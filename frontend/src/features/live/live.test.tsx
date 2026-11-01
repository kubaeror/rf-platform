import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, renderHook, waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import type {
  LiveRepeaterSummary,
  LiveSondeDetail,
  LiveSondeSummary,
  WebSdrSummary,
} from '@/types/api'

import {
  LIVE_TILE_REFRESH_MS,
  useLiveRepeaters,
  useLiveSondes,
  useLiveTileVersion,
  useLiveWebSdrs,
  useSondeDetail,
} from './useLive'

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
  status: 'ONLINE',
  users: 3,
  last_checked_at: '2026-11-01T12:00:00Z',
  last_online_at: '2026-11-01T12:00:00Z',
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

beforeEach(() => {
  requests.length = 0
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
  it('increments every refresh interval', () => {
    vi.useFakeTimers()

    try {
      const { result } = renderHook(() => useLiveTileVersion())

      expect(LIVE_TILE_REFRESH_MS).toBe(30_000)

      const initial = result.current
      act(() => {
        vi.advanceTimersByTime(LIVE_TILE_REFRESH_MS)
      })

      expect(result.current).toBe(initial + 1)
    } finally {
      vi.useRealTimers()
    }
  })
})
