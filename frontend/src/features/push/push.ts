import { ApiError, apiFetch } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type {
  PushConfigResponse,
  PushSubscriptionSummary,
} from '@/types/api'

export const PUSH_MESSAGES = {
  unsupported:
    'Powiadomienia w przeglądarce wymagają HTTPS i obsługi Web Push w tej przeglądarce.',
  disabled: 'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
  denied:
    'Zablokowano powiadomienia w tej przeglądarce — zmień uprawnienia w ustawieniach przeglądarki.',
  permissionDismissed:
    'Nie przyznano zgody na powiadomienia. Kliknij ponownie, aby zaakceptować prośbę przeglądarki.',
  securityNote: 'Wylogowanie wyłącza subskrypcję na tym urządzeniu',
  createWatchdogHint:
    'Utwórz watchdoga z kanałem Powiadomienie w przeglądarce',
  subscribeFallback:
    'Nie udało się włączyć powiadomień w przeglądarce. Spróbuj ponownie.',
  unsubscribeFallback:
    'Nie udało się wyłączyć powiadomień na tym urządzeniu.',
  testFallback: 'Nie udało się wysłać testowego powiadomienia.',
} as const

export class PushError extends Error {
  readonly code: string

  constructor(code: string, message?: string) {
    super(message ?? code)
    this.name = 'PushError'
    this.code = code
  }
}

export const SERVICE_WORKER_TIMEOUT_MS = 500

function settleWithTimeout<T>(
  operation: Promise<T>,
  timeoutMs: number,
): Promise<T | null> {
  return new Promise((resolve) => {
    let settled = false
    const timer = setTimeout(() => {
      if (!settled) {
        settled = true
        resolve(null)
      }
    }, timeoutMs)

    operation.then(
      (value) => {
        if (!settled) {
          settled = true
          clearTimeout(timer)
          resolve(value)
        }
      },
      () => {
        if (!settled) {
          settled = true
          clearTimeout(timer)
          resolve(null)
        }
      },
    )
  })
}

/**
 * Resolve a ready service worker registration without ever waiting forever.
 * `getRegistration()` can return undefined while the worker is still
 * installing (or before the first registration exists), so fall back to
 * `navigator.serviceWorker.ready` raced against a short timeout; every wait is
 * bounded and a missing worker resolves null instead of hanging forever.
 */
async function getServiceWorkerRegistration(): Promise<ServiceWorkerRegistration | null> {
  if (typeof navigator === 'undefined' || !('serviceWorker' in navigator)) {
    return null
  }

  const container = navigator.serviceWorker
  if (typeof container.getRegistration === 'function') {
    try {
      const registration = await settleWithTimeout(
        Promise.resolve(container.getRegistration()),
        SERVICE_WORKER_TIMEOUT_MS,
      )
      if (registration) {
        return registration
      }
    } catch {
      // Fall through to `ready`, which may still resolve once active.
    }
  }

  if (!container.ready || typeof container.ready.then !== 'function') {
    return null
  }

  return settleWithTimeout(
    Promise.resolve(container.ready),
    SERVICE_WORKER_TIMEOUT_MS,
  )
}

function isToleratedUnsubscribeError(error: unknown): boolean {
  if (error instanceof ApiError) {
    return error.status === 401
  }
  if (error instanceof Error) {
    return error.name === 'TypeError' || error.name === 'AbortError'
  }
  return false
}

export function isPushSupported(): boolean {
  if (typeof window === 'undefined' || typeof navigator === 'undefined') {
    return false
  }

  return Boolean(
    window.isSecureContext &&
      'serviceWorker' in navigator &&
      'PushManager' in window &&
      'Notification' in window,
  )
}

export function currentNotificationPermission(): NotificationPermission {
  if (
    typeof window === 'undefined' ||
    !('Notification' in window) ||
    typeof window.Notification.permission !== 'string'
  ) {
    return 'default'
  }

  return window.Notification.permission
}

/**
 * Convert an unpadded base64url VAPID key into the raw bytes expected by
 * `PushManager.subscribe({ applicationServerKey })`.
 */
export function urlBase64ToUint8Array(base64url: string): Uint8Array {
  if (typeof base64url !== 'string') {
    throw new PushError('invalid_vapid_key', 'VAPID key must be a string')
  }

  const normalized = base64url.trim()
  if (!normalized || !/^[A-Za-z0-9_-]+={0,2}$/.test(normalized)) {
    throw new PushError('invalid_vapid_key', 'VAPID key is invalid')
  }

  const unpadded = normalized.replace(/=+$/, '')
  const base64 =
    unpadded.replace(/-/g, '+').replace(/_/g, '/') +
    '='.repeat((4 - (unpadded.length % 4)) % 4)

  let raw: string
  try {
    raw = atob(base64)
  } catch {
    throw new PushError('invalid_vapid_key', 'VAPID key is invalid')
  }

  const output = new Uint8Array(raw.length)
  for (let index = 0; index < raw.length; index += 1) {
    output[index] = raw.charCodeAt(index)
  }

  return output
}

function subscriptionPayload(subscription: PushSubscription): {
  endpoint: string
  keys: { p256dh: string; auth: string }
} {
  const json =
    typeof subscription.toJSON === 'function' ? subscription.toJSON() : null
  const endpoint =
    typeof json?.endpoint === 'string' ? json.endpoint.trim() : ''
  const p256dh =
    typeof json?.keys?.p256dh === 'string' ? json.keys.p256dh.trim() : ''
  const auth =
    typeof json?.keys?.auth === 'string' ? json.keys.auth.trim() : ''

  if (!endpoint || !p256dh || !auth) {
    throw new PushError(
      'invalid_subscription',
      'Browser push subscription is incomplete',
    )
  }

  return { endpoint, keys: { p256dh, auth } }
}

/**
 * Request notification permission, create or reuse the browser push
 * subscription, and register it with the API. Failures carry a `PushError`
 * code or propagate the `ApiError` code from the registration request.
 */
export async function subscribeToPush(
  vapidPublicKey: string,
): Promise<PushSubscriptionSummary> {
  if (!isPushSupported()) {
    throw new PushError(
      'unsupported',
      'Web Push is unavailable in this browser or insecure context',
    )
  }

  const applicationServerKey = urlBase64ToUint8Array(vapidPublicKey)
  const permission = await window.Notification.requestPermission()
  if (permission === 'denied') {
    throw new PushError(
      'permission_denied',
      `Notification permission was ${permission}`,
    )
  }
  if (permission !== 'granted') {
    throw new PushError(
      'permission_not_granted',
      `Notification permission was ${permission}`,
    )
  }

  const registration = await getServiceWorkerRegistration()
  if (!registration?.pushManager) {
    throw new PushError(
      'service_worker_unavailable',
      'PushManager is unavailable for this service worker',
    )
  }

  let subscription = await registration.pushManager.getSubscription()
  if (!subscription) {
    subscription = await registration.pushManager.subscribe({
      userVisibleOnly: true,
      applicationServerKey: applicationServerKey as unknown as BufferSource,
    })
  }

  const payload = subscriptionPayload(subscription)

  return apiFetch<PushSubscriptionSummary>('/api/v1/push/subscriptions', {
    method: 'POST',
    body: {
      ...payload,
      user_agent: navigator.userAgent,
    },
  })
}

/**
 * Remove the browser subscription on this device. When `deleteServer` is true
 * the registration is also removed on the API before logout; network and 401
 * failures are tolerated so logout is never blocked.
 */
export async function unsubscribeFromPush({
  deleteServer,
}: {
  deleteServer: boolean
}): Promise<void> {
  if (typeof navigator === 'undefined' || !('serviceWorker' in navigator)) {
    return
  }

  const registration = await getServiceWorkerRegistration()
  if (!registration?.pushManager) {
    return
  }

  const subscription = await registration.pushManager
    .getSubscription()
    .catch(() => null)
  if (!subscription) {
    return
  }

  const endpoint = subscription.endpoint
  try {
    await subscription.unsubscribe()
  } catch {
    // Best effort: continue to the server cleanup with the captured endpoint.
  }

  if (deleteServer) {
    try {
      await apiFetch<void>('/api/v1/push/unsubscribe', {
        method: 'POST',
        body: { endpoint },
      })
    } catch (error) {
      // Logout and expired sessions tolerate network/401 failures. Other API
      // errors surface to the card so it does not report a false success.
      if (!isToleratedUnsubscribeError(error)) {
        throw error
      }
    }
  }
}

/** Whether this browser currently holds an active PushSubscription. */
export async function hasLocalPushSubscription(): Promise<boolean> {
  if (!isPushSupported()) {
    return false
  }

  const registration = await getServiceWorkerRegistration()
  if (!registration?.pushManager) {
    return false
  }

  try {
    const subscription = await settleWithTimeout(
      Promise.resolve(registration.pushManager.getSubscription()),
      SERVICE_WORKER_TIMEOUT_MS,
    )
    return Boolean(subscription)
  } catch {
    return false
  }
}

/**
 * Listen for the service worker's `pushsubscriptionchange` relay and register
 * a fresh subscription when WebPush is enabled on the server. Returns an
 * unsubscribe cleanup function.
 */
export function handlePushSubscriptionChange(): () => void {
  if (
    typeof navigator === 'undefined' ||
    !('serviceWorker' in navigator) ||
    typeof navigator.serviceWorker.addEventListener !== 'function'
  ) {
    return () => {}
  }

  const listener = (event: MessageEvent) => {
    const data = event.data as { type?: unknown } | null
    if (!data || data.type !== 'rf-push-subscription-change') {
      return
    }

    void (async () => {
      try {
        if (!isPushSupported()) {
          return
        }
        const config = await apiFetch<PushConfigResponse>(
          '/api/v1/push/config',
        )
        if (!config.enabled || !config.vapid_public_key) {
          return
        }
        await subscribeToPush(config.vapid_public_key)
      } catch {
        // Best effort; the next manual enable or visit can re-register.
      }
    })()
  }

  navigator.serviceWorker.addEventListener('message', listener)

  return () => {
    navigator.serviceWorker.removeEventListener('message', listener)
  }
}

function resolveSameOriginPath(raw: unknown): string | null {
  if (typeof raw !== 'string' || typeof window === 'undefined') {
    return null
  }

  const trimmed = raw.trim()
  if (!trimmed || /^(?:javascript|data|vbscript):/i.test(trimmed)) {
    return null
  }

  try {
    const resolved = new URL(trimmed, window.location.origin)
    if (resolved.origin !== window.location.origin) {
      return null
    }
    return `${resolved.pathname}${resolved.search}${resolved.hash}`
  } catch {
    return null
  }
}

/**
 * Handle the service worker's `rf-push-navigate` fallback message when a
 * window client did not support `navigate()`. Only same-origin paths are
 * accepted; cross-origin and script URLs are ignored.
 */
export function handlePushNavigationMessages(
  navigate?: (url: string) => void,
): () => void {
  if (
    typeof window === 'undefined' ||
    typeof navigator === 'undefined' ||
    !('serviceWorker' in navigator) ||
    typeof navigator.serviceWorker.addEventListener !== 'function'
  ) {
    return () => {}
  }

  const listener = (event: MessageEvent) => {
    const data = event.data as { type?: unknown; url?: unknown } | null
    if (!data || data.type !== 'rf-push-navigate') {
      return
    }

    const target = resolveSameOriginPath(data.url)
    if (!target) {
      return
    }

    if (navigate) {
      navigate(target)
    } else {
      window.location.assign(target)
    }
  }

  navigator.serviceWorker.addEventListener('message', listener)

  return () => {
    navigator.serviceWorker.removeEventListener('message', listener)
  }
}

export function pushErrorMessage(error: unknown): string {
  if (error instanceof PushError) {
    if (error.code === 'permission_denied') {
      return PUSH_MESSAGES.denied
    }
    if (error.code === 'permission_not_granted') {
      return PUSH_MESSAGES.permissionDismissed
    }
    if (error.code === 'unsupported') {
      return PUSH_MESSAGES.unsupported
    }
    if (error.code === 'invalid_vapid_key') {
      return PUSH_MESSAGES.disabled
    }
    return PUSH_MESSAGES.subscribeFallback
  }

  return apiErrorMessage(error, PUSH_MESSAGES.subscribeFallback)
}
