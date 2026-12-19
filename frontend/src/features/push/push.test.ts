import { waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '../../test/msw'
import {
  PushError,
  SERVICE_WORKER_TIMEOUT_MS,
  handlePushNavigationMessages,
  handlePushSubscriptionChange,
  isPushSupported,
  subscribeToPush,
  unsubscribeFromPush,
  urlBase64ToUint8Array,
} from './push'

const VAPID_PUBLIC_KEY = 'A'.repeat(87)
const ENDPOINT = 'https://fcm.googleapis.com/fcm/send/abc123'
const P256DH = 'B'.repeat(87)
const AUTH = 'auth-secret-123'

type WindowProp = 'isSecureContext' | 'PushManager' | 'Notification'
const WINDOW_PROPS: WindowProp[] = [
  'isSecureContext',
  'PushManager',
  'Notification',
]
const originalWindowProps = new Map<WindowProp, PropertyDescriptor | undefined>()
const originalServiceWorker = Object.getOwnPropertyDescriptor(
  navigator,
  'serviceWorker',
)

for (const prop of WINDOW_PROPS) {
  originalWindowProps.set(prop, Object.getOwnPropertyDescriptor(window, prop))
}

function restoreWindowProps() {
  for (const prop of WINDOW_PROPS) {
    const descriptor = originalWindowProps.get(prop)
    if (descriptor) {
      Object.defineProperty(window, prop, descriptor)
    } else {
      Reflect.deleteProperty(window, prop)
    }
  }

  if (originalServiceWorker) {
    Object.defineProperty(navigator, 'serviceWorker', originalServiceWorker)
  } else {
    Reflect.deleteProperty(navigator, 'serviceWorker')
  }
}

function defineWindowProp(prop: WindowProp, value: unknown) {
  Object.defineProperty(window, prop, {
    configurable: true,
    writable: true,
    value,
  })
}

function makePushSubscription(
  overrides: {
    endpoint?: string
    p256dh?: string
    auth?: string
  } = {},
) {
  const endpoint = overrides.endpoint ?? ENDPOINT
  const p256dh = overrides.p256dh ?? P256DH
  const auth = overrides.auth ?? AUTH

  return {
    endpoint,
    options: {},
    unsubscribe: vi.fn(async () => true),
    toJSON: vi.fn(() => ({
      endpoint,
      expirationTime: null,
      keys: { p256dh, auth },
    })),
  }
}

function installPushEnvironment({
  permission = 'default' as NotificationPermission,
  permissionResult = 'granted' as NotificationPermission,
  registration,
  supported = true,
  secureContext = true,
  ready,
  getRegistration,
}: {
  permission?: NotificationPermission
  permissionResult?: NotificationPermission
  registration?: Record<string, unknown>
  supported?: boolean
  secureContext?: boolean
  ready?: Promise<unknown>
  getRegistration?: () => Promise<unknown>
} = {}) {
  const requestPermission = vi.fn(async () => permissionResult)
  const listeners = new Map<string, Set<(event: MessageEvent) => void>>()
  const serviceWorker = {
    ready: ready ?? Promise.resolve(registration),
    ...(getRegistration ? { getRegistration } : {}),
    addEventListener: vi.fn(
      (type: string, listener: (event: MessageEvent) => void) => {
        const set = listeners.get(type) ?? new Set()
        set.add(listener)
        listeners.set(type, set)
      },
    ),
    removeEventListener: vi.fn(
      (type: string, listener: (event: MessageEvent) => void) => {
        listeners.get(type)?.delete(listener)
      },
    ),
    dispatch: (type: string, event: MessageEvent) => {
      for (const listener of listeners.get(type) ?? []) {
        listener(event)
      }
    },
  }

  defineWindowProp('isSecureContext', secureContext)
  if (supported) {
    defineWindowProp('PushManager', class PushManager {})
    defineWindowProp('Notification', {
      permission,
      requestPermission,
    })
  } else {
    Reflect.deleteProperty(window, 'PushManager')
    Reflect.deleteProperty(window, 'Notification')
  }
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    writable: true,
    value: serviceWorker,
  })

  return { requestPermission, serviceWorker }
}

function makeRegistration({
  existing = null,
  subscribeResult,
}: {
  existing?: ReturnType<typeof makePushSubscription> | null
  subscribeResult?: ReturnType<typeof makePushSubscription>
}) {
  const getSubscription = vi.fn(async () => existing)
  const subscribe = vi.fn(async (options?: PushSubscriptionOptionsInit) => {
    void options
    return subscribeResult ?? makePushSubscription()
  })

  return {
    pushManager: { getSubscription, subscribe },
  }
}


beforeEach(() => {
  document.cookie = 'rf_csrf=csrf-push-test; path=/'
})

afterEach(() => {
  vi.useRealTimers()
  restoreWindowProps()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
  vi.clearAllMocks()
})

describe('urlBase64ToUint8Array', () => {
  it('decodes URL-safe base64 and tolerates missing padding', () => {
    expect(Array.from(urlBase64ToUint8Array('AQID'))).toEqual([1, 2, 3])
    expect(Array.from(urlBase64ToUint8Array('AQIDBA'))).toEqual([
      1, 2, 3, 4,
    ])
    expect(Array.from(urlBase64ToUint8Array('SGVsbG8'))).toEqual([
      72, 101, 108, 108, 111,
    ])
    expect(
      Array.from(urlBase64ToUint8Array('SGVsbG8td29ybGRf')).map((byte) =>
        String.fromCharCode(byte),
      ).join(''),
    ).toBe('Hello-world_')
  })

  it('throws a PushError for invalid base64url input', () => {
    expect(() => urlBase64ToUint8Array('@@@')).toThrow(PushError)
  })
})

describe('isPushSupported', () => {
  it('requires a secure context and serviceWorker, PushManager, and Notification', () => {
    installPushEnvironment({ registration: makeRegistration({}) })
    expect(isPushSupported()).toBe(true)

    installPushEnvironment({
      registration: makeRegistration({}),
      secureContext: false,
    })
    expect(isPushSupported()).toBe(false)

    installPushEnvironment({
      registration: makeRegistration({}),
      supported: false,
    })
    expect(isPushSupported()).toBe(false)

    installPushEnvironment({ registration: makeRegistration({}) })
    Reflect.deleteProperty(navigator, 'serviceWorker')
    expect(isPushSupported()).toBe(false)
  })
})

describe('subscribeToPush', () => {
  it('requests permission, subscribes with the VAPID key, and registers the subscription', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ subscribeResult: subscription })
    const { requestPermission } = installPushEnvironment({ registration })
    let postedBody: unknown = null
    let csrfHeader: string | null = null

    server.use(
      http.post('/api/v1/push/subscriptions', async ({ request }) => {
        postedBody = await request.json()
        csrfHeader = request.headers.get('x-csrf-token')
        return HttpResponse.json(
          {
            id: 'sub-1',
            endpoint_host: 'fcm.googleapis.com',
            created_at: '2026-12-14T12:00:00Z',
            last_success_at: null,
            last_failure_at: null,
            failure_count: 0,
          },
          { status: 201 },
        )
      }),
    )

    const result = await subscribeToPush(VAPID_PUBLIC_KEY)

    expect(result.id).toBe('sub-1')
    expect(requestPermission).toHaveBeenCalledTimes(1)
    expect(registration.pushManager.getSubscription).toHaveBeenCalledTimes(1)
    expect(registration.pushManager.subscribe).toHaveBeenCalledTimes(1)
    const options = registration.pushManager.subscribe.mock.calls[0]?.[0]
    expect(options).toBeDefined()
    if (!options) {
      throw new Error('subscribe options missing')
    }
    expect(options.userVisibleOnly).toBe(true)
    expect(options.applicationServerKey).toBeInstanceOf(Uint8Array)
    expect(options.applicationServerKey).toHaveLength(65)
    expect(csrfHeader).toBe('csrf-push-test')
    expect(postedBody).toEqual({
      endpoint: ENDPOINT,
      keys: { p256dh: P256DH, auth: AUTH },
      user_agent: navigator.userAgent,
    })
  })

  it('reuses an existing browser subscription instead of subscribing again', async () => {
    const existing = makePushSubscription()
    const registration = makeRegistration({ existing })
    installPushEnvironment({ registration, permission: 'granted' })
    let postCount = 0
    server.use(
      http.post('/api/v1/push/subscriptions', () => {
        postCount += 1
        return HttpResponse.json(
          {
            id: 'sub-existing',
            endpoint_host: 'fcm.googleapis.com',
            created_at: '2026-12-14T12:00:00Z',
            last_success_at: null,
            last_failure_at: null,
            failure_count: 0,
          },
          { status: 201 },
        )
      }),
    )

    const result = await subscribeToPush(VAPID_PUBLIC_KEY)

    expect(result.id).toBe('sub-existing')
    expect(registration.pushManager.subscribe).not.toHaveBeenCalled()
    expect(postCount).toBe(1)
  })

  it('rejects with a permission_denied code when the user denies notifications', async () => {
    const registration = makeRegistration({})
    installPushEnvironment({
      registration,
      permissionResult: 'denied',
    })
    let postCount = 0
    server.use(
      http.post('/api/v1/push/subscriptions', () => {
        postCount += 1
        return HttpResponse.json({}, { status: 201 })
      }),
    )

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).rejects.toMatchObject({
      name: 'PushError',
      code: 'permission_denied',
    })
    expect(registration.pushManager.getSubscription).not.toHaveBeenCalled()
    expect(postCount).toBe(0)
  })

  it('rejects with an unsupported code when Web Push is unavailable or insecure', async () => {
    installPushEnvironment({
      registration: makeRegistration({}),
      secureContext: false,
    })

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).rejects.toMatchObject({
      name: 'PushError',
      code: 'unsupported',
    })
  })

  it('distinguishes a dismissed permission prompt from a denied one', async () => {
    const registration = makeRegistration({})
    installPushEnvironment({
      registration,
      permissionResult: 'default',
    })

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).rejects.toMatchObject({
      name: 'PushError',
      code: 'permission_not_granted',
    })
    expect(registration.pushManager.getSubscription).not.toHaveBeenCalled()
  })

  it('falls back to navigator.serviceWorker.ready when getRegistration initially returns undefined', async () => {
    const registration = makeRegistration({})
    const getRegistration = vi.fn(async () => undefined)
    installPushEnvironment({
      registration,
      getRegistration,
      ready: Promise.resolve(registration),
    })
    server.use(
      http.post('/api/v1/push/subscriptions', () =>
        HttpResponse.json(
          {
            id: 'sub-ready',
            endpoint_host: 'fcm.googleapis.com',
            created_at: '2026-12-14T12:00:00Z',
            last_success_at: null,
            last_failure_at: null,
            failure_count: 0,
          },
          { status: 201 },
        ),
      ),
    )

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).resolves.toMatchObject({
      id: 'sub-ready',
    })
    expect(getRegistration).toHaveBeenCalledTimes(1)
    expect(registration.pushManager.subscribe).toHaveBeenCalledTimes(1)
  })

  it('rejects after the bounded timeout when no service worker registration ever becomes ready', async () => {
    vi.useFakeTimers()
    try {
      installPushEnvironment({
        registration: makeRegistration({}),
        ready: new Promise(() => {}),
      })

      const pending = subscribeToPush(VAPID_PUBLIC_KEY)
      const assertion = expect(pending).rejects.toMatchObject({
        name: 'PushError',
        code: 'service_worker_unavailable',
      })
      await vi.advanceTimersByTimeAsync(SERVICE_WORKER_TIMEOUT_MS)
      await assertion
    } finally {
      vi.useRealTimers()
    }
  })

  it('rejects an invalid VAPID key before requesting permission', async () => {
    const registration = makeRegistration({})
    const { requestPermission } = installPushEnvironment({ registration })

    await expect(subscribeToPush('@@@')).rejects.toMatchObject({
      name: 'PushError',
      code: 'invalid_vapid_key',
    })
    expect(requestPermission).not.toHaveBeenCalled()
  })

  it('propagates an API error with its code when registration fails', async () => {
    const registration = makeRegistration({})
    installPushEnvironment({ registration })
    server.use(
      http.post('/api/v1/push/subscriptions', () =>
        HttpResponse.json(
          {
            error: {
              code: 'webpush_not_configured',
              message: 'WebPush is not configured on this server',
            },
          },
          { status: 503 },
        ),
      ),
    )

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).rejects.toMatchObject({
      code: 'webpush_not_configured',
    })
  })

  it('rejects a subscription without encryption keys', async () => {
    const subscription = makePushSubscription({ p256dh: '', auth: '' })
    const registration = makeRegistration({ subscribeResult: subscription })
    installPushEnvironment({ registration })

    await expect(subscribeToPush(VAPID_PUBLIC_KEY)).rejects.toMatchObject({
      name: 'PushError',
      code: 'invalid_subscription',
    })
  })
})

describe('unsubscribeFromPush', () => {
  it('unsubscribes locally and deletes the server subscription by endpoint', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ existing: subscription })
    installPushEnvironment({ registration, permission: 'granted' })
    let posted: unknown = null

    server.use(
      http.post('/api/v1/push/unsubscribe', async ({ request }) => {
        posted = await request.json()
        return new HttpResponse(null, { status: 204 })
      }),
    )

    await unsubscribeFromPush({ deleteServer: true })

    expect(subscription.unsubscribe).toHaveBeenCalledTimes(1)
    expect(posted).toEqual({ endpoint: ENDPOINT })
  })

  it('does not call the API when deleteServer is false', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ existing: subscription })
    installPushEnvironment({ registration, permission: 'granted' })
    let postCount = 0
    server.use(
      http.post('/api/v1/push/unsubscribe', () => {
        postCount += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    await unsubscribeFromPush({ deleteServer: false })

    expect(subscription.unsubscribe).toHaveBeenCalledTimes(1)
    expect(postCount).toBe(0)
  })

  it('resolves without a browser subscription or service worker support', async () => {
    const registration = makeRegistration({ existing: null })
    installPushEnvironment({ registration, permission: 'granted' })
    let postCount = 0
    server.use(
      http.post('/api/v1/push/unsubscribe', () => {
        postCount += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )

    await expect(
      unsubscribeFromPush({ deleteServer: true }),
    ).resolves.toBeUndefined()
    expect(postCount).toBe(0)

    Reflect.deleteProperty(navigator, 'serviceWorker')
    await expect(
      unsubscribeFromPush({ deleteServer: true }),
    ).resolves.toBeUndefined()
  })

  it('tolerates a 401 during logout cleanup', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ existing: subscription })
    installPushEnvironment({ registration, permission: 'granted' })
    server.use(
      http.post('/api/v1/push/unsubscribe', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'expired' } },
          { status: 401 },
        ),
      ),
    )

    await expect(
      unsubscribeFromPush({ deleteServer: true }),
    ).resolves.toBeUndefined()
  })

  it('tolerates a network failure during logout cleanup', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ existing: subscription })
    installPushEnvironment({ registration, permission: 'granted' })
    server.use(http.post('/api/v1/push/unsubscribe', () => HttpResponse.error()))

    await expect(
      unsubscribeFromPush({ deleteServer: true }),
    ).resolves.toBeUndefined()
  })

  it('surfaces non-tolerated server cleanup errors to the caller', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ existing: subscription })
    installPushEnvironment({ registration, permission: 'granted' })
    server.use(
      http.post('/api/v1/push/unsubscribe', () =>
        HttpResponse.json(
          { error: { code: 'internal_error', message: 'delete boom' } },
          { status: 500 },
        ),
      ),
    )

    await expect(
      unsubscribeFromPush({ deleteServer: true }),
    ).rejects.toMatchObject({ status: 500 })
  })

  it('resolves after the bounded timeout when the service worker ready promise never settles', async () => {
    vi.useFakeTimers()
    try {
      installPushEnvironment({
        registration: makeRegistration({}),
        ready: new Promise(() => {}),
      })

      const pending = unsubscribeFromPush({ deleteServer: true })
      await vi.advanceTimersByTimeAsync(SERVICE_WORKER_TIMEOUT_MS)
      await expect(pending).resolves.toBeUndefined()
    } finally {
      vi.useRealTimers()
    }
  })
})

describe('handlePushSubscriptionChange', () => {
  it('resubscribes from /api/v1/push/config when the service worker reports a change', async () => {
    const subscription = makePushSubscription()
    const registration = makeRegistration({ subscribeResult: subscription })
    const { serviceWorker } = installPushEnvironment({
      registration,
      permission: 'granted',
    })
    let postCount = 0
    server.use(
      http.get('/api/v1/push/config', () =>
        HttpResponse.json({
          enabled: true,
          vapid_public_key: VAPID_PUBLIC_KEY,
        }),
      ),
      http.post('/api/v1/push/subscriptions', () => {
        postCount += 1
        return HttpResponse.json(
          {
            id: 'sub-resubscribed',
            endpoint_host: 'fcm.googleapis.com',
            created_at: '2026-12-14T12:00:00Z',
            last_success_at: null,
            last_failure_at: null,
            failure_count: 0,
          },
          { status: 201 },
        )
      }),
    )

    const cleanup = handlePushSubscriptionChange()
    expect(serviceWorker.addEventListener).toHaveBeenCalledWith(
      'message',
      expect.any(Function),
    )

    serviceWorker.dispatch('message', {
      data: { type: 'ignored-message' },
    } as MessageEvent)
    serviceWorker.dispatch('message', {
      data: { type: 'rf-push-subscription-change' },
    } as MessageEvent)

    await waitFor(() => expect(postCount).toBe(1))
    cleanup()
    expect(serviceWorker.removeEventListener).toHaveBeenCalledWith(
      'message',
      expect.any(Function),
    )
  })

  it('does nothing when the service worker API is unavailable', () => {
    Reflect.deleteProperty(navigator, 'serviceWorker')
    const cleanup = handlePushSubscriptionChange()
    expect(() => cleanup()).not.toThrow()
  })
})


describe('handlePushNavigationMessages', () => {
  it('navigates to validated same-origin paths and ignores unsafe targets', () => {
    const { serviceWorker } = installPushEnvironment({
      registration: makeRegistration({}),
    })
    const navigate = vi.fn()
    const cleanup = handlePushNavigationMessages(navigate)

    serviceWorker.dispatch('message', {
      data: { type: 'rf-push-navigate', url: '/watchdogs?station=1' },
    } as MessageEvent)
    expect(navigate).toHaveBeenCalledWith('/watchdogs?station=1')

    navigate.mockClear()
    for (const url of [
      'https://evil.example/phish',
      '//evil.example/phish',
      'javascript:alert(1)',
      'data:text/html,boom',
    ]) {
      serviceWorker.dispatch('message', {
        data: { type: 'rf-push-navigate', url },
      } as MessageEvent)
    }
    expect(navigate).not.toHaveBeenCalled()

    cleanup()
    expect(serviceWorker.removeEventListener).toHaveBeenCalledWith(
      'message',
      expect.any(Function),
    )
  })

  it('does nothing without service worker support', () => {
    Reflect.deleteProperty(navigator, 'serviceWorker')
    const cleanup = handlePushNavigationMessages(vi.fn())
    expect(() => cleanup()).not.toThrow()
  })
})
