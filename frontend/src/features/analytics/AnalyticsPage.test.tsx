import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes, useLocation } from 'react-router-dom'
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { RequireAuth } from '@/features/auth/RequireAuth'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  BtsAnalyticsResponse,
  CoverageResponse,
  CoverageTrendsResponse,
  RegionChoroplethFeature,
  RegionChoroplethResponse,
} from '@/types/api'

import { AnalyticsPage as AnalyticsView } from './AnalyticsPage'

const coverageRequests: URL[] = []
const regionRequests: URL[] = []
const btsRequests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function makeTrends(): CoverageTrendsResponse {
  return {
    generated_at: '2026-12-09T10:00:00Z',
    points: [
      {
        month: '2026-11',
        snapshot_date: '2026-11-14',
        stations: 8,
        geolocated: 6,
        channels: 12,
      },
      {
        month: '2026-12',
        snapshot_date: '2026-12-09',
        stations: 12,
        geolocated: 9,
        channels: 20,
      },
    ],
  }
}

function trendsHandler() {
  return http.get('/api/v1/analytics/coverage/trends', () =>
    HttpResponse.json(makeTrends()),
  )
}

function makeRegionFeature(
  overrides: Partial<RegionChoroplethFeature> = {},
): RegionChoroplethFeature {
  return {
    teryt_code: '02',
    name: 'dolnośląskie',
    stations: 4,
    geolocated: 3,
    channels: 8,
    geometry: {
      type: 'Polygon',
      coordinates: [
        [
          [14, 50],
          [16, 50],
          [16, 52],
          [14, 52],
          [14, 50],
        ],
      ],
    },
    ...overrides,
  }
}

function makeRegions(
  features: RegionChoroplethFeature[] = [
    makeRegionFeature(),
    makeRegionFeature({
      teryt_code: '14',
      name: 'mazowieckie',
      stations: 7,
      geolocated: 6,
      channels: 11,
      geometry: {
        type: 'Polygon',
        coordinates: [
          [
            [19, 51],
            [22, 51],
            [22, 54],
            [19, 54],
            [19, 51],
          ],
        ],
      },
    }),
  ],
  level: 1 | 2 = 1,
): RegionChoroplethResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    level,
    features,
  }
}

function makeCountyRegions(): RegionChoroplethResponse {
  return makeRegions(
    [
      makeRegionFeature({
        teryt_code: '1401',
        name: 'warszawski',
        stations: 3,
        geolocated: 2,
        channels: 4,
      }),
      makeRegionFeature({
        teryt_code: '1465',
        name: 'Warszawa',
        stations: 4,
        geolocated: 4,
        channels: 8,
      }),
    ],
    2,
  )
}

function makeBtsAnalytics(
  overrides: Partial<BtsAnalyticsResponse> = {},
): BtsAnalyticsResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    totals: {
      sites: 12,
      matched: 5,
      uke_only: 3,
      opencellid_only: 2,
      ambiguous: 2,
      uke_permits: 9,
      opencellid_cells: 7,
    },
    by_operator: [
      { operator_key: 'orange', operator_name: 'Orange', sites: 6, matched: 4 },
    ],
    by_match_state: [{ match_state: 'MATCHED', sites: 5 }],
    by_member_source: [
      { source_key: 'UKE', members: 9 },
      { source_key: 'OPENCELLID', members: 7 },
    ],
    by_location_precision: [{ location_precision: 'UKE_PERMIT', sites: 7 }],
    freshness: {
      source: 'BTS_MATCH',
      data_freshness: 'HOURLY',
      last_success_at: '2026-12-14T11:00:00Z',
      stale: false,
    },
    ...overrides,
  }
}

function btsAnalyticsHandler(
  build: () => BtsAnalyticsResponse = makeBtsAnalytics,
) {
  return http.get('/api/v1/analytics/bts', ({ request }) => {
    btsRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

function regionsHandler(build: () => RegionChoroplethResponse = makeRegions) {
  return http.get('/api/v1/analytics/coverage/regions', ({ request }) => {
    regionRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

function levelRegionsHandler() {
  return http.get('/api/v1/analytics/coverage/regions', ({ request }) => {
    const url = new URL(request.url)
    regionRequests.push(url)
    return HttpResponse.json(
      url.searchParams.get('level') === '2'
        ? makeCountyRegions()
        : makeRegions(),
    )
  })
}

beforeEach(() => {
  coverageRequests.length = 0
  regionRequests.length = 0
  btsRequests.length = 0
  server.use(trendsHandler(), regionsHandler(), btsAnalyticsHandler())
})

function LocationDisplay() {
  const location = useLocation()

  return (
    <div data-testid="location">{`${location.pathname}${location.search}`}</div>
  )
}

function makeCoverage(
  overrides: Partial<CoverageResponse> = {},
): CoverageResponse {
  return {
    generated_at: '2026-12-09T10:00:00Z',
    totals: {
      stations: 12,
      geolocated: 9,
      channels: 20,
      operators: 3,
      sources: 2,
    },
    by_source: [
      { source: 'RRL', stations: 8, geolocated: 6, channels: 14 },
      { source: 'SIIS', stations: 4, geolocated: 3, channels: 6 },
    ],
    by_band: [
      { band: 'HF', stations: 2, channels: 3 },
      { band: 'VHF', stations: 7, channels: 9 },
      { band: 'UHF', stations: 5, channels: 5 },
      { band: 'SHF', stations: 3, channels: 3 },
      { band: 'EHF', stations: 0, channels: 0 },
    ],
    by_operator: [
      { operator: 'Operator A', stations: 8, channels: 14 },
      { operator: 'Operator B', stations: 3, channels: 5 },
      { operator: 'Nieprzypisane', stations: 1, channels: 1 },
    ],
    by_region: [
      {
        teryt_code: '02',
        name: 'dolnośląskie',
        stations: 4,
        geolocated: 3,
      },
      {
        teryt_code: '14',
        name: 'mazowieckie',
        stations: 7,
        geolocated: 6,
      },
      {
        teryt_code: null,
        name: 'Nieprzypisane',
        stations: 1,
        geolocated: 0,
      },
    ],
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
        last_success_at: '2026-12-09T09:00:00Z',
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

function coverageHandler(build: () => CoverageResponse = makeCoverage) {
  return http.get('/api/v1/analytics/coverage', ({ request }) => {
    coverageRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

function renderPage(route = '/analytics') {
  return renderWithProviders(
    <>
      <AnalyticsView />
      <LocationDisplay />
    </>,
    { route },
  )
}

describe('AnalyticsPage', () => {
  it('renders coverage cards and band, operator, region, and freshness tables', async () => {
    coverageRequests.length = 0
    server.use(coverageHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Pokrycie',
      }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).not.toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(coverageRequests).toHaveLength(1)

    const stations = await screen.findByTestId('analytics-card-stations')
    expect(stations).toHaveAttribute('data-slot', 'card')
    expect(within(stations).getByText('Stacje')).toBeInTheDocument()
    expect(within(stations).getByText('12')).toBeInTheDocument()

    expect(
      within(screen.getByTestId('analytics-card-geolocated')).getByText('75%'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-channels')).getByText('20'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-operators')).getByText('3'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-sources')).getByText('2'),
    ).toBeInTheDocument()
    expect(
      within(screen.getByTestId('analytics-card-stale-sources')).getByText(
        '1',
      ),
    ).toBeInTheDocument()

    const bands = screen.getByTestId('analytics-bands')
    expect(within(bands).getByText('HF')).toBeInTheDocument()
    expect(within(bands).getByText('VHF')).toBeInTheDocument()
    expect(within(bands).getByText('EHF')).toBeInTheDocument()
    expect(within(bands).getAllByTestId('analytics-band-row')).toHaveLength(5)

    const operators = screen.getByTestId('analytics-operators')
    expect(within(operators).getByText('Operator A')).toBeInTheDocument()
    expect(within(operators).getByText('Operator B')).toBeInTheDocument()

    const regions = screen.getByTestId('analytics-regions')
    expect(within(regions).getByText('dolnośląskie')).toBeInTheDocument()
    expect(within(regions).getByText('mazowieckie')).toBeInTheDocument()
    expect(within(regions).getByText('Nieprzypisane')).toBeInTheDocument()

    const freshness = screen.getByTestId('analytics-freshness')
    expect(within(freshness).getByText('OpenCelliD')).toBeInTheDocument()
    expect(within(freshness).getByText('OpenStreetMap')).toBeInTheDocument()
    expect(within(freshness).getByText('Dzienna')).toBeInTheDocument()
    expect(within(freshness).getByText('Tygodniowa')).toBeInTheDocument()
    expect(within(freshness).getByText('Nieaktualne')).toBeInTheDocument()
    expect(within(freshness).getByText('Aktualne')).toBeInTheDocument()
    expect(within(freshness).queryByText('OPENCELLID')).not.toBeInTheDocument()
    expect(within(freshness).queryByText('OSM')).not.toBeInTheDocument()
    expect(within(freshness).queryByText('DAILY')).not.toBeInTheDocument()
    expect(within(freshness).queryByText('WEEKLY')).not.toBeInTheDocument()
  })

  it('translates freshness source keys and levels and never renders raw codes', async () => {
    server.use(
      coverageHandler(() =>
        makeCoverage({
          freshness: [
            {
              source: 'UKE',
              data_freshness: 'ARCHIVAL',
              last_success_at: '2026-12-01T09:00:00Z',
              stale: true,
            },
            {
              source: 'RRL',
              data_freshness: 'DAILY',
              last_success_at: '2026-12-09T09:00:00Z',
              stale: false,
            },
            {
              source: 'RADIOLINK',
              data_freshness: 'LIVE',
              last_success_at: '2026-12-09T09:30:00Z',
              stale: false,
            },
            {
              source: 'FETCH',
              data_freshness: 'HOURLY',
              last_success_at: '2026-12-09T09:15:00Z',
              stale: false,
            },
            {
              source: 'INTERNAL_SOURCE_CODE',
              data_freshness: 'UNKNOWN',
              last_success_at: null,
              stale: true,
            },
          ],
        }),
      ),
    )

    renderPage()

    const freshness = await screen.findByTestId('analytics-freshness')
    expect(within(freshness).getByText('Dane UKE')).toBeInTheDocument()
    expect(within(freshness).getByText('Rejestr RRL (UKE)')).toBeInTheDocument()
    expect(
      within(freshness).getByText('Łącza radiolinkowe (UKE)'),
    ).toBeInTheDocument()
    expect(within(freshness).getByText('Pobieranie danych')).toBeInTheDocument()
    expect(within(freshness).getByText('Archiwalna')).toBeInTheDocument()
    expect(within(freshness).getByText('Na żywo')).toBeInTheDocument()
    expect(within(freshness).getByText('Godzinowa')).toBeInTheDocument()
    expect(
      within(freshness).getAllByText('Nieznana wartość').length,
    ).toBeGreaterThan(0)

    for (const raw of [
      'FETCH',
      'ARCHIVAL',
      'HOURLY',
      'LIVE',
      'INTERNAL_SOURCE_CODE',
      'UNKNOWN',
    ]) {
      expect(within(freshness).queryByText(raw)).not.toBeInTheDocument()
    }
    expect(freshness).not.toHaveTextContent('FETCH')
    expect(freshness).not.toHaveTextContent('INTERNAL_SOURCE_CODE')
  })

  it('shows a proper empty state for the freshness table', async () => {
    server.use(coverageHandler(() => makeCoverage({ freshness: [] })))
    renderPage()

    expect(
      await screen.findByText(
        'Brak źródeł workerów z zapisanym przebiegiem.',
      ),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('analytics-freshness')).not.toBeInTheDocument()
  })

  it('uses container-aware layout for the summary cards and tables', async () => {
    server.use(coverageHandler())
    renderPage()

    const page = await screen.findByTestId('analytics-page')
    expect(page).toHaveClass('@container')
    const cardGrid = (await screen.findByTestId('analytics-card-stations'))
      .parentElement
    expect(cardGrid).toHaveClass(
      'grid-cols-2',
      '@2xl:grid-cols-3',
      '@6xl:grid-cols-6',
    )
    expect(cardGrid?.className).not.toMatch(/(^|\s)xl:grid-cols-6(\s|$)/)
    const bands = await screen.findByTestId('analytics-bands')
    const tablesGrid = bands.closest('.grid')
    expect(tablesGrid?.className).toContain('@5xl:grid-cols-2')
  })

  it('shows the empty state based on zero stations even when regions exist', async () => {
    server.use(
      coverageHandler(() =>
        makeCoverage({
          totals: {
            stations: 0,
            geolocated: 0,
            channels: 0,
            operators: 0,
            sources: 0,
          },
          by_band: [],
          by_operator: [],
          quality: {
            missing_location: 0,
            missing_operator: 0,
            unknown_quality: 0,
            stale_sources: 0,
          },
          freshness: [],
        }),
      ),
    )

    renderPage()

    expect(
      await screen.findByText('Brak danych do analizy'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('analytics-bands')).not.toBeInTheDocument()
  })

  it('shows an error state with retry when the request fails', async () => {
    server.use(
      http.get('/api/v1/analytics/coverage', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'failed' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('failed')
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('guards the analytics route with an authenticated session', async () => {
    coverageRequests.length = 0
    server.use(
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'unauthorized' } },
          { status: 401 },
        ),
      ),
      coverageHandler(),
    )

    renderWithProviders(
      <Routes>
        <Route element={<RequireAuth />}>
          <Route path="/analytics/*" element={<AnalyticsView />} />
        </Route>
        <Route path="/login" element={<h1>Logowanie testowe</h1>} />
      </Routes>,
      { route: '/analytics' },
    )

    expect(
      await screen.findByRole('heading', { name: 'Logowanie testowe' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { name: 'Pokrycie' }),
    ).not.toBeInTheDocument()
    expect(coverageRequests).toHaveLength(0)
  })

  it('canonicalizes filter query parameters, dropping invalid values with replace', async () => {
    server.use(coverageHandler())

    renderPage('/analytics?source=RRL&band=BAD&region=14&operator=')

    await screen.findByTestId('analytics-card-stations')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?region=14&source=RRL',
      )
    })
    expect(
      coverageRequests.some((url) => {
        const params = url.searchParams
        return (
          params.get('region') === '14' &&
          params.get('source') === 'RRL' &&
          !params.has('band') &&
          !params.has('operator')
        )
      }),
    ).toBe(true)
    expect(
      screen.getByText('Pokazano dane dla wybranych filtrów'),
    ).toBeInTheDocument()
    expect(screen.getByTestId('analytics-filter-count')).toHaveTextContent(
      'Wyniki: 12 stacji',
    )
  })

  it('populates region, operator, and source select options from allowlists and the base snapshot', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler())

    renderPage()
    await screen.findByTestId('analytics-card-stations')

    await user.click(screen.getByRole('combobox', { name: 'Region' }))
    const regionOptions = await screen.findAllByRole('option')
    expect(regionOptions).toHaveLength(18)
    expect(regionOptions.map((option) => option.textContent)).toEqual(
      expect.arrayContaining([
        'Wszystkie regiony',
        'dolnośląskie',
        'mazowieckie',
        'Nieprzypisane',
      ]),
    )
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(
        screen.queryByRole('option', { name: 'dolnośląskie' }),
      ).not.toBeInTheDocument()
    })

    await user.click(screen.getByRole('combobox', { name: 'Operator' }))
    const operatorOptions = await screen.findAllByRole('option')
    expect(operatorOptions).toHaveLength(4)
    expect(operatorOptions.map((option) => option.textContent)).toEqual(
      expect.arrayContaining([
        'Wszyscy operatorzy',
        'Operator A',
        'Operator B',
        'Nieprzypisane',
      ]),
    )
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(
        screen.queryByRole('option', { name: 'Operator A' }),
      ).not.toBeInTheDocument()
    })

    await user.click(screen.getByRole('combobox', { name: 'Źródło' }))
    const sourceOptions = await screen.findAllByRole('option')
    expect(sourceOptions).toHaveLength(3)
    expect(sourceOptions.map((option) => option.textContent)).toEqual(
      expect.arrayContaining(['Wszystkie źródła', 'RRL', 'SIIS']),
    )
  })

  it('sends selected filters to the API, shows the filter banner, and clears via Wyczyść filtry', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler())

    renderPage()
    await screen.findByTestId('analytics-card-stations')

    async function choose(combobox: string, option: string) {
      await user.click(screen.getByRole('combobox', { name: combobox }))
      await user.click(await screen.findByRole('option', { name: option }))
    }

    await choose('Pasmo', 'VHF')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('band=VHF')
    })
    await choose('Region', 'mazowieckie')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('region=14')
    })
    await choose('Operator', 'Operator B')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        'operator=Operator+B',
      )
    })
    await choose('Źródło', 'RRL')
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF&region=14&operator=Operator+B&source=RRL',
      )
    })

    await waitFor(() => {
      expect(
        coverageRequests.some((url) => {
          const params = url.searchParams
          return (
            params.get('band') === 'VHF' &&
            params.get('region') === '14' &&
            params.get('operator') === 'Operator B' &&
            params.get('source') === 'RRL'
          )
        }),
      ).toBe(true)
    })
    expect(
      await screen.findByText('Pokazano dane dla wybranych filtrów'),
    ).toBeInTheDocument()
    expect(screen.getByTestId('analytics-filter-count')).toHaveTextContent(
      'Wyniki: 12 stacji, 20 kanałów',
    )
    expect(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('/analytics')
      expect(screen.getByTestId('location')).not.toHaveTextContent('?')
    })
    expect(
      screen.queryByText('Pokazano dane dla wybranych filtrów'),
    ).not.toBeInTheDocument()
    expect(screen.getByRole('combobox', { name: 'Pasmo' })).toHaveTextContent(
      'Wszystkie pasma',
    )
  })

  it('clears only data filters and preserves regionLevel=2', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler(), levelRegionsHandler())

    renderPage('/analytics?band=VHF&region=14&regionLevel=2')
    await screen.findByRole('img', { name: /Mapa pokrycia powiatów/ })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?regionLevel=2',
      )
    })
    expect(
      screen.queryByText('Pokazano dane dla wybranych filtrów'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Powiaty' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Choroplet powiatów',
      }),
    ).toBeVisible()
    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia powiatów/ }),
    ).toBeVisible()
  })

  it('supports a real operator or source named all without colliding with the all-options sentinel', async () => {
    const user = userEvent.setup()
    server.use(
      coverageHandler(() =>
        makeCoverage({
          by_source: [
            { source: 'all', stations: 4, geolocated: 3, channels: 6 },
            { source: 'RRL', stations: 8, geolocated: 6, channels: 14 },
          ],
          by_operator: [
            { operator: 'all', stations: 3, channels: 5 },
            { operator: 'Operator A', stations: 8, channels: 14 },
          ],
        }),
      ),
      regionsHandler(),
    )

    renderPage()
    await screen.findByTestId('analytics-card-stations')

    expect(
      screen.getByRole('combobox', { name: 'Operator' }),
    ).toHaveTextContent('Wszyscy operatorzy')
    await user.click(screen.getByRole('combobox', { name: 'Operator' }))
    await user.click(await screen.findByRole('option', { name: 'all' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?operator=all',
      )
      expect(
        coverageRequests.some(
          (url) => url.searchParams.get('operator') === 'all',
        ),
      ).toBe(true)
    })
    expect(
      screen.getByRole('combobox', { name: 'Operator' }),
    ).toHaveTextContent('all')

    expect(
      screen.getByRole('combobox', { name: 'Źródło' }),
    ).toHaveTextContent('Wszystkie źródła')
    await user.click(screen.getByRole('combobox', { name: 'Źródło' }))
    await user.click(await screen.findByRole('option', { name: 'all' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?operator=all&source=all',
      )
      expect(
        coverageRequests.some(
          (url) =>
            url.searchParams.get('operator') === 'all' &&
            url.searchParams.get('source') === 'all',
        ),
      ).toBe(true)
    })
    expect(
      screen.getByRole('combobox', { name: 'Źródło' }),
    ).toHaveTextContent('all')
  })

  it('keeps previous cards and choropleth visible while filtered requests are pending', async () => {
    const user = userEvent.setup()
    let releaseCoverage: (() => void) | undefined
    let releaseRegions: (() => void) | undefined
    const coverageGate = new Promise<void>((resolve) => {
      releaseCoverage = resolve
    })
    const regionsGate = new Promise<void>((resolve) => {
      releaseRegions = resolve
    })
    server.use(
      http.get('/api/v1/analytics/coverage', async ({ request }) => {
        const url = new URL(request.url)
        coverageRequests.push(url)
        if (url.searchParams.get('band') === 'VHF') {
          await coverageGate
        }
        return HttpResponse.json(makeCoverage())
      }),
      http.get('/api/v1/analytics/coverage/regions', async ({ request }) => {
        const url = new URL(request.url)
        regionRequests.push(url)
        if (url.searchParams.get('band') === 'VHF') {
          await regionsGate
        }
        return HttpResponse.json(makeRegions())
      }),
    )

    renderPage()
    expect(await screen.findByTestId('analytics-card-stations')).toBeInTheDocument()
    expect(
      await screen.findByTestId('region-choropleth-svg'),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('img', { name: /Trendy pokrycia/ }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('combobox', { name: 'Pasmo' }))
    await user.click(await screen.findByRole('option', { name: 'VHF' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('band=VHF')
      expect(
        coverageRequests.some(
          (url) => url.searchParams.get('band') === 'VHF',
        ),
      ).toBe(true)
      expect(
        regionRequests.some(
          (url) => url.searchParams.get('band') === 'VHF',
        ),
      ).toBe(true)
    })

    expect(screen.getByTestId('analytics-updating')).toHaveTextContent(
      'Aktualizowanie wyników…',
    )
    expect(screen.getByTestId('choropleth-updating')).toHaveTextContent(
      'Aktualizowanie choropletu…',
    )
    expect(screen.getByTestId('analytics-card-stations')).toBeInTheDocument()
    expect(screen.getByTestId('region-choropleth-svg')).toBeInTheDocument()
    expect(
      screen.queryByRole('status', { name: 'Ładowanie…' }),
    ).not.toBeInTheDocument()

    act(() => {
      releaseCoverage?.()
      releaseRegions?.()
    })
    await waitFor(() => {
      expect(
        screen.queryByTestId('analytics-updating'),
      ).not.toBeInTheDocument()
      expect(
        screen.queryByTestId('choropleth-updating'),
      ).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('analytics-card-stations')).toBeInTheDocument()
    expect(screen.getByTestId('region-choropleth-svg')).toBeInTheDocument()
  })

  it('selects a choropleth region into the URL filter and clears only the region selection', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler(), regionsHandler())

    renderPage('/analytics?band=VHF')
    await screen.findByRole('img', { name: /Mapa pokrycia województw/ })

    const list = screen.getByTestId('choropleth-region-list')
    await user.click(
      within(list).getByRole('button', { name: /mazowieckie/ }),
    )

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF&region=14',
      )
    })
    await waitFor(() => {
      expect(
        regionRequests.some((url) => {
          const params = url.searchParams
          return params.get('band') === 'VHF' && params.get('region') === '14'
        }),
      ).toBe(true)
      expect(
        coverageRequests.some((url) => {
          const params = url.searchParams
          return params.get('band') === 'VHF' && params.get('region') === '14'
        }),
      ).toBe(true)
    })
    await waitFor(() => {
      expect(
        within(screen.getByTestId('choropleth-region-list')).getByRole(
          'button',
          { name: /mazowieckie/ },
        ),
      ).toHaveAttribute('aria-pressed', 'true')
    })
    expect(screen.getByTestId('analytics-regions')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść wybór regionu' }),
    )
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF',
      )
    })
    expect(
      screen.queryByRole('button', { name: 'Wyczyść wybór regionu' }),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(
        within(screen.getByTestId('choropleth-region-list')).getByRole(
          'button',
          { name: /mazowieckie/ },
        ),
      ).toHaveAttribute('aria-pressed', 'false')
    })
  })

  it('highlights a URL-selected region and allows clicking SVG paths', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler(), regionsHandler())

    renderPage('/analytics?region=14')
    const path = await screen.findByTestId('choropleth-region-14')
    expect(path).toHaveAttribute('data-selected', 'true')
    expect(
      within(screen.getByTestId('choropleth-region-list')).getByRole(
        'button',
        { name: /mazowieckie/ },
      ),
    ).toHaveAttribute('aria-pressed', 'true')

    await user.click(screen.getByTestId('choropleth-region-02'))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?region=02',
      )
    })
    await waitFor(() => {
      expect(
        screen.getByTestId('choropleth-region-02'),
      ).toHaveAttribute('data-selected', 'true')
    })
  })

  it('shows the empty boundaries message while keeping the static regions table', async () => {
    server.use(
      coverageHandler(),
      regionsHandler(() => makeRegions([])),
    )

    renderPage()

    expect(
      await screen.findByText(
        'Brak granic administracyjnych w bazie — pokazano tabelę regionów',
      ),
    ).toBeInTheDocument()
    const regions = screen.getByTestId('analytics-regions')
    expect(within(regions).getByText('dolnośląskie')).toBeInTheDocument()
    expect(within(regions).getByText('mazowieckie')).toBeInTheDocument()
    expect(within(regions).getByText('Nieprzypisane')).toBeInTheDocument()
    expect(screen.queryByTestId('region-choropleth-svg')).not.toBeInTheDocument()
  })

  it('renders the derived BTS analytics section on the page', async () => {
    server.use(coverageHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'BTS (warstwa pochodna)',
      }),
    ).toBeVisible()
    expect(await screen.findByTestId('bts-card-sites')).toHaveTextContent('12')
    expect(screen.getByTestId('bts-analytics-attribution')).toHaveTextContent(
      'CC BY-SA 4.0',
    )
    expect(screen.getByTestId('bts-analytics-link')).toHaveAttribute(
      'href',
      '/bts',
    )
  })

  it('toggles powiaty via regionLevel, selects a county filter, and preserves filters', async () => {
    const user = userEvent.setup()
    server.use(coverageHandler(), levelRegionsHandler())

    renderPage('/analytics?band=VHF&region=14')
    await screen.findByRole('img', { name: /Mapa pokrycia województw/ })

    await user.click(screen.getByRole('radio', { name: 'Powiaty' }))

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF&region=14&regionLevel=2',
      )
    })
    await waitFor(() => {
      expect(
        regionRequests.some((url) => {
          const params = url.searchParams
          return (
            params.get('level') === '2' &&
            params.get('band') === 'VHF' &&
            params.get('region') === '14'
          )
        }),
      ).toBe(true)
    })
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Choroplet powiatów',
      }),
    ).toBeVisible()
    expect(
      screen.getByRole('img', { name: /Mapa pokrycia powiatów/ }),
    ).toBeVisible()
    expect(
      screen.getByRole('radio', { name: 'Powiaty' }),
    ).toHaveAttribute('aria-checked', 'true')

    const list = screen.getByTestId('choropleth-region-list')
    await user.click(
      within(list).getByRole('button', { name: /Warszawa/ }),
    )

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF&region=1465&regionLevel=2',
      )
    })
    await waitFor(() => {
      expect(
        coverageRequests.some((url) => {
          const params = url.searchParams
          return (
            params.get('band') === 'VHF' &&
            params.get('region') === '1465' &&
            !params.has('regionLevel')
          )
        }),
      ).toBe(true)
      expect(
        regionRequests.some((url) => {
          const params = url.searchParams
          return (
            params.get('band') === 'VHF' &&
            params.get('region') === '1465' &&
            params.get('level') === '2'
          )
        }),
      ).toBe(true)
    })
    expect(
      screen.getByRole('combobox', { name: 'Region' }),
    ).toHaveTextContent('Powiat 1465')

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść wybór regionu' }),
    )
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF&regionLevel=2',
      )
    })

    await user.click(screen.getByRole('radio', { name: 'Województwa' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?band=VHF',
      )
    })
    await waitFor(() => {
      expect(
        screen.getByRole('heading', {
          level: 2,
          name: 'Choroplet województw',
        }),
      ).toBeVisible()
    })
  })

  it('normalizes an invalid regionLevel URL value back to level 1', async () => {
    server.use(coverageHandler())

    renderPage('/analytics?regionLevel=3&region=14')

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?region=14',
      )
    })
    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeVisible()
    expect(
      screen.getByRole('radio', { name: 'Województwa' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      regionRequests.every(
        (url) => url.searchParams.get('level') !== '2',
      ),
    ).toBe(true)
  })

  it('canonicalizes regionLevel=1 to absent in the URL', async () => {
    server.use(coverageHandler())

    renderPage('/analytics?regionLevel=1&region=14')

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/analytics?region=14',
      )
    })
    expect(screen.getByTestId('location')).not.toHaveTextContent('regionLevel')
    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeVisible()
    expect(
      screen.getByRole('radio', { name: 'Województwa' }),
    ).toHaveAttribute('aria-checked', 'true')
  })
})
