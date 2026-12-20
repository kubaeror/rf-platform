import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useLocation } from 'react-router-dom'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  WATCHDOG_EVENT_LABELS,
  WATCHDOG_EVENT_TYPES,
} from '@/features/watchdogs/useWatchdogs'
import {
  WATCHDOG_VALIDATION_MESSAGES,
  WatchdogDialog,
  formatDigestHour,
  minutesToTime,
  timeToMinutes,
} from '@/features/watchdogs/WatchdogDialog'
import { WATCHDOG_EVENT_GROUPS } from '@/lib/watchdogLabels'
import App from '@/App'
import {
  WatchdogsPage,
  parseWatchdogNewParams,
} from '@/features/watchdogs/WatchdogsPage'
import { FakeEventSource } from '@/test/fakeEventSource'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  AlertEventSummary,
  Role,
  WatchdogSummary,
} from '@/types/api'

vi.mock('sonner', () => ({
  toast: {
    info: vi.fn(),
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const requests: URL[] = []

const DISCORD_WEBHOOK =
  'https://discord.com/api/webhooks/123456789012345678/token'
const STATION_TARGET_ID = 'station-1'
const ORANGE_SITE_KEY = 'uke:1111111111111111'

const SEARCH_STATION = {
  id: STATION_TARGET_ID,
  station_name: 'Warszawa RRL',
  callsign: 'SP5ABC',
  station_kind: 'FB',
  network_type: 'RRL',
  source_type: 'RRL',
  status: 'ACTIVE',
  location: { lat: 52.2297, lon: 21.0122 },
  location_name: 'Warszawa',
  location_precision: 'EXACT',
  valid_to: null,
  data_quality: 'HIGH',
}

const SEARCH_BTS_SITE = {
  site_key: ORANGE_SITE_KEY,
  operator_key: 'orange',
  operator_name: 'Orange',
  match_state: 'MATCHED',
  confidence: 99,
  network_types: ['LTE'],
  has_uke: true,
  has_opencellid: true,
  cell_count: 1,
  permit_count: 2,
  status: 'ACTIVE',
  location: { lat: 52.2, lon: 21.0 },
  location_precision: 'UKE_PERMIT',
  location_name: 'Warszawa',
  last_seen_at: '2026-12-14T12:00:00Z',
  licenses: [],
}

function searchHandler(requests: URL[] = []) {
  return http.get('/api/v1/search', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)
    const query = url.searchParams.get('q') ?? ''

    return HttpResponse.json({
      query,
      stations: [SEARCH_STATION],
      bts_sites: [SEARCH_BTS_SITE],
      operators: [],
      equipment: [],
      broadcast_sites: [],
      amateur_nodes: [],
    })
  })
}

const SEARCH_SATELLITE = {
  id: 'sat-1',
  norad_cat_id: 25544,
  name: 'ISS',
  alt_names: 'ZARYA',
  status: 'IN_ORBIT',
  categories: ['active', 'amateur'],
  tle_epoch: '2026-12-03T14:29:06Z',
  tle_age_hours: 120.5,
  active_transponder_count: 1,
  has_transponders: true,
}

function satelliteSearchHandler(requests: URL[] = []) {
  return http.get('/api/v1/satellites', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)
    const q = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const matches =
      !q ||
      `${SEARCH_SATELLITE.name} ${SEARCH_SATELLITE.alt_names} ${SEARCH_SATELLITE.norad_cat_id}`
        .toLowerCase()
        .includes(q)
    const items = matches ? [SEARCH_SATELLITE] : []
    return HttpResponse.json({
      items,
      total: items.length,
      limit: Number(url.searchParams.get('limit') ?? 50),
      offset: 0,
    })
  })
}

beforeAll(() => {
  // Radix Select/DropdownMenu/Dialog use pointer-capture and scroll APIs that
  // jsdom does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  vi.clearAllMocks()
})

const pushSupportOriginals = {
  isSecureContext: Object.getOwnPropertyDescriptor(window, 'isSecureContext'),
  PushManager: Object.getOwnPropertyDescriptor(window, 'PushManager'),
  Notification: Object.getOwnPropertyDescriptor(window, 'Notification'),
  serviceWorker: Object.getOwnPropertyDescriptor(navigator, 'serviceWorker'),
}

function restorePushSupport() {
  for (const key of ['isSecureContext', 'PushManager', 'Notification'] as const) {
    const original = pushSupportOriginals[key]
    if (original) {
      Object.defineProperty(window, key, original)
    } else {
      Reflect.deleteProperty(window, key)
    }
  }
  if (pushSupportOriginals.serviceWorker) {
    Object.defineProperty(
      navigator,
      'serviceWorker',
      pushSupportOriginals.serviceWorker,
    )
  } else {
    Reflect.deleteProperty(navigator, 'serviceWorker')
  }
}

function installPushSupport() {
  Object.defineProperty(window, 'isSecureContext', {
    configurable: true,
    value: true,
  })
  Object.defineProperty(window, 'PushManager', {
    configurable: true,
    value: class PushManager {},
  })
  Object.defineProperty(window, 'Notification', {
    configurable: true,
    value: {
      permission: 'default',
      requestPermission: vi.fn(async () => 'default'),
    },
  })
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    value: { ready: Promise.resolve({}) },
  })
}

afterEach(() => {
  vi.useRealTimers()
  restorePushSupport()
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function installMobileMatchMedia() {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: query === '(max-width: 767px)',
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(() => false),
    })),
  )
}

function makeWatchdog(overrides: Partial<WatchdogSummary> = {}): WatchdogSummary {
  return {
    id: 'watchdog-1',
    name: 'Watchdog Warszawa',
    channel_type: 'DISCORD_WEBHOOK',
    target_endpoint: DISCORD_WEBHOOK,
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
    event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
    is_active: true,
    quiet_hours_start_min: null,
    quiet_hours_end_min: null,
    quiet_hours_timezone: 'Europe/Warsaw',
    digest_enabled: false,
    digest_hour: 8,
    last_digest_at: null,
    last_fired_at: '2026-11-01T12:00:00Z',
    created_at: '2026-10-01T10:00:00Z',
    updated_at: '2026-10-01T10:00:00Z',
    ...overrides,
  }
}

function makeEvent(
  overrides: Partial<AlertEventSummary> = {},
): AlertEventSummary {
  return {
    id: 'event-1',
    watchdog_id: 'watchdog-1',
    user_id: 'user-1',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja SP1ABC',
    body: 'Stacja SP1ABC została dodana.',
    status: 'SENT',
    attempts: 1,
    sent_at: '2026-11-01T12:00:00Z',
    error: null,
    created_at: '2026-11-01T11:59:00Z',
    ...overrides,
  }
}

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'user-1', username: 'anna', role },
    }),
  )
}

function watchdogsHandler(items: WatchdogSummary[]) {
  return http.get('/api/v1/watchdogs', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({
      items,
      total: items.length,
      limit: 50,
      offset: 0,
    })
  })
}

function eventsHandler(items: AlertEventSummary[]) {
  return http.get('/api/v1/watchdogs/events', ({ request }) => {
    requests.push(new URL(request.url))

    return HttpResponse.json({
      items,
      total: items.length,
      limit: 50,
      offset: 0,
    })
  })
}

function renderPage(role: Role = 'admin') {
  server.use(meHandler(role))

  return renderWithProviders(<WatchdogsPage />, { route: '/watchdogs' })
}

async function openAction(
  user: ReturnType<typeof userEvent.setup>,
  watchdogName: string,
  action: string,
) {
  await user.click(
    screen.getByRole('button', { name: `Akcje dla ${watchdogName}` }),
  )
  await user.click(await screen.findByRole('menuitem', { name: action }))
}

async function clearAndType(
  user: ReturnType<typeof userEvent.setup>,
  label: string,
  value: string,
) {
  const field = screen.getByLabelText(label)
  await user.clear(field)
  if (value) {
    await user.type(field, value)
  }
}

describe('WatchdogsPage', () => {
  it('shows the empty state when the user has no watchdogs or alerts', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Watchdogi' }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      screen.queryByRole('heading', { level: 2, name: 'Watchdogi' }),
    ).not.toBeInTheDocument()
    expect(
      await screen.findByText(
        'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByText('Brak ostatnich alertów.')).toBeInTheDocument()
    expect(screen.queryByTestId('watchdogs-table')).not.toBeInTheDocument()
  })

  it('shows list errors exclusively with no empty state and retries', async () => {
    let listRequests = 0

    server.use(
      http.get('/api/v1/watchdogs', () => {
        listRequests += 1
        if (listRequests === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'teapot',
                message: 'raw English backend failure',
              },
            },
            { status: 418 },
          )
        }

        return HttpResponse.json({
          items: [makeWatchdog()],
          total: 1,
          limit: 50,
          offset: 0,
        })
      }),
      eventsHandler([]),
    )

    const user = userEvent.setup()
    renderPage('user')

    expect(
      await screen.findByText('Nie udało się pobrać listy watchdogów.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('raw English backend failure')).not.toBeInTheDocument()
    expect(
      screen.queryByText(
        'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
      ),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('watchdogs-table')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    expect(listRequests).toBe(2)
  })

  it('shows recent-alert errors exclusively with no empty state and retries events', async () => {
    let eventRequests = 0

    server.use(
      watchdogsHandler([makeWatchdog()]),
      http.get('/api/v1/watchdogs/events', () => {
        eventRequests += 1
        if (eventRequests === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'teapot',
                message: 'raw English events failure',
              },
            },
            { status: 418 },
          )
        }

        return HttpResponse.json({
          items: [makeEvent()],
          total: 1,
          limit: 50,
          offset: 0,
        })
      }),
    )

    const user = userEvent.setup()
    renderPage('user')

    expect(
      await screen.findByText('Nie udało się pobrać ostatnich alertów.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('raw English events failure'),
    ).not.toBeInTheDocument()
    expect(screen.queryByText('Brak ostatnich alertów.')).not.toBeInTheDocument()
    expect(screen.queryByTestId('watchdog-events-table')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByTestId('watchdog-events-table')).toBeInTheDocument()
    expect(eventRequests).toBe(2)
  })

  it('uses mobile cards for watchdogs and recent alerts with touch-friendly actions', async () => {
    installMobileMatchMedia()
    server.use(watchdogsHandler([makeWatchdog()]), eventsHandler([makeEvent()]))

    const user = userEvent.setup()
    renderPage('user')

    expect(await screen.findByText('Watchdog Warszawa')).toBeInTheDocument()
    const watchdogTable = screen.getByTestId('watchdogs-table')
    expect(
      watchdogTable.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table', { name: 'Watchdogi' })).not.toBeInTheDocument()

    const watchdogList = screen.getByRole('list', { name: 'Watchdogi' })
    expect(within(watchdogList).getByText('Watchdog Warszawa')).toBeInTheDocument()
    expect(within(watchdogList).getByText(/Obszar/)).toBeInTheDocument()
    expect(within(watchdogList).getByText('Nowa stacja')).toBeInTheDocument()

    const trigger = within(watchdogList).getByRole('button', {
      name: 'Akcje dla Watchdog Warszawa',
    })
    expect(trigger).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(trigger)
    const menuItem = await screen.findByRole('menuitem', { name: 'Edytuj' })
    expect(menuItem).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    })

    const eventsTable = await screen.findByTestId('watchdog-events-table')
    expect(
      eventsTable.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.getByRole('list', { name: 'Ostatnie alerty' })).toBeInTheDocument()
    expect(screen.queryByTestId('watchdog-events-table')?.querySelector('table')).toBeNull()
  })

  it('renders Polish fallbacks instead of raw channel, event, or status codes', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog({
          channel_type: 'UNKNOWN_CHANNEL',
          event_types: ['UNKNOWN_EVENT'],
        }),
      ]),
      eventsHandler([
        makeEvent({
          event_type: 'UNKNOWN_EVENT',
          status: 'UNKNOWN_STATUS',
        }),
      ]),
    )

    renderPage('user')

    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    expect(await screen.findByTestId('watchdog-events-table')).toBeInTheDocument()

    expect(screen.queryByText('UNKNOWN_CHANNEL')).not.toBeInTheDocument()
    expect(screen.queryByText('UNKNOWN_EVENT')).not.toBeInTheDocument()
    expect(screen.queryByText('UNKNOWN_STATUS')).not.toBeInTheDocument()
    expect(
      screen.getAllByText('Nieznana wartość').length,
    ).toBeGreaterThanOrEqual(4)
  })

  it('lists watchdogs with masked targets, filters, event types and recent alerts', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog(),
        makeWatchdog({
          id: 'watchdog-2',
          name: 'Watchdog Telegram',
          channel_type: 'TELEGRAM',
          target_endpoint: '@kanal',
          target_masked: true,
          center: null,
          radius_meters: null,
          teryt_code: '1465',
          freq_min_hz: 145_000_000,
          freq_max_hz: 146_000_000,
          event_types: ['REPEATER_STATUS'],
          is_active: false,
          last_fired_at: null,
        }),
      ]),
      eventsHandler([makeEvent()]),
    )

    renderPage()

    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()

    for (const column of [
      'Nazwa',
      'Kanał',
      'Cel',
      'Filtry',
      'Typy zdarzeń',
      'Aktywny',
      'Ostatni alert',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }
    expect(
      screen.queryByRole('columnheader', { name: 'Właściciel' }),
    ).not.toBeInTheDocument()

    const rows = screen.getAllByTestId('watchdog-row')
    expect(rows).toHaveLength(2)

    const areaRow = rows[0]
    expect(within(areaRow).getByText('Watchdog Warszawa')).toBeInTheDocument()
    const areaTarget = within(areaRow).getByTestId('watchdog-target')
    expect(areaTarget).toHaveTextContent('Widoczny')
    expect(areaTarget).not.toHaveTextContent('Discord')
    expect(within(areaRow).getByText(/Obszar/)).toBeInTheDocument()
    expect(within(areaRow).getByText(/52,2297/)).toBeInTheDocument()
    expect(within(areaRow).getByText(/50,0 km/)).toBeInTheDocument()
    expect(within(areaRow).getByText('Nowa stacja')).toBeInTheDocument()
    expect(within(areaRow).getByText('Zmiana kanału')).toBeInTheDocument()
    expect(within(areaRow).getByText('Aktywny')).toBeInTheDocument()
    expect(within(areaRow).getByText(/01\.11\.2026/)).toBeInTheDocument()

    const terytRow = rows[1]
    const terytTarget = within(terytRow).getByTestId('watchdog-target')
    expect(terytTarget).toHaveTextContent('Ukryty')
    expect(terytTarget).not.toHaveTextContent('Telegram')
    expect(within(terytRow).getByText(/TERYT 1465/)).toBeInTheDocument()
    expect(within(terytRow).getByText(/145,000 MHz/)).toBeInTheDocument()
    expect(within(terytRow).getByText(/146,000 MHz/)).toBeInTheDocument()
    expect(within(terytRow).getByText('Zmiana statusu przemiennika')).toBeInTheDocument()
    expect(within(terytRow).getByText('Nieaktywny')).toBeInTheDocument()
    expect(within(terytRow).getAllByText('—').length).toBeGreaterThan(0)

    // The endpoint itself must never be rendered.
    expect(screen.queryByText(DISCORD_WEBHOOK)).not.toBeInTheDocument()
    expect(screen.queryByText('@kanal')).not.toBeInTheDocument()

    expect(await screen.findByTestId('watchdog-events-table')).toBeInTheDocument()
    for (const column of ['Czas', 'Zdarzenie', 'Tytuł', 'Status', 'Próby']) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }
    const eventRow = screen.getByTestId('watchdog-event-row')
    expect(within(eventRow).getByText('Nowa stacja')).toBeInTheDocument()
    expect(within(eventRow).getByText('Nowa stacja SP1ABC')).toBeInTheDocument()
    expect(within(eventRow).getByText('Wysłany')).toBeInTheDocument()
    expect(within(eventRow).getByText('1')).toBeInTheDocument()
    expect(within(eventRow).getByText(/01\.11\.2026/)).toBeInTheDocument()
  })

  it('validates the create dialog and creates a watchdog', async () => {
    let posted: unknown = null
    let getCount = 0
    let items: WatchdogSummary[] = []

    server.use(
      http.get('/api/v1/watchdogs', () => {
        getCount += 1
        return HttpResponse.json({
          items,
          total: items.length,
          limit: 50,
          offset: 0,
        })
      }),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        const created = makeWatchdog({ id: 'watchdog-new' })
        items = [created]
        return HttpResponse.json(created, {
          status: 201,
        })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )
    const initialGets = getCount

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    expect(
      await screen.findByRole('dialog', { name: 'Nowy watchdog' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.nameRequired),
    ).toBeInTheDocument()

    const nameField = screen.getByLabelText('Nazwa')
    expect(nameField).toHaveAttribute('aria-invalid', 'true')
    expect(nameField).toHaveAttribute(
      'aria-describedby',
      'watchdog-name-error',
    )
    await waitFor(() => expect(nameField).toHaveFocus())

    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog Warszawa')
    await user.click(screen.getByLabelText('Nazwa'))

    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    expect(
      screen.getByRole('option', { name: 'Discord' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('option', { name: 'Telegram' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('option', {
        name: 'Powiadomienie w przeglądarce (WebPush)',
      }),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('option', { name: 'Discord' }))

    await user.type(
      screen.getByLabelText('Adres docelowy'),
      'https://example.test/webhook',
    )
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.discordInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Adres docelowy', DISCORD_WEBHOOK)
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.filterRequired),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByRole('checkbox', { name: 'Obszar' })).toHaveFocus(),
    )
    expect(posted).toBeNull()

    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(
      screen.getByLabelText('Szerokość geograficzna'),
      '52.2297',
    )
    await user.type(
      screen.getByLabelText('Długość geograficzna'),
      '21.0122',
    )
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Watchdog Warszawa',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: DISCORD_WEBHOOK,
        center: { lat: 52.2297, lon: 21.0122 },
        radius_meters: 50_000,
        teryt_code: null,
        station_id: null,
        bts_site_key: null,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [...WATCHDOG_EVENT_TYPES],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    expect(screen.getByText('Watchdog Warszawa')).toBeInTheDocument()
  })

  it('submits the watchdog form with Enter and focuses the first invalid field', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage('user')
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    expect(dialog.querySelector('form')).not.toBeNull()

    const nameField = screen.getByLabelText('Nazwa')
    nameField.focus()
    await user.keyboard('{Enter}')

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.nameRequired),
    ).toBeInTheDocument()
    await waitFor(() => expect(nameField).toHaveFocus())

    await user.type(nameField, 'Watchdog')
    await user.keyboard('{Enter}')

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.targetRequired),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByLabelText('Adres docelowy')).toHaveFocus(),
    )
  })

  it('maps a failed create to Polish copy without leaking the backend message', async () => {
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', () =>
        HttpResponse.json(
          {
            error: {
              code: 'validation_error',
              message: 'raw English backend message',
            },
          },
          { status: 400 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage('user')
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'TERYT' }))
    await user.type(screen.getByLabelText('Kod TERYT'), '1465')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText('Nieprawidłowe dane. Popraw zaznaczone pola.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('raw English backend message'),
    ).not.toBeInTheDocument()
    expect(screen.getByRole('dialog', { name: 'Nowy watchdog' })).toBeInTheDocument()
  })

  it('uses shared field and checkbox primitives with linked, labelled controls', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })

    const nameField = within(dialog).getByLabelText('Nazwa')
    expect(nameField.closest('[data-slot="field"]')).not.toBeNull()

    const areaCheckbox = within(dialog).getByRole('checkbox', {
      name: 'Obszar',
    })
    expect(areaCheckbox).toHaveAttribute('data-slot', 'checkbox')
    expect(areaCheckbox.closest('[data-slot="checkbox-field"]')).not.toBeNull()
    await user.click(within(dialog).getByText('Obszar'))
    expect(areaCheckbox).toBeChecked()
    await user.click(within(dialog).getByText('Obszar'))
    expect(areaCheckbox).not.toBeChecked()

    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    const alert = await within(dialog).findByRole('alert')
    expect(alert).toHaveAttribute('data-slot', 'field-error')
    expect(alert).toHaveAttribute('id', 'watchdog-name-error')
    expect(nameField).toHaveAccessibleDescription(
      WATCHDOG_VALIDATION_MESSAGES.nameRequired,
    )
  })

  it('restores legacy control IDs while preserving latitude, longitude and TERYT error associations', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))

    const latitude = screen.getByLabelText('Szerokość geograficzna')
    const longitude = screen.getByLabelText('Długość geograficzna')
    expect(latitude).toHaveAttribute('id', 'watchdog-lat')
    expect(longitude).toHaveAttribute('id', 'watchdog-lon')

    await user.type(latitude, 'abc')
    await user.type(longitude, '21.0')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid),
    ).toBeInTheDocument()
    expect(latitude).toHaveAttribute('id', 'watchdog-lat')
    expect(latitude).toHaveAttribute(
      'aria-describedby',
      'watchdog-latitude-error',
    )
    expect(
      document.getElementById('watchdog-latitude-error'),
    ).toHaveTextContent(WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid)

    await user.clear(latitude)
    await user.type(latitude, '52.2')
    await user.clear(longitude)
    await user.type(longitude, '999')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.longitudeInvalid),
    ).toBeInTheDocument()
    expect(longitude).toHaveAttribute('id', 'watchdog-lon')
    expect(longitude).toHaveAttribute(
      'aria-describedby',
      'watchdog-longitude-error',
    )
    expect(
      document.getElementById('watchdog-longitude-error'),
    ).toHaveTextContent(WATCHDOG_VALIDATION_MESSAGES.longitudeInvalid)

    await user.clear(longitude)
    await user.type(longitude, '21.0')
    const terytCheckbox = screen.getByRole('checkbox', { name: 'TERYT' })
    expect(terytCheckbox).toHaveAttribute('id', 'watchdog-teryt')
    await user.click(terytCheckbox)
    const terytCode = screen.getByLabelText('Kod TERYT')
    expect(terytCode).toHaveAttribute('id', 'watchdog-teryt-code')
    await user.type(terytCode, '1')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.terytInvalid),
    ).toBeInTheDocument()
    expect(terytCode).toHaveAttribute(
      'aria-describedby',
      'watchdog-teryt-error',
    )
    expect(document.getElementById('watchdog-teryt-error')).toHaveTextContent(
      WATCHDOG_VALIDATION_MESSAGES.terytInvalid,
    )
    expect(screen.getByRole('checkbox', { name: 'Obszar' })).toHaveAttribute(
      'id',
      'watchdog-area',
    )
  })

  it('renders Polish fallbacks for prototype-named channel, event, and status codes', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog({
          channel_type: 'constructor',
          event_types: ['toString'],
        }),
      ]),
      eventsHandler([
        makeEvent({
          event_type: '__proto__',
          status: 'hasOwnProperty',
        }),
      ]),
    )

    renderPage('user')

    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    expect(await screen.findByTestId('watchdog-events-table')).toBeInTheDocument()

    expect(screen.queryByText('constructor')).not.toBeInTheDocument()
    expect(screen.queryByText('toString')).not.toBeInTheDocument()
    expect(screen.queryByText('__proto__')).not.toBeInTheDocument()
    expect(screen.queryByText('hasOwnProperty')).not.toBeInTheDocument()
    expect(
      screen.getAllByText('Nieznana wartość').length,
    ).toBeGreaterThanOrEqual(4)
  })

  it('validates Telegram targets and submits a Telegram watchdog', async () => {
    let posted: Record<string, unknown> | null = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog Telegram')
    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    await user.click(await screen.findByRole('option', { name: 'Telegram' }))

    await user.type(
      screen.getByLabelText('Adres docelowy'),
      'niepoprawny cel!',
    )
    await user.click(screen.getByRole('checkbox', { name: 'TERYT' }))
    await user.type(screen.getByLabelText('Kod TERYT'), '1465')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.telegramInvalid),
    ).toBeInTheDocument()
    const targetField = screen.getByLabelText('Adres docelowy')
    expect(targetField).toHaveAttribute('aria-invalid', 'true')
    expect(targetField).toHaveAttribute(
      'aria-describedby',
      'watchdog-target-error',
    )
    expect(posted).toBeNull()

    await clearAndType(user, 'Adres docelowy', '@kanal_test')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toMatchObject({
        name: 'Watchdog Telegram',
        channel_type: 'TELEGRAM',
        target_endpoint: '@kanal_test',
      })
    })
  })

  it('enforces radius, TERYT and frequency bounds', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)

    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0')
    await clearAndType(user, 'Promień (m)', '99')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.radiusInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Promień (m)', '500001')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.radiusInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Promień (m)', '50000')
    await user.click(screen.getByRole('checkbox', { name: 'TERYT' }))
    await user.type(screen.getByLabelText('Kod TERYT'), '1')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.terytInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Kod TERYT', '12345678')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.terytInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Kod TERYT', '1465')
    await user.click(screen.getByRole('checkbox', { name: 'Częstotliwość' }))
    await user.type(
      screen.getByLabelText('Częstotliwość od (MHz)'),
      '500',
    )
    await user.type(
      screen.getByLabelText('Częstotliwość do (MHz)'),
      '100',
    )
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.frequencyOrder),
    ).toBeInTheDocument()

    await clearAndType(user, 'Częstotliwość od (MHz)', '0')
    await clearAndType(user, 'Częstotliwość do (MHz)', '100')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid),
    ).toBeInTheDocument()

    await clearAndType(user, 'Częstotliwość od (MHz)', '145')
    await clearAndType(user, 'Częstotliwość do (MHz)', '0')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid),
    ).toBeInTheDocument()

    expect(posted).toBeNull()
  })

  it('associates an empty area error with both coordinate fields', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(
        WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired,
      ),
    ).toBeInTheDocument()

    for (const label of [
      'Szerokość geograficzna',
      'Długość geograficzna',
    ]) {
      const field = screen.getByLabelText(label)
      expect(field).toHaveAttribute('aria-invalid', 'true')
      expect(field).toHaveAttribute(
        'aria-describedby',
        'watchdog-coordinates-error',
      )
    }
  })

  it('keeps the shared area error until both coordinate fields are filled', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(
        WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired,
      ),
    ).toBeInTheDocument()

    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2')

    expect(
      screen.getByText(WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired),
    ).toBeInTheDocument()

    for (const label of [
      'Szerokość geograficzna',
      'Długość geograficzna',
    ]) {
      const field = screen.getByLabelText(label)
      expect(field).toHaveAttribute('aria-invalid', 'true')
      expect(field).toHaveAttribute(
        'aria-describedby',
        'watchdog-coordinates-error',
      )
    }

    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0')

    expect(
      screen.queryByText(WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired),
    ).not.toBeInTheDocument()

    for (const label of [
      'Szerokość geograficzna',
      'Długość geograficzna',
    ]) {
      const field = screen.getByLabelText(label)
      expect(field).not.toHaveAttribute('aria-invalid')
      expect(field).not.toHaveAttribute(
        'aria-describedby',
        'watchdog-coordinates-error',
      )
    }

    // Validation is submit-scoped: clearing one half again does not re-add the
    // shared error until the next submit.
    await user.clear(screen.getByLabelText('Długość geograficzna'))

    expect(
      screen.queryByText(WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired),
    ).not.toBeInTheDocument()
    expect(
      screen.getByLabelText('Długość geograficzna'),
    ).not.toHaveAttribute('aria-describedby', 'watchdog-coordinates-error')
  })

  it('clears a stale target error when the channel changes', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(
      screen.getByLabelText('Adres docelowy'),
      'https://example.test/webhook',
    )
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.discordInvalid),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    await user.click(await screen.findByRole('option', { name: 'Telegram' }))

    expect(
      screen.queryByText(WATCHDOG_VALIDATION_MESSAGES.discordInvalid),
    ).not.toBeInTheDocument()
    expect(screen.getByLabelText('Adres docelowy')).not.toHaveAttribute(
      'aria-invalid',
    )
  })

  it('creates a WEBPUSH watchdog without a target endpoint and shows the enable note', async () => {
    installPushSupport()
    let posted: Record<string, unknown> | null = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.get('/api/v1/push/config', () =>
        HttpResponse.json({
          enabled: true,
          vapid_public_key: 'A'.repeat(87),
        }),
      ),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          makeWatchdog({
            name: 'Watchdog WebPush',
            channel_type: 'WEBPUSH',
            target_endpoint: null,
          }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog WebPush')
    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    await user.click(
      await screen.findByRole('option', {
        name: 'Powiadomienie w przeglądarce (WebPush)',
      }),
    )

    expect(screen.queryByLabelText('Adres docelowy')).not.toBeInTheDocument()
    expect(
      await screen.findByText(
        /Włącz powiadomienia w sekcji «Powiadomienia przeglądarki» powyżej/,
      ),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('checkbox', { name: 'TERYT' }))
    await user.type(screen.getByLabelText('Kod TERYT'), '1465')
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Watchdog WebPush',
        channel_type: 'WEBPUSH',
        target_endpoint: '',
        center: null,
        radius_meters: null,
        teryt_code: '1465',
        station_id: null,
        bts_site_key: null,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [...WATCHDOG_EVENT_TYPES],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
    await waitFor(() =>
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument(),
    )
  })

  it('shows the disabled server note for a WEBPUSH watchdog when WebPush is not configured', async () => {
    installPushSupport()
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.get('/api/v1/push/config', () =>
        HttpResponse.json({ enabled: false, vapid_public_key: null }),
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )
    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    await user.click(
      await screen.findByRole('option', {
        name: 'Powiadomienie w przeglądarce (WebPush)',
      }),
    )

    expect(
      await within(dialog).findByText(
        'Powiadomienia WebPush nie są skonfigurowane na serwerze.',
      ),
    ).toBeInTheDocument()
  })

  it('shows the unsupported browser note for WEBPUSH without fetching push config', async () => {
    let configRequests = 0
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.get('/api/v1/push/config', () => {
        configRequests += 1
        return HttpResponse.json({ enabled: true, vapid_public_key: 'A'.repeat(87) })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )
    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    await user.click(screen.getByRole('combobox', { name: 'Kanał' }))
    await user.click(
      await screen.findByRole('option', {
        name: 'Powiadomienie w przeglądarce (WebPush)',
      }),
    )

    expect(
      await within(dialog).findByText(
        'Powiadomienia w przeglądarce wymagają HTTPS i obsługi Web Push w tej przeglądarce.',
      ),
    ).toBeInTheDocument()
    expect(configRequests).toBe(0)
  })

  it('edits a WEBPUSH watchdog without a target endpoint and submits an empty endpoint', async () => {
    installPushSupport()
    let patched: { id: string; body: Record<string, unknown> } | null = null

    server.use(
      watchdogsHandler([
        makeWatchdog({
          id: 'watchdog-webpush',
          name: 'Watchdog WebPush',
          channel_type: 'WEBPUSH',
          target_endpoint: null,
          target_masked: false,
          center: null,
          radius_meters: null,
          teryt_code: '1465',
        }),
      ]),
      eventsHandler([]),
      http.get('/api/v1/push/config', () =>
        HttpResponse.json({
          enabled: true,
          vapid_public_key: 'A'.repeat(87),
        }),
      ),
      http.patch('/api/v1/watchdogs/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: (await request.json()) as Record<string, unknown>,
        }
        return HttpResponse.json(
          makeWatchdog({
            id: 'watchdog-webpush',
            name: 'Watchdog WebPush',
            channel_type: 'WEBPUSH',
            target_endpoint: null,
          }),
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog WebPush')
    await openAction(user, 'Watchdog WebPush', 'Edytuj')
    expect(
      await screen.findByRole('dialog', { name: 'Edytuj watchdoga' }),
    ).toBeInTheDocument()

    expect(screen.getByRole('combobox', { name: 'Kanał' })).toHaveTextContent(
      'Powiadomienie w przeglądarce (WebPush)',
    )
    expect(screen.queryByLabelText('Adres docelowy')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'watchdog-webpush',
        body: {
          name: 'Watchdog WebPush',
          channel_type: 'WEBPUSH',
          target_endpoint: '',
          center: null,
          radius_meters: null,
          teryt_code: '1465',
          station_id: null,
          bts_site_key: null,
          freq_min_hz: null,
          freq_max_hz: null,
          event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
          is_active: true,
          quiet_hours_start_min: null,
          quiet_hours_end_min: null,
          quiet_hours_timezone: 'Europe/Warsaw',
          digest_enabled: false,
          digest_hour: 8,
        },
      })
    })
  })

  it('rejects a non-numeric maximum frequency instead of dropping it', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Częstotliwość' }))
    await user.type(
      screen.getByLabelText('Częstotliwość od (MHz)'),
      '145',
    )
    await user.type(
      screen.getByLabelText('Częstotliwość do (MHz)'),
      'abc',
    )
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid),
    ).toBeInTheDocument()

    const maxField = screen.getByLabelText('Częstotliwość do (MHz)')
    expect(maxField).toHaveAttribute('aria-invalid', 'true')
    expect(maxField).toHaveAttribute(
      'aria-describedby',
      'watchdog-freq-max-error',
    )
    expect(document.getElementById('watchdog-freq-max-error')).toHaveTextContent(
      WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid,
    )
    await waitFor(() => expect(maxField).toHaveFocus())
    expect(posted).toBeNull()
  })

  it('associates the event-type error with its fieldset', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'TERYT' }))
    await user.type(screen.getByLabelText('Kod TERYT'), '1465')

    for (const type of WATCHDOG_EVENT_TYPES) {
      await user.click(
        screen.getByRole('checkbox', {
          name: WATCHDOG_EVENT_LABELS[type],
        }),
      )
    }

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.eventTypeRequired),
    ).toBeInTheDocument()

    const group = screen.getByRole('group', { name: 'Typy zdarzeń' })
    expect(group).toHaveAttribute('aria-invalid', 'true')
    expect(group).toHaveAttribute(
      'aria-describedby',
      'watchdog-event-types-error',
    )
    await waitFor(() => expect(group).toHaveFocus())
    expect(posted).toBeNull()
  })

  it('labels_and_groups_cover_all_fourteen_event_types', () => {
    expect(WATCHDOG_EVENT_TYPES).toHaveLength(14)
    expect(
      WATCHDOG_EVENT_GROUPS.flatMap((group) => [...group.types]).sort(),
    ).toEqual([...WATCHDOG_EVENT_TYPES].sort())
    expect(WATCHDOG_EVENT_TYPES).not.toContain('TEST')
    expect(WATCHDOG_EVENT_LABELS).toMatchObject({
      SATELLITE_PASS: 'Przelot satelity',
      BTS_NEW: 'Nowy BTS',
      BTS_CHANGED: 'Zmiana BTS',
      BTS_MATCH_CHANGED: 'Zmiana dopasowania BTS',
      BTS_EXPIRED: 'BTS wygasł',
    })
  })

  it('renders_the_bts_group_and_area_only_hint', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))

    expect(
      await screen.findByText('BTS (warstwa pochodna)'),
    ).toBeInTheDocument()
    for (const label of [
      'Nowy BTS',
      'Zmiana BTS',
      'Zmiana dopasowania BTS',
      'BTS wygasł',
    ]) {
      expect(screen.getByRole('checkbox', { name: label })).toBeInTheDocument()
    }
    expect(
      screen.getByText(
        'Alerty BTS działają tylko z filtrem obszaru — filtry TERYT i częstotliwości ich nie obejmują.',
      ),
    ).toBeInTheDocument()
  })

  it('submits_bts_event_types_on_create', async () => {
    let posted: Record<string, unknown> | null = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog BTS')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2297')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0122')

    for (const type of WATCHDOG_EVENT_TYPES) {
      await user.click(
        screen.getByRole('checkbox', { name: WATCHDOG_EVENT_LABELS[type] }),
      )
    }

    for (const label of [
      'Nowy BTS',
      'Zmiana BTS',
      'Zmiana dopasowania BTS',
      'BTS wygasł',
      'Nowa stacja',
    ]) {
      await user.click(screen.getByRole('checkbox', { name: label }))
    }

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted?.event_types).toEqual([
        'STATION_NEW',
        'BTS_NEW',
        'BTS_CHANGED',
        'BTS_MATCH_CHANGED',
        'BTS_EXPIRED',
      ])
    })
  })

  it('still_rejects_an_empty_event_type_selection', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2297')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0122')

    for (const type of WATCHDOG_EVENT_TYPES) {
      await user.click(
        screen.getByRole('checkbox', { name: WATCHDOG_EVENT_LABELS[type] }),
      )
    }

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.eventTypeRequired),
    ).toBeInTheDocument()
    expect(posted).toBeNull()
  })

  it('renders_bts_event_labels_in_the_watchdog_list', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog({ event_types: ['BTS_NEW', 'BTS_EXPIRED'] }),
      ]),
      eventsHandler([]),
    )

    renderPage()

    expect(await screen.findByText('Nowy BTS')).toBeInTheDocument()
    expect(screen.getByText('BTS wygasł')).toBeInTheDocument()
  })

  it('edits a masked watchdog without sending its hidden endpoint', async () => {
    let patched: { id: string; body: Record<string, unknown> } | null = null

    server.use(
      watchdogsHandler([
        makeWatchdog({
          name: 'Ukryty watchdog',
          channel_type: 'TELEGRAM',
          // A masked payload may still carry a stale endpoint in a fixture;
          // the edit form must never prefill it.
          target_endpoint: DISCORD_WEBHOOK,
          target_masked: true,
          center: null,
          radius_meters: null,
          teryt_code: '1465',
        }),
      ]),
      eventsHandler([]),
      http.patch(
        '/api/v1/watchdogs/:id',
        async ({ request, params }) => {
          patched = {
            id: String(params.id),
            body: (await request.json()) as Record<string, unknown>,
          }
          return HttpResponse.json(
            makeWatchdog({ name: 'Ukryty watchdog 2' }),
          )
        },
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Ukryty watchdog')

    await openAction(user, 'Ukryty watchdog', 'Edytuj')
    expect(
      await screen.findByRole('dialog', { name: 'Edytuj watchdoga' }),
    ).toBeInTheDocument()

    expect(screen.getByLabelText('Adres docelowy')).toHaveValue('')
    expect(screen.queryByDisplayValue(DISCORD_WEBHOOK)).not.toBeInTheDocument()
    expect(
      screen.getByText(
        'Cel tego watchdoga jest ukryty. Pozostaw pole puste, aby go nie zmieniać.',
      ),
    ).toBeInTheDocument()

    // Typing and then clearing a masked target must still count as untouched,
    // otherwise the empty field blocks the save.
    const targetField = screen.getByLabelText('Adres docelowy')
    await user.type(targetField, 'chwilowa wartość')
    await user.clear(targetField)
    expect(targetField).toHaveValue('')

    await clearAndType(user, 'Nazwa', 'Ukryty watchdog 2')
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    expect(
      screen.queryByText(WATCHDOG_VALIDATION_MESSAGES.targetRequired),
    ).not.toBeInTheDocument()

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'watchdog-1',
        body: {
          name: 'Ukryty watchdog 2',
          channel_type: 'TELEGRAM',
          center: null,
          radius_meters: null,
          teryt_code: '1465',
          station_id: null,
          bts_site_key: null,
          freq_min_hz: null,
          freq_max_hz: null,
          event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
          is_active: true,
          quiet_hours_start_min: null,
          quiet_hours_end_min: null,
          quiet_hours_timezone: 'Europe/Warsaw',
          digest_enabled: false,
          digest_hour: 8,
        },
      })
    })
  })

  it('edits a watchdog and refreshes the list', async () => {
    let patched: { id: string; body: unknown } | null = null
    let getCount = 0
    let items = [
      makeWatchdog({
        center: null,
        radius_meters: null,
        teryt_code: '1465',
        event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
      }),
    ]

    server.use(
      http.get('/api/v1/watchdogs', () => {
        getCount += 1
        return HttpResponse.json({
          items,
          total: items.length,
          limit: 50,
          offset: 0,
        })
      }),
      eventsHandler([]),
      http.patch(
        '/api/v1/watchdogs/:id',
        async ({ request, params }) => {
          patched = { id: String(params.id), body: await request.json() }
          const updated = makeWatchdog({ name: 'Nowa nazwa' })
          items = [updated]
          return HttpResponse.json(updated)
        },
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog Warszawa')
    const initialGets = getCount

    await openAction(user, 'Watchdog Warszawa', 'Edytuj')
    expect(
      await screen.findByRole('dialog', { name: 'Edytuj watchdoga' }),
    ).toBeInTheDocument()

    expect(screen.getByLabelText('Nazwa')).toHaveValue('Watchdog Warszawa')
    expect(screen.getByLabelText('Adres docelowy')).toHaveValue(DISCORD_WEBHOOK)
    expect(screen.getByLabelText('Kod TERYT')).toHaveValue('1465')
    expect(
      screen.getByRole('checkbox', { name: 'Nowa stacja' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Zmiana kanału' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Nowy kanał' }),
    ).not.toBeChecked()

    await clearAndType(user, 'Nazwa', 'Nowa nazwa')
    await user.click(screen.getByRole('checkbox', { name: 'Watchdog aktywny' }))
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'watchdog-1',
        body: {
          name: 'Nowa nazwa',
          channel_type: 'DISCORD_WEBHOOK',
          target_endpoint: DISCORD_WEBHOOK,
          center: null,
          radius_meters: null,
          teryt_code: '1465',
          station_id: null,
          bts_site_key: null,
          freq_min_hz: null,
          freq_max_hz: null,
          event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
          is_active: false,
          quiet_hours_start_min: null,
          quiet_hours_end_min: null,
          quiet_hours_timezone: 'Europe/Warsaw',
          digest_enabled: false,
          digest_hour: 8,
        },
      })
    })
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(await screen.findByText('Nowa nazwa')).toBeInTheDocument()
    expect(screen.queryByText('Watchdog Warszawa')).not.toBeInTheDocument()
  })

  it('confirms before deleting a watchdog and refreshes the list', async () => {
    let deleteCount = 0
    let deletedUrl: string | null = null
    let getCount = 0
    let items = [makeWatchdog()]

    server.use(
      http.get('/api/v1/watchdogs', () => {
        getCount += 1
        return HttpResponse.json({
          items,
          total: items.length,
          limit: 50,
          offset: 0,
        })
      }),
      eventsHandler([]),
      http.delete('/api/v1/watchdogs/:id', ({ request }) => {
        deleteCount += 1
        deletedUrl = request.url
        items = []
        return new HttpResponse(null, { status: 204 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog Warszawa')
    const initialGets = getCount

    await openAction(user, 'Watchdog Warszawa', 'Usuń')
    const confirmDialog = await screen.findByRole('alertdialog', {
      name: 'Usuń watchdoga',
    })
    expect(confirmDialog).toBeInTheDocument()
    expect(
      screen.getByText(
        'Czy na pewno usunąć watchdoga Watchdog Warszawa? Tej operacji nie można cofnąć.',
      ),
    ).toBeInTheDocument()
    expect(deleteCount).toBe(0)

    await user.click(screen.getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    expect(deleteCount).toBe(0)
    expect(toast.success).not.toHaveBeenCalled()

    await openAction(user, 'Watchdog Warszawa', 'Usuń')
    const confirmDialogAgain = await screen.findByRole('alertdialog', {
      name: 'Usuń watchdoga',
    })
    const confirmButton = within(confirmDialogAgain).getByRole('button', {
      name: 'Usuń watchdoga',
    })
    expect(confirmButton).toHaveAttribute('data-variant', 'destructive')
    await user.click(confirmButton)

    await waitFor(() => expect(deleteCount).toBe(1))
    expect(deletedUrl).toContain('/api/v1/watchdogs/watchdog-1')
    await waitFor(() => expect(getCount).toBeGreaterThan(initialGets))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith('Watchdog został usunięty.'),
    )
    expect(
      await screen.findByText(
        'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
      ),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('watchdogs-table')).not.toBeInTheDocument()
  })

  it('keeps the delete alert dialog open with a mapped Polish error on failure', async () => {
    server.use(
      watchdogsHandler([makeWatchdog()]),
      eventsHandler([]),
      http.delete('/api/v1/watchdogs/:id', () =>
        HttpResponse.json(
          {
            error: {
              code: 'teapot',
              message: 'raw English delete failure',
            },
          },
          { status: 418 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage('user')
    await screen.findByText('Watchdog Warszawa')

    await openAction(user, 'Watchdog Warszawa', 'Usuń')
    const dialog = await screen.findByRole('alertdialog', {
      name: 'Usuń watchdoga',
    })
    await user.click(
      within(dialog).getByRole('button', { name: 'Usuń watchdoga' }),
    )

    expect(
      await within(dialog).findByRole('alert'),
    ).toHaveTextContent('Nie udało się usunąć watchdoga.')
    expect(
      screen.queryByText('raw English delete failure'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('alertdialog', { name: 'Usuń watchdoga' }),
    ).toBeInTheDocument()
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('queues a test alert and refreshes recent alerts', async () => {
    let testedUrl: string | null = null
    let eventGets = 0

    server.use(
      watchdogsHandler([makeWatchdog()]),
      http.get('/api/v1/watchdogs/events', () => {
        eventGets += 1
        return HttpResponse.json({
          items: [],
          total: 0,
          limit: 50,
          offset: 0,
        })
      }),
      http.post('/api/v1/watchdogs/:id/test', ({ request }) => {
        testedUrl = request.url
        return HttpResponse.json({ queued: true }, { status: 202 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog Warszawa')
    const initialEventGets = eventGets

    await openAction(user, 'Watchdog Warszawa', 'Testuj')

    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        'Testowy alert zakolejkowany.',
      ),
    )
    expect(toast.success).toHaveBeenCalledTimes(1)
    expect(
      screen.queryByText('Testowy alert zakolejkowany.'),
    ).not.toBeInTheDocument()
    expect(testedUrl).toContain('/api/v1/watchdogs/watchdog-1/test')
    await waitFor(() =>
      expect(eventGets).toBeGreaterThan(initialEventGets),
    )
  })

  it('shows a mapped Polish error for a failed test alert and clears it on the next action', async () => {
    server.use(
      watchdogsHandler([makeWatchdog()]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs/:id/test', () =>
        HttpResponse.json(
          {
            error: {
              code: 'validation_error',
              message: 'raw English backend message',
            },
          },
          { status: 400 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage('user')
    await screen.findByText('Watchdog Warszawa')

    await openAction(user, 'Watchdog Warszawa', 'Testuj')

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nieprawidłowe dane. Popraw zaznaczone pola.',
    )
    expect(
      screen.queryByText('raw English backend message'),
    ).not.toBeInTheDocument()
    expect(toast.success).not.toHaveBeenCalled()
    expect(toast.error).not.toHaveBeenCalled()

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))

    expect(
      screen.queryByText('Nieprawidłowe dane. Popraw zaznaczone pola.'),
    ).not.toBeInTheDocument()
  })

  it('allows a normal user without an admin role', async () => {
    server.use(watchdogsHandler([makeWatchdog()]), eventsHandler([]))

    renderPage('user')

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Watchdogi' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Ostatnie alerty' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { name: 'Twoje ostatnie alerty' }),
    ).not.toBeInTheDocument()
    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    expect(screen.queryByTestId('access-denied')).not.toBeInTheDocument()
    expect(
      screen.queryByText('Brak dostępu'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('checkbox', {
        name: 'Pokaż watchdogi wszystkich użytkowników',
      }),
    ).not.toBeInTheDocument()
    expect(
      requests.every((url) => !url.searchParams.has('all')),
    ).toBe(true)
  })

  it('lets an admin switch to the all-users view with owner info', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog(),
        makeWatchdog({
          id: 'watchdog-2',
          name: 'Watchdog innego użytkownika',
          target_endpoint: null,
          target_masked: true,
        }),
      ]),
      eventsHandler([]),
    )

    const user = userEvent.setup()
    renderPage('admin')
    expect(await screen.findByTestId('watchdogs-table')).toBeInTheDocument()
    const listRequests = () =>
      requests.filter((url) => url.pathname === '/api/v1/watchdogs')
    expect(listRequests()).toHaveLength(1)
    expect(listRequests()[0]?.searchParams.has('all')).toBe(false)
    expect(
      screen.queryByRole('columnheader', { name: 'Właściciel' }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Ostatnie alerty' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Ostatnie zdarzenia zakolejkowane dla Twoich watchdogów.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { name: 'Twoje ostatnie alerty' }),
    ).not.toBeInTheDocument()

    await user.click(
      screen.getByRole('checkbox', {
        name: 'Pokaż watchdogi wszystkich użytkowników',
      }),
    )

    await waitFor(() => {
      expect(listRequests().at(-1)?.searchParams.get('all')).toBe('true')
    })
    expect(
      screen.getByRole('columnheader', { name: 'Właściciel' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Twoje ostatnie alerty',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Alerty dotyczą wyłącznie Twoich watchdogów — nie obejmują watchdogów innych użytkowników.',
      ),
    ).toBeInTheDocument()

    const rows = screen.getAllByTestId('watchdog-row')
    expect(within(rows[0]).getByText('Ty')).toBeInTheDocument()
    expect(
      within(rows[1]).getByText('Inny użytkownik'),
    ).toBeInTheDocument()
  })

  it('routes /watchdogs and marks Watchdogi active in the sidebar', async () => {
    server.use(
      meHandler('user'),
      watchdogsHandler([makeWatchdog()]),
      eventsHandler([]),
    )

    const user = userEvent.setup()
    renderWithProviders(<App />, { route: '/watchdogs' })

    expect(
      await screen.findByRole('heading', { name: 'Watchdogi' }),
    ).toBeInTheDocument()

    const sidebar = screen.getByRole('navigation', { name: 'Menu główne' })
    expect(
      within(sidebar).getByRole('link', { name: 'Watchdogi' }),
    ).toHaveAttribute('aria-current', 'page')

    await user.click(await screen.findByRole('button', { name: /anna/ }))
    await screen.findByRole('menuitem', { name: 'Zmień hasło' })
    expect(
      screen.queryByRole('menuitem', { name: 'Watchdogi' }),
    ).not.toBeInTheDocument()
  })

  it('renders station and BTS summary links in the table', async () => {
    const watchdog = makeWatchdog({
      center: null,
      radius_meters: null,
      teryt_code: '1465',
      freq_min_hz: 145_000_000,
      freq_max_hz: null,
      station_id: STATION_TARGET_ID,
      station_name: 'Warszawa RRL',
      bts_site_key: ORANGE_SITE_KEY,
      bts_operator_key: 'orange',
    })
    server.use(watchdogsHandler([watchdog]), eventsHandler([]))

    renderPage()

    const row = await screen.findByTestId('watchdog-row')
    expect(within(row).getByText(/TERYT 1465/)).toBeInTheDocument()
    expect(within(row).getByText(/145,000 MHz/)).toBeInTheDocument()
    expect(
      within(row).getByRole('link', { name: 'Stacja: Warszawa RRL' }),
    ).toHaveAttribute('href', '/map?station=station-1')
    expect(
      within(row).getByRole('link', {
        name: 'BTS: Orange · uke:1111111111111111',
      }),
    ).toHaveAttribute('href', '/bts?site=uke%3A1111111111111111')
  })

  it('renders station and BTS summary links in mobile cards', async () => {
    installMobileMatchMedia()
    server.use(
      watchdogsHandler([
        makeWatchdog({
          center: null,
          radius_meters: null,
          station_id: STATION_TARGET_ID,
          station_name: 'Warszawa RRL',
          bts_site_key: ORANGE_SITE_KEY,
          bts_operator_key: 'orange',
        }),
      ]),
      eventsHandler([]),
    )

    renderPage()

    const list = await screen.findByRole('list', { name: 'Watchdogi' })
    expect(
      within(list).getByRole('link', { name: 'Stacja: Warszawa RRL' }),
    ).toHaveAttribute('href', '/map?station=station-1')
    expect(
      within(list).getByRole('link', {
        name: 'BTS: Orange · uke:1111111111111111',
      }),
    ).toHaveAttribute('href', '/bts?site=uke%3A1111111111111111')
  })

  it('searches for station and BTS targets, allows clearing, and submits them on create', async () => {
    let posted: Record<string, unknown> | null = null
    const searchRequests: URL[] = []

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      searchHandler(searchRequests),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          makeWatchdog({
            id: 'watchdog-targets',
            station_id: STATION_TARGET_ID,
            station_name: 'Warszawa RRL',
            bts_site_key: ORANGE_SITE_KEY,
            bts_operator_key: 'orange',
          }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    expect(screen.queryByText(/identyfikatorze/)).not.toBeInTheDocument()
    expect(
      screen.getByText(/aby wyszukać stację po nazwie/),
    ).toHaveTextContent('lokalizacji lub operatorze')
    expect(
      screen.getByText(/aby wyszukać stację bazową/),
    ).toHaveTextContent('operatorze, nazwie lub numerze pozwolenia')
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog celów')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)

    const stationSearch = screen.getByLabelText('Stacja')
    await user.type(stationSearch, 'Warsz')
    const stationOption = await screen.findByRole('button', {
      name: 'Warszawa RRL (SP5ABC)',
    })
    await user.click(stationOption)
    expect(screen.getByTestId('watchdog-station-target')).toHaveTextContent(
      'Warszawa RRL (SP5ABC)',
    )

    await user.click(screen.getByRole('button', { name: 'Wyczyść stację' }))
    expect(screen.queryByTestId('watchdog-station-target')).not.toBeInTheDocument()

    await user.type(stationSearch, 'Warsz')
    await user.click(
      await screen.findByRole('button', { name: 'Warszawa RRL (SP5ABC)' }),
    )

    const btsSearch = screen.getByLabelText('BTS')
    await user.type(btsSearch, 'Orange')
    const btsOption = await screen.findByRole('button', {
      name: 'Orange · uke:1111111111111111',
    })
    await user.click(btsOption)
    expect(screen.getByTestId('watchdog-bts-target')).toHaveTextContent(
      'Orange · uke:1111111111111111',
    )

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Watchdog celów',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: DISCORD_WEBHOOK,
        center: null,
        radius_meters: null,
        teryt_code: null,
        station_id: STATION_TARGET_ID,
        bts_site_key: ORANGE_SITE_KEY,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [...WATCHDOG_EVENT_TYPES],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
    expect(
      searchRequests.some(
        (url) =>
          url.searchParams.get('q') === 'Warsz' &&
          url.searchParams.get('limit') === '5',
      ),
    ).toBe(true)
    expect(
      searchRequests.some(
        (url) =>
          url.searchParams.get('q') === 'Orange' &&
          url.searchParams.get('limit') === '5',
      ),
    ).toBe(true)
    expect(toast.success).toHaveBeenCalledWith(
      'Utworzono watchdog',
      expect.objectContaining({
        action: expect.objectContaining({
          label: 'Przejdź do watchdogów',
        }),
      }),
    )
  })

  it('shows a Polish error when target search fails without leaking raw text', async () => {
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.get('/api/v1/search', () =>
        HttpResponse.json(
          {
            error: {
              code: 'teapot',
              message: 'raw English search failure',
            },
          },
          { status: 418 },
        ),
      ),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Stacja'), 'Warsz')

    expect(
      await screen.findByText('Nie udało się wyszukać stacji.'),
    ).toBeInTheDocument()
    await user.type(screen.getByLabelText('BTS'), 'Orange')
    expect(
      await screen.findByText('Nie udało się wyszukać BTS.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('raw English search failure'),
    ).not.toBeInTheDocument()
  })

  it('populates existing station and BTS targets when editing and clears them with null', async () => {
    let patched: { id: string; body: Record<string, unknown> } | null = null

    server.use(
      watchdogsHandler([
        makeWatchdog({
          id: 'watchdog-targets',
          name: 'Watchdog celów',
          center: { lat: 52.2297, lon: 21.0122 },
          radius_meters: 50_000,
          station_id: STATION_TARGET_ID,
          station_name: 'Warszawa RRL',
          bts_site_key: ORANGE_SITE_KEY,
          bts_operator_key: 'orange',
          event_types: ['STATION_NEW', 'BTS_NEW'],
        }),
      ]),
      eventsHandler([]),
      http.patch('/api/v1/watchdogs/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: (await request.json()) as Record<string, unknown>,
        }
        return HttpResponse.json(makeWatchdog({ name: 'Watchdog celów' }))
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog celów')

    await openAction(user, 'Watchdog celów', 'Edytuj')
    expect(
      await screen.findByRole('dialog', { name: 'Edytuj watchdoga' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('watchdog-station-target')).toHaveTextContent(
      'Warszawa RRL',
    )
    expect(screen.getByTestId('watchdog-bts-target')).toHaveTextContent(
      'Orange · uke:1111111111111111',
    )
    expect(screen.getByRole('checkbox', { name: 'Nowa stacja' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'Nowy BTS' })).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Zmiana stacji' }),
    ).not.toBeChecked()

    await user.click(screen.getByRole('button', { name: 'Wyczyść stację' }))
    await user.click(screen.getByRole('button', { name: 'Wyczyść BTS' }))
    expect(screen.queryByTestId('watchdog-station-target')).not.toBeInTheDocument()
    expect(screen.queryByTestId('watchdog-bts-target')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'watchdog-targets',
        body: {
          name: 'Watchdog celów',
          channel_type: 'DISCORD_WEBHOOK',
          target_endpoint: DISCORD_WEBHOOK,
          center: { lat: 52.2297, lon: 21.0122 },
          radius_meters: 50_000,
          teryt_code: null,
          station_id: null,
          bts_site_key: null,
          freq_min_hz: null,
          freq_max_hz: null,
          event_types: ['STATION_NEW', 'BTS_NEW'],
          is_active: true,
          quiet_hours_start_min: null,
          quiet_hours_end_min: null,
          quiet_hours_timezone: 'Europe/Warsaw',
          digest_enabled: false,
          digest_hour: 8,
        },
      })
    })
  })

  it('debounces shared target search until 250 ms and issues one request', async () => {
    const searchRequests: URL[] = []
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      searchHandler(searchRequests),
    )
    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const stationSearch = screen.getByLabelText('Stacja')

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    fireEvent.change(stationSearch, { target: { value: 'Warsz' } })
    expect(searchRequests).toHaveLength(0)

    act(() => {
      vi.advanceTimersByTime(249)
    })
    expect(searchRequests).toHaveLength(0)

    act(() => {
      vi.advanceTimersByTime(1)
    })
    vi.useRealTimers()

    await waitFor(() => {
      expect(
        searchRequests.filter(
          (url) => url.searchParams.get('q') === 'Warsz',
        ),
      ).toHaveLength(1)
    })
    expect(searchRequests).toHaveLength(1)
  })

  it('debounces satellite search until 250 ms and issues one request', async () => {
    const satelliteRequests: URL[] = []
    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      satelliteSearchHandler(satelliteRequests),
    )
    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Tryb celu' }),
    )
    await user.click(
      await screen.findByRole('option', { name: 'Przelot satelity' }),
    )
    const satelliteSearch = within(dialog).getByLabelText('Satelita')

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    fireEvent.change(satelliteSearch, { target: { value: 'IS' } })
    expect(satelliteRequests).toHaveLength(0)

    act(() => {
      vi.advanceTimersByTime(249)
    })
    expect(satelliteRequests).toHaveLength(0)

    act(() => {
      vi.advanceTimersByTime(1)
    })
    vi.useRealTimers()

    await waitFor(() => {
      expect(
        satelliteRequests.filter(
          (url) => url.searchParams.get('q') === 'IS',
        ),
      ).toHaveLength(1)
    })
    expect(satelliteRequests).toHaveLength(1)
  })

  it('keeps the open dialog and typed values when the prefilled station label changes', async () => {
    const user = userEvent.setup()
    const { rerender } = renderWithProviders(
      <WatchdogDialog
        open
        onOpenChange={() => {}}
        initialStation={{ id: 'station-1', label: 'Warszawa RRL' }}
      />,
      { route: '/watchdogs' },
    )

    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    await user.type(within(dialog).getByLabelText('Nazwa'), 'Moja nazwa')
    expect(
      within(dialog).getByTestId('watchdog-station-target'),
    ).toHaveTextContent('Warszawa RRL')

    rerender(
      <WatchdogDialog
        open
        onOpenChange={() => {}}
        initialStation={{
          id: 'station-1',
          label: 'Warszawa RRL — po odświeżeniu',
        }}
      />,
    )

    const currentDialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(within(currentDialog).getByLabelText('Nazwa')).toHaveValue(
      'Moja nazwa',
    )
    expect(
      within(currentDialog).getByTestId('watchdog-station-target'),
    ).toHaveTextContent(/^Warszawa RRL$/)
    expect(
      within(currentDialog).getByTestId('watchdog-station-target'),
    ).not.toHaveTextContent('po odświeżeniu')
  })

  it('converts between HH:MM time inputs and schedule minutes', () => {
    expect(minutesToTime(0)).toBe('00:00')
    expect(minutesToTime(1320)).toBe('22:00')
    expect(minutesToTime(420)).toBe('07:00')
    expect(minutesToTime(1439)).toBe('23:59')
    expect(minutesToTime(-5)).toBe('00:00')

    expect(timeToMinutes('00:00')).toBe(0)
    expect(timeToMinutes('22:00')).toBe(1320)
    expect(timeToMinutes('07:00')).toBe(420)
    expect(timeToMinutes('23:59')).toBe(1439)
    expect(timeToMinutes('24:00')).toBeNull()
    expect(timeToMinutes('7:00')).toBeNull()
    expect(timeToMinutes('22:60')).toBeNull()
    expect(timeToMinutes('')).toBeNull()

    expect(formatDigestHour(0)).toBe('00:00')
    expect(formatDigestHour(8)).toBe('08:00')
    expect(formatDigestHour(23)).toBe('23:00')
  })

  it('shows quiet hours and daily digest summary in the watchdog table', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog({
          quiet_hours_start_min: 1320,
          quiet_hours_end_min: 420,
          digest_enabled: true,
          digest_hour: 8,
        }),
      ]),
      eventsHandler([]),
    )

    renderPage()

    const row = await screen.findByTestId('watchdog-row')
    expect(within(row).getByText(/Cisza 22:00–07:00/)).toBeInTheDocument()
    expect(within(row).getByText(/Digest 08:00/)).toBeInTheDocument()
  })

  it('creates a watchdog with quiet hours and a daily digest hour', async () => {
    let posted: Record<string, unknown> | null = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          makeWatchdog({
            quiet_hours_start_min: 22 * 60 + 30,
            quiet_hours_end_min: 6 * 60 + 45,
            digest_enabled: true,
            digest_hour: 9,
          }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog harmonogram')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2297')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0122')

    await user.click(
      screen.getByRole('checkbox', { name: 'Cisza nocna (Europe/Warsaw)' }),
    )
    expect(screen.getByLabelText('Cisza od')).toHaveValue('22:00')
    expect(screen.getByLabelText('Cisza do')).toHaveValue('07:00')
    fireEvent.change(screen.getByLabelText('Cisza od'), {
      target: { value: '22:30' },
    })
    fireEvent.change(screen.getByLabelText('Cisza do'), {
      target: { value: '06:45' },
    })

    await user.click(screen.getByRole('checkbox', { name: 'Dzienny digest' }))
    await user.click(screen.getByRole('combobox', { name: 'Godzina digestu' }))
    expect(
      screen.getByRole('option', { name: 'o 08:00' }),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('option', { name: 'o 09:00' }))

    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toMatchObject({
        name: 'Watchdog harmonogram',
        quiet_hours_start_min: 22 * 60 + 30,
        quiet_hours_end_min: 6 * 60 + 45,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: true,
        digest_hour: 9,
      })
    })
  })

  it('validates quiet hours start and end', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog cisza')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.click(screen.getByRole('checkbox', { name: 'Obszar' }))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '52.2')
    await user.type(screen.getByLabelText('Długość geograficzna'), '21.0')
    await user.click(
      screen.getByRole('checkbox', { name: 'Cisza nocna (Europe/Warsaw)' }),
    )

    fireEvent.change(screen.getByLabelText('Cisza do'), {
      target: { value: '22:00' },
    })
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.quietSame),
    ).toBeInTheDocument()
    const endField = screen.getByLabelText('Cisza do')
    expect(endField).toHaveAttribute('aria-invalid', 'true')
    expect(endField).toHaveAttribute(
      'aria-describedby',
      'watchdog-quiet-end-error',
    )
    expect(document.getElementById('watchdog-quiet-end-error')).toHaveTextContent(
      WATCHDOG_VALIDATION_MESSAGES.quietSame,
    )
    expect(posted).toBeNull()

    fireEvent.change(screen.getByLabelText('Cisza od'), {
      target: { value: '' },
    })
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))
    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.quietStartRequired),
    ).toBeInTheDocument()
    expect(posted).toBeNull()

    fireEvent.change(screen.getByLabelText('Cisza od'), {
      target: { value: '22:00' },
    })
    fireEvent.change(screen.getByLabelText('Cisza do'), {
      target: { value: '07:00' },
    })
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    await waitFor(() => {
      expect(posted).toMatchObject({
        quiet_hours_start_min: 1320,
        quiet_hours_end_min: 420,
        quiet_hours_timezone: 'Europe/Warsaw',
      })
    })
  })

  it('prefills schedule on edit, clears quiet hours with null, and updates digest hour', async () => {
    let patched: { id: string; body: Record<string, unknown> } | null = null

    server.use(
      watchdogsHandler([
        makeWatchdog({
          quiet_hours_start_min: 1320,
          quiet_hours_end_min: 420,
          digest_enabled: true,
          digest_hour: 8,
        }),
      ]),
      eventsHandler([]),
      http.patch('/api/v1/watchdogs/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: (await request.json()) as Record<string, unknown>,
        }
        return HttpResponse.json(
          makeWatchdog({ digest_hour: 10 }),
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Watchdog Warszawa')

    await openAction(user, 'Watchdog Warszawa', 'Edytuj')
    const quietCheckbox = screen.getByRole('checkbox', {
      name: 'Cisza nocna (Europe/Warsaw)',
    })
    const digestCheckbox = screen.getByRole('checkbox', {
      name: 'Dzienny digest',
    })
    expect(quietCheckbox).toBeChecked()
    expect(digestCheckbox).toBeChecked()
    expect(screen.getByLabelText('Cisza od')).toHaveValue('22:00')
    expect(screen.getByLabelText('Cisza do')).toHaveValue('07:00')
    expect(
      screen.getByRole('combobox', { name: 'Godzina digestu' }),
    ).toHaveTextContent('o 08:00')

    await user.click(quietCheckbox)
    expect(screen.queryByLabelText('Cisza od')).not.toBeInTheDocument()
    await user.click(
      screen.getByRole('combobox', { name: 'Godzina digestu' }),
    )
    await user.click(screen.getByRole('option', { name: 'o 10:00' }))
    await user.click(screen.getByRole('button', { name: 'Zapisz zmiany' }))

    await waitFor(() => {
      expect(patched).not.toBeNull()
      expect(patched?.body).toMatchObject({
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: true,
        digest_hour: 10,
      })
    })
  })

  it('requires at least one target when only station or BTS pickers are cleared', async () => {
    let posted: unknown = null

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      searchHandler(),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    await user.type(screen.getByLabelText('Nazwa'), 'Watchdog')
    await user.type(screen.getByLabelText('Adres docelowy'), DISCORD_WEBHOOK)
    await user.type(screen.getByLabelText('Stacja'), 'Warsz')
    await user.click(
      await screen.findByRole('button', { name: 'Warszawa RRL (SP5ABC)' }),
    )
    await user.click(screen.getByRole('button', { name: 'Wyczyść stację' }))
    await user.click(screen.getByRole('button', { name: 'Utwórz watchdoga' }))

    expect(
      await screen.findByText(WATCHDOG_VALIDATION_MESSAGES.filterRequired),
    ).toBeInTheDocument()
    expect(posted).toBeNull()
  })
})

function LocationProbe() {
  const location = useLocation()
  return (
    <div data-testid="watchdogs-location-probe">
      {location.pathname + location.search}
    </div>
  )
}

function renderPageAt(route: string, role: Role = 'user') {
  server.use(meHandler(role))

  return renderWithProviders(
    <>
      <WatchdogsPage />
      <LocationProbe />
    </>,
    { route },
  )
}

describe('WatchdogsPage live SSE updates', () => {
  it('refreshes watchdogs and recent alerts when an SSE alert arrives', async () => {
    FakeEventSource.reset()
    vi.stubGlobal('EventSource', FakeEventSource)
    vi.stubEnv('VITE_FIXTURE_MODE', '')
    server.use(
      watchdogsHandler([makeWatchdog()]),
      eventsHandler([makeEvent()]),
    )

    try {
      renderApp({
        route: '/watchdogs',
        user: { id: 'user-1', username: 'anna', role: 'admin' },
      })

      expect(
        await screen.findByRole('heading', { level: 1, name: 'Watchdogi' }),
      ).toBeInTheDocument()
      expect(await screen.findByText('Nowa stacja SP1ABC')).toBeInTheDocument()
      await waitFor(() => {
        expect(FakeEventSource.instances).toHaveLength(1)
      })
      const source = FakeEventSource.instances[0]
      const initialWatchdogs = requests.filter(
        (url) => url.pathname === '/api/v1/watchdogs',
      ).length
      const initialEvents = requests.filter(
        (url) => url.pathname === '/api/v1/watchdogs/events',
      ).length

      act(() => {
        source.emitAlert({
          id: 'alert-sse-1',
          watchdog_id: 'watchdog-1',
          event_type: 'STATION_NEW',
          entity_type: 'STATION',
          entity_id: '11111111-2222-3333-4444-555555555555',
          status: 'PENDING',
          title: 'Nowa stacja: SP2XYZ',
          created_at: '2026-12-18T01:02:03Z',
        })
      })

      await waitFor(() => {
        expect(
          requests.filter((url) => url.pathname === '/api/v1/watchdogs')
            .length,
        ).toBeGreaterThan(initialWatchdogs)
        expect(
          requests.filter(
            (url) => url.pathname === '/api/v1/watchdogs/events',
          ).length,
        ).toBeGreaterThan(initialEvents)
      })
      expect(toast.info).toHaveBeenCalledWith(
        'Nowa stacja: SP2XYZ',
        expect.objectContaining({
          description: 'Nowa stacja',
          action: expect.objectContaining({ label: 'Pokaż' }),
        }),
      )
    } finally {
      vi.unstubAllGlobals()
      vi.unstubAllEnvs()
    }
  })
})

describe('WatchdogsPage URL prefill', () => {
  it('parses and validates new-watchdog URL parameters', () => {
    expect(parseWatchdogNewParams('')).toBeNull()
    expect(parseWatchdogNewParams('?new=0&lat=52&lon=21')).toBeNull()
    expect(
      parseWatchdogNewParams('?new=1&lat=52.2297&lon=21.0122&radius_m=25000'),
    ).toEqual({
      center: { lat: 52.2297, lon: 21.0122 },
      radiusMeters: 25000,
    })
    expect(
      parseWatchdogNewParams('?new=1&lat=95&lon=21&radius_m=50'),
    ).toEqual({
      center: null,
      radiusMeters: 50000,
    })
    expect(
      parseWatchdogNewParams('?new=1&lat=52&lon=21&radius_m=500000'),
    ).toEqual({
      center: { lat: 52, lon: 21 },
      radiusMeters: 500000,
    })
    expect(
      parseWatchdogNewParams('?new=1&lat=52&lon=21&radius_m=500001'),
    ).toEqual({
      center: { lat: 52, lon: 21 },
      radiusMeters: 50000,
    })
  })

  it('opens the create dialog prefilled from the URL and clears only the new params on close', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))
    const user = userEvent.setup()

    renderPageAt(
      '/watchdogs?new=1&lat=52.2297&lon=21.0122&radius_m=25000&keep=1',
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(within(dialog).getByRole('checkbox', { name: 'Obszar' })).toBeChecked()
    expect(
      within(dialog).getByLabelText('Szerokość geograficzna'),
    ).toHaveValue('52.2297')
    expect(
      within(dialog).getByLabelText('Długość geograficzna'),
    ).toHaveValue('21.0122')
    expect(within(dialog).getByLabelText('Promień (m)')).toHaveValue('25000')

    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('watchdogs-location-probe')).toHaveTextContent(
      '/watchdogs?keep=1',
    )
  })

  it('ignores invalid prefill values, still opens the dialog, and clears params on Escape', async () => {
    server.use(watchdogsHandler([]), eventsHandler([]))
    const user = userEvent.setup()

    renderPageAt('/watchdogs?new=1&lat=52&lon=21&radius_m=50')

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(
      within(dialog).getByRole('checkbox', { name: 'Obszar' }),
    ).toBeChecked()
    expect(within(dialog).getByLabelText('Promień (m)')).toHaveValue('50000')

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('watchdogs-location-probe')).toHaveTextContent(
      /^\/watchdogs$/,
    )
  })

  it('creates a satellite watchdog from the dialog with debounced satellite search', async () => {
    let posted: Record<string, unknown> | null = null
    const satelliteRequests: URL[] = []

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      satelliteSearchHandler(satelliteRequests),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          makeWatchdog({
            name: 'Przeloty ISS',
            satellite_norad_id: 25544,
            satellite_name: 'ISS',
          }),
          { status: 201 },
        )
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    await user.type(within(dialog).getByLabelText('Nazwa'), 'Przeloty ISS')
    await user.type(
      within(dialog).getByLabelText('Adres docelowy'),
      DISCORD_WEBHOOK,
    )
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Tryb celu' }),
    )
    await user.click(
      await screen.findByRole('option', { name: 'Przelot satelity' }),
    )

    expect(
      within(dialog).queryByRole('checkbox', { name: 'Obszar' }),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).queryByRole('group', { name: 'Typy zdarzeń' }),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).getByLabelText('Szerokość geograficzna obserwatora'),
    ).toHaveValue('52.2297')
    expect(
      within(dialog).getByLabelText('Długość geograficzna obserwatora'),
    ).toHaveValue('21.0122')

    await user.type(within(dialog).getByLabelText('Satelita'), 'IS')
    await waitFor(
      () => {
        expect(satelliteRequests).toHaveLength(1)
      },
      { timeout: 2000 },
    )
    expect(satelliteRequests[0]?.pathname).toBe('/api/v1/satellites')
    expect(satelliteRequests[0]?.searchParams.get('q')).toBe('IS')
    expect(satelliteRequests[0]?.searchParams.get('limit')).toBe('5')
    await user.click(
      await within(dialog).findByRole('button', {
        name: 'ISS · NORAD 25544',
      }),
    )
    expect(
      within(dialog).getByTestId('watchdog-satellite-target'),
    ).toHaveTextContent('ISS · NORAD 25544')

    const minElevation = within(dialog).getByLabelText(
      'Minimalna elewacja (°)',
    )
    const notifyBefore = within(dialog).getByLabelText(
      'Powiadom przed przelotem (min)',
    )
    expect(
      within(dialog).getByText(
        'Zakres: 0–180 minut; 0 = najbliższy przebieg harmonogramu.',
      ),
    ).toBeInTheDocument()
    await user.clear(minElevation)
    await user.type(minElevation, '20')
    await user.clear(notifyBefore)
    await user.type(notifyBefore, '30')

    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Przeloty ISS',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: DISCORD_WEBHOOK,
        center: { lat: 52.2297, lon: 21.0122 },
        radius_meters: null,
        teryt_code: null,
        station_id: null,
        bts_site_key: null,
        satellite_norad_id: 25544,
        satellite_min_elevation_deg: 20,
        satellite_notify_before_min: 30,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: ['SATELLITE_PASS'],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
  })

  it('validates satellite selection, observer coordinates, and ranges', async () => {
    let posted: unknown = null
    const satelliteRequests: URL[] = []

    server.use(
      watchdogsHandler([]),
      eventsHandler([]),
      satelliteSearchHandler(satelliteRequests),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = await request.json()
        return HttpResponse.json(makeWatchdog(), { status: 201 })
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText(
      'Brak watchdogów. Dodaj pierwszy, aby otrzymywać alerty.',
    )
    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    const dialog = await screen.findByRole('dialog', { name: 'Nowy watchdog' })
    await user.type(within(dialog).getByLabelText('Nazwa'), 'Przeloty')
    await user.type(
      within(dialog).getByLabelText('Adres docelowy'),
      DISCORD_WEBHOOK,
    )
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Tryb celu' }),
    )
    await user.click(
      await screen.findByRole('option', { name: 'Przelot satelity' }),
    )

    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    expect(
      await within(dialog).findByText(
        WATCHDOG_VALIDATION_MESSAGES.satelliteRequired,
      ),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(within(dialog).getByLabelText('Satelita')).toHaveFocus(),
    )

    await user.type(within(dialog).getByLabelText('Satelita'), 'IS')
    await user.click(
      await within(dialog).findByRole('button', {
        name: 'ISS · NORAD 25544',
      }),
    )

    const lat = within(dialog).getByLabelText(
      'Szerokość geograficzna obserwatora',
    )
    const lon = within(dialog).getByLabelText(
      'Długość geograficzna obserwatora',
    )
    const minElevation = within(dialog).getByLabelText(
      'Minimalna elewacja (°)',
    )
    const notifyBefore = within(dialog).getByLabelText(
      'Powiadom przed przelotem (min)',
    )

    await user.clear(lat)
    await user.type(lat, '91')
    await user.clear(minElevation)
    await user.type(minElevation, '91')
    await user.clear(notifyBefore)
    await user.type(notifyBefore, '181')
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    expect(
      await within(dialog).findByText(
        WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid,
      ),
    ).toBeInTheDocument()
    await waitFor(() => expect(lat).toHaveFocus())

    await user.clear(lat)
    await user.type(lat, '52.2')
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    expect(
      await within(dialog).findByText(
        WATCHDOG_VALIDATION_MESSAGES.satelliteMinElevationInvalid,
      ),
    ).toBeInTheDocument()

    await user.clear(minElevation)
    await user.type(minElevation, '10')
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    expect(
      await within(dialog).findByText(
        WATCHDOG_VALIDATION_MESSAGES.satelliteNotifyBeforeInvalid,
      ),
    ).toBeInTheDocument()

    await user.clear(notifyBefore)
    await user.type(notifyBefore, '15')
    await user.clear(lat)
    await user.type(lat, '999')
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )
    expect(posted).toBeNull()
    expect(lon).toBeInTheDocument()
  })

  it('populates satellite fields when editing and keeps the satellite target on save', async () => {
    let patched: { id: string; body: Record<string, unknown> } | null = null
    server.use(
      watchdogsHandler([
        makeWatchdog({
          id: 'watchdog-satellite',
          name: 'Przeloty ISS',
          center: { lat: 52.2297, lon: 21.0122 },
          radius_meters: null,
          satellite_norad_id: 25544,
          satellite_name: 'ISS',
          satellite_min_elevation_deg: 20,
          satellite_notify_before_min: 30,
          event_types: ['SATELLITE_PASS'],
        }),
      ]),
      eventsHandler([]),
      http.patch('/api/v1/watchdogs/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: (await request.json()) as Record<string, unknown>,
        }
        return HttpResponse.json(makeWatchdog({ name: 'Przeloty ISS' }))
      }),
    )

    const user = userEvent.setup()
    renderPage()
    await screen.findByText('Przeloty ISS')
    await openAction(user, 'Przeloty ISS', 'Edytuj')
    const dialog = await screen.findByRole('dialog', {
      name: 'Edytuj watchdoga',
    })

    expect(
      within(dialog).getByRole('combobox', { name: 'Tryb celu' }),
    ).toHaveTextContent('Przelot satelity')
    expect(
      within(dialog).getByTestId('watchdog-satellite-target'),
    ).toHaveTextContent('ISS · NORAD 25544')
    expect(
      within(dialog).getByLabelText('Minimalna elewacja (°)'),
    ).toHaveValue('20')
    expect(
      within(dialog).getByLabelText('Powiadom przed przelotem (min)'),
    ).toHaveValue('30')
    expect(
      within(dialog).getByLabelText('Szerokość geograficzna obserwatora'),
    ).toHaveValue('52.2297')
    expect(
      within(dialog).queryByRole('checkbox', { name: 'Obszar' }),
    ).not.toBeInTheDocument()

    await user.click(
      within(dialog).getByRole('button', { name: 'Zapisz zmiany' }),
    )
    await waitFor(() => expect(patched).not.toBeNull())
    const saved = patched as {
      id: string
      body: Record<string, unknown>
    } | null
    expect(saved?.id).toBe('watchdog-satellite')
    expect(saved?.body).toMatchObject({
      center: { lat: 52.2297, lon: 21.0122 },
      radius_meters: null,
      satellite_norad_id: 25544,
      satellite_min_elevation_deg: 20,
      satellite_notify_before_min: 30,
      event_types: ['SATELLITE_PASS'],
      station_id: null,
      bts_site_key: null,
      teryt_code: null,
      freq_min_hz: null,
      freq_max_hz: null,
    })
  })

  it('renders a satellite pass summary link on /watchdogs', async () => {
    server.use(
      watchdogsHandler([
        makeWatchdog({
          center: { lat: 52.2297, lon: 21.0212 },
          radius_meters: null,
          satellite_norad_id: 25544,
          satellite_name: 'ISS',
          satellite_min_elevation_deg: 10,
          satellite_notify_before_min: 15,
          event_types: ['SATELLITE_PASS'],
        }),
      ]),
      eventsHandler([]),
    )

    renderPage()

    const row = await screen.findByTestId('watchdog-row')
    const link = within(row).getByRole('link', {
      name: 'Przeloty: ISS (min. 10°, 15 min przed)',
    })
    expect(link).toHaveAttribute('href', '/open-data/satellites?sat=25544')
    expect(within(row).getByText('Przelot satelity')).toBeInTheDocument()
    expect(within(row).queryByText(/Obszar/)).not.toBeInTheDocument()
  })
})
