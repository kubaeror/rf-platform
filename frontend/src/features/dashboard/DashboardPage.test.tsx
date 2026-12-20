import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { describe, expect, it } from 'vitest'

import { useAuth } from '@/features/auth/useAuth'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  AlertEventSummary,
  AuthUser,
  CoverageResponse,
  FavoriteItem,
  LiveSummary,
  PropagationSummary,
  Role,
} from '@/types/api'

import { DashboardPage } from './DashboardPage'

const FIXTURE_NOW = '2026-12-14T12:00:00Z'

const ADMIN: AuthUser = {
  id: 'admin-1',
  username: 'anna',
  role: 'admin',
}

const REGULAR: AuthUser = {
  id: 'user-1',
  username: 'marek',
  role: 'user',
}

function mockUser(role: Role) {
  const user: AuthUser = role === 'admin' ? ADMIN : REGULAR

  server.use(
    http.get('/api/v1/auth/me', () => HttpResponse.json({ user })),
  )
}

function makeCoverage(
  overrides: Partial<CoverageResponse> = {},
): CoverageResponse {
  return {
    generated_at: FIXTURE_NOW,
    totals: {
      stations: 12,
      geolocated: 9,
      channels: 20,
      operators: 3,
      sources: 2,
    },
    by_source: [],
    by_band: [],
    by_operator: [],
    by_region: [],
    quality: {
      missing_location: 3,
      missing_operator: 1,
      unknown_quality: 2,
      stale_sources: 1,
    },
    freshness: [
      {
        source: 'OPENCELLID',
        data_freshness: 'DAILY',
        last_success_at: FIXTURE_NOW,
        stale: false,
      },
      {
        source: 'OSM',
        data_freshness: 'WEEKLY',
        last_success_at: '2026-11-01T09:00:00Z',
        stale: true,
      },
    ],
    ...overrides,
  }
}

function makePropagation(): PropagationSummary {
  return {
    source_key: 'NOAA_SWPC',
    generated_at: FIXTURE_NOW,
    geomagnetic: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      kp_estimated: 5.33,
      kp_estimated_at: FIXTURE_NOW,
      kp_3h: 4.67,
      kp_3h_valid_at: '2026-12-14T06:00:00Z',
    },
    scales: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      valid_on: '2026-12-14',
      lead_day: 0,
      r_scale: 0,
      r_text: 'none',
      s_scale: 0,
      s_text: 'none',
      g_scale: 0,
      g_text: 'none',
    },
    solar_wind: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      speed_kms: 558,
      density_pcm3: 6.4,
      bt_nt: 10,
      bz_nt: -5.2,
    },
    xray: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      class: 'B7.6',
      flux_wm2: 6e-7,
    },
    proton: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      ge10mev_pfu: 0.228,
    },
    drap: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      poland_haf_max_mhz: 12.5,
      poland_haf_mean_mhz: 7.5,
    },
    f107: {
      source_key: 'NOAA_SWPC',
      as_of: '2026-12-13T20:00:00Z',
      stale: false,
      sfu: 127,
    },
    alerts: {
      source_key: 'NOAA_SWPC',
      as_of: FIXTURE_NOW,
      stale: false,
      alerts: [
        {
          id: 1,
          product_id: 'ALTTP2',
          issue_datetime: '2026-12-14T08:45:00Z',
          message_code: 'ALT',
          serial_number: '123',
          message: 'Spokojne warunki HF',
          fetched_at: '2026-12-14T08:46:00Z',
        },
      ],
    },
  }
}

function makeLiveSummary(): LiveSummary {
  return {
    repeaters: 4,
    sondes: 2,
    web_sdrs: 7,
    mesh_nodes: { total: 9, meshtastic: 5, meshcore: 4 },
    last_repeater_update: FIXTURE_NOW,
    last_sonde_update: FIXTURE_NOW,
    last_web_sdr_check: FIXTURE_NOW,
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
    title: 'Nowa stacja SP5ABC',
    body: 'Stacja SP5ABC została dodana.',
    status: 'SENT',
    attempts: 1,
    sent_at: '2026-12-14T11:00:00Z',
    error: null,
    created_at: '2026-12-14T10:59:00Z',
    ...overrides,
  }
}

function makeFavorite(
  overrides: Partial<FavoriteItem> = {},
): FavoriteItem {
  return {
    entity_type: 'STATION',
    entity_key: 'station-1',
    label: 'Warszawa RRL',
    subtitle: 'Warszawa',
    available: true,
    created_at: '2026-12-14T11:00:00Z',
    ...overrides,
  }
}

interface DashboardFixtures {
  coverage?: CoverageResponse
  propagation?: PropagationSummary
  live?: LiveSummary
  events?: AlertEventSummary[]
  favorites?: FavoriteItem[]
}

function installDashboardHandlers({
  coverage = makeCoverage(),
  propagation = makePropagation(),
  live = makeLiveSummary(),
  events = [makeEvent()],
  favorites = [],
}: DashboardFixtures = {}) {
  const requests = {
    coverage: [] as URL[],
    propagation: [] as URL[],
    live: [] as URL[],
    events: [] as URL[],
    favorites: [] as URL[],
  }

  server.use(
    http.get('/api/v1/analytics/coverage', ({ request }) => {
      requests.coverage.push(new URL(request.url))
      return HttpResponse.json(coverage)
    }),
    http.get('/api/v1/propagation/summary', ({ request }) => {
      requests.propagation.push(new URL(request.url))
      return HttpResponse.json(propagation)
    }),
    http.get('/api/v1/live/summary', ({ request }) => {
      requests.live.push(new URL(request.url))
      return HttpResponse.json(live)
    }),
    http.get('/api/v1/watchdogs/events', ({ request }) => {
      const url = new URL(request.url)
      requests.events.push(url)
      return HttpResponse.json({
        items: events,
        total: events.length,
        limit: Number(url.searchParams.get('limit') ?? 50),
        offset: 0,
      })
    }),
    http.get('/api/v1/me/favorites', ({ request }) => {
      requests.favorites.push(new URL(request.url))
      return HttpResponse.json({ items: favorites })
    }),
  )

  return requests
}

function renderDashboard() {
  return renderWithProviders(<DashboardPage />, { route: '/' })
}

function RoleProbe() {
  const { user } = useAuth()

  return <span data-testid="role">{user?.role ?? 'loading'}</span>
}

describe('DashboardPage', () => {
  it('renders KPI cards, widgets, shortcuts, and freshness from fixture data', async () => {
    mockUser('admin')
    const requests = installDashboardHandlers()

    renderDashboard()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Pulpit' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()

    const stations = await screen.findByTestId('dashboard-kpi-stations')
    expect(within(stations).getByText('Aktywne stacje')).toBeInTheDocument()
    expect(within(stations).getByText('12')).toBeInTheDocument()

    const channels = screen.getByTestId('dashboard-kpi-channels')
    expect(within(channels).getByText('Kanały')).toBeInTheDocument()
    expect(within(channels).getByText('20')).toBeInTheDocument()

    const operators = screen.getByTestId('dashboard-kpi-operators')
    expect(within(operators).getByText('Operatorzy')).toBeInTheDocument()
    expect(within(operators).getByText('3')).toBeInTheDocument()

    const fresh = screen.getByTestId('dashboard-kpi-fresh')
    expect(within(fresh).getByText('Źródła w normie')).toBeInTheDocument()
    expect(within(fresh).getByText('1')).toBeInTheDocument()

    const stale = screen.getByTestId('dashboard-kpi-stale')
    expect(within(stale).getByText('Przestarzałe źródła')).toBeInTheDocument()
    expect(within(stale).getByText('1')).toBeInTheDocument()

    expect(
      screen.getByRole('link', { name: 'Otwórz mapę' }),
    ).toHaveAttribute('href', '/map')

    const shortcuts = screen.getByTestId('dashboard-shortcuts')
    const expectedShortcuts: Array<[string, string]> = [
      ['BTS', '/bts'],
      ['Skaner', '/map?panel=scanner'],
      ['LOS', '/map?panel=los'],
      ['Propagacja', '/propagation'],
      ['Watchdogi', '/watchdogs'],
      ['Dane otwarte', '/open-data'],
      ['Narzędzia', '/tools'],
    ]
    for (const [label, href] of expectedShortcuts) {
      expect(
        within(shortcuts).getByRole('link', { name: label }),
      ).toHaveAttribute('href', href)
    }

    const live = await screen.findByTestId('dashboard-live')
    await waitFor(() => {
      expect(within(live).getByText('Przemienniki')).toBeInTheDocument()
    })
    expect(within(live).getByText('4')).toBeInTheDocument()
    expect(within(live).getByText('Sondy')).toBeInTheDocument()
    expect(within(live).getByText('2')).toBeInTheDocument()
    expect(within(live).getByText('WebSDR')).toBeInTheDocument()
    expect(within(live).getByText('7')).toBeInTheDocument()
    expect(within(live).getByText('Węzły mesh')).toBeInTheDocument()
    expect(within(live).getByText('9')).toBeInTheDocument()
    expect(
      within(live).getByText(/Meshtastic: 5 · MeshCore: 4/),
    ).toBeInTheDocument()

    const propagation = await screen.findByTestId('dashboard-propagation')
    expect(within(propagation).getByText('Kp')).toBeInTheDocument()
    expect(within(propagation).getByText('4,7')).toBeInTheDocument()
    expect(
      within(propagation).getByText('Wiatr słoneczny'),
    ).toBeInTheDocument()
    expect(within(propagation).getByText('558 km/s')).toBeInTheDocument()
    expect(within(propagation).getByText('Alerty kosmiczne')).toBeInTheDocument()
    expect(within(propagation).getByText('1')).toBeInTheDocument()
    expect(
      within(propagation).getByRole('link', {
        name: 'Szczegóły propagacji',
      }),
    ).toHaveAttribute('href', '/propagation')

    const alerts = await screen.findByTestId('dashboard-alerts-list')
    expect(
      within(alerts).getByText('Nowa stacja SP5ABC'),
    ).toBeInTheDocument()
    expect(within(alerts).getByText('Wysłany')).toBeInTheDocument()
    expect(
      within(alerts).getByText(/Nowa stacja ·/),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Wszystkie watchdogi' }),
    ).toHaveAttribute('href', '/watchdogs')

    const freshness = await screen.findByTestId('dashboard-freshness-table')
    expect(within(freshness).getByText('OpenCelliD')).toBeInTheDocument()
    expect(within(freshness).getByText('OpenStreetMap')).toBeInTheDocument()
    expect(within(freshness).getByText('Aktualne')).toBeInTheDocument()
    expect(within(freshness).getByText('Nieaktualne')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Pełna analiza' }),
    ).toHaveAttribute('href', '/analytics')

    expect(requests.live).toHaveLength(1)
    expect(requests.live[0]?.pathname).toBe('/api/v1/live/summary')
    expect(requests.coverage).toHaveLength(1)
    expect(requests.propagation).toHaveLength(1)
    expect(requests.events).toHaveLength(1)
    expect(requests.events[0]?.searchParams.get('limit')).toBe('5')
  })

  it('shows "Brak alertów" when the recent alerts list is empty', async () => {
    mockUser('admin')
    installDashboardHandlers({ events: [] })

    renderDashboard()

    expect(await screen.findByText('Brak alertów')).toBeInTheDocument()
    expect(
      screen.queryByTestId('dashboard-alerts-list'),
    ).not.toBeInTheDocument()
  })

  it('shows the first five favorites with links and an all-favorites link', async () => {
    mockUser('admin')
    const favorites = [
      makeFavorite(),
      makeFavorite({
        entity_type: 'BTS_SITE',
        entity_key: 'uke:1111111111111111',
        label: 'Orange BTS',
        subtitle: 'orange',
      }),
      makeFavorite({
        entity_type: 'REPEATER',
        entity_key: 'repeater-1',
        label: 'SP5E2E',
        subtitle: 'Warszawa',
      }),
      makeFavorite({
        entity_key: 'station-2',
        label: 'Kraków RRL',
        subtitle: 'Kraków',
      }),
      makeFavorite({
        entity_key: 'station-3',
        label: 'Poznań RRL',
        subtitle: 'Poznań',
      }),
      makeFavorite({
        entity_key: 'station-4',
        label: 'Gdańsk RRL',
        subtitle: 'Gdańsk',
      }),
      makeFavorite({
        entity_key: 'station-missing',
        label: null,
        subtitle: null,
        available: false,
      }),
    ]
    installDashboardHandlers({ favorites })

    renderDashboard()

    const card = await screen.findByTestId('dashboard-favorites')
    await waitFor(() => {
      expect(
        within(card).getAllByTestId('dashboard-favorite-row'),
      ).toHaveLength(5)
    })
    expect(
      within(card).getByRole('link', { name: 'Warszawa RRL' }),
    ).toHaveAttribute(
      'href',
      '/map?station=station-1&layers=stations',
    )
    expect(
      within(card).getByRole('link', { name: 'Orange BTS' }),
    ).toHaveAttribute('href', '/bts?site=uke%3A1111111111111111')
    expect(
      within(card).getByRole('link', { name: 'SP5E2E' }),
    ).toHaveAttribute('href', '/map?live=repeater%3Arepeater-1')
    expect(
      within(card).queryByText('Gdańsk RRL'),
    ).not.toBeInTheDocument()
    expect(
      within(card).getByRole('link', { name: 'Wszystkie ulubione' }),
    ).toHaveAttribute('href', '/favorites')
  })

  it('localizes network route subtitles in dashboard favorites', async () => {
    mockUser('admin')
    installDashboardHandlers({
      favorites: [
        makeFavorite({
          entity_type: 'NETWORK_ROUTE',
          entity_key: '31',
          label: 'TEST-CABLE-1',
          subtitle: 'SUBMARINE_CABLE',
        }),
      ],
    })

    renderDashboard()

    const card = await screen.findByTestId('dashboard-favorites')
    expect(await within(card).findByText('Kabel podmorski')).toBeInTheDocument()
    expect(
      within(card).queryByText('SUBMARINE_CABLE'),
    ).not.toBeInTheDocument()
    expect(
      within(card).getByRole('link', { name: 'TEST-CABLE-1' }),
    ).toHaveAttribute('href', '/network?tab=routes&route=31')
  })

  it('shows the favorites empty state with a prompt to add a station', async () => {
    mockUser('admin')
    installDashboardHandlers({ favorites: [] })

    renderDashboard()

    const card = await screen.findByTestId('dashboard-favorites')
    expect(
      await within(card).findByText(
        'Brak ulubionych — dodaj stację z karty stacji',
      ),
    ).toBeInTheDocument()
    expect(
      within(card).queryByTestId('dashboard-favorites-list'),
    ).not.toBeInTheDocument()
  })

  it('shows an unavailable favorite without a link', async () => {
    mockUser('admin')
    installDashboardHandlers({
      favorites: [
        makeFavorite({
          entity_key: 'station-missing',
          label: null,
          subtitle: null,
          available: false,
        }),
      ],
    })

    renderDashboard()

    const card = await screen.findByTestId('dashboard-favorites')
    await waitFor(() => {
      expect(
        within(card).getByTestId('dashboard-favorite-row'),
      ).toBeInTheDocument()
    })
    expect(within(card).getByText('Niedostępne')).toBeInTheDocument()
    expect(
      within(card).getByText('station-missing'),
    ).toBeInTheDocument()
    expect(
      within(card).queryByRole('link', { name: 'station-missing' }),
    ).not.toBeInTheDocument()
  })

  it('shows a favorites error state and retries', async () => {
    mockUser('admin')
    let calls = 0
    installDashboardHandlers()
    server.use(
      http.get('/api/v1/me/favorites', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal',
                message: 'raw favorites failure',
              },
            },
            { status: 500 },
          )
        }
        return HttpResponse.json({ items: [makeFavorite()] })
      }),
    )

    const user = userEvent.setup()
    renderDashboard()

    const card = await screen.findByTestId('dashboard-favorites')
    expect(
      await within(card).findByText(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      ),
    ).toBeInTheDocument()
    expect(
      within(card).queryByText('raw favorites failure'),
    ).not.toBeInTheDocument()
    expect(
      within(card).queryByTestId('dashboard-favorites-list'),
    ).not.toBeInTheDocument()

    await user.click(
      within(card).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await within(card).findByText('Warszawa RRL')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows an error with retry when the live summary request fails', async () => {
    mockUser('admin')
    let calls = 0

    const requests = installDashboardHandlers()
    server.use(
      http.get('/api/v1/live/summary', ({ request }) => {
        calls += 1
        requests.live.push(new URL(request.url))

        if (calls === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'teapot',
                message: 'raw live failure',
              },
            },
            { status: 418 },
          )
        }

        return HttpResponse.json(makeLiveSummary())
      }),
    )

    const user = userEvent.setup()
    renderDashboard()

    const live = await screen.findByTestId('dashboard-live')
    expect(
      await within(live).findByText('Nie udało się pobrać danych na żywo.'),
    ).toBeInTheDocument()
    expect(
      within(live).queryByText('raw live failure'),
    ).not.toBeInTheDocument()
    expect(
      within(live).queryByText('Przemienniki'),
    ).not.toBeInTheDocument()

    await user.click(
      within(live).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await within(live).findByText('Przemienniki'),
    ).toBeInTheDocument()
    expect(within(live).getByText('4')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('keeps the KPI grid visible when stations are zero but freshness data exists', async () => {
    mockUser('admin')
    installDashboardHandlers({
      coverage: makeCoverage({
        totals: {
          stations: 0,
          geolocated: 0,
          channels: 0,
          operators: 0,
          sources: 0,
        },
      }),
    })

    renderDashboard()

    const stations = await screen.findByTestId('dashboard-kpi-stations')
    expect(within(stations).getByText('0')).toBeInTheDocument()
    expect(screen.getByTestId('dashboard-kpi-fresh')).toHaveTextContent('1')
    expect(screen.getByTestId('dashboard-kpi-stale')).toHaveTextContent('1')
    expect(screen.getByTestId('dashboard-freshness-table')).toBeInTheDocument()
    expect(screen.queryByText('Brak danych o pokryciu')).not.toBeInTheDocument()
  })

  it('shows the coverage and freshness empty states only when both are empty', async () => {
    mockUser('admin')
    installDashboardHandlers({
      coverage: makeCoverage({
        totals: {
          stations: 0,
          geolocated: 0,
          channels: 0,
          operators: 0,
          sources: 0,
        },
        freshness: [],
      }),
    })

    renderDashboard()

    expect(await screen.findByText('Brak danych o pokryciu')).toBeInTheDocument()
    expect(
      await screen.findByText('Brak danych o świeżości źródeł.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('dashboard-kpi-stations'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('dashboard-freshness-table'),
    ).not.toBeInTheDocument()
  })

  it('shows the freshness empty state when only freshness is empty', async () => {
    mockUser('admin')
    installDashboardHandlers({
      coverage: makeCoverage({ freshness: [] }),
    })

    renderDashboard()

    expect(
      await screen.findByText('Brak danych o świeżości źródeł.'),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('dashboard-kpi-stations')).toHaveTextContent(
      '12',
    )
    expect(
      screen.queryByTestId('dashboard-freshness-table'),
    ).not.toBeInTheDocument()
  })

  it('shows live and propagation empty states for zeroed snapshots', async () => {
    mockUser('admin')
    const propagation = makePropagation()
    propagation.geomagnetic.kp_estimated = null
    propagation.geomagnetic.kp_3h = null
    propagation.solar_wind.speed_kms = null
    propagation.alerts.alerts = []

    installDashboardHandlers({
      live: {
        repeaters: 0,
        sondes: 0,
        web_sdrs: 0,
        mesh_nodes: { total: 0, meshtastic: 0, meshcore: 0 },
        last_repeater_update: FIXTURE_NOW,
        last_sonde_update: FIXTURE_NOW,
        last_web_sdr_check: FIXTURE_NOW,
      },
      propagation,
    })

    renderDashboard()

    const live = await screen.findByTestId('dashboard-live')
    expect(
      await within(live).findByText('Brak danych na żywo'),
    ).toBeInTheDocument()
    expect(within(live).queryByText('Przemienniki')).not.toBeInTheDocument()

    const propagationCard = await screen.findByTestId('dashboard-propagation')
    expect(
      await within(propagationCard).findByText('Brak danych propagacji.'),
    ).toBeInTheDocument()
    expect(within(propagationCard).queryByText('Kp')).not.toBeInTheDocument()
  })

  it('keeps stale coverage and freshness data with inline retry errors after a failed background refresh', async () => {
    mockUser('admin')
    let coverageCalls = 0
    installDashboardHandlers()
    server.use(
      http.get('/api/v1/analytics/coverage', () => {
        coverageCalls += 1
        if (coverageCalls === 1) {
          return HttpResponse.json(makeCoverage())
        }
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw refresh failure' } },
          { status: 500 },
        )
      }),
    )

    const { queryClient } = renderDashboard()
    await screen.findByTestId('dashboard-kpi-stations')
    await screen.findByTestId('dashboard-freshness-table')

    await act(async () => {
      await queryClient.invalidateQueries({
        queryKey: ['analytics', 'coverage'],
      })
    })

    const kpiError = await screen.findByText(
      'Nie udało się odświeżyć wskaźników pokrycia. Pokazuję ostatnie znane dane.',
    )
    expect(kpiError.closest('[role="alert"]')).not.toBeNull()
    expect(
      screen
        .getByText(
          'Nie udało się odświeżyć świeżości źródeł. Pokazuję ostatnie znane dane.',
        )
        .closest('[role="alert"]'),
    ).not.toBeNull()
    expect(screen.getByTestId('dashboard-kpi-stations')).toHaveTextContent('12')
    expect(screen.getByTestId('dashboard-freshness-table')).toBeInTheDocument()
    expect(screen.queryByText('raw refresh failure')).not.toBeInTheDocument()
  })

  it('keeps stale live data with an inline retry that recovers', async () => {
    mockUser('admin')
    let liveCalls = 0
    const user = userEvent.setup()
    installDashboardHandlers()
    server.use(
      http.get('/api/v1/live/summary', () => {
        liveCalls += 1
        if (liveCalls === 2) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw live refresh failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeLiveSummary())
      }),
    )

    const { queryClient } = renderDashboard()
    const live = await screen.findByTestId('dashboard-live')
    await within(live).findByText('Przemienniki')

    await act(async () => {
      await queryClient.invalidateQueries({ queryKey: ['live-summary'] })
    })

    const refreshError = await within(live).findByText(
      'Nie udało się odświeżyć danych na żywo. Pokazuję ostatnie znane dane.',
    )
    expect(refreshError.closest('[role="alert"]')).not.toBeNull()
    expect(within(live).getByText('Przemienniki')).toBeInTheDocument()
    expect(within(live).getByText('4')).toBeInTheDocument()
    expect(
      within(live).queryByText('raw live refresh failure'),
    ).not.toBeInTheDocument()

    await user.click(
      within(live).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() => {
      expect(
        within(live).queryByText(
          'Nie udało się odświeżyć danych na żywo. Pokazuję ostatnie znane dane.',
        ),
      ).not.toBeInTheDocument()
    })
    expect(liveCalls).toBe(3)
  })

  it('shows admin links only to admins', async () => {
    mockUser('admin')
    installDashboardHandlers()

    const adminRender = renderWithProviders(
      <>
        <DashboardPage />
        <RoleProbe />
      </>,
      { route: '/' },
    )

    const statusLink = await screen.findByRole('link', {
      name: 'Status danych',
    })
    expect(statusLink).toHaveAttribute('href', '/admin/data-status')
    expect(screen.getByRole('link', { name: 'Workery' })).toHaveAttribute(
      'href',
      '/admin/workers',
    )
    expect(screen.queryByRole('link', { name: /Audyt/i })).not.toBeInTheDocument()
    expect(screen.queryByRole('link', { name: /SLO/i })).not.toBeInTheDocument()

    adminRender.unmount()

    mockUser('user')
    renderWithProviders(
      <>
        <DashboardPage />
        <RoleProbe />
      </>,
      { route: '/' },
    )

    await waitFor(() => {
      expect(screen.getByTestId('role')).toHaveTextContent('user')
    })
    expect(screen.queryByTestId('dashboard-admin')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'Workery' }),
    ).not.toBeInTheDocument()
  })
})
