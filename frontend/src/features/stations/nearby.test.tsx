import { screen, waitFor, within } from '@testing-library/react'
import { delay, http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it } from 'vitest'

import { server } from '@/test/msw'
import {
  renderWithProviders,
  resetRenderedMapUi,
  seedRenderedMapUi,
} from '@/test/render'
import type { NearbyResponse, StationDetail } from '@/types/api'

import { formatNearbyDistance } from './nearby'
import { StationPanel } from './StationPanel'

const nearByRequests: URL[] = []

function makeDetail(overrides: Partial<StationDetail> = {}): StationDetail {
  return {
    id: 'station-1',
    station_name: 'Alpha FM',
    callsign: 'SP5ABC',
    station_kind: 'FB',
    network_type: 'FM',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 52.2, lon: 21.0 },
    location_name: 'Warszawa',
    location_precision: 'EXACT',
    valid_to: '2027-01-01',
    data_quality: 'HIGH',
    permit_number: 'RRL/1',
    permit_status: 'Ważne',
    operator_name: 'Operator A',
    teryt_code: '146501',
    coverage_radius_km: 5,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: '2026-01-01',
    last_seen_snapshot: '2026-09-30',
    channels: [],
    sources: [],
    ...overrides,
  }
}

function makeNearby(overrides: Partial<NearbyResponse> = {}): NearbyResponse {
  return {
    station_id: 'station-1',
    radius_m: 5000,
    station_location: { lat: 52.2, lon: 21.0 },
    groups: [
      {
        kind: 'CELL_SITES',
        source: 'OPENCELLID',
        license: 'CC BY-SA 4.0',
        attribution: 'Cell attribution',
        count: 5,
        truncated: true,
        items: [
          {
            id: 'LTE:260:1:1:1',
            name: null,
            distance_m: 342.6,
            source_url: 'javascript:alert(1)',
            license: 'CC BY-SA 4.0',
            attribution: 'Cell attribution',
            precision: 'estimated',
            range_m: 1500,
            samples: 12,
          },
          {
            id: 'GSM:260:2:2:2',
            name: 'Named cell',
            distance_m: 1370,
            source_url: null,
            license: null,
            attribution: null,
            precision: 'estimated',
            range_m: null,
            samples: null,
          },
        ],
      },
      {
        kind: 'BROADCAST',
        source: 'UKE_DAB',
        license: 'CC BY 4.0',
        attribution: 'UKE DAB attribution',
        count: 1,
        truncated: false,
        items: [
          {
            id: 'dab-site-1',
            name: 'DAB Site',
            distance_m: 2200,
            source_url: 'https://example.test/dab-site-1',
            license: null,
            attribution: null,
            precision: null,
            range_m: null,
            samples: null,
          },
        ],
      },
    ],
    ...overrides,
  }
}

function detailHandler() {
  return http.get('/api/v1/stations/:id', () =>
    HttpResponse.json(makeDetail()),
  )
}

function historyHandler() {
  return http.get('/api/v1/stations/:id/history', () =>
    HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 }),
  )
}

function nearbyHandler(build: () => NearbyResponse | Response = makeNearby) {
  return http.get('/api/v1/stations/:id/nearby', ({ request }) => {
    nearByRequests.push(new URL(request.url))
    const result = build()
    return result instanceof Response ? result : HttpResponse.json(result)
  })
}

function renderPanel() {
  seedRenderedMapUi({ selectedStationId: 'station-1', asOf: null })
  return renderWithProviders(<StationPanel />)
}

afterEach(() => {
  nearByRequests.length = 0
  resetRenderedMapUi()
})

describe('Station nearby panel', () => {
  it('renders group counts, provenance, distance, OpenCelliD caveats, and safe links', async () => {
    server.use(detailHandler(), historyHandler(), nearbyHandler())

    renderPanel()

    expect(
      await screen.findByRole('heading', { name: 'W pobliżu' }),
    ).toBeInTheDocument()
    await waitFor(() => expect(nearByRequests).toHaveLength(1))

    const cell = screen.getByTestId('nearby-group-OPENCELLID')
    expect(within(cell).getByText('Stacje bazowe')).toBeInTheDocument()
    expect(within(cell).getByText('Liczba: 5')).toBeInTheDocument()
    expect(within(cell).getByText('Pokazano 2 z 5')).toBeInTheDocument()
    expect(
      within(cell).getByText('CC BY-SA 4.0 · Cell attribution'),
    ).toBeInTheDocument()
    expect(within(cell).getByText('LTE:260:1:1:1')).toBeInTheDocument()
    expect(within(cell).getByText('343 m')).toBeInTheDocument()
    expect(within(cell).getByText('1,4 km')).toBeInTheDocument()
    expect(
      within(cell).getAllByText('Pozycja szacowana (OpenCelliD)'),
    ).toHaveLength(2)
    expect(within(cell).getByText('Zasięg: 1,5 km')).toBeInTheDocument()
    expect(within(cell).getByText('Próbki: 12')).toBeInTheDocument()
    expect(
      within(cell).queryByRole('link', { name: 'javascript:alert(1)' }),
    ).not.toBeInTheDocument()

    const dab = screen.getByTestId('nearby-group-UKE_DAB')
    expect(within(dab).getByText('Radiofonia i telewizja')).toBeInTheDocument()
    expect(within(dab).getByText('DAB Site')).toBeInTheDocument()
    expect(within(dab).getByText('2,2 km')).toBeInTheDocument()
    const link = within(dab).getByRole('link', {
      name: 'https://example.test/dab-site-1',
    })
    expect(link).toHaveAttribute('href', 'https://example.test/dab-site-1')
    expect(link).toHaveAttribute('target', '_blank')
    expect(link).toHaveAttribute('rel', 'noreferrer')
    expect(link).toHaveClass(
      'break-all',
      'max-w-full',
      'pointer-coarse:inline-flex',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
      'pointer-coarse:items-center',
    )
  })

  it('shows a loading state while the nearby request is pending', async () => {
    server.use(
      detailHandler(),
      historyHandler(),
      http.get('/api/v1/stations/:id/nearby', async () => {
        await delay(500)
        return HttpResponse.json(makeNearby())
      }),
    )

    renderPanel()

    const heading = await screen.findByRole('heading', {
      name: 'W pobliżu',
    })
    const section = heading.closest('section') as HTMLElement
    expect(
      await within(section).findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
  })

  it('shows the empty state with the requested radius', async () => {
    server.use(
      detailHandler(),
      historyHandler(),
      nearbyHandler(() => makeNearby({ groups: [] })),
    )

    renderPanel()

    expect(
      await screen.findByText('Brak danych w promieniu 5 km'),
    ).toBeInTheDocument()
  })

  it('tells the user when the station has no coordinates', async () => {
    server.use(
      detailHandler(),
      historyHandler(),
      nearbyHandler(() =>
        makeNearby({ station_location: null, groups: [] }),
      ),
    )

    renderPanel()

    expect(
      await screen.findByText('Stacja nie ma współrzędnych'),
    ).toBeInTheDocument()
  })

  it('shows a retryable error when the nearby request fails', async () => {
    server.use(
      detailHandler(),
      historyHandler(),
      nearbyHandler(
        () =>
          new Response(
            JSON.stringify({
              error: { code: 'internal', message: 'failed' },
            }),
            { status: 500, headers: { 'Content-Type': 'application/json' } },
          ),
      ),
    )

    renderPanel()

    expect(
      await screen.findByText('Nie udało się pobrać danych w pobliżu.'),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('does not request nearby data in historical snapshot mode', async () => {
    server.use(detailHandler(), historyHandler(), nearbyHandler())

    renderWithProviders(<StationPanel />, {
      mapUi: {
        selectedStationId: 'station-1',
        asOf: '2026-09-30',
      },
    })

    expect(
      await screen.findByText('Dane bieżące niedostępne dla migawki'),
    ).toBeInTheDocument()
    expect(screen.queryByText(/dla snapshotu/)).not.toBeInTheDocument()
    expect(nearByRequests).toHaveLength(0)
  })
})

describe('nearby distance formatting', () => {
  it('formats sub-tenth-mile distances without showing 0,0 mi', () => {
    expect(formatNearbyDistance(10, 'mi')).toBe('<0,1 mi')
    expect(formatNearbyDistance(50, 'mi')).toBe('<0,1 mi')
    expect(formatNearbyDistance(342.6, 'mi')).toBe('0,2 mi')
    expect(formatNearbyDistance(5000, 'mi')).toBe('3,1 mi')
    expect(formatNearbyDistance(10, 'km')).toBe('10 m')
    expect(formatNearbyDistance(0, 'mi')).toBe('0,0 mi')
  })
})
