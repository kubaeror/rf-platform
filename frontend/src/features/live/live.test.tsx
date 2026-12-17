import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import {
  act,
  fireEvent,
  renderHook,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useState, type ForwardedRef, type ReactNode } from 'react'
import { useLocation } from 'react-router-dom'
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/App'
import { LayerManager } from '@/features/map/LayerManager'
import { createDefaultMapUiState } from '@/features/map/mapUiState'
import { registerMapHandle } from '@/features/map/mapHandle'
import { sondeTrackGeoJson } from '@/features/map/mapLayers'
import { AnalysisPanel } from '@/features/map/AnalysisPanel'
import { parseLiveParam } from '@/features/map/mapSearch'
import type { LiveSelection } from '@/features/map/mapUiState'
import { MapPage } from '@/routes/MapPage'
import { server } from '@/test/msw'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
  seedRenderedMapUi,
} from '@/test/render'
import type {
  LiveAprsDetail,
  LiveAprsSummary,
  LiveRepeaterDetail,
  LiveRepeaterSummary,
  LiveSondeDetail,
  LiveSondeSummary,
  MeshNodeSummary,
  WebSdrSummary,
} from '@/types/api'

import { LiveDetailPopover } from './LiveDetailPopover'
import { LiveListStatus } from './LiveListStatus'
import { LivePanel } from './LivePanel'
import {
  LIVE_REPEATER_REFRESH_MS,
  LIVE_SONDE_REFRESH_MS,
  LIVE_TILE_REFRESH_MS,
  LIVE_WEB_SDR_REFRESH_MS,
  WEB_SDR_DETAIL_LIMIT,
  useLivePagedList,
  useLiveRepeaters,
  useLiveSondes,
  useLiveAprs,
  useLiveTileVersion,
  useLiveWebSdrs,
  useSondeDetail,
} from './useLive'

const mapFlyTo = vi.hoisted(() => vi.fn())

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      _props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: typeof mapFlyTo }>,
    ) {
      React.useImperativeHandle(ref, () => ({ flyTo: mapFlyTo }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

function LocationProbe() {
  const location = useLocation()

  return (
    <div data-testid="location-probe">
      {location.pathname + location.search}
    </div>
  )
}

function currentSearch(): string {
  const text = screen.getByTestId('location-probe').textContent ?? ''
  const index = text.indexOf('?')
  return index === -1 ? '' : text.slice(index)
}

function LivePopoverHarness() {
  const [selection, setSelection] = useState<LiveSelection | null>(null)

  return (
    <div>
      <button
        type="button"
        onClick={() => setSelection({ kind: 'repeater', id: 'repeater-1' })}
      >
        Pierwszy
      </button>
      <button
        type="button"
        onClick={() => setSelection({ kind: 'repeater', id: 'repeater-2' })}
      >
        Drugi
      </button>
      {selection ? (
        <LiveDetailPopover
          selection={selection}
          onClose={() => setSelection(null)}
        />
      ) : null}
    </div>
  )
}

const requests: URL[] = []

server.events.on('request:start', ({ request }) => {
  requests.push(new URL(request.url))
})

const repeater: LiveRepeaterSummary = {
  id: 'repeater-1',
  source_type: 'BRANDMEISTER',
  source_id: '260101',
  callsign: 'SP1ABC',
  name: 'Warszawa',
  repeater_kind: 'REPEATER',
  location: { lat: 52.2297, lon: 21.0122 },
  location_name: 'Warszawa',
  freq_tx_hz: 439_000_000,
  freq_rx_hz: 431_000_000,
  color_code: 1,
  ctcss_tenths_hz: null,
  mode: 'DMR',
  status: 'ONLINE',
  last_seen_at: '2026-11-01T12:00:00Z',
  updated_at: '2026-11-01T12:00:00Z',
}

const sonde: LiveSondeSummary = {
  serial: 'S1234567',
  sonde_type: 'RS41',
  manufacturer: 'Vaisala',
  frequency_hz: 402_500_000,
  status: 'ACTIVE',
  latest_position: { lat: 52.1, lon: 20.9 },
  latest_alt_m: 12_500,
  latest_vel_v_mps: 4.8,
  latest_vel_h_mps: 12.3,
  latest_heading_deg: 270,
  last_seen_at: '2026-11-01T12:00:00Z',
}

const sondeDetail: LiveSondeDetail = {
  ...sonde,
  positions: [
    {
      observed_at: '2026-11-01T12:00:00Z',
      location: { lat: 52.1, lon: 20.9 },
      alt_m: 12_500,
      vel_v_mps: 4.8,
      vel_h_mps: 12.3,
      heading_deg: 270,
      temperature_c: -45.2,
      humidity_pct: 12,
      pressure_hpa: 180,
      snr_db: 8.5,
    },
  ],
}

const webSdr: WebSdrSummary = {
  id: 'web-sdr-1',
  name: 'WebSDR Warszawa',
  url: 'https://websdr.example.com',
  location: { lat: 52.2, lon: 21.0 },
  location_name: 'Warszawa',
  bands: '80m,40m',
  bands_hz: [[3_500_000, 4_000_000]],
  sdr_type: 'WEBSDR',
  status: 'ONLINE',
  users: 3,
  users_max: 20,
  ext_api: 0,
  last_checked_at: '2026-11-01T12:00:00Z',
  last_online_at: '2026-11-01T12:00:00Z',
  attribution: 'WebSDR / operator',
  stale: false,
}

const aprsStation: LiveAprsSummary = {
  callsign: 'SQ9IAB-13',
  base_callsign: 'SQ9IAB',
  ssid: '13',
  packet_type: 'WEATHER',
  position: { lat: 49.9815, lon: 20.072167 },
  altitude_m: null,
  speed_kmh: null,
  course_deg: null,
  symbol: { table: '/', code: '_' },
  comment: 'op. Rafal QRV SR9OA',
  weather: {
    wind_dir_deg: 0,
    wind_speed_kmh: 0,
    wind_gust_kmh: 0,
    temp_c: 0.56,
    rain_1h_mm: 0,
    rain_24h_mm: 0,
    humidity_pct: 85,
    pressure_hpa: 1051.1,
  },
  telemetry: null,
  last_seen_at: '2026-12-04T02:16:39Z',
  confidence: 'HIGH',
  attribution: 'APRS-IS / T2POLAND',
}

const meshNode: MeshNodeSummary = {
  id: 7,
  source: 'MESHTASTIC',
  node_id: '!010b5c24',
  node_id_native: '17521700',
  long_name: 'W7FED SANDIA',
  short_name: 'SAND',
  role: 'ROUTER',
  hardware: 'PORTDUINO',
  firmware: '2.7.26',
  region: 'US',
  modem_preset: 'LONG_FAST',
  radio_params: null,
  lat: 35.2059392,
  lon: -106.4566784,
  altitude_m: 3252,
  precision_bits: 13,
  battery_pct: null,
  voltage_v: null,
  snr: null,
  rssi: null,
  hops: null,
  last_seen_at: '2026-12-04T00:04:13Z',
  first_seen_at: '2026-12-04T02:10:00Z',
  confidence: 0.7,
  license: 'Public MQTT; no explicit data licence',
  attribution: 'Meshtastic MQTT via MeshMap.net',
}

const aprsDetail: LiveAprsDetail = {
  ...aprsStation,
  observed_at: '2026-12-04T02:16:00Z',
  first_seen_at: '2026-12-04T01:00:00Z',
  packet_count: 42,
  license: 'AMATEUR_RADIO_PUBLIC',
  telemetry: {
    format: 'TNC2',
    sequence: '012',
    analog: [75, 4, 0, 0, 100],
    digital: '00111110',
  },
}

const repeaterDetail: LiveRepeaterDetail = {
  ...repeater,
  description: 'Przemiennik testowy',
  website: 'https://repeater.example.com',
  first_seen_at: '2026-10-01T12:00:00Z',
  last_changed_at: '2026-10-30T12:00:00Z',
}

const sondeDetailWithTrack: LiveSondeDetail = {
  ...sonde,
  positions: [
    ...sondeDetail.positions,
    {
      observed_at: '2026-11-01T12:05:00Z',
      location: { lat: 52.12, lon: 20.92 },
      alt_m: 12_800,
      vel_v_mps: 4.9,
      vel_h_mps: 12.4,
      heading_deg: 271,
      temperature_c: -45.5,
      humidity_pct: 11,
      pressure_hpa: 178,
      snr_db: 8.2,
    },
  ],
}

function installLiveHandlers() {
  server.use(
    http.get('/api/v1/live/repeaters/:id', () =>
      HttpResponse.json(repeaterDetail),
    ),
    http.get('/api/v1/live/sondes/:serial', () =>
      HttpResponse.json(sondeDetailWithTrack),
    ),
    http.get('/api/v1/live/aprs/:callsign', () =>
      HttpResponse.json(aprsDetail),
    ),
    http.get('/api/v1/live/repeaters', () =>
      HttpResponse.json({
        items: [repeater],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/v1/live/sondes', () =>
      HttpResponse.json({
        items: [sonde],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/v1/live/aprs', () =>
      HttpResponse.json({
        items: [aprsStation],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/v1/live/web-sdrs', () =>
      HttpResponse.json({
        items: [webSdr],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/v1/live/mesh-nodes', () =>
      HttpResponse.json({
        items: [meshNode],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
  )
}

function createWrapper() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  })

  return function Wrapper({ children }: { children: ReactNode }) {
    return (
      <QueryClientProvider client={queryClient}>
        {children}
      </QueryClientProvider>
    )
  }
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  resetRenderedMapUi()
  registerMapHandle(null)
  mapFlyTo.mockClear()
})

describe('live list hooks', () => {
  it('loads live repeaters with the current bbox', async () => {
    server.use(
      http.get('/api/v1/live/repeaters', () =>
        HttpResponse.json({
          items: [repeater],
          total: 1,
          limit: 50,
          offset: 0,
        }),
      ),
    )

    const { result } = renderHook(
      () => useLiveRepeaters({ bbox: '14,49,24,55' }),
      { wrapper: createWrapper() },
    )

    await waitFor(() => expect(result.current.data?.items).toHaveLength(1))

    expect(requests[0]?.pathname).toBe('/api/v1/live/repeaters')
    expect(requests[0]?.searchParams.get('bbox')).toBe('14,49,24,55')
  })

  it('loads live sondes', async () => {
    server.use(
      http.get('/api/v1/live/sondes', () =>
        HttpResponse.json({
          items: [sonde],
          total: 1,
          limit: 50,
          offset: 0,
        }),
      ),
    )

    const { result } = renderHook(() => useLiveSondes({ status: 'ACTIVE' }), {
      wrapper: createWrapper(),
    })

    await waitFor(() => expect(result.current.data?.items).toHaveLength(1))

    expect(requests[0]?.pathname).toBe('/api/v1/live/sondes')
    expect(requests[0]?.searchParams.get('status')).toBe('ACTIVE')
  })

  it('loads live APRS stations with the packet type filter', async () => {
    server.use(
      http.get('/api/v1/live/aprs', () =>
        HttpResponse.json({
          items: [aprsStation],
          total: 1,
          limit: 50,
          offset: 0,
        }),
      ),
    )

    const { result } = renderHook(
      () => useLiveAprs({ packet_type: 'WEATHER', since: 24 }),
      { wrapper: createWrapper() },
    )

    await waitFor(() => expect(result.current.data?.items).toHaveLength(1))
    expect(requests[0]?.pathname).toBe('/api/v1/live/aprs')
    expect(requests[0]?.searchParams.get('packet_type')).toBe('WEATHER')
    expect(requests[0]?.searchParams.get('since')).toBe('24')
  })

  it('loads live WebSDR receivers', async () => {
    server.use(
      http.get('/api/v1/live/web-sdrs', () =>
        HttpResponse.json({
          items: [webSdr],
          total: 1,
          limit: 50,
          offset: 0,
        }),
      ),
    )

    const { result } = renderHook(() => useLiveWebSdrs({}), {
      wrapper: createWrapper(),
    })

    await waitFor(() => expect(result.current.data?.items).toHaveLength(1))

    expect(requests[0]?.pathname).toBe('/api/v1/live/web-sdrs')
  })
})

describe('useSondeDetail', () => {
  it('loads a sonde track for the requested window', async () => {
    server.use(
      http.get('/api/v1/live/sondes/:serial', () =>
        HttpResponse.json(sondeDetail),
      ),
    )

    const { result } = renderHook(() => useSondeDetail('S1234567', 3), {
      wrapper: createWrapper(),
    })

    await waitFor(() =>
      expect(result.current.data?.positions).toHaveLength(1),
    )

    expect(requests[0]?.pathname).toBe('/api/v1/live/sondes/S1234567')
    expect(requests[0]?.searchParams.get('hours')).toBe('3')
  })

  it('does not fetch without a serial', () => {
    const { result } = renderHook(() => useSondeDetail(null, 2), {
      wrapper: createWrapper(),
    })

    expect(result.current.data).toBeUndefined()
    expect(requests).toHaveLength(0)
  })
})

describe('useLiveTileVersion', () => {
  it('increments every refresh interval and stops after unmount', () => {
    vi.useFakeTimers()

    try {
      const { result, unmount } = renderHook(() => useLiveTileVersion())

      expect(LIVE_TILE_REFRESH_MS).toBe(30_000)

      const initial = result.current
      act(() => {
        vi.advanceTimersByTime(LIVE_TILE_REFRESH_MS)
      })

      expect(result.current).toBe(initial + 1)

      unmount()
      act(() => {
        vi.advanceTimersByTime(LIVE_TILE_REFRESH_MS)
      })

      expect(result.current).toBe(initial + 1)
    } finally {
      vi.useRealTimers()
    }
  })
})

async function expectRefetchInterval(
  useHook: () => unknown,
  delay: number,
): Promise<void> {
  const setIntervalSpy = vi.spyOn(window, 'setInterval')
  const clearIntervalSpy = vi.spyOn(window, 'clearInterval')

  try {
    const { unmount } = renderHook(useHook, { wrapper: createWrapper() })

    await waitFor(() => {
      expect(
        setIntervalSpy.mock.calls.some(([, interval]) => interval === delay),
      ).toBe(true)
    })

    const index = setIntervalSpy.mock.calls.findIndex(
      ([, interval]) => interval === delay,
    )
    const intervalId = setIntervalSpy.mock.results[index]?.value

    unmount()

    await waitFor(() => {
      expect(clearIntervalSpy).toHaveBeenCalledWith(intervalId)
    })
  } finally {
    vi.restoreAllMocks()
  }
}

describe('live list refetch intervals', () => {
  it('polls repeaters every minute and clears the timer on unmount', async () => {
    installLiveHandlers()

    expect(LIVE_REPEATER_REFRESH_MS).toBe(60_000)
    await expectRefetchInterval(
      () => useLiveRepeaters({}),
      LIVE_REPEATER_REFRESH_MS,
    )
  })

  it('polls sondes every 15 seconds and clears the timer on unmount', async () => {
    installLiveHandlers()

    expect(LIVE_SONDE_REFRESH_MS).toBe(15_000)
    await expectRefetchInterval(
      () => useLiveSondes({ status: 'ACTIVE' }),
      LIVE_SONDE_REFRESH_MS,
    )
  })

  it('polls WebSDR receivers every minute and clears the timer on unmount', async () => {
    installLiveHandlers()

    expect(LIVE_WEB_SDR_REFRESH_MS).toBe(60_000)
    await expectRefetchInterval(
      () => useLiveWebSdrs({}),
      LIVE_WEB_SDR_REFRESH_MS,
    )
  })
})

describe('useLivePagedList', () => {
  it('deduplicates rows that shift between accumulated pages', async () => {
    type Row = { id: string }
    const page = (items: Row[], offset: number) => ({
      items,
      total: 3,
      limit: 2,
      offset,
    })

    const { result, rerender } = renderHook(
      ({ data }: { data: ReturnType<typeof page> }) =>
        useLivePagedList(data, false, 'live', (row) => row.id),
      { initialProps: { data: page([{ id: 'a' }, { id: 'b' }], 0) } },
    )

    expect(result.current.items.map((row) => row.id)).toEqual(['a', 'b'])

    rerender({ data: page([{ id: 'b' }, { id: 'c' }], 2) })

    await waitFor(() => {
      expect(result.current.items.map((row) => row.id)).toEqual([
        'a',
        'b',
        'c',
      ])
    })
  })

  it('reports no more pages once every offset row has been fetched', async () => {
    type Row = { id: string }
    const page = (items: Row[], offset: number) => ({
      items,
      total: 4,
      limit: 2,
      offset,
    })

    const { result, rerender } = renderHook(
      ({ data }: { data: ReturnType<typeof page> }) =>
        useLivePagedList(data, false, 'live', (row) => row.id),
      { initialProps: { data: page([{ id: 'a' }, { id: 'b' }], 0) } },
    )

    expect(result.current.hasMore).toBe(true)

    rerender({ data: page([{ id: 'b' }, { id: 'c' }], 2) })

    await waitFor(() => {
      expect(result.current.items.map((row) => row.id)).toEqual([
        'a',
        'b',
        'c',
      ])
    })
    // The raw accumulated count reached the total even though dedupe kept
    // fewer unique rows, so another offset page cannot exist.
    expect(result.current.hasMore).toBe(false)
  })

  it('reports another page while the raw accumulated count is below total', async () => {
    type Row = { id: string }
    const page = (items: Row[], offset: number) => ({
      items,
      total: 5,
      limit: 2,
      offset,
    })

    const { result, rerender } = renderHook(
      ({ data }: { data: ReturnType<typeof page> }) =>
        useLivePagedList(data, false, 'live', (row) => row.id),
      { initialProps: { data: page([{ id: 'a' }, { id: 'b' }], 0) } },
    )

    rerender({ data: page([{ id: 'b' }, { id: 'c' }], 2) })

    await waitFor(() => {
      expect(result.current.items.map((row) => row.id)).toEqual([
        'a',
        'b',
        'c',
      ])
    })
    expect(result.current.hasMore).toBe(true)
  })
})

describe('LiveListStatus', () => {
  it('keeps the count during a background refresh', () => {
    renderWithProviders(
      <LiveListStatus
        total={12}
        isPending={false}
        isFetching
        hasBbox={false}
      />,
    )

    expect(screen.getByText('Znaleziono: 12')).toBeInTheDocument()
    expect(screen.queryByText('Ładowanie…')).not.toBeInTheDocument()
    expect(
      screen.getByRole('status', { name: 'Odświeżanie listy' }),
    ).toBeInTheDocument()
  })
})

describe('LivePanel', () => {
  it('adds the Live tab to the side panel and lists repeaters', async () => {
    installLiveHandlers()
    seedRenderedMapUi({ panel: 'live' })

    renderWithProviders(<AnalysisPanel open onOpenChange={() => {}} />)

    expect(screen.getByRole('tab', { name: 'Live' })).toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Przemienniki' }),
    ).toBeChecked()
    expect(screen.getByRole('radiogroup', { name: 'Sekcje live' })).toHaveClass(
      'flex-wrap',
      'max-w-full',
    )
    expect(await screen.findByText('SP1ABC')).toBeInTheDocument()
  })

  it('switches to the section that owns the current selection', async () => {
    installLiveHandlers()
    seedRenderedMapUi({
      liveSelection: { kind: 'sonde', serial: 'S1234567' },
    })

    renderWithProviders(<LivePanel />)

    expect(screen.getByRole('radio', { name: 'Sondy' })).toBeChecked()
    expect(await screen.findByText('S1234567')).toBeInTheDocument()
  })

  it('queries the current map bbox with a 50 item page', async () => {
    installLiveHandlers()
    seedRenderedMapUi({
      mapView: { lat: 52, lon: 19, zoom: 6, bbox: '14,49,24,55' },
    })

    renderWithProviders(<LivePanel />)

    await screen.findByText('SP1ABC')

    const request = requests.find(
      (url) => url.pathname === '/api/v1/live/repeaters',
    )
    expect(request?.searchParams.get('bbox')).toBe('14,49,24,55')
    expect(request?.searchParams.get('limit')).toBe('50')
  })

  it('resets the page offset before a bbox change issues a request', async () => {
    server.use(
      http.get('/api/v1/live/repeaters', ({ request }) => {
        const url = new URL(request.url)
        const offset = Number(url.searchParams.get('offset') ?? '0')

        return HttpResponse.json({
          items: [
            offset === 0
              ? repeater
              : {
                  ...repeater,
                  id: 'repeater-2',
                  source_id: '260102',
                  callsign: 'SP2DEF',
                  name: 'Kraków',
                },
          ],
          total: 100,
          limit: 50,
          offset,
        })
      }),
    )
    seedRenderedMapUi({
      mapView: {
        ...createDefaultMapUiState().mapView,
        bbox: '14,49,24,55',
      },
    })
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    await screen.findByText('SP1ABC')
    await user.click(screen.getByRole('button', { name: 'Wczytaj więcej' }))

    await waitFor(() => {
      expect(
        requests.some(
          (url) =>
            url.pathname === '/api/v1/live/repeaters' &&
            url.searchParams.get('bbox') === '14,49,24,55' &&
            url.searchParams.get('offset') === '50',
        ),
      ).toBe(true)
    })

    act(() => {
      getRenderedMapUi().setMapView({
        ...getRenderedMapUi().mapView,
        bbox: '15,50,23,54',
      })
    })

    await waitFor(() => {
      expect(
        requests.some(
          (url) =>
            url.pathname === '/api/v1/live/repeaters' &&
            url.searchParams.get('bbox') === '15,50,23,54' &&
            url.searchParams.get('offset') === '0',
        ),
      ).toBe(true)
    })
    expect(
      requests.some(
        (url) =>
          url.pathname === '/api/v1/live/repeaters' &&
          url.searchParams.get('bbox') === '15,50,23,54' &&
          url.searchParams.get('offset') === '50',
      ),
    ).toBe(false)

    const firstBboxSecondPage = requests.filter(
      (url) =>
        url.pathname === '/api/v1/live/repeaters' &&
        url.searchParams.get('bbox') === '14,49,24,55' &&
        url.searchParams.get('offset') === '50',
    ).length

    act(() => {
      getRenderedMapUi().setMapView({
        ...getRenderedMapUi().mapView,
        bbox: '14,49,24,55',
      })
    })

    await waitFor(() => {
      expect(
        requests.filter(
          (url) =>
            url.pathname === '/api/v1/live/repeaters' &&
            url.searchParams.get('bbox') === '14,49,24,55' &&
            url.searchParams.get('offset') === '0',
        ).length,
      ).toBeGreaterThanOrEqual(2)
    })
    // Returning to an earlier bbox must not resurrect its old page offset.
    expect(
      requests.filter(
        (url) =>
          url.pathname === '/api/v1/live/repeaters' &&
          url.searchParams.get('bbox') === '14,49,24,55' &&
          url.searchParams.get('offset') === '50',
      ),
    ).toHaveLength(firstBboxSecondPage)
  })

  it('does not restart the search debounce when the bbox changes', async () => {
    server.use(
      http.get('/api/v1/live/repeaters', ({ request }) => {
        const offset = Number(
          new URL(request.url).searchParams.get('offset') ?? '0',
        )

        return HttpResponse.json({
          items: [repeater],
          total: 1,
          limit: 50,
          offset,
        })
      }),
    )
    seedRenderedMapUi({
      mapView: {
        ...createDefaultMapUiState().mapView,
        bbox: '14,49,24,55',
      },
    })

    renderWithProviders(<LivePanel />)

    await screen.findByText('SP1ABC')

    vi.useFakeTimers()
    try {
      fireEvent.change(
        screen.getByRole('searchbox', { name: 'Szukaj przemienników' }),
        { target: { value: 'abc' } },
      )
      await act(async () => {
        await vi.advanceTimersByTimeAsync(100)
      })

      // A bbox change recomputes the filter key and the paged offset. The
      // search timer must keep running from the original keystroke.
      act(() => {
        getRenderedMapUi().setMapView({
          ...getRenderedMapUi().mapView,
          bbox: '15,50,23,54',
        })
      })

      await act(async () => {
        await vi.advanceTimersByTimeAsync(150)
      })
      // Let the debounced state update and the query it schedules flush before
      // restoring real timers; the debounce itself ended at 250 ms.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(0)
      })
    } finally {
      vi.useRealTimers()
    }

    await waitFor(() => {
      expect(
        requests.some(
          (url) =>
            url.pathname === '/api/v1/live/repeaters' &&
            url.searchParams.get('q') === 'abc' &&
            url.searchParams.get('offset') === '0',
        ),
      ).toBe(true)
    })
  })

  it('debounces APRS and mesh search queries', async () => {
    installLiveHandlers()
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)
    await screen.findByText('SP1ABC')

    await user.click(screen.getByRole('radio', { name: 'APRS' }))
    await screen.findByText('SQ9IAB-13')
    requests.length = 0

    fireEvent.change(
      screen.getByRole('searchbox', { name: 'Szukaj stacji APRS' }),
      { target: { value: 'SQ9' } },
    )
    expect(
      requests.some(
        (url) =>
          url.pathname === '/api/v1/live/aprs' &&
          url.searchParams.get('q') === 'SQ9',
      ),
    ).toBe(false)
    await waitFor(
      () => {
        expect(
          requests.some(
            (url) =>
              url.pathname === '/api/v1/live/aprs' &&
              url.searchParams.get('q') === 'SQ9',
          ),
        ).toBe(true)
      },
      { timeout: 1500 },
    )

    await user.click(screen.getByRole('radio', { name: 'Mesh' }))
    await screen.findByText('W7FED SANDIA')
    requests.length = 0

    fireEvent.change(
      screen.getByRole('searchbox', { name: 'Szukaj węzłów mesh' }),
      { target: { value: 'W7FED' } },
    )
    expect(
      requests.some(
        (url) =>
          url.pathname === '/api/v1/live/mesh-nodes' &&
          url.searchParams.get('q') === 'W7FED',
      ),
    ).toBe(false)
    await waitFor(
      () => {
        expect(
          requests.some(
            (url) =>
              url.pathname === '/api/v1/live/mesh-nodes' &&
              url.searchParams.get('q') === 'W7FED',
          ),
        ).toBe(true)
      },
      { timeout: 1500 },
    )
  })

  it('hides Wczytaj więcej when a duplicate second page reaches total', async () => {
    const firstPage = Array.from({ length: 50 }, (_, index) => ({
      ...repeater,
      id: `repeater-${index}`,
      callsign: `SP${index}ABC`,
    }))

    server.use(
      http.get('/api/v1/live/repeaters', ({ request }) => {
        const offset = Number(
          new URL(request.url).searchParams.get('offset') ?? '0',
        )

        return HttpResponse.json({
          // The second page is a shifted duplicate: the deduped list still has
          // 50 rows while the raw accumulated count reaches the total.
          items: offset === 0 ? firstPage : [firstPage[49]],
          total: 51,
          limit: 50,
          offset,
        })
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    expect(await screen.findByText('SP0ABC')).toBeInTheDocument()
    const more = screen.getByRole('button', { name: 'Wczytaj więcej' })

    await user.click(more)

    await waitFor(() => {
      expect(
        requests.some(
          (url) =>
            url.pathname === '/api/v1/live/repeaters' &&
            url.searchParams.get('offset') === '50',
        ),
      ).toBe(true)
    })

    await waitFor(() => {
      expect(
        screen.queryByRole('button', { name: 'Wczytaj więcej' }),
      ).not.toBeInTheDocument()
    })
  })

  it('selects a repeater, flies to it, and opens its detail', async () => {
    installLiveHandlers()
    const user = userEvent.setup()
    const flyTo = vi.fn()
    registerMapHandle({ flyTo })

    renderWithProviders(<LivePanel />)

    await user.click(await screen.findByRole('button', { name: /SP1ABC/ }))

    expect(getRenderedMapUi().liveSelection).toEqual({
      kind: 'repeater',
      id: 'repeater-1',
    })
    expect(flyTo).toHaveBeenCalledWith({ lat: 52.2297, lon: 21.0122 }, 12)
  })

  it('opens the map popover after selecting a live list item', async () => {
    installLiveHandlers()
    const user = userEvent.setup()

    renderWithProviders(<MapPage />, { route: '/map?panel=live' })

    await user.click(await screen.findByRole('button', { name: /SP1ABC/ }))

    const popover = await screen.findByTestId('live-detail-popover')
    expect(within(popover).getByText('SP1ABC')).toBeInTheDocument()
    expect(
      within(popover).getByText('Przemiennik testowy'),
    ).toBeInTheDocument()
  })

  it('uses the export menu for the current repeater filters without as_of', async () => {
    installLiveHandlers()
    let exportRequest: URL | null = null
    let acceptHeader: string | null = null
    server.use(
      http.get('/api/v1/export/repeaters', ({ request }) => {
        exportRequest = new URL(request.url)
        acceptHeader = request.headers.get('accept')
        return new HttpResponse('{"type":"FeatureCollection","features":[]}', {
          headers: {
            'content-type': 'application/geo+json',
            'content-disposition':
              'attachment; filename="rf-repeaters-20261214.geojson"',
          },
        })
      }),
    )
    seedRenderedMapUi({
      mapView: { lat: 52, lon: 19, zoom: 6, bbox: '14,49,24,55' },
    })
    const originalCreateObjectUrl = Object.getOwnPropertyDescriptor(
      URL,
      'createObjectURL',
    )
    const originalRevokeObjectUrl = Object.getOwnPropertyDescriptor(
      URL,
      'revokeObjectURL',
    )
    Object.defineProperty(URL, 'createObjectURL', {
      configurable: true,
      writable: true,
      value: vi.fn(() => 'blob:export'),
    })
    Object.defineProperty(URL, 'revokeObjectURL', {
      configurable: true,
      writable: true,
      value: vi.fn(),
    })
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {})

    try {
      const user = userEvent.setup()
      renderWithProviders(<LivePanel />)

      await screen.findByText('SP1ABC')
      await user.click(
        screen.getByRole('combobox', { name: 'Źródło przemiennika' }),
      )
      await user.click(
        await screen.findByRole('option', { name: 'BrandMeister' }),
      )
      await user.click(
        screen.getByRole('combobox', { name: 'Status przemiennika' }),
      )
      await user.click(await screen.findByRole('option', { name: 'Online' }))
      await user.type(
        screen.getByRole('searchbox', { name: 'Szukaj przemienników' }),
        'SP1',
      )
      await waitFor(
        () => {
          expect(
            requests.some(
              (url) =>
                url.pathname === '/api/v1/live/repeaters' &&
                url.searchParams.get('q') === 'SP1',
            ),
          ).toBe(true)
        },
        { timeout: 1500 },
      )

      await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
      await user.click(await screen.findByRole('menuitem', { name: 'GeoJSON' }))

      await waitFor(() => {
        expect(exportRequest).not.toBeNull()
      })
      expect(exportRequest!.pathname).toBe('/api/v1/export/repeaters')
      expect(acceptHeader).toBe('application/geo+json')
      const params = exportRequest!.searchParams
      expect(params.get('format')).toBe('geojson')
      expect(params.get('q')).toBe('SP1')
      expect(params.get('source_type')).toBe('BRANDMEISTER')
      expect(params.get('status')).toBe('ONLINE')
      expect(params.get('bbox')).toBe('14,49,24,55')
      expect(params.has('as_of')).toBe(false)
      expect(clickSpy).toHaveBeenCalled()
    } finally {
      clickSpy.mockRestore()
      if (originalCreateObjectUrl) {
        Object.defineProperty(URL, 'createObjectURL', originalCreateObjectUrl)
      } else {
        Reflect.deleteProperty(URL, 'createObjectURL')
      }
      if (originalRevokeObjectUrl) {
        Object.defineProperty(URL, 'revokeObjectURL', originalRevokeObjectUrl)
      } else {
        Reflect.deleteProperty(URL, 'revokeObjectURL')
      }
    }
  })

  it('closes the mobile sheet after selecting a live item', async () => {
    installLiveHandlers()
    seedRenderedMapUi({ panelOpen: true })
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    await user.click(await screen.findByRole('button', { name: /SP1ABC/ }))

    expect(getRenderedMapUi().panelOpen).toBe(false)
    expect(getRenderedMapUi().liveSelection).toEqual({
      kind: 'repeater',
      id: 'repeater-1',
    })
  })

  it('closes a controlled analysis panel before selecting a live item', async () => {
    installLiveHandlers()
    seedRenderedMapUi({ panel: 'live' })
    const onOpenChange = vi.fn()
    const user = userEvent.setup()

    renderWithProviders(
      <AnalysisPanel open onOpenChange={onOpenChange} />,
    )

    await user.click(await screen.findByRole('button', { name: /SP1ABC/ }))

    expect(onOpenChange).toHaveBeenCalledWith(false)
    expect(getRenderedMapUi().liveSelection).toEqual({
      kind: 'repeater',
      id: 'repeater-1',
    })
  })

  it('lists sondes and WebSDR receivers in their sections', async () => {
    installLiveHandlers()
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    await screen.findByText('SP1ABC')

    await user.click(screen.getByRole('radio', { name: 'Sondy' }))
    expect(await screen.findByText('S1234567')).toBeInTheDocument()
    expect(screen.getByText('402,500 MHz')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'APRS' }))
    expect(await screen.findByText('SQ9IAB-13')).toBeInTheDocument()
    expect(screen.getByText('op. Rafal QRV SR9OA')).toBeInTheDocument()
    expect(screen.getByText('Pogoda')).toBeInTheDocument()
    expect(screen.getByText('Wysoka')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Mesh' }))
    expect(await screen.findByText('W7FED SANDIA')).toBeInTheDocument()
    expect(screen.getByText(/!010b5c24/)).toBeInTheDocument()
    expect(screen.getByText('Router')).toBeInTheDocument()
    expect(screen.getByText(/Meshtastic MQTT via MeshMap.net/)).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'WebSDR' }))
    expect(await screen.findByText('WebSDR Warszawa')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Otwórz' })).toHaveAttribute(
      'href',
      'https://websdr.example.com',
    )
  })

  it('shows the designed empty copy for each section', async () => {
    const emptyPage = () =>
      HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 })
    server.use(
      http.get('/api/v1/live/repeaters', emptyPage),
      http.get('/api/v1/live/sondes', emptyPage),
      http.get('/api/v1/live/aprs', emptyPage),
      http.get('/api/v1/live/web-sdrs', emptyPage),
    )
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    expect(
      await screen.findByText('Brak przemienników w tym obszarze.'),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Sondy' }))
    expect(await screen.findByText('Brak aktywnych sond.')).toBeInTheDocument()

    await user.click(
      screen.getByRole('combobox', { name: 'Status sondy' }),
    )
    await user.click(
      await screen.findByRole('option', { name: 'Wylądowana' }),
    )
    await waitFor(() => {
      expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    })
    expect(
      await screen.findByText('Brak wylądowanych sond.'),
    ).toBeInTheDocument()

    await user.click(
      screen.getByRole('combobox', { name: 'Status sondy' }),
    )
    await user.click(await screen.findByRole('option', { name: 'Wszystkie' }))
    await waitFor(() => {
      expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    })
    expect(await screen.findByText('Brak sond.')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'APRS' }))
    expect(await screen.findByText('Brak stacji APRS.')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'WebSDR' }))
    expect(
      await screen.findByText('Brak skonfigurowanych odbiorników WebSDR.'),
    ).toBeInTheDocument()
  })

  it('hides live data in historical mode and returns to now', async () => {
    installLiveHandlers()
    seedRenderedMapUi({ asOf: '2026-09-30' })
    const user = userEvent.setup()

    renderWithProviders(<LivePanel />)

    expect(
      screen.getByText('Dane live są dostępne tylko dla teraz.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('radio', { name: 'Przemienniki' }),
    ).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Wróć do teraz' }))

    expect(getRenderedMapUi().asOf).toBeNull()
    expect(getRenderedMapUi().liveSelection).toBeNull()
    expect(await screen.findByText('SP1ABC')).toBeInTheDocument()
  })
})

function expectCoarseLink(link: HTMLElement) {
  expect(link).toHaveClass(
    'pointer-coarse:inline-flex',
    'pointer-coarse:min-h-11',
    'pointer-coarse:min-w-11',
    'pointer-coarse:items-center',
    'max-w-full',
  )
}

describe('LiveDetailPopover', () => {
  it('shows repeater detail fields and BrandMeister attribution', async () => {
    installLiveHandlers()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByText('SP1ABC')).toBeInTheDocument()
    expect(screen.getByText('Przemiennik testowy')).toBeInTheDocument()
    expect(screen.getByText(/439,000 MHz/)).toBeInTheDocument()
    const attribution = screen.getByRole('link', { name: 'BrandMeister' })
    expect(attribution).toHaveAttribute(
      'href',
      'https://brandmeister.network',
    )
    expectCoarseLink(attribution)
    expect(attribution).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
    const website = screen.getByRole('link', {
      name: 'https://repeater.example.com',
    })
    expect(website).toHaveAttribute(
      'href',
      'https://repeater.example.com',
    )
    expectCoarseLink(website)
    expect(website).toHaveClass('break-all')
    for (const link of screen.getAllByRole('link')) {
      expectCoarseLink(link)
    }
  })

  it('attributes FM Poland repeaters to FM Poland', async () => {
    server.use(
      http.get('/api/v1/live/repeaters/:id', () =>
        HttpResponse.json({ ...repeaterDetail, source_type: 'FM_POLAND' }),
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByRole('link', { name: 'FM Poland' })).toHaveAttribute(
      'href',
      'https://fm-poland.pl',
    )
    expect(
      screen.queryByRole('link', { name: 'BrandMeister' }),
    ).not.toBeInTheDocument()
  })

  it('shows the sonde track and SondeHub attribution', async () => {
    installLiveHandlers()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'sonde', serial: 'S1234567' }}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByText(/Punkty trasy: 2/)).toBeInTheDocument()
    expect(screen.getByText('S1234567')).toBeInTheDocument()
    expect(screen.getByText(/CC BY-SA 2.0/)).toBeInTheDocument()
    const attribution = screen.getByRole('link', { name: 'SondeHub' })
    expect(attribution).toHaveAttribute('href', 'https://sondehub.org')
    expectCoarseLink(attribution)
    expect(attribution).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
  })

  it('shows APRS weather, telemetry, and attribution', async () => {
    installLiveHandlers()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'aprs', callsign: 'SQ9IAB-13' }}
        onClose={vi.fn()}
      />,
    )

    expect((await screen.findAllByText('Pogoda')).length).toBeGreaterThan(0)
    expect(screen.getByText('SQ9IAB-13')).toBeInTheDocument()
    expect(screen.getByText('op. Rafal QRV SR9OA')).toBeInTheDocument()
    expect(screen.getByText('0.6 °C')).toBeInTheDocument()
    expect(screen.getByText('Telemetria')).toBeInTheDocument()
    expect(screen.getByText(/Kanały: 75/)).toBeInTheDocument()
    const aprsAttribution = screen.getByRole('link', {
      name: 'APRS-IS / T2POLAND',
    })
    expect(aprsAttribution).toBeInTheDocument()
    expectCoarseLink(aprsAttribution)
    expect(aprsAttribution).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
    expect(
      screen.getByText('Amateur radio public data / APRS-IS'),
    ).toBeInTheDocument()
    const aprsFiLink = screen.getByRole('link', {
      name: 'Zobacz w aprs.fi',
    })
    expect(aprsFiLink).toHaveAttribute(
      'href',
      `https://aprs.fi/#!call=a%2F${encodeURIComponent('SQ9IAB-13')}`,
    )
    expectCoarseLink(aprsFiLink)
    expect(aprsFiLink).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
    for (const link of screen.getAllByRole('link')) {
      expectCoarseLink(link)
    }
  })

  it('wraps long source URLs and attribution labels in the popover', async () => {
    const longUrl = `https://repeater.example.com/${'segment/'.repeat(30)}end`
    const longAttribution = `APRS-IS-${'verylongattribution'.repeat(12)}`
    server.use(
      http.get('/api/v1/live/repeaters/:id', () =>
        HttpResponse.json({ ...repeaterDetail, website: longUrl }),
      ),
      http.get('/api/v1/live/aprs/:callsign', () =>
        HttpResponse.json({ ...aprsDetail, attribution: longAttribution }),
      ),
    )

    const { unmount } = renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={vi.fn()}
      />,
    )

    const website = await screen.findByRole('link', { name: longUrl })
    expect(website).toHaveAttribute('href', longUrl)
    expectCoarseLink(website)
    expect(website).toHaveClass('break-all')
    unmount()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'aprs', callsign: 'SQ9IAB-13' }}
        onClose={vi.fn()}
      />,
    )

    const attribution = await screen.findByRole('link', {
      name: longAttribution,
    })
    expectCoarseLink(attribution)
    expect(attribution).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
  })

  it('links a WebSDR receiver and its operator', async () => {
    installLiveHandlers()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'websdr', id: 'web-sdr-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByText('WebSDR Warszawa')).toBeInTheDocument()
    const openReceiver = screen.getByRole('link', {
      name: 'Otwórz odbiornik',
    })
    expect(openReceiver).toHaveAttribute(
      'href',
      'https://websdr.example.com',
    )
    expectCoarseLink(openReceiver)
    expect(openReceiver).toHaveClass(
      'break-words',
      '[overflow-wrap:anywhere]',
    )
    const operator = screen.getByRole('link', {
      name: 'WebSDR / operator',
    })
    expect(operator).toHaveAttribute('href', 'https://websdr.example.com')
    expectCoarseLink(operator)
    for (const link of screen.getAllByRole('link')) {
      expectCoarseLink(link)
    }
    expect(screen.getByText('Odbiornik: WebSDR Warszawa')).toBeInTheDocument()
    expect(screen.getByText('Tylko web')).toBeInTheDocument()
    expect(screen.getByText('3 / 20')).toBeInTheDocument()
  })

  it('does not link a WebSDR receiver with a non-http URL', async () => {
    server.use(
      http.get('/api/v1/live/web-sdrs', () =>
        HttpResponse.json({
          items: [{ ...webSdr, url: 'javascript:alert(1)' }],
          total: 1,
          limit: 200,
          offset: 0,
        }),
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'websdr', id: 'web-sdr-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(await screen.findByText('WebSDR Warszawa')).toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'Otwórz odbiornik' }),
    ).not.toBeInTheDocument()
  })

  it('closes through the close button', async () => {
    installLiveHandlers()
    const onClose = vi.fn()
    const user = userEvent.setup()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={onClose}
      />,
    )

    await user.click(screen.getByRole('button', { name: 'Zamknij szczegóły' }))

    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('closes on Escape', async () => {
    installLiveHandlers()
    const onClose = vi.fn()
    const user = userEvent.setup()

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={onClose}
      />,
    )

    await screen.findByText('Przemiennik testowy')
    await user.keyboard('{Escape}')

    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('closes with the latest onClose after a rerender', async () => {
    installLiveHandlers()
    const firstOnClose = vi.fn()
    const secondOnClose = vi.fn()
    const user = userEvent.setup()

    const { rerender } = renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={firstOnClose}
      />,
    )

    await screen.findByText('Przemiennik testowy')

    rerender(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={secondOnClose}
      />,
    )

    await user.keyboard('{Escape}')

    expect(firstOnClose).not.toHaveBeenCalled()
    expect(secondOnClose).toHaveBeenCalledTimes(1)
  })

  it('restores focus to the most recent trigger', async () => {
    installLiveHandlers()
    const user = userEvent.setup()

    renderWithProviders(<LivePopoverHarness />)

    await user.click(screen.getByRole('button', { name: 'Pierwszy' }))
    await screen.findByText('Przemiennik testowy')

    await user.click(screen.getByRole('button', { name: 'Drugi' }))
    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: 'Zamknij szczegóły' }),
      ).toHaveFocus()
    })

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Drugi' })).toHaveFocus()
    })
  })

  it('renders an unknown repeater source without a fallback link', async () => {
    server.use(
      http.get('/api/v1/live/repeaters/:id', () =>
        HttpResponse.json({ ...repeaterDetail, source_type: 'LOCAL_LIST' }),
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(
      await screen.findByText('Lista lokalna (brak linku)'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('link', { name: 'FM Poland' }),
    ).not.toBeInTheDocument()
  })

  it('distinguishes a WebSDR outside a complete page from a failed request', async () => {
    server.use(
      http.get('/api/v1/live/web-sdrs', () =>
        HttpResponse.json({
          items: [webSdr],
          total: 1,
          limit: WEB_SDR_DETAIL_LIMIT,
          offset: 0,
        }),
      ),
    )

    const { unmount } = renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'websdr', id: 'missing-web-sdr' }}
        onClose={vi.fn()}
      />,
    )

    expect(
      await screen.findByText('Nie znaleziono odbiornika na liście.'),
    ).toBeInTheDocument()

    const request = requests.find(
      (url) => url.pathname === '/api/v1/live/web-sdrs',
    )
    expect(request?.searchParams.get('limit')).toBe(
      String(WEB_SDR_DETAIL_LIMIT),
    )

    unmount()

    server.use(
      http.get('/api/v1/live/web-sdrs', () =>
        HttpResponse.json({
          items: [],
          total: 500,
          limit: WEB_SDR_DETAIL_LIMIT,
          offset: 0,
        }),
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'websdr', id: 'later-page-web-sdr' }}
        onClose={vi.fn()}
      />,
    )

    expect(
      await screen.findByText(
        'Nie znaleziono odbiornika w bieżącej liście.',
      ),
    ).toBeInTheDocument()
  })

  it('reports a WebSDR lookup failure instead of not found', async () => {
    server.use(
      http.get(
        '/api/v1/live/web-sdrs',
        () => new HttpResponse(null, { status: 500 }),
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'websdr', id: 'web-sdr-1' }}
        onClose={vi.fn()}
      />,
    )

    expect(
      await screen.findByText('Nie udało się pobrać szczegółów.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('Nie znaleziono odbiornika na liście.'),
    ).not.toBeInTheDocument()
  })
})

describe('sondeTrackGeoJson', () => {
  it('builds a track line and the latest point', () => {
    const collection = sondeTrackGeoJson(
      sondeDetailWithTrack.positions,
      'S1234567',
    )

    expect(collection.features).toHaveLength(2)
    expect(collection.features[0]?.geometry).toEqual({
      type: 'LineString',
      coordinates: [
        [20.9, 52.1],
        [20.92, 52.12],
      ],
    })
    expect(collection.features[1]?.geometry).toEqual({
      type: 'Point',
      coordinates: [20.92, 52.12],
    })
  })

  it('draws only the halo point without a two-point track', () => {
    const single = sondeTrackGeoJson(sondeDetail.positions, 'S1234567')

    expect(single.features).toHaveLength(1)
    expect(single.features[0]?.geometry).toEqual({
      type: 'Point',
      coordinates: [20.9, 52.1],
    })
    expect(sondeTrackGeoJson(null, null).features).toEqual([])
  })
})

describe('parseLiveParam', () => {
  it('parses each supported live kind', () => {
    expect(parseLiveParam('repeater:rep-1')).toEqual({
      kind: 'repeater',
      id: 'rep-1',
    })
    expect(parseLiveParam('sonde:S1234567')).toEqual({
      kind: 'sonde',
      serial: 'S1234567',
    })
    expect(parseLiveParam('websdr:web-sdr-1')).toEqual({
      kind: 'websdr',
      id: 'web-sdr-1',
    })
  })

  it('ignores missing, malformed, and unknown values', () => {
    expect(parseLiveParam(null)).toBeNull()
    expect(parseLiveParam('')).toBeNull()
    expect(parseLiveParam('repeater')).toBeNull()
    expect(parseLiveParam('repeater:')).toBeNull()
    expect(parseLiveParam('unknown:value')).toBeNull()
    expect(parseLiveParam('repeater:a:b')).toBeNull()
    expect(parseLiveParam('   ')).toBeNull()
  })
})

describe('live deep links', () => {
  beforeEach(() => {
    installLiveHandlers()
  })

  it('opens the live panel and selects a repeater from ?live=', async () => {
    renderWithProviders(<App />, { route: '/map?live=repeater:repeater-1' })

    expect(
      await screen.findByRole('radio', { name: 'Przemienniki' }),
    ).toBeChecked()
    await waitFor(() => {
      expect(mapFlyTo).toHaveBeenCalledWith({ lat: 52.2297, lon: 21.0122 }, 12)
    })
    const popover = await screen.findByTestId('live-detail-popover')
    expect(within(popover).getByText('SP1ABC')).toBeInTheDocument()
  })

  it('selects a sonde and flies once its detail loads from ?live=sonde:', async () => {
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map?live=sonde:S1234567' },
    )

    expect(
      await screen.findByRole('radio', { name: 'Sondy' }),
    ).toBeChecked()
    await waitFor(() => {
      expect(mapFlyTo).toHaveBeenCalledWith({ lat: 52.1, lon: 20.9 }, 11)
    })
    expect(new URLSearchParams(currentSearch()).get('live')).toBe(
      'sonde:S1234567',
    )
    expect(await screen.findByTestId('live-detail-popover')).toBeInTheDocument()
  })

  it('selects a WebSDR receiver and flies from ?live=websdr:', async () => {
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map?live=websdr:web-sdr-1' },
    )

    expect(
      await screen.findByRole('radio', { name: 'WebSDR' }),
    ).toBeChecked()
    await waitFor(() => {
      expect(mapFlyTo).toHaveBeenCalledWith({ lat: 52.2, lon: 21.0 }, 11)
    })
    expect(await screen.findByTestId('live-detail-popover')).toBeInTheDocument()
  })

  it('flies to a deep-linked sonde once its track loads', async () => {
    renderWithProviders(<MapPage />, { route: '/map?live=sonde:S1234567' })

    await waitFor(() => {
      expect(mapFlyTo).toHaveBeenCalledWith({ lat: 52.1, lon: 20.9 }, 11)
    })
  })

  it('flies to a deep-linked WebSDR receiver once it loads', async () => {
    renderWithProviders(<MapPage />, { route: '/map?live=websdr:web-sdr-1' })

    await waitFor(() => {
      expect(mapFlyTo).toHaveBeenCalledWith({ lat: 52.2, lon: 21.0 }, 11)
    })
  })

  it('replaces ?station= with ?live= when a live item is selected', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map?station=station-1&panel=live' },
    )

    await user.click(await screen.findByRole('button', { name: /SP1ABC/ }))

    await waitFor(() => {
      const params = new URLSearchParams(currentSearch())
      expect(params.get('live')).toBe('repeater:repeater-1')
      expect(params.has('station')).toBe(false)
    })
  })

  it('does not fly to a superseded deep-link item', async () => {
    let requested = false
    let release = () => {}

    server.use(
      http.get('/api/v1/live/repeaters/repeater-1', async () => {
        requested = true
        await new Promise<void>((resolve) => {
          release = resolve
        })

        return HttpResponse.json(repeaterDetail)
      }),
    )

    const { router } = renderWithProviders(<App />, {
      route: '/map?live=repeater:repeater-1',
    })
    if (!router) {
      throw new Error('expected app router')
    }

    await waitFor(() => {
      expect(requested).toBe(true)
    })

    await act(async () => {
      await router.navigate('/map?live=repeater:repeater-2')
    })
    act(() => release())

    await waitFor(() => {
      expect(mapFlyTo).not.toHaveBeenCalled()
    })
  })

  it('ignores an invalid ?live= value and removes the param', async () => {
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map?live=unknown:value' },
    )

    await waitFor(() => {
      expect(currentSearch()).toBe('')
    })
    expect(
      screen.queryByTestId('live-detail-popover'),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('removes ?live= when the selection clears', async () => {
    renderWithProviders(
      <>
        <MapPage />
        <LocationProbe />
      </>,
      { route: '/map?live=repeater:repeater-1' },
    )

    const popover = await screen.findByTestId('live-detail-popover')
    fireEvent.click(
      within(popover).getByLabelText('Zamknij szczegóły'),
    )

    await waitFor(() => {
      expect(new URLSearchParams(currentSearch()).has('live')).toBe(false)
    })
  })
})

describe('LayerManager live layers', () => {
  it('mesh children are disabled until the parent toggle is on', async () => {
    const user = userEvent.setup()

    renderWithProviders(<LayerManager open onOpenChange={() => {}} />)

    const mesh = screen.getByRole('checkbox', { name: 'Mesh' })
    const meshtastic = screen.getByRole('checkbox', { name: 'Meshtastic' })
    const meshcore = screen.getByRole('checkbox', { name: 'MeshCore' })

    expect(mesh).not.toBeChecked()
    expect(meshtastic).toBeChecked()
    expect(meshcore).not.toBeChecked()
    expect(meshtastic).toBeDisabled()
    expect(meshcore).toBeDisabled()

    await user.click(mesh)

    expect(getRenderedMapUi().filters.showMesh).toBe(true)
    expect(meshtastic).toBeEnabled()
    expect(meshcore).toBeEnabled()
  })

  it('toggles the live repeater, sonde, and WebSDR layers', async () => {
    const user = userEvent.setup()

    renderWithProviders(<LayerManager open onOpenChange={() => {}} />)

    expect(
      screen.getByRole('checkbox', { name: 'Przemienniki' }),
    ).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'Sondy' })).toBeChecked()
    expect(screen.getByRole('checkbox', { name: 'WebSDR' })).toBeChecked()

    await user.click(screen.getByRole('checkbox', { name: 'Sondy' }))

    expect(getRenderedMapUi().filters.showSondes).toBe(false)
  })
})
