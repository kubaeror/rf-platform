import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderApp } from '@/test/render'
import type {
  ChannelSummary,
  NearbyResponse,
  SourceSummary,
  StationDetail,
} from '@/types/api'

function makeChannel(
  overrides: Partial<ChannelSummary> = {},
): ChannelSummary {
  return {
    channel_key: 'chan-a',
    freq_tx_hz: 145_500_000,
    freq_rx_hz: 145_500_000,
    bandwidth_hz: 12_500,
    emission_code: '16K0F3E',
    modulation: 'FM',
    is_digital: false,
    erp_dbw: 20,
    erp_watts: 100,
    eirp_dbm: 20,
    antenna_height_agl: 30,
    azimuth_deg: 0,
    elevation_deg: null,
    antenna_gain_db: 6,
    polarization: 'V',
    channel_role: 'TX',
    status: 'ACTIVE',
    valid_from: '2026-01-01',
    valid_to: null,
    ...overrides,
  }
}

function makeSource(overrides: Partial<SourceSummary> = {}): SourceSummary {
  return {
    source_type: 'RRL',
    source_record_id: 'RRL/1',
    source_dataset: '1070',
    source_file: 'rrl.xlsx',
    source_url: 'https://example.test/rrl.xlsx',
    source_license: 'CC BY 4.0',
    retrieved_at: '2026-09-30T10:00:00Z',
    ...overrides,
  }
}

function makeDetail(overrides: Partial<StationDetail> = {}): StationDetail {
  return {
    id: 'station-1',
    station_name: 'Alpha FM',
    callsign: 'SP5ABC',
    station_kind: 'FB',
    network_type: 'FM',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 52.2297, lon: 21.0122 },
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
    channels: [makeChannel()],
    sources: [makeSource()],
    ...overrides,
  }
}

function makeNearby(overrides: Partial<NearbyResponse> = {}): NearbyResponse {
  return {
    station_id: 'station-1',
    radius_m: 5000,
    station_location: { lat: 52.2297, lon: 21.0122 },
    groups: [
      {
        kind: 'CELL_SITES',
        source: 'OPENCELLID',
        license: 'CC BY-SA 4.0',
        attribution: 'OpenCelliD contributors',
        count: 1,
        truncated: false,
        items: [
          {
            id: 'cell-1',
            name: 'Orange LTE',
            distance_m: 350,
            source_url: 'https://opencellid.org',
            license: 'CC BY-SA 4.0',
            attribution: 'OpenCelliD contributors',
            precision: 'estimated',
            range_m: 500,
            samples: 12,
          },
        ],
      },
    ],
    ...overrides,
  }
}

function detailHandler(
  build: (url: URL, call: number) => StationDetail | Response,
  requests: URL[] = [],
) {
  let call = 0

  return http.get('/api/v1/stations/:id', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)
    call += 1
    const result = build(url, call)
    return result instanceof Response ? result : HttpResponse.json(result)
  })
}

function nearbyHandler(
  response: NearbyResponse | Response,
  requests?: URL[],
) {
  return http.get('/api/v1/stations/:id/nearby', ({ request }) => {
    requests?.push(new URL(request.url))
    return response instanceof Response
      ? response
      : HttpResponse.json(response)
  })
}

afterEach(() => {
  vi.unstubAllGlobals()
  document.title = 'RF Platform'
})

describe('StationReportPage', () => {
  it('renders station data, channels, nearby items, sources and attribution without raw fields', async () => {
    const detailRequests: URL[] = []
    const nearbyRequests: URL[] = []
    const detail = {
      ...makeDetail({
        channels: [
          {
            ...makeChannel(),
            raw: { secret: 'raw-channel-secret' },
          } as unknown as ChannelSummary,
        ],
        sources: [
          {
            ...makeSource(),
            raw: { secret: 'raw-source-secret' },
          } as unknown as SourceSummary,
        ],
      }),
      raw: { secret: 'raw-station-secret' },
    } as unknown as StationDetail
    const nearbyBase = makeNearby()
    const nearby = {
      ...nearbyBase,
      raw: { secret: 'raw-nearby-secret' },
      groups: [
        {
          ...nearbyBase.groups[0]!,
          raw: { secret: 'raw-group-secret' },
          items: [
            {
              ...nearbyBase.groups[0]!.items[0]!,
              raw: { secret: 'raw-item-secret' },
            },
          ],
        },
      ],
    } as unknown as NearbyResponse

    server.use(
      detailHandler(() => detail, detailRequests),
      nearbyHandler(nearby, nearbyRequests),
    )

    const { router } = renderApp({ route: '/stations/station-1/print' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Raport stacji' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(router.state.location.pathname).toBe('/stations/station-1/print')
    await waitFor(() => {
      expect(document.title).toBe('Raport stacji — RF Platform')
    })
    expect(screen.getByTestId('print-controls')).toBeInTheDocument()
    expect(screen.getByTestId('report-generated-at')).toBeInTheDocument()
    expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument()
    expect(screen.queryByTestId('map-shell')).not.toBeInTheDocument()

    expect(detailRequests.at(-1)?.searchParams.has('as_of')).toBe(false)
    await waitFor(() => {
      expect(nearbyRequests).toHaveLength(1)
    })
    expect(nearbyRequests[0]?.searchParams.get('radius_m')).toBe('5000')
    expect(nearbyRequests[0]?.searchParams.get('limit')).toBe('50')

    expect(screen.getByText('Operator A')).toBeInTheDocument()
    expect(screen.getByText('RRL/1')).toBeInTheDocument()
    expect(screen.getByText('Status pozwolenia: Ważne')).toBeInTheDocument()
    expect(screen.getAllByText('Rejestr RRL (UKE)').length).toBeGreaterThan(0)
    expect(screen.queryByText('RRL')).not.toBeInTheDocument()
    expect(screen.queryByText('(Ważne)')).not.toBeInTheDocument()
    expect(screen.getByText('chan-a')).toBeInTheDocument()
    expect(screen.getByText('145,500 MHz')).toBeInTheDocument()
    expect(screen.getByText('16K0F3E')).toBeInTheDocument()
    expect(screen.getByText('Nadawcza')).toBeInTheDocument()
    expect(screen.getByText('20,0 dBm')).toBeInTheDocument()
    expect(screen.getAllByText('Aktywna').length).toBeGreaterThan(0)

    expect(screen.getByText('rrl.xlsx')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'https://example.test/rrl.xlsx' }),
    ).toHaveAttribute('href', 'https://example.test/rrl.xlsx')
    expect(screen.getAllByText('CC BY 4.0').length).toBeGreaterThan(0)
    expect(
      screen.getByText(/Urząd Komunikacji Elektronicznej/i),
    ).toBeInTheDocument()

    const nearbyGroup = screen.getByTestId('nearby-group-OPENCELLID')
    expect(nearbyGroup).toBeInTheDocument()
    expect(within(nearbyGroup).getByText('OpenCelliD')).toBeInTheDocument()
    expect(within(nearbyGroup).queryByText('OPENCELLID')).not.toBeInTheDocument()
    expect(screen.getByText('Orange LTE')).toBeInTheDocument()
    expect(screen.getByText('350 m')).toBeInTheDocument()
    expect(screen.getByText('Pozycja szacowana')).toBeInTheDocument()
    expect(screen.getByText('Zasięg: 500 m')).toBeInTheDocument()
    expect(screen.getByText('Próbki: 12')).toBeInTheDocument()
    expect(screen.getAllByText(/CC BY-SA 4\.0/).length).toBeGreaterThan(0)

    expect(screen.getByTestId('report-footer')).toHaveTextContent(
      'Wygenerowano w RF Platform — dane referencyjne',
    )
    expectHeadingHierarchy()

    const text = document.body.textContent ?? ''
    for (const secret of [
      'raw-station-secret',
      'raw-channel-secret',
      'raw-source-secret',
      'raw-nearby-secret',
      'raw-group-secret',
      'raw-item-secret',
    ]) {
      expect(text).not.toContain(secret)
    }
  })

  it('passes as_of to station detail and never fetches nearby data in historical mode', async () => {
    const detailRequests: URL[] = []
    const nearbyRequests: URL[] = []
    server.use(
      detailHandler(() => makeDetail(), detailRequests),
      nearbyHandler(makeNearby(), nearbyRequests),
    )

    renderApp({ route: '/stations/station-1/print?as_of=2026-09-30' })

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(detailRequests[0]?.searchParams.get('as_of')).toBe('2026-09-30')
    expect(nearbyRequests).toHaveLength(0)
    expect(screen.getByText('Migawka historyczna: 30.09.2026')).toBeInTheDocument()
    expect(
      screen.getByText(/migawce historycznej nie są wyświetlane/i),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('nearby-group-OPENCELLID'),
    ).not.toBeInTheDocument()
    expect(screen.getByTestId('report-footer')).toHaveTextContent(
      'Wygenerowano w RF Platform — dane referencyjne',
    )
  })

  it('maps detail errors to Polish, retries, and hides raw error text', async () => {
    const detailRequests: URL[] = []
    const nearbyRequests: URL[] = []
    server.use(
      detailHandler((_url, call) => {
        if (call === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal_error',
                message: 'boom secret backend',
              },
            },
            { status: 500 },
          )
        }
        return makeDetail()
      }, detailRequests),
      nearbyHandler(makeNearby(), nearbyRequests),
    )
    const user = userEvent.setup()

    renderApp({ route: '/stations/station-1/print' })

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom secret backend')
    expect(nearbyRequests).toHaveLength(0)

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(detailRequests).toHaveLength(2)
    await waitFor(() => {
      expect(nearbyRequests).toHaveLength(1)
    })
  })

  it('shows a not-found state for a missing station without fetching nearby data', async () => {
    const nearbyRequests: URL[] = []
    server.use(
      detailHandler(() =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'station not found' } },
          { status: 404 },
        ),
      ),
      nearbyHandler(makeNearby(), nearbyRequests),
    )

    renderApp({ route: '/stations/missing/print' })

    expect(
      await screen.findByText('Stacja nie znaleziona'),
    ).toBeInTheDocument()
    expect(nearbyRequests).toHaveLength(0)
  })

  it('never renders unsafe source_url values as links in sources or nearby items', async () => {
    const unsafeUrls = [
      'javascript:alert(1)',
      'data:text/html,<script>alert(1)</script>',
    ]
    const baseNearby = makeNearby()
    const baseGroup = baseNearby.groups[0]!
    const baseItem = baseGroup.items[0]!
    server.use(
      detailHandler(() =>
        makeDetail({
          sources: unsafeUrls.map((source_url, index) =>
            makeSource({
              source_record_id: `RRL/${index + 1}`,
              source_url,
            }),
          ),
        }),
      ),
      nearbyHandler(
        makeNearby({
          groups: [
            {
              ...baseGroup,
              items: unsafeUrls.map((source_url, index) => ({
                ...baseItem,
                id: `cell-${index + 1}`,
                source_url,
              })),
            },
          ],
        }),
      ),
    )

    renderApp({ route: '/stations/station-1/print' })

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(await screen.findAllByTestId('nearby-item')).toHaveLength(2)

    for (const element of Array.from(
      document.querySelectorAll<HTMLElement>('[href]'),
    )) {
      const href = element.getAttribute('href') ?? ''
      expect(href, href).not.toMatch(/^\s*(javascript|data):/i)
    }
    expect(
      screen.queryByRole('link', { name: /javascript:/i }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: /data:/i }),
    ).not.toBeInTheDocument()
  })

  it('calls window.print and returns to the station view with Wróć', async () => {
    const printSpy = vi.fn()
    vi.stubGlobal('print', printSpy)
    server.use(
      detailHandler(() => makeDetail()),
      nearbyHandler(makeNearby()),
    )
    const user = userEvent.setup()

    const { router } = renderApp({ route: '/stations/station-1/print' })
    await screen.findByRole('heading', { level: 2, name: 'Alpha FM' })

    await user.click(screen.getByRole('button', { name: 'Drukuj' }))
    expect(printSpy).toHaveBeenCalledTimes(1)

    await user.click(screen.getByRole('button', { name: 'Wróć' }))
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/map')
    })
    expect(
      new URLSearchParams(router.state.location.search).get('station'),
    ).toBe('station-1')
  })

  it('is protected by authentication and preserves the return target', async () => {
    const { router } = renderApp({
      route: '/stations/station-1/print?as_of=2026-09-30',
      user: null,
    })

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/login')
    })
    expect(router.state.location.search).toBe(
      '?returnTo=%2Fstations%2Fstation-1%2Fprint%3Fas_of%3D2026-09-30',
    )
  })
})
