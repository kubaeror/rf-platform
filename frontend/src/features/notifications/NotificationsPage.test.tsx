import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { AlertStreamBridge } from '@/features/events/AlertStreamBridge'
import { resetAlertAudioForTests } from '@/features/events/useAlertStream'
import { FakeEventSource } from '@/test/fakeEventSource'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  AlertStreamEvent,
  NotificationSummary,
  UserPreferences,
} from '@/types/api'
import { formatDateTime } from '@/lib/format'

import { NotificationsPage } from './NotificationsPage'

const toastMock = vi.hoisted(() => ({
  error: vi.fn(),
  info: vi.fn(),
  success: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: toastMock }))

const DEFAULTS: UserPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: '2026-12-14T12:00:00Z',
}

function makeNotification(
  overrides: Partial<NotificationSummary> = {},
): NotificationSummary {
  return {
    id: 'notification-1',
    watchdog_id: 'watchdog-1',
    watchdog_name: 'Watchdog Warszawa',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja: Warszawa RRL',
    body: 'Wykryto nową stację Warszawa RRL.',
    status: 'UNREAD',
    read_at: null,
    dismissed_at: null,
    created_at: '2026-12-14T11:45:00Z',
    ...overrides,
  }
}

function makePage(
  items: NotificationSummary[],
  overrides: Partial<{ total: number; limit: number; offset: number }> = {},
) {
  return {
    items,
    total: items.length,
    limit: 20,
    offset: 0,
    ...overrides,
  }
}

function LocationDisplay() {
  const location = useLocation()
  return (
    <span data-testid="location">{`${location.pathname}${location.search}`}</span>
  )
}

function makeAlertEvent(
  overrides: Partial<AlertStreamEvent> = {},
): AlertStreamEvent {
  return {
    id: 'alert-1',
    watchdog_id: 'watchdog-1',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    status: 'PENDING',
    title: 'Nowa stacja: SP1ABC',
    created_at: '2026-12-18T01:02:03Z',
    ...overrides,
  }
}

function installMockAudioContext() {
  const created: MockAudioContext[] = []

  class MockAudioContext {
    state: 'suspended' | 'running' | 'closed'
    currentTime = 0.25
    destination = {}
    oscillator = {
      type: 'sine',
      frequency: { value: 0 },
      connect: vi.fn(),
      start: vi.fn(),
      stop: vi.fn(),
    }
    gainNode = {
      gain: {
        setValueAtTime: vi.fn(),
        exponentialRampToValueAtTime: vi.fn(),
      },
      connect: vi.fn(),
    }
    resume = vi.fn(() => {
      this.state = 'running'
      return Promise.resolve()
    })
    close = vi.fn(() => {
      this.state = 'closed'
      return Promise.resolve()
    })
    createOscillator = vi.fn(() => this.oscillator)
    createGain = vi.fn(() => this.gainNode)

    constructor() {
      this.state = 'suspended'
      created.push(this)
    }
  }

  vi.stubGlobal('AudioContext', MockAudioContext)
  return { created }
}

function preferencesHandler() {
  return http.get('/api/v1/me/preferences', () => HttpResponse.json(DEFAULTS))
}

beforeEach(() => {
  resetAlertAudioForTests()
  vi.clearAllMocks()
})

afterEach(() => {
  resetAlertAudioForTests()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  document.title = 'RF Platform'
})

describe('NotificationsPage', () => {
  it('renders the lazy /notifications route with title, cards, labels and preferences', async () => {
    const notification = makeNotification()
    const requests: URL[] = []
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(makePage([notification]))
      }),
    )

    const { router } = renderApp({ route: '/notifications' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Powiadomienia' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(document.title).toBe('Powiadomienia — RF Platform')
    })
    expect(router.state.location.pathname).toBe('/notifications')
    expect(router.state.location.search).toBe('')
    expect(
      screen.getByRole('heading', { level: 2, name: 'Preferencje powiadomień' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Lista powiadomień' }),
    ).toBeInTheDocument()

    const tab = screen.getByRole('radio', { name: 'Nieprzeczytane' })
    expect(tab).toHaveAttribute('aria-checked', 'true')
    expect(screen.getByRole('radio', { name: 'Wszystkie' })).toHaveAttribute(
      'aria-checked',
      'false',
    )
    expect(screen.getByRole('radio', { name: 'Ukryte' })).toHaveAttribute(
      'aria-checked',
      'false',
    )

    const card = await screen.findByTestId('notification-card')
    expect(within(card).getByRole('heading', { level: 3 })).toHaveTextContent(
      'Nowa stacja: Warszawa RRL',
    )
    expect(card).toHaveTextContent('Wykryto nową stację Warszawa RRL.')
    expect(card).toHaveTextContent('Nowa stacja')
    expect(card).toHaveTextContent('Watchdog: Watchdog Warszawa')
    expect(card).toHaveTextContent(formatDateTime(notification.created_at))
    expect(card).toHaveTextContent('Nieprzeczytane')
    expect(card).not.toHaveTextContent('STATION_NEW')

    const requestsBeforeAssert = [...requests]
    expect(requestsBeforeAssert.at(-1)?.pathname).toBe('/api/v1/notifications')
    expect(requestsBeforeAssert.at(-1)?.searchParams.get('status')).toBe(
      'unread',
    )
    expect(requestsBeforeAssert.at(-1)?.searchParams.get('limit')).toBe('20')
    expect(requestsBeforeAssert.at(-1)?.searchParams.get('offset')).toBe('0')

    expect(
      await screen.findByRole('checkbox', {
        name: 'Pokazuj powiadomienia toast',
      }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).not.toBeChecked()
  })

  it('canonicalizes invalid URL params once and switches tabs with status in the URL', async () => {
    const requests: URL[] = []
    const unread = makeNotification()
    const read = makeNotification({
      id: 'notification-read',
      title: 'Przeczytany alert',
      event_type: 'STATION_CHANGED',
      status: 'READ',
      read_at: '2026-12-14T12:00:00Z',
      created_at: '2026-12-14T10:00:00Z',
    })
    const dismissed = makeNotification({
      id: 'notification-dismissed',
      title: 'Przelot satelity ISS',
      event_type: 'SATELLITE_PASS',
      entity_type: 'SATELLITE',
      entity_id: '25544',
      status: 'DISMISSED',
      read_at: '2026-12-13T09:00:00Z',
      dismissed_at: '2026-12-13T09:05:00Z',
      created_at: '2026-12-13T08:00:00Z',
    })
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const status = url.searchParams.get('status')
        const items =
          status === 'all'
            ? [unread, read]
            : status === 'dismissed'
              ? [dismissed]
              : [unread]
        return HttpResponse.json(makePage(items))
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <NotificationsPage />
        <LocationDisplay />
      </>,
      { route: '/notifications?status=bogus&page=0&utm=1' },
    )

    await screen.findByTestId('notification-card')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications',
      )
    })
    expect(requests.at(-1)?.searchParams.get('status')).toBe('unread')

    await user.click(screen.getByRole('radio', { name: 'Wszystkie' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications?status=all',
      )
    })
    expect(
      screen.getByRole('radio', { name: 'Wszystkie' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(requests.at(-1)?.searchParams.get('status')).toBe('all')
    expect(await screen.findByText('Przeczytany alert')).toBeInTheDocument()
    expect(screen.getByText('Przeczytane')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Ukryte' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications?status=dismissed',
      )
    })
    expect(requests.at(-1)?.searchParams.get('status')).toBe('dismissed')
    expect(await screen.findByText('Przelot satelity ISS')).toBeInTheDocument()
    expect(screen.getByText('Przelot satelity')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Nieprzeczytane' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications',
      )
    })
  })

  it('paginates the filtered list and only shows mark-all on the unread tab', async () => {
    const requests: URL[] = []
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return HttpResponse.json(
          makePage(
            [
              makeNotification({
                id: `notification-${offset}`,
                title: `Powiadomienie ${offset}`,
              }),
            ],
            { total: 45, offset },
          ),
        )
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <NotificationsPage />
        <LocationDisplay />
      </>,
      { route: '/notifications' },
    )

    expect(await screen.findByText('Powiadomienie 0')).toBeInTheDocument()
    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 45')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Oznacz wszystkie jako przeczytane' }),
    ).toBeEnabled()

    await user.click(
      screen.getByRole('button', { name: 'Następna strona' }),
    )
    expect(await screen.findByText('Powiadomienie 20')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications?page=2',
      )
    })
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('20')
    expect(requests.at(-1)?.searchParams.get('status')).toBe('unread')
    expect(screen.getByText('Strona 2 z 3')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Wszystkie' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/notifications?status=all',
      )
    })
    expect(
      screen.queryByRole('button', { name: 'Oznacz wszystkie jako przeczytane' }),
    ).not.toBeInTheDocument()
  })

  it('replaces an out-of-range page with the clamped page and never flashes the empty state', async () => {
    const requests: URL[] = []
    let releaseFirstPage!: () => void
    const firstPageGate = new Promise<void>((resolve) => {
      releaseFirstPage = resolve
    })
    let markedRead = false
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 20) {
          return HttpResponse.json(
            makePage(
              markedRead
                ? []
                : [
                    makeNotification({
                      id: 'n21',
                      title: 'Ostatnia na stronie 2',
                    }),
                  ],
              { total: markedRead ? 20 : 21, offset, limit: 20 },
            ),
          )
        }
        if (offset === 0) {
          await firstPageGate
          return HttpResponse.json(
            makePage(
              [
                makeNotification({
                  id: 'n1',
                  title: 'Pierwsza strona',
                }),
              ],
              { total: 20, offset: 0, limit: 20 },
            ),
          )
        }
        return HttpResponse.json(
          makePage([], { total: 0, offset, limit: 20 }),
        )
      }),
      http.post('/api/v1/notifications/:id/read', ({ params }) => {
        markedRead = true
        return HttpResponse.json(
          makeNotification({
            id: String(params.id),
            status: 'READ',
            read_at: '2026-12-14T12:00:00Z',
          }),
        )
      }),
    )
    const user = userEvent.setup()

    const { router } = renderApp({ route: '/notifications?page=2' })

    expect(
      await screen.findByText('Ostatnia na stronie 2'),
    ).toBeInTheDocument()
    const card = screen
      .getByText('Ostatnia na stronie 2')
      .closest('[data-testid="notification-card"]') as HTMLElement
    await user.click(
      within(card).getByRole('button', {
        name: 'Oznacz jako przeczytane',
      }),
    )

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(router.state.historyAction).toBe('REPLACE')
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')
    expect(screen.queryByText('Brak powiadomień')).not.toBeInTheDocument()
    expect(screen.getByLabelText('Ładowanie…')).toBeInTheDocument()

    await act(async () => {
      releaseFirstPage()
    })

    expect(await screen.findByText('Pierwsza strona')).toBeInTheDocument()
    expect(screen.queryByText('Brak powiadomień')).not.toBeInTheDocument()
    expect(screen.getByText('Strona 1 z 1')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 20')).toBeInTheDocument()
  })

  it('marks one notification read and dismisses another with list refreshes', async () => {
    const calls: string[] = []
    let items = [
      makeNotification({ id: 'n1', title: 'Pierwsze powiadomienie' }),
      makeNotification({ id: 'n2', title: 'Drugie powiadomienie' }),
    ]
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', ({ request }) => {
        const url = new URL(request.url)
        const status = url.searchParams.get('status')
        const visible =
          status === 'all'
            ? items.filter((item) => item.status !== 'DISMISSED')
            : status === 'dismissed'
              ? items.filter((item) => item.status === 'DISMISSED')
              : items.filter((item) => item.status === 'UNREAD')
        return HttpResponse.json(makePage(visible))
      }),
      http.post('/api/v1/notifications/:id/read', ({ params, request }) => {
        calls.push(new URL(request.url).pathname)
        const id = String(params.id)
        items = items.map((item) =>
          item.id === id
            ? { ...item, status: 'READ', read_at: '2026-12-14T12:00:00Z' }
            : item,
        )
        return HttpResponse.json(items.find((item) => item.id === id))
      }),
      http.post('/api/v1/notifications/:id/dismiss', ({ params, request }) => {
        calls.push(new URL(request.url).pathname)
        const id = String(params.id)
        items = items.map((item) =>
          item.id === id
            ? {
                ...item,
                status: 'DISMISSED',
                read_at: item.read_at ?? '2026-12-14T12:00:00Z',
                dismissed_at: '2026-12-14T12:00:00Z',
              }
            : item,
        )
        return HttpResponse.json(items.find((item) => item.id === id))
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    const firstCard = (await screen.findByText('Pierwsze powiadomienie')).closest(
      '[data-testid="notification-card"]',
    ) as HTMLElement
    await user.click(
      within(firstCard).getByRole('button', {
        name: 'Oznacz jako przeczytane',
      }),
    )
    await waitFor(() => {
      expect(screen.queryByText('Pierwsze powiadomienie')).not.toBeInTheDocument()
    })
    expect(calls).toEqual(['/api/v1/notifications/n1/read'])

    const secondCard = screen
      .getByText('Drugie powiadomienie')
      .closest('[data-testid="notification-card"]') as HTMLElement
    await user.click(within(secondCard).getByRole('button', { name: 'Ukryj' }))
    await waitFor(() => {
      expect(screen.queryByText('Drugie powiadomienie')).not.toBeInTheDocument()
    })
    expect(calls).toEqual([
      '/api/v1/notifications/n1/read',
      '/api/v1/notifications/n2/dismiss',
    ])
    expect(await screen.findByText('Brak powiadomień')).toBeInTheDocument()
  })

  it('opens an unread notification, marks it read and navigates to its deep link', async () => {
    const paths: string[] = []
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', () =>
        HttpResponse.json(
          makePage([
            makeNotification({
              id: 'notification-open',
              entity_type: 'STATION',
              entity_id: 'station-1',
            }),
          ]),
        ),
      ),
      http.post('/api/v1/notifications/:id/read', ({ params, request }) => {
        paths.push(new URL(request.url).pathname)
        return HttpResponse.json(
          makeNotification({
            id: String(params.id),
            status: 'READ',
            read_at: '2026-12-14T12:00:00Z',
          }),
        )
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <NotificationsPage />
        <LocationDisplay />
      </>,
      { route: '/notifications' },
    )

    const card = await screen.findByTestId('notification-card')
    await user.click(within(card).getByRole('button', { name: 'Otwórz' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/map?station=station-1&layers=stations',
      )
    })
    expect(paths).toEqual(['/api/v1/notifications/notification-open/read'])
  })

  it('marks all unread notifications read and disables the action when none remain', async () => {
    let readAllCalls = 0
    let items = [
      makeNotification({ id: 'n1', title: 'Pierwsze' }),
      makeNotification({ id: 'n2', title: 'Drugie' }),
    ]
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', ({ request }) => {
        const status = new URL(request.url).searchParams.get('status')
        const visible =
          status === 'all'
            ? items
            : status === 'dismissed'
              ? []
              : items.filter((item) => item.status === 'UNREAD')
        return HttpResponse.json(makePage(visible))
      }),
      http.post('/api/v1/notifications/read-all', () => {
        readAllCalls += 1
        const updated = items.filter(
          (item) => item.status === 'UNREAD' && item.dismissed_at === null,
        ).length
        items = items.map((item) =>
          item.status === 'UNREAD'
            ? { ...item, status: 'READ', read_at: '2026-12-14T12:00:00Z' }
            : item,
        )
        return HttpResponse.json({ updated })
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    await screen.findByText('Pierwsze')
    const markAll = screen.getByRole('button', {
      name: 'Oznacz wszystkie jako przeczytane',
    })
    expect(markAll).toBeEnabled()
    await user.click(markAll)

    await waitFor(() => {
      expect(readAllCalls).toBe(1)
    })
    expect(await screen.findByText('Brak powiadomień')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Oznacz wszystkie jako przeczytane' }),
    ).toBeDisabled()
  })

  it('shows a loading state, then Polish error with retry, then the recovered list', async () => {
    let resolveFirst!: (response: Response) => void
    const firstRequest = new Promise<Response>((resolve) => {
      resolveFirst = resolve
    })
    let calls = 0
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', () => {
        calls += 1
        if (calls === 1) {
          return firstRequest
        }
        return HttpResponse.json(
          makePage([makeNotification({ title: 'Po ponowieniu' })]),
        )
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    expect(
      await screen.findByLabelText('Ładowanie…'),
    ).toBeInTheDocument()

    await act(async () => {
      resolveFirst(
        HttpResponse.json(
          { error: { code: 'internal', message: 'RAW_NOTIFICATION_FAILURE' } },
          { status: 500 },
        ),
      )
    })

    expect(
      await screen.findByText('Wystąpił błąd serwera. Spróbuj ponownie później.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('RAW_NOTIFICATION_FAILURE')).not.toBeInTheDocument()
    expect(screen.queryByText('Brak powiadomień')).not.toBeInTheDocument()
    expect(screen.queryByTestId('notification-card')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(await screen.findByText('Po ponowieniu')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows the empty state with a disabled mark-all on the unread tab', async () => {
    server.use(
      preferencesHandler(),
      http.get('/api/v1/notifications', () => HttpResponse.json(makePage([]))),
    )

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    expect(await screen.findByText('Brak powiadomień')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Oznacz wszystkie jako przeczytane' }),
    ).toBeDisabled()
    expect(screen.queryByTestId('notification-card')).not.toBeInTheDocument()
  })

  it('saves notification preferences via PATCH and updates checkboxes from the response', async () => {
    const patches: unknown[] = []
    let preferences = DEFAULTS
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(preferences)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Partial<UserPreferences>
        patches.push(body)
        preferences = {
          ...preferences,
          ...body,
          updated_at: '2026-12-14T12:30:00Z',
        }
        return HttpResponse.json(preferences)
      }),
      http.get('/api/v1/notifications', () =>
        HttpResponse.json(makePage([makeNotification()])),
      ),
    )
    const user = userEvent.setup()

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    const toastCheckbox = await screen.findByRole('checkbox', {
      name: 'Pokazuj powiadomienia toast',
    })
    const soundCheckbox = screen.getByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    expect(toastCheckbox).toBeChecked()
    expect(soundCheckbox).not.toBeChecked()

    await user.click(soundCheckbox)
    await waitFor(() => {
      expect(soundCheckbox).toBeChecked()
    })
    expect(patches).toEqual([{ sound_enabled: true }])

    await user.click(toastCheckbox)
    await waitFor(() => {
      expect(toastCheckbox).not.toBeChecked()
    })
    expect(patches).toEqual([
      { sound_enabled: true },
      { toast_enabled: false },
    ])
    expect(screen.queryByTestId('preferences-save-error')).not.toBeInTheDocument()
  })

  it('arms audio synchronously when enabling sound and plays a tone for an SSE alert', async () => {
    FakeEventSource.reset()
    vi.stubGlobal('EventSource', FakeEventSource)
    vi.stubEnv('VITE_FIXTURE_MODE', '')
    const { created } = installMockAudioContext()
    let preferences = DEFAULTS
    server.use(
      http.get('/api/v1/me/preferences', () => HttpResponse.json(preferences)),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Partial<UserPreferences>
        preferences = {
          ...preferences,
          ...body,
          updated_at: '2026-12-14T12:30:00Z',
        }
        return HttpResponse.json(preferences)
      }),
      http.get('/api/v1/notifications', () =>
        HttpResponse.json(makePage([makeNotification()])),
      ),
    )
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <AlertStreamBridge />
        <NotificationsPage />
      </>,
      { route: '/notifications' },
    )

    const soundCheckbox = await screen.findByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    expect(soundCheckbox).not.toBeChecked()
    await waitFor(() => {
      expect(FakeEventSource.instances).toHaveLength(1)
    })

    await user.click(soundCheckbox)

    await waitFor(() => {
      expect(soundCheckbox).toBeChecked()
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('running')

    const source = FakeEventSource.instances[0]
    act(() => source.emitAlert(makeAlertEvent()))
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.oscillator.start).toHaveBeenCalledTimes(1)
    expect(context.oscillator.stop).toHaveBeenCalledTimes(1)
  })

  it('shows Polish preferences load/save errors without raw messages or blocking notifications', async () => {
    let prefGets = 0
    server.use(
      http.get('/api/v1/me/preferences', () => {
        prefGets += 1
        if (prefGets === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'RAW_PREF_LOAD_FAILURE' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(DEFAULTS)
      }),
      http.patch('/api/v1/me/preferences', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'RAW_PREF_SAVE_FAILURE' } },
          { status: 500 },
        ),
      ),
      http.get('/api/v1/notifications', () =>
        HttpResponse.json(makePage([makeNotification()])),
      ),
    )
    const user = userEvent.setup()

    renderWithProviders(<NotificationsPage />, { route: '/notifications' })

    expect(await screen.findByTestId('notification-card')).toBeInTheDocument()
    const panel = screen.getByTestId('notification-preferences')
    expect(
      await within(panel).findByText(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      ),
    ).toBeInTheDocument()
    expect(panel).not.toHaveTextContent('RAW_PREF_LOAD_FAILURE')

    await user.click(
      within(panel).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    const soundCheckbox = await within(panel).findByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    expect(soundCheckbox).not.toBeChecked()

    await user.click(soundCheckbox)
    const saveError = await within(panel).findByTestId('preferences-save-error')
    expect(saveError).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(saveError).not.toHaveTextContent('RAW_PREF_SAVE_FAILURE')
    expect(soundCheckbox).not.toBeChecked()
    expect(screen.getByTestId('notification-card')).toBeInTheDocument()
  })
})
