import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
} from '@/types/api'

import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_MSFD_UNKNOWN_LABEL,
  MARITIME_SIPAM_ATTRIBUTION,
} from './maritime'
import { MaritimePage } from './MaritimePage'

const requests = {
  zones: [] as URL[],
  ports: [] as URL[],
  features: [] as URL[],
  bathymetry: [] as URL[],
  habitats: [] as URL[],
  humanActivities: [] as URL[],
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  for (const list of Object.values(requests)) {
    list.length = 0
  }
  // The default section mounts zones/ports before a test switches sections.
  server.use(zonesHandler([]), portsHandler([]))
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function page<T>(items: T[], total = items.length) {
  return { items, total, limit: 50, offset: 0 }
}

function makeZone(overrides: Partial<MaritimeFeature> = {}): MaritimeFeature {
  return {
    id: '11111111-1111-4111-8111-111111111111',
    source: 'SIPAM',
    dataset: 'a_view_eez',
    external_id: 'eez-1',
    name: 'Polska strefa ekonomiczna',
    name_short: 'EEZ',
    feature_type: 'EEZ',
    status: 'obowiązująca',
    country: 'PL',
    valid_from: null,
    valid_to: null,
    license: 'CC BY 3.0 PL',
    attribution: MARITIME_SIPAM_ATTRIBUTION,
    source_url: 'https://sipam.gov.pl/',
    confidence: 'HIGH',
    fetched_at: '2026-12-05T10:00:00Z',
    properties: { area_official: '32000' },
    geometry: null,
    bbox: null,
    ...overrides,
  }
}

function makePort(overrides: Partial<MaritimeFeature> = {}): MaritimeFeature {
  return makeZone({
    id: '22222222-2222-4222-8222-222222222222',
    dataset: 'a_view_port',
    external_id: 'port-1',
    name: 'Port Gdańsk',
    name_short: 'GDA',
    feature_type: 'PORT',
    properties: { port_type_code: '1', area_official: '500' },
    ...overrides,
  })
}

function makeFeature(
  overrides: Partial<MaritimeFeature> = {},
): MaritimeFeature {
  return makeZone({
    id: '33333333-3333-4333-8333-333333333333',
    dataset: 'a_view_wreck',
    external_id: 'wreck-1',
    name: 'Wrak testowy',
    name_short: 'W-1',
    feature_type: 'WRECK',
    properties: {
      min_wreck_depth: '42.5',
      length: '120',
      width: '15',
      height: '8',
    },
    ...overrides,
  })
}

function makeBathymetry(
  overrides: Partial<MaritimeContour> = {},
): MaritimeContour {
  return {
    id: 1,
    source: 'EMODNET_BATHY',
    dataset: 'DTM_2024',
    external_id: 'contours:1',
    elevation_m: -50,
    license: 'CC BY 4.0',
    attribution: MARITIME_BATHYMETRY_ATTRIBUTION,
    source_url: 'https://emodnet.ec.europa.eu/en/bathymetry',
    fetched_at: '2026-12-05T10:00:00Z',
    geometry: { type: 'LineString', coordinates: [[18, 54], [19, 55]] },
    bbox: [18, 54, 19, 55],
    ...overrides,
  }
}

function makeHabitat(overrides: Partial<MaritimeHabitat> = {}): MaritimeHabitat {
  return {
    id: 1,
    source: 'EMODNET_HABITATS',
    dataset: 'EUSeaMap_2025',
    external_id: 'EUSeaMap_2025:1',
    eunis2019_code: 'MB33',
    eunis2019_description: 'Baltic infralittoral coarse sediment',
    eunis_level2: 'MB3: Infralittoral coarse sediment',
    substrate: 'Coarse substrate',
    biozone: 'Infralittoral',
    energy_class: 'Moderate',
    salinity: 'Brackish',
    oxygen: 'Well oxygenated',
    msfd_bbht: 'Infralittoral coarse sediment',
    license: 'CC BY 4.0',
    attribution: MARITIME_HABITATS_ATTRIBUTION,
    source_url: 'https://emodnet.ec.europa.eu/en/seabed-habitats',
    confidence: 'MEDIUM',
    fetched_at: '2026-12-05T10:00:00Z',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [18, 54],
            [19, 54],
            [19, 55],
            [18, 54],
          ],
        ],
      ],
    },
    bbox: [18, 54, 19, 55],
    ...overrides,
  }
}

function zonesHandler(items: MaritimeFeature[]) {
  return http.get('/api/v1/maritime/zones', ({ request }) => {
    requests.zones.push(new URL(request.url))
    return HttpResponse.json(page(items))
  })
}

function portsHandler(items: MaritimeFeature[]) {
  return http.get('/api/v1/maritime/ports', ({ request }) => {
    requests.ports.push(new URL(request.url))
    return HttpResponse.json(page(items))
  })
}

const FEATURE_TYPE_BY_QUERY: Record<string, string> = {
  wreck: 'WRECK',
  restricted_zone: 'RESTRICTED_ZONE',
  traffic_route: 'TRAFFIC_ROUTE',
  safety_zone: 'SAFETY_ZONE',
  cable_pipeline: 'CABLE_PIPELINE',
  wind_farm: 'WIND_FARM',
  investment_permit: 'INVESTMENT_PERMIT',
}

function featuresHandler(items: MaritimeFeature[]) {
  return http.get('/api/v1/maritime/features', ({ request }) => {
    const url = new URL(request.url)
    requests.features.push(url)
    const type = url.searchParams.get('type')
    const storedType = type ? FEATURE_TYPE_BY_QUERY[type] : undefined
    return HttpResponse.json(
      page(
        storedType
          ? items.filter((item) => item.feature_type === storedType)
          : items,
      ),
    )
  })
}

function bathymetryHandler(items: MaritimeContour[]) {
  return http.get('/api/v1/maritime/bathymetry', ({ request }) => {
    requests.bathymetry.push(new URL(request.url))
    return HttpResponse.json({
      ...page(items),
      source: 'EMODNET_BATHY',
      not_for_navigation: true,
      notice: 'Dane batymetryczne nie są przeznaczone do nawigacji.',
    })
  })
}

function habitatsHandler(items: MaritimeHabitat[]) {
  return http.get('/api/v1/maritime/habitats', ({ request }) => {
    requests.habitats.push(new URL(request.url))
    return HttpResponse.json(page(items))
  })
}

function humanActivitiesHandler(items: MaritimeFeature[]) {
  return http.get('/api/v1/maritime/human-activities', ({ request }) => {
    const url = new URL(request.url)
    requests.humanActivities.push(url)
    const type = url.searchParams.get('type')
    const matches =
      type === 'wind_farm'
        ? items.filter((item) => item.feature_type.startsWith('WIND_FARM'))
        : type === 'pipeline'
          ? items.filter((item) => item.feature_type === 'PIPELINE')
          : type === 'port'
            ? items.filter((item) => item.feature_type === 'PORT_POINT')
            : items
    return HttpResponse.json(page(matches))
  })
}

function renderPage() {
  return renderWithProviders(<MaritimePage />)
}

function renderSection(route = '/open-data/maritime') {
  return renderApp({ route })
}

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
      dispatchEvent: vi.fn(),
    })),
  )
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('MaritimePage', () => {
  it('renders the five sections and the SIPAM attribution by default', async () => {
    server.use(zonesHandler([]), portsHandler([]))

    renderPage()

    expect(screen.getByTestId('open-data-maritime')).toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Strefy i porty' }),
    ).toHaveAttribute('aria-checked', 'true')
    for (const label of [
      'Strefy i porty',
      'Bezpieczeństwo',
      'Infrastruktura',
      'Dno morskie',
      'Aktywność człowieka',
    ]) {
      expect(screen.getByRole('radio', { name: label })).toBeInTheDocument()
    }

    expect(screen.getByTestId('maritime-attribution')).toHaveTextContent(
      MARITIME_SIPAM_ATTRIBUTION,
    )
    expect(screen.getByTestId('maritime-pending-sources')).toHaveTextContent(
      'EFIS',
    )
    expect(screen.getByTestId('maritime-pending-sources')).toHaveTextContent(
      'GFW',
    )
  })

  it('renders the zone and port tables separately', async () => {
    const coastline = makeZone({
      id: '99999999-9999-4999-8999-999999999999',
      dataset: 'a_view_coastline',
      external_id: 'coastline-1',
      name: 'Linia brzegowa testowa',
      feature_type: 'COASTLINE',
      properties: {},
    })
    server.use(
      zonesHandler([makeZone(), coastline]),
      portsHandler([makePort()]),
    )

    renderPage()

    expect(await screen.findByTestId('maritime-zones-table')).toBeInTheDocument()
    expect(screen.getByText('Polska strefa ekonomiczna')).toBeInTheDocument()
    expect(screen.getByText('Wyłączna strefa ekonomiczna')).toBeInTheDocument()
    expect(screen.getByText('Linia brzegowa testowa')).toBeInTheDocument()
    expect(screen.getByText('Linia brzegowa')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-ports-table')).toBeInTheDocument()
    expect(screen.getByText('Port Gdańsk')).toBeInTheDocument()
    expect(screen.getByText('Port')).toBeInTheDocument()
    expect(requests.zones[0]?.searchParams.get('limit')).toBe('50')
    expect(requests.ports[0]?.searchParams.get('limit')).toBe('50')
  })

  it('shows only safety features in Bezpieczeństwo and filters by type', async () => {
    const user = userEvent.setup()
    const wreck = makeFeature()
    const restricted = makeFeature({
      id: '44444444-4444-4444-8444-444444444444',
      dataset: 'a_view_restricted_zone',
      external_id: 'zone-1',
      name: 'Strefa testowa',
      feature_type: 'RESTRICTED_ZONE',
      properties: {},
    })
    const windFarm = makeFeature({
      id: '55555555-5555-4555-8555-555555555555',
      dataset: 'Morskie_farmy_wiatrowe',
      external_id: 'owf-1',
      name: 'Farma wiatrowa',
      feature_type: 'WIND_FARM',
      properties: { target_mw: '100' },
    })
    server.use(featuresHandler([wreck, restricted, windFarm]))

    renderPage()
    await user.click(
      await screen.findByRole('radio', { name: 'Bezpieczeństwo' }),
    )

    expect(await screen.findByTestId('maritime-features-table')).toBeInTheDocument()
    expect(screen.getByText('Wrak testowy')).toBeInTheDocument()
    expect(screen.getByText('Strefa testowa')).toBeInTheDocument()
    expect(screen.queryByText('Farma wiatrowa')).not.toBeInTheDocument()
    expect(screen.getByText('gł. 42,5 m · dł. 120 m')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-attribution')).toHaveTextContent(
      MARITIME_SIPAM_ATTRIBUTION,
    )

    const requestedTypes = requests.features.map((url) =>
      url.searchParams.get('type'),
    )
    expect(requestedTypes).toEqual(
      expect.arrayContaining([
        'wreck',
        'restricted_zone',
        'traffic_route',
        'safety_zone',
      ]),
    )

    await selectOption(user, 'Filtr typu danych morskich', 'Wrak')

    await waitFor(() => {
      expect(screen.queryByText('Strefa testowa')).not.toBeInTheDocument()
    })
    expect(screen.getByText('Wrak testowy')).toBeInTheDocument()
  })

  it('shows cable and wind-farm infrastructure without safety rows', async () => {
    const user = userEvent.setup()
    const cable = makeFeature({
      id: '55555555-5555-4555-8555-555555555555',
      dataset: 'a_view_cable_pipeline_permit',
      external_id: 'cable-1',
      name: 'Kabel podmorski',
      feature_type: 'CABLE_PIPELINE',
      properties: { length: '1250' },
    })
    const wreck = makeFeature()
    server.use(featuresHandler([cable, wreck]))

    renderPage()
    await user.click(
      await screen.findByRole('radio', { name: 'Infrastruktura' }),
    )

    expect(await screen.findByTestId('maritime-features-table')).toBeInTheDocument()
    expect(screen.getByText('Kabel podmorski')).toBeInTheDocument()
    expect(screen.getByText('Kabel/rurociąg')).toBeInTheDocument()
    expect(screen.getByText('dł. 1250 m')).toBeInTheDocument()
    expect(screen.queryByText('Wrak testowy')).not.toBeInTheDocument()
  })

  it('loads the next 200-row page instead of truncating a large type', async () => {
    const user = userEvent.setup()
    const wreck = (index: number) =>
      makeFeature({
        id: `99999999-9999-4999-8999-99999999999${index}`,
        external_id: `wreck-${index}`,
        name: `Wrak ${index}`,
        feature_type: 'WRECK',
      })

    server.use(
      http.get('/api/v1/maritime/features', ({ request }) => {
        const url = new URL(request.url)
        requests.features.push(url)

        if (url.searchParams.get('type') !== 'wreck') {
          return HttpResponse.json(page([], 0))
        }

        const offset = Number(url.searchParams.get('offset') ?? 0)
        const items =
          offset === 0
            ? [wreck(1), wreck(2)]
            : offset === 200
              ? [wreck(3)]
              : []

        return HttpResponse.json({
          items,
          total: 598,
          limit: 200,
          offset,
        })
      }),
    )

    renderPage()
    await user.click(
      await screen.findByRole('radio', { name: 'Bezpieczeństwo' }),
    )

    expect(await screen.findByText('Wrak 1')).toBeInTheDocument()
    expect(screen.getByText('Wyświetlono 2 z 598')).toBeInTheDocument()

    requests.features.length = 0
    await user.click(screen.getByRole('button', { name: 'Pokaż więcej' }))

    await waitFor(() => {
      expect(
        requests.features.some(
          (url) =>
            url.searchParams.get('type') === 'wreck' &&
            url.searchParams.get('offset') === '200',
        ),
      ).toBe(true)
    })

    expect(await screen.findByText('Wrak 3')).toBeInTheDocument()
    expect(screen.getByText('Wyświetlono 3 z 598')).toBeInTheDocument()
    expect(screen.getByText('Wrak 1')).toBeInTheDocument()
  })

  it('renders bathymetry with the not-for-navigation warning and habitat filters', async () => {
    const user = userEvent.setup()
    server.use(
      bathymetryHandler([makeBathymetry()]),
      habitatsHandler([makeHabitat()]),
    )

    renderPage()
    await user.click(await screen.findByRole('radio', { name: 'Dno morskie' }))

    expect(
      await screen.findByTestId('maritime-bathymetry-table'),
    ).toBeInTheDocument()
    expect(screen.getByTestId('maritime-bathymetry-warning')).toHaveTextContent(
      'nie do nawigacji',
    )
    expect(screen.getByText('-50 m')).toBeInTheDocument()
    expect(
      screen.getByTestId('maritime-bathymetry-attribution'),
    ).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)

    expect(await screen.findByTestId('maritime-habitats-table')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-habitats-modelled')).toHaveTextContent(
      'modelowane',
    )
    expect(screen.getByText('MB33')).toBeInTheDocument()
    expect(
      screen.getByText('MB3 — grube osady infralitoralu'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('MB3: Infralittoral coarse sediment'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('searchbox', { name: 'Filtr substratu' }),
    ).toHaveAttribute('placeholder', 'np. grube osady')
    expect(
      screen.getByTestId('maritime-habitats-attribution'),
    ).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)

    await user.type(
      screen.getByRole('spinbutton', { name: 'Minimalna wysokość konturu' }),
      '-50',
    )
    await waitFor(() => {
      expect(
        requests.bathymetry.at(-1)?.searchParams.get('min_elevation_m'),
      ).toBe('-50')
    })

    await user.type(
      screen.getByRole('searchbox', { name: 'Filtr kodu EUNIS' }),
      'MB33',
    )
    await waitFor(
      () => {
        expect(
          requests.habitats.at(-1)?.searchParams.get('eunis2019'),
        ).toBe('MB33')
      },
      { timeout: 3000 },
    )
  })

  it('renders human activities with EMODnet attribution and a type filter', async () => {
    const user = userEvent.setup()
    const windFarm = makeFeature({
      id: '66666666-6666-4666-8666-666666666666',
      dataset: 'windfarms',
      external_id: 'wind-1',
      name: 'Farma Bałtyk',
      feature_type: 'WIND_FARM_POINT',
      status: 'Operational',
      properties: { power_mw: '21', n_turbines: '7', area_sqkm: '3.5' },
      source: 'EMODNET_HA',
      attribution: MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    })
    const pipeline = makeFeature({
      id: '77777777-7777-4777-8777-777777777777',
      dataset: 'pipelines',
      external_id: 'pipe-1',
      name: 'Rurociąg bałtycki',
      feature_type: 'PIPELINE',
      status: 'Operational',
      properties: { length_m: '1000' },
      source: 'EMODNET_HA',
      attribution: MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    })
    server.use(humanActivitiesHandler([windFarm, pipeline]))

    renderPage()
    await user.click(
      await screen.findByRole('radio', { name: 'Aktywność człowieka' }),
    )

    expect(
      await screen.findByTestId('maritime-human-activities-table'),
    ).toBeInTheDocument()
    expect(screen.getByText('Farma Bałtyk')).toBeInTheDocument()
    expect(screen.getByText('21 MW · turbin: 7 · 3,5 km²')).toBeInTheDocument()
    expect(screen.getByText('Rurociąg bałtycki')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-attribution')).toHaveTextContent(
      MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    )

    requests.humanActivities.length = 0
    await selectOption(
      user,
      'Filtr typu aktywności człowieka',
      'Rurociąg',
    )

    await waitFor(() => {
      expect(
        requests.humanActivities.at(-1)?.searchParams.get('type'),
      ).toBe('pipeline')
    })

    requests.humanActivities.length = 0
    await selectOption(
      user,
      'Filtr statusu aktywności człowieka',
      'Aktywna',
    )

    await waitFor(() => {
      expect(
        requests.humanActivities.at(-1)?.searchParams.get('status'),
      ).toBe('Active')
    })
  })

  it('shows a retry state when a maritime request fails', async () => {
    server.use(
      http.get('/api/v1/maritime/zones', () =>
        HttpResponse.json({ error: 'boom' }, { status: 500 }),
      ),
      portsHandler([makePort()]),
    )

    renderSection()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('maritime-zones-table')).not.toBeInTheDocument()
    const zonesSection = screen
      .getByTestId('maritime-zones-ports')
      .querySelector('section')
    expect(zonesSection).not.toBeNull()
    expect(
      within(zonesSection as HTMLElement).queryByRole('navigation', {
        name: 'Paginacja',
      }),
    ).not.toBeInTheDocument()
  })

  it('keeps a maritime retry button pending until the refetch promise settles', async () => {
    const user = userEvent.setup()
    let resolveRetry: (() => void) | undefined
    const retryPending = new Promise<void>((resolve) => {
      resolveRetry = resolve
    })
    let calls = 0
    server.use(
      http.get('/api/v1/maritime/zones', async () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        await retryPending
        return HttpResponse.json(page([makeZone()]))
      }),
      portsHandler([]),
    )

    renderSection()

    const alert = await screen.findByRole('alert')
    const retry = within(alert).getByRole('button', {
      name: 'Spróbuj ponownie',
    })
    await user.click(retry)

    expect(retry).toBeDisabled()
    expect(retry).toHaveAttribute('aria-busy', 'true')

    await act(async () => {
      resolveRetry?.()
    })

    expect(
      await screen.findByTestId('maritime-zones-table'),
    ).toBeInTheDocument()
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('translates known MSFD BBHT descriptors and keeps unknown text secondary in the table', async () => {
    server.use(
      bathymetryHandler([makeBathymetry()]),
      habitatsHandler([
        makeHabitat(),
        makeHabitat({
          id: 2,
          external_id: 'EUSeaMap_2025:2',
          eunis2019_code: 'MC1',
          msfd_bbht: 'Unmapped <benthic> phrase',
        }),
      ]),
    )

    renderSection('/open-data/maritime?section=seabed')

    const habitats = await screen.findByTestId('maritime-habitats-table')
    expect(
      await within(habitats).findByText('Grube osady infralitoralu'),
    ).toBeInTheDocument()
    expect(
      within(habitats).queryByText('Infralittoral coarse sediment'),
    ).not.toBeInTheDocument()
    expect(
      within(habitats).getByText(MARITIME_MSFD_UNKNOWN_LABEL),
    ).toBeInTheDocument()
    const raw = within(habitats).getByText('Unmapped <benthic> phrase')
    expect(raw.tagName).toBe('CODE')
    expect(raw).toHaveClass('select-all')
  })

  it('translates maritime statuses, substrate, biozone, confidence and source codes', async () => {
    const windFarm = makeFeature({
      id: '66666666-6666-4666-8666-666666666666',
      dataset: 'windfarms',
      external_id: 'wind-1',
      name: 'Farma Bałtyk',
      feature_type: 'WIND_FARM_POINT',
      status: 'Operational',
      properties: { power_mw: '21', n_turbines: '7', area_sqkm: '3.5' },
      source: 'EMODNET_HA',
    })
    const pipeline = makeFeature({
      id: '77777777-7777-4777-8777-777777777777',
      dataset: 'pipelines',
      external_id: 'pipe-1',
      name: 'Rurociąg bałtycki',
      feature_type: 'PIPELINE',
      status: 'Construction',
      properties: { length_m: '1000' },
      source: 'EMODNET_HA',
    })
    server.use(
      humanActivitiesHandler([windFarm, pipeline]),
      bathymetryHandler([]),
      habitatsHandler([makeHabitat()]),
    )

    renderSection('/open-data/maritime?section=human-activity')

    const activities = await screen.findByTestId(
      'maritime-human-activities-table',
    )
    expect(within(activities).getByText('Eksploatowana')).toBeInTheDocument()
    expect(within(activities).getByText('W budowie')).toBeInTheDocument()
    expect(within(activities).queryByText('Operational')).not.toBeInTheDocument()
    expect(within(activities).queryByText('Construction')).not.toBeInTheDocument()
    expect(
      within(activities).getAllByText('EMODnet Aktywność człowieka').length,
    ).toBeGreaterThan(0)
    expect(within(activities).queryByText('EMODNET_HA')).not.toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('radio', { name: 'Dno morskie' }))
    const habitats = await screen.findByTestId('maritime-habitats-table')
    expect(await within(habitats).findByText('Grube osady')).toBeInTheDocument()
    expect(within(habitats).getByText('Infralitoral')).toBeInTheDocument()
    expect(within(habitats).getByText('Średnia')).toBeInTheDocument()
    expect(within(habitats).queryByText('Coarse substrate')).not.toBeInTheDocument()
    expect(within(habitats).queryByText('MEDIUM')).not.toBeInTheDocument()
    expect(within(habitats).queryByText('EMODNET_HABITATS')).not.toBeInTheDocument()
  })

  it('restores safety filters and loaded page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    const wreck = makeFeature()
    server.use(
      http.get('/api/v1/maritime/features', ({ request }) => {
        const url = new URL(request.url)
        requests.features.push(url)
        return HttpResponse.json({
          items: url.searchParams.get('offset') === '200' ? [] : [wreck],
          total: 1,
          limit: 200,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )
    const { router } = renderSection(
      '/open-data/maritime?section=safety&q=wrak&type=WRECK&page=2',
    )

    expect(
      await screen.findByRole('radio', { name: 'Bezpieczeństwo' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj: obiektów bezpieczeństwa',
      }),
    ).toHaveValue('wrak')
    expect(await screen.findByText('Wrak testowy')).toBeInTheDocument()
    await waitFor(() => {
      expect(
        requests.features.some(
          (url) =>
            url.searchParams.get('type') === 'wreck' &&
            url.searchParams.get('q') === 'wrak' &&
            url.searchParams.get('offset') === '200',
        ),
      ).toBe(true)
    })

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    )
    await waitFor(() => {
      expect(router.state.location.search).toBe('?section=safety')
    })

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?section=safety&q=wrak&type=WRECK&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj: obiektów bezpieczeństwa',
      }),
    ).toHaveValue('wrak')
  })

  it('sends the source substrate code when filtering with the Polish label', async () => {
    const user = userEvent.setup()
    server.use(
      bathymetryHandler([makeBathymetry()]),
      habitatsHandler([makeHabitat()]),
    )

    renderSection('/open-data/maritime?section=seabed')

    const substrate = await screen.findByRole('searchbox', {
      name: 'Filtr substratu',
    })
    expect(substrate).toHaveAttribute('placeholder', 'np. grube osady')

    await user.type(substrate, 'grube osady')

    await waitFor(
      () => {
        expect(
          requests.habitats.at(-1)?.searchParams.get('substrate'),
        ).toBe('Coarse substrate')
      },
      { timeout: 3000 },
    )
  })

  it('restores seabed elevation, habitat filters and independent pages from the URL', async () => {
    server.use(
      bathymetryHandler([makeBathymetry()]),
      habitatsHandler([makeHabitat()]),
    )

    renderSection(
      '/open-data/maritime?section=seabed&min_elevation_m=-100&max_elevation_m=0&bathymetry_page=2&eunis=MB33&substrate=Coarse%20substrate&habitat_page=2',
    )

    expect(
      await screen.findByTestId('maritime-bathymetry-table'),
    ).toBeInTheDocument()
    expect(
      await screen.findByTestId('maritime-habitats-table'),
    ).toBeInTheDocument()
    await waitFor(() => {
      const bathy = requests.bathymetry.at(-1)
      expect(bathy?.searchParams.get('min_elevation_m')).toBe('-100')
      expect(bathy?.searchParams.get('max_elevation_m')).toBe('0')
      expect(bathy?.searchParams.get('offset')).toBe('50')
      const habitat = requests.habitats.at(-1)
      expect(habitat?.searchParams.get('eunis2019')).toBe('MB33')
      expect(habitat?.searchParams.get('substrate')).toBe('Coarse substrate')
      expect(habitat?.searchParams.get('offset')).toBe('50')
    })
    expect(
      screen.getByRole('spinbutton', {
        name: 'Minimalna wysokość konturu',
      }),
    ).toHaveValue(-100)
    expect(
      screen.getByRole('searchbox', { name: 'Filtr kodu EUNIS' }),
    ).toHaveValue('MB33')
  })

  it('keeps drafts while typing and debounces seabed filters', async () => {
    server.use(
      bathymetryHandler([makeBathymetry()]),
      habitatsHandler([makeHabitat()]),
    )
    const { router } = renderSection('/open-data/maritime?section=seabed')

    await screen.findByTestId('maritime-bathymetry-table')
    const elevation = screen.getByRole('spinbutton', {
      name: 'Minimalna wysokość konturu',
    })
    const before = requests.bathymetry.length

    fireEvent.change(elevation, { target: { value: '-50' } })
    expect(elevation).toHaveValue(-50)
    expect(router.state.location.search).toBe('?section=seabed')
    expect(requests.bathymetry.length).toBe(before)

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?section=seabed&min_elevation_m=-50',
      )
    })
    await waitFor(() => {
      expect(
        requests.bathymetry.at(-1)?.searchParams.get('min_elevation_m'),
      ).toBe('-50')
    })

    const eunis = screen.getByRole('searchbox', {
      name: 'Filtr kodu EUNIS',
    })
    const habitatBefore = requests.habitats.length
    fireEvent.change(eunis, { target: { value: 'MB33 ' } })
    expect(eunis).toHaveValue('MB33 ')
    expect(requests.habitats.length).toBe(habitatBefore)
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?section=seabed&min_elevation_m=-50&eunis=MB33',
      )
    })
    expect(eunis).toHaveValue('MB33 ')
  })

  it('keeps seabed attribution blocks visible while loading', async () => {
    let resolveBathymetry: (() => void) | undefined
    let resolveHabitats: (() => void) | undefined
    const bathymetryPending = new Promise<void>((resolve) => {
      resolveBathymetry = resolve
    })
    const habitatsPending = new Promise<void>((resolve) => {
      resolveHabitats = resolve
    })
    server.use(
      http.get('/api/v1/maritime/bathymetry', async () => {
        await bathymetryPending
        return HttpResponse.json({
          ...page([makeBathymetry()]),
          source: 'EMODNET_BATHY',
          not_for_navigation: true,
          notice: 'Dane batymetryczne nie są przeznaczone do nawigacji.',
        })
      }),
      http.get('/api/v1/maritime/habitats', async () => {
        await habitatsPending
        return HttpResponse.json(page([makeHabitat()]))
      }),
    )

    renderSection('/open-data/maritime?section=seabed')

    expect(await screen.findByTestId('open-data-maritime')).toBeInTheDocument()
    expect(
      document.querySelector(
        '[data-slot="loading-state"][data-variant="table"]',
      ),
    ).not.toBeNull()
    expect(
      screen.getByTestId('maritime-bathymetry-attribution'),
    ).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)
    expect(
      screen.getByTestId('maritime-habitats-attribution'),
    ).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)
    const pageAttribution = screen.getByTestId('maritime-attribution')
    expect(pageAttribution).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)
    expect(pageAttribution).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)

    await act(async () => {
      resolveBathymetry?.()
      resolveHabitats?.()
    })
    expect(
      await screen.findByTestId('maritime-bathymetry-table'),
    ).toBeInTheDocument()
    expect(
      await screen.findByTestId('maritime-habitats-table'),
    ).toBeInTheDocument()
  })

  it('keeps seabed attribution blocks visible on error with wrapping URL text', async () => {
    server.use(
      http.get('/api/v1/maritime/bathymetry', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
      http.get('/api/v1/maritime/habitats', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderSection('/open-data/maritime?section=seabed')

    const alerts = await screen.findAllByRole('alert')
    expect(alerts.length).toBeGreaterThanOrEqual(2)
    const bathymetryAttribution = screen.getByTestId(
      'maritime-bathymetry-attribution',
    )
    const habitatsAttribution = screen.getByTestId(
      'maritime-habitats-attribution',
    )
    expect(bathymetryAttribution).toHaveTextContent(
      MARITIME_BATHYMETRY_ATTRIBUTION,
    )
    expect(habitatsAttribution).toHaveTextContent(
      MARITIME_HABITATS_ATTRIBUTION,
    )
    expect(
      within(habitatsAttribution).getByText(MARITIME_HABITATS_ATTRIBUTION),
    ).toHaveClass('break-words', '[overflow-wrap:anywhere]')
    expect(habitatsAttribution).toHaveTextContent(
      'https://emodnet.ec.europa.eu/en/seabed-habitats',
    )
    const pageAttribution = screen.getByTestId('maritime-attribution')
    expect(pageAttribution).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)
    expect(pageAttribution).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)
  })

  it('keeps seabed attribution blocks visible when results are empty', async () => {
    server.use(bathymetryHandler([]), habitatsHandler([]))

    renderSection('/open-data/maritime?section=seabed')

    expect(
      await screen.findAllByText(/worker nie uruchomił się jeszcze/i),
    ).not.toHaveLength(0)
    expect(
      screen.getByTestId('maritime-bathymetry-attribution'),
    ).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)
    expect(
      screen.getByTestId('maritime-habitats-attribution'),
    ).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)
    const pageAttribution = screen.getByTestId('maritime-attribution')
    expect(pageAttribution).toHaveTextContent(MARITIME_BATHYMETRY_ATTRIBUTION)
    expect(pageAttribution).toHaveTextContent(MARITIME_HABITATS_ATTRIBUTION)
  })

  it('shows loading states instead of blank tables while data is pending', async () => {
    let resolveRequest: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      resolveRequest = resolve
    })
    const pageResponse = () =>
      HttpResponse.json(page([makeZone()]))
    server.use(
      http.get('/api/v1/maritime/zones', async () => {
        await pending
        return pageResponse()
      }),
      http.get('/api/v1/maritime/ports', async () => {
        await pending
        return HttpResponse.json(page([makePort()]))
      }),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-maritime')).toBeInTheDocument()
    expect(
      document.querySelector(
        '[data-slot="loading-state"][data-variant="table"]',
      ),
    ).not.toBeNull()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()

    await act(async () => {
      resolveRequest?.()
    })
    expect(
      await screen.findByTestId('maritime-zones-table'),
    ).toBeInTheDocument()
    expect(
      await screen.findByTestId('maritime-ports-table'),
    ).toBeInTheDocument()
  })

  it('wraps long maritime identifiers and renders mobile cards', async () => {
    installMobileMatchMedia()
    const longId = `feature-${'x'.repeat(180)}`
    server.use(
      zonesHandler([makeZone({ external_id: longId })]),
      portsHandler([makePort()]),
    )

    renderSection()

    expect(await screen.findByText(longId)).toHaveClass('break-all')
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
