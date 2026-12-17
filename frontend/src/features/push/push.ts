import { apiFetch } from '@/lib/api'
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
  if (permission !== 'granted') {
    throw new PushError(
      'permission_denied',
      `Notification permission was ${permission}`,
    )
  }

  const registration = await navigator.serviceWorker.ready
  if (!registration.pushManager) {
    throw new PushError(
      'unsupported',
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

  try {
    const registration = await navigator.serviceWorker.ready
    if (!registration?.pushManager) {
      return
    }

    const subscription = await registration.pushManager.getSubscription()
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
      } catch {
        // Logout must proceed even if the session expired or the network failed.
      }
    }
  } catch {
    // No ready registration or push manager; nothing to clean up locally.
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

export function pushErrorMessage(error: unknown): string {
  if (error instanceof PushError) {
    if (error.code === 'permission_denied') {
      return PUSH_MESSAGES.denied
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
