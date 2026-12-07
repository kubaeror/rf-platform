import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
} from '@/types/api'

import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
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
      screen.getByRole('button', { name: 'Strefy i porty' }),
    ).toHaveAttribute('aria-pressed', 'true')
    for (const label of [
      'Strefy i porty',
      'Bezpieczeństwo',
      'Infrastruktura',
      'Dno morskie',
      'Aktywność człowieka',
    ]) {
      expect(screen.getByRole('button', { name: label })).toBeInTheDocument()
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
      await screen.findByRole('button', { name: 'Bezpieczeństwo' }),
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
      await screen.findByRole('button', { name: 'Infrastruktura' }),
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
      await screen.findByRole('button', { name: 'Bezpieczeństwo' }),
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
    await user.click(await screen.findByRole('button', { name: 'Dno morskie' }))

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
    expect(screen.getByText('MB3: Infralittoral coarse sediment')).toBeInTheDocument()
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
      await screen.findByRole('button', { name: 'Aktywność człowieka' }),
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
      portsHandler([]),
    )

    renderPage()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      /Nie udało się pobrać/,
    )
    expect(
      within(screen.getByRole('alert')).getByRole('button', {
        name: 'Spróbuj ponownie',
      }),
    ).toBeInTheDocument()
  })
})
