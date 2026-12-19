import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  PushConfigResponse,
  PushSubscriptionSummary,
  WatchdogsResponse,
} from '@/types/api'

import { PushNotificationsCard } from './PushNotificationsCard'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const VAPID_PUBLIC_KEY = 'A'.repeat(87)
const ENDPOINT = 'https://fcm.googleapis.com/fcm/send/abc123'
const P256DH = 'B'.repeat(87)
const AUTH = 'auth-secret-123'

const DISABLED_CONFIG: PushConfigResponse = {
  enabled: false,
  vapid_public_key: null,
}

const ENABLED_CONFIG: PushConfigResponse = {
  enabled: true,
  vapid_public_key: VAPID_PUBLIC_KEY,
}

const SUMMARY_ONE: PushSubscriptionSummary = {
  id: 'sub-1',
  endpoint_host: 'fcm.googleapis.com',
  created_at: '2026-12-10T10:00:00Z',
  last_success_at: '2026-12-14T12:00:00Z',
  last_failure_at: null,
  failure_count: 0,
}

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

function restoreEnv() {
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

function makePushSubscription() {
  return {
    endpoint: ENDPOINT,
    options: {},
    unsubscribe: vi.fn(async () => true),
    toJSON: vi.fn(() => ({
      endpoint: ENDPOINT,
      expirationTime: null,
      keys: { p256dh: P256DH, auth: AUTH },
    })),
  }
}

function installPushEnvironment({
  permission = 'default' as NotificationPermission,
  permissionResult = 'granted' as NotificationPermission,
  existing = null as ReturnType<typeof makePushSubscription> | null,
  supported = true,
} = {}) {
  const subscription = makePushSubscription()
  let current = existing
  if (existing) {
    existing.unsubscribe = vi.fn(async () => {
      current = null
      return true
    })
  }
  const pushManager = {
    getSubscription: vi.fn(async () => current),
    subscribe: vi.fn(async () => {
      current = subscription
      return subscription
    }),
  }
  const registration = { pushManager }
  const requestPermission = vi.fn(async () => permissionResult)
  const serviceWorker = {
    ready: Promise.resolve(registration),
  }

  defineWindowProp('isSecureContext', true)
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

  return { subscription, pushManager, requestPermission }
}

function configHandler(config: PushConfigResponse) {
  return http.get('/api/v1/push/config', () => HttpResponse.json(config))
}

function subscriptionsHandler(items: PushSubscriptionSummary[]) {
  return http.get('/api/v1/push/subscriptions', () =>
    HttpResponse.json({ items }),
  )
}

function watchdogsHandler(items: WatchdogsResponse['items'] = []) {
  return http.get('/api/v1/watchdogs', () =>
    HttpResponse.json({
      items,
      total: items.length,
      limit: 50,
      offset: 0,
    }),
  )
}

function makeWebpushWatchdog(
  overrides: Partial<WatchdogsResponse['items'][number]> = {},
) {
  return {
    id: 'watchdog-webpush',
    name: 'Watchdog przeglądarki',
    channel_type: 'WEBPUSH',
    target_endpoint: null,
    target_masked: false,
    center: { lat: 52.2297, lon: 21.0122 },
    radius_meters: 50_000,
    teryt_code: null,
    station_id: null,
    station_name: null,
    bts_site_key: null,
    bts_operator_key: null,
    satellite_norad_id: null,
    satellite_name: null,
    satellite_min_elevation_deg: 10,
    satellite_notify_before_min: 15,
    freq_min_hz: null,
    freq_max_hz: null,
    event_types: ['STATION_NEW'],
    is_active: true,
    quiet_hours_start_min: null,
    quiet_hours_end_min: null,
    quiet_hours_timezone: 'Europe/Warsaw',
    digest_enabled: false,
    digest_hour: 8,
    last_digest_at: null,
    last_fired_at: null,
    created_at: '2026-12-10T10:00:00Z',
    updated_at: '2026-12-10T10:00:00Z',
    ...overrides,
  }
}

function renderCard() {
  return renderWithProviders(<PushNotificationsCard />)
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  restoreEnv()
})

describe('PushNotificationsCard', () => {
  it('shows the unsupported/insecure message without calling the API', async () => {
    let requests = 0
    installPushEnvironment({ supported: false })
    server.use(
      http.get('/api/v1/push/config', () => {
        requests += 1
        return HttpResponse.json(DISABLED_CONFIG)
      }),
      http.get('/api/v1/push/subscriptions', () => {
        requests += 1
        return HttpResponse.json({ items: [] })
      }),
      http.get('/api/v1/watchdogs', () => {
        requests += 1
        return HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 })
      }),
    )

    renderCard()

    expect(
      screen.getByText(
        'Powiadomienia w przeglądarce wymagają HTTPS i obsługi Web Push w tej przeglądarce.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Powiadomienia przeglądarki',
      }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    ).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 25))
    expect(requests).toBe(0)
  })

  it('shows a loading indicator while the server config is pending', async () => {
    installPushEnvironment()
    server.use(
      http.get('/api/v1/push/config', async () => {
        await new Promise((resolve) => setTimeout(resolve, 50))
        return HttpResponse.json(DISABLED_CONFIG)
      }),
    )

    renderCard()

    expect(
      screen.getByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByText(
        'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
      ),
    ).toBeInTheDocument()
  })

  it('shows the disabled state when server config reports WebPush disabled', async () => {
    installPushEnvironment()
    server.use(configHandler(DISABLED_CONFIG))

    renderCard()

    expect(
      await screen.findByText(
        'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    ).not.toBeInTheDocument()
  })

  it('shows the denied permission message and does not offer enable', async () => {
    installPushEnvironment({ permission: 'denied' })
    server.use(configHandler(ENABLED_CONFIG))

    renderCard()

    expect(
      await screen.findByText(
        'Zablokowano powiadomienia w tej przeglądarce — zmień uprawnienia w ustawieniach przeglądarki.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    ).not.toBeInTheDocument()
  })

  it('shows an error with retry when the config request fails and recovers', async () => {
    installPushEnvironment()
    let calls = 0
    server.use(
      http.get('/api/v1/push/config', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal_error', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(DISABLED_CONFIG)
      }),
    )

    renderCard()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom')

    const user = userEvent.setup()
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await screen.findByText(
        'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
      ),
    ).toBeInTheDocument()
  })

  it('requests permission, subscribes, shows a Polish toast, and refreshes subscriptions', async () => {
    const env = installPushEnvironment({ permission: 'default' })
    const items: PushSubscriptionSummary[] = []
    server.use(
      configHandler(ENABLED_CONFIG),
      http.get('/api/v1/push/subscriptions', () =>
        HttpResponse.json({ items }),
      ),
      http.post('/api/v1/push/subscriptions', async () => {
        items.push(SUMMARY_ONE)
        return HttpResponse.json(SUMMARY_ONE, { status: 201 })
      }),
      watchdogsHandler([]),
    )

    renderCard()

    const enable = await screen.findByRole('button', {
      name: 'Włącz powiadomienia w przeglądarce',
    })
    const user = userEvent.setup()
    await user.click(enable)

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Powiadomienia w przeglądarce zostały włączone.',
      )
    })
    expect(env.requestPermission).toHaveBeenCalledTimes(1)
    expect(env.pushManager.subscribe).toHaveBeenCalledTimes(1)
    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('1')
    expect(
      screen.getByRole('button', { name: 'Wyłącz na tym urządzeniu' }),
    ).toBeEnabled()
    expect(
      screen.getByText('Wylogowanie wyłącza subskrypcję na tym urządzeniu'),
    ).toBeInTheDocument()
  })

  it('keeps the enable action when the permission prompt is dismissed', async () => {
    installPushEnvironment({
      permission: 'default',
      permissionResult: 'default',
    })
    server.use(configHandler(ENABLED_CONFIG))

    renderCard()

    const enable = await screen.findByRole('button', {
      name: 'Włącz powiadomienia w przeglądarce',
    })
    const user = userEvent.setup()
    await user.click(enable)

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie przyznano zgody na powiadomienia. Kliknij ponownie, aby zaakceptować prośbę przeglądarki.',
      )
    })
    expect(
      screen.getByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    ).toBeEnabled()
    expect(
      screen.queryByText(
        'Zablokowano powiadomienia w tej przeglądarce — zmień uprawnienia w ustawieniach przeglądarki.',
      ),
    ).not.toBeInTheDocument()
  })

  it('shows a Polish error toast and denied state when permission is refused', async () => {
    installPushEnvironment({
      permission: 'default',
      permissionResult: 'denied',
    })
    server.use(configHandler(ENABLED_CONFIG))

    renderCard()

    const user = userEvent.setup()
    await user.click(
      await screen.findByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Zablokowano powiadomienia w tej przeglądarce — zmień uprawnienia w ustawieniach przeglądarki.',
      )
    })
    expect(
      await screen.findByText(
        'Zablokowano powiadomienia w tej przeglądarce — zmień uprawnienia w ustawieniach przeglądarki.',
      ),
    ).toBeInTheDocument()
  })

  it('shows subscription counts and last success/failure when permission is granted', async () => {
    installPushEnvironment({ permission: 'granted', existing: makePushSubscription() })
    server.use(
      configHandler(ENABLED_CONFIG),
      subscriptionsHandler([
        {
          ...SUMMARY_ONE,
          last_success_at: '2026-12-14T12:00:00Z',
          last_failure_at: '2026-12-13T08:30:00Z',
          failure_count: 2,
        },
        {
          ...SUMMARY_ONE,
          id: 'sub-2',
          endpoint_host: 'updates.push.services.mozilla.com',
          last_success_at: '2026-12-12T09:00:00Z',
          last_failure_at: null,
        },
      ]),
      watchdogsHandler([]),
    )

    renderCard()

    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('2')
    expect(screen.getByTestId('push-last-success')).toHaveTextContent(
      /14\.12\.2026/,
    )
    expect(screen.getByTestId('push-last-failure')).toHaveTextContent(
      /13\.12\.2026/,
    )
    expect(
      screen.getByText(
        'Utwórz watchdoga z kanałem Powiadomienie w przeglądarce',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', {
        name: 'Wyślij testowe powiadomienie',
      }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByText('Wylogowanie wyłącza subskrypcję na tym urządzeniu'),
    ).toBeInTheDocument()
  })

  it('sends a test alert through the first active WEBPUSH watchdog', async () => {
    installPushEnvironment({ permission: 'granted', existing: makePushSubscription() })
    let testedId: string | null = null
    server.use(
      configHandler(ENABLED_CONFIG),
      subscriptionsHandler([SUMMARY_ONE]),
      watchdogsHandler([
        makeWebpushWatchdog({
          id: 'discord',
          name: 'Discord',
          channel_type: 'DISCORD_WEBHOOK',
          target_endpoint: 'https://discord.com/api/webhooks/1/t',
        }),
        makeWebpushWatchdog({
          id: 'inactive-webpush',
          name: 'Nieaktywny WebPush',
          is_active: false,
        }),
        makeWebpushWatchdog({ id: 'active-webpush' }),
      ]),
      http.post('/api/v1/watchdogs/:id/test', ({ params }) => {
        testedId = String(params.id)
        return HttpResponse.json({ queued: true })
      }),
    )

    renderCard()

    const testButton = await screen.findByRole('button', {
      name: 'Wyślij testowe powiadomienie',
    })
    const user = userEvent.setup()
    await user.click(testButton)

    await waitFor(() => expect(testedId).toBe('active-webpush'))
    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Testowe powiadomienie zakolejkowane.',
      )
    })
  })

  it('shows the enable action when permission is granted but no browser subscription exists', async () => {
    const env = installPushEnvironment({
      permission: 'granted',
      existing: null,
    })
    const items: PushSubscriptionSummary[] = []
    server.use(
      configHandler(ENABLED_CONFIG),
      http.get('/api/v1/push/subscriptions', () =>
        HttpResponse.json({ items }),
      ),
      http.post('/api/v1/push/subscriptions', () => {
        items.push(SUMMARY_ONE)
        return HttpResponse.json(SUMMARY_ONE, { status: 201 })
      }),
      watchdogsHandler([]),
    )

    renderCard()

    expect(
      await screen.findByText(
        'Powiadomienia na tym urządzeniu są wyłączone. Włącz je ponownie, aby otrzymywać alerty.',
      ),
    ).toBeInTheDocument()
    const user = userEvent.setup()
    await user.click(
      screen.getByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    )

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Powiadomienia w przeglądarce zostały włączone.',
      )
    })
    expect(env.pushManager.subscribe).toHaveBeenCalledTimes(1)
    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('1')
  })

  it('keeps the enable action after a failed registration and allows retry', async () => {
    const env = installPushEnvironment({
      permission: 'granted',
      existing: null,
    })
    let posts = 0
    const items: PushSubscriptionSummary[] = []
    server.use(
      configHandler(ENABLED_CONFIG),
      http.get('/api/v1/push/subscriptions', () =>
        HttpResponse.json({ items }),
      ),
      watchdogsHandler([]),
      http.post('/api/v1/push/subscriptions', () => {
        posts += 1
        if (posts === 1) {
          return HttpResponse.json(
            { error: { code: 'internal_error', message: 'registration boom' } },
            { status: 500 },
          )
        }
        items.push(SUMMARY_ONE)
        return HttpResponse.json(SUMMARY_ONE, { status: 201 })
      }),
    )

    renderCard()

    const user = userEvent.setup()
    await user.click(
      await screen.findByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    const retry = await screen.findByRole('button', {
      name: 'Włącz powiadomienia w przeglądarce',
    })
    expect(retry).toBeEnabled()
    await user.click(retry)

    await waitFor(() => expect(posts).toBe(2))
    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('1')
    expect(env.pushManager.subscribe).toHaveBeenCalledTimes(1)
  })

  it('handles a watchdogs list error with retry without showing the create hint', async () => {
    installPushEnvironment({
      permission: 'granted',
      existing: makePushSubscription(),
    })
    let calls = 0
    server.use(
      configHandler(ENABLED_CONFIG),
      subscriptionsHandler([SUMMARY_ONE]),
      http.get('/api/v1/watchdogs', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal_error', message: 'watchdogs boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({
          items: [makeWebpushWatchdog()],
          total: 1,
          limit: 50,
          offset: 0,
        })
      }),
    )

    renderCard()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(
      screen.queryByText(
        'Utwórz watchdoga z kanałem Powiadomienie w przeglądarce',
      ),
    ).not.toBeInTheDocument()
    const user = userEvent.setup()
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByRole('button', {
        name: 'Wyślij testowe powiadomienie',
      }),
    ).toBeInTheDocument()
  })

  it('shows a Polish error when queueing the test alert fails', async () => {
    installPushEnvironment({ permission: 'granted', existing: makePushSubscription() })
    server.use(
      configHandler(ENABLED_CONFIG),
      subscriptionsHandler([SUMMARY_ONE]),
      watchdogsHandler([makeWebpushWatchdog()]),
      http.post('/api/v1/watchdogs/:id/test', () =>
        HttpResponse.json(
          { error: { code: 'rate_limited', message: 'too many' } },
          { status: 429 },
        ),
      ),
    )

    renderCard()

    const user = userEvent.setup()
    await user.click(
      await screen.findByRole('button', {
        name: 'Wyślij testowe powiadomienie',
      }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Zbyt wiele żądań. Spróbuj ponownie za chwilę.',
      )
    })
  })

  it('unsubscribes on this device, deletes the server subscription, and allows re-enabling', async () => {
    const existing = makePushSubscription()
    const env = installPushEnvironment({ permission: 'granted', existing })
    let items: PushSubscriptionSummary[] = [SUMMARY_ONE]
    let deletedEndpoint: unknown = null
    let subscribes = 0
    server.use(
      configHandler(ENABLED_CONFIG),
      http.get('/api/v1/push/subscriptions', () =>
        HttpResponse.json({ items }),
      ),
      watchdogsHandler([]),
      http.post('/api/v1/push/subscriptions', () => {
        subscribes += 1
        items = [SUMMARY_ONE]
        return HttpResponse.json(SUMMARY_ONE, { status: 201 })
      }),
      http.post('/api/v1/push/unsubscribe', async ({ request }) => {
        deletedEndpoint = await request.json()
        items = []
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderCard()

    const user = userEvent.setup()
    await user.click(
      await screen.findByRole('button', {
        name: 'Wyłącz na tym urządzeniu',
      }),
    )

    await waitFor(() => expect(deletedEndpoint).toEqual({ endpoint: ENDPOINT }))
    expect(existing.unsubscribe).toHaveBeenCalledTimes(1)
    expect(toast.success).toHaveBeenCalledWith(
      'Powiadomienia na tym urządzeniu zostały wyłączone.',
    )
    const enableAgain = await screen.findByRole('button', {
      name: 'Włącz powiadomienia w przeglądarce',
    })
    expect(enableAgain).toBeEnabled()
    expect(
      screen.queryByRole('button', { name: 'Wyłącz na tym urządzeniu' }),
    ).not.toBeInTheDocument()

    await user.click(enableAgain)
    await waitFor(() => expect(subscribes).toBe(1))
    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('1')
    expect(env.pushManager.subscribe).toHaveBeenCalledTimes(1)
  })

  it('reports a server cleanup failure instead of a false success and stays re-enableable', async () => {
    const existing = makePushSubscription()
    installPushEnvironment({ permission: 'granted', existing })
    server.use(
      configHandler(ENABLED_CONFIG),
      subscriptionsHandler([SUMMARY_ONE]),
      watchdogsHandler([]),
      http.post('/api/v1/push/unsubscribe', () =>
        HttpResponse.json(
          { error: { code: 'internal_error', message: 'delete boom' } },
          { status: 500 },
        ),
      ),
    )

    renderCard()

    const user = userEvent.setup()
    await user.click(
      await screen.findByRole('button', {
        name: 'Wyłącz na tym urządzeniu',
      }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(toast.success).not.toHaveBeenCalled()
    expect(existing.unsubscribe).toHaveBeenCalledTimes(1)
    expect(
      await screen.findByRole('button', {
        name: 'Włącz powiadomienia w przeglądarce',
      }),
    ).toBeEnabled()
  })

  it('shows a retry state when the subscriptions request fails', async () => {
    installPushEnvironment({ permission: 'granted', existing: makePushSubscription() })
    let calls = 0
    server.use(
      configHandler(ENABLED_CONFIG),
      http.get('/api/v1/push/subscriptions', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal_error', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ items: [SUMMARY_ONE] })
      }),
      watchdogsHandler([]),
    )

    renderCard()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    const user = userEvent.setup()
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('push-subscription-count'),
    ).toHaveTextContent('1')
  })
})
