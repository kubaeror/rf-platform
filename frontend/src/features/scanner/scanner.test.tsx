import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { MapPage } from '@/routes/MapPage'
import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  ChannelSummary,
  GeoPoint,
  Page,
  ScanItem,
  StationSummary,
} from '@/types/api'

import { ScannerPanel } from './ScannerPanel'

const virtualizer = vi.hoisted(() => ({
  items: null as null | Array<{
    index: number
    start: number
    size: number
    key: number
  }>,
}))

vi.mock('@tanstack/react-virtual', () => ({
  useVirtualizer: (options: { count: number }) => ({
    getTotalSize: () => options.count * 64,
    getVirtualItems: () =>
      virtualizer.items ??
      Array.from({ length: options.count }, (_, index) => ({
        index,
        start: index * 64,
        size: 64,
        key: index,
      })),
    measureElement: () => {},
  }),
}))

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

vi.mock('@/features/map/MapView', () => ({
  MapView: ({
    onMapPoint,
  }: {
    onMapPoint: (point: GeoPoint) => void
  }) => (
    <button
      type="button"
      data-testid="mock-map-point"
      onClick={() => onMapPoint({ lat: 51.5, lon: 20.5 })}
    >
      Mapa
    </button>
  ),
}))

function makeStation(
  overrides: Partial<StationSummary> = {},
): StationSummary {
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
    ...overrides,
  }
}

function makeChannel(
  overrides: Partial<ChannelSummary> = {},
): ChannelSummary {
  return {
    channel_key: 'chan-a',
    freq_tx_hz: 448_687_500,
    freq_rx_hz: 448_687_500,
    bandwidth_hz: 12_500,
    emission_code: '11K0F3E',
    modulation: 'FM',
    is_digital: false,
    erp_dbw: 10,
    erp_watts: 10,
    eirp_dbm: 20,
    antenna_height_agl: 30,
    azimuth_deg: 90,
    elevation_deg: 0,
    antenna_gain_db: 3,
    polarization: 'V',
    channel_role: 'TX',
    status: 'ACTIVE',
    valid_from: '2026-01-01',
    valid_to: '2027-01-01',
    ...overrides,
  }
}

function makeScanItem(overrides: Partial<ScanItem> = {}): ScanItem {
  return {
    station: makeStation(),
    channel: makeChannel(),
    distance_km: 12.34,
    bearing_deg: 45,
    eirp_dbm: 20,
    path_loss_db: 110,
    received_power_dbm: -60,
    audibility: 'AUDIBLE',
    ...overrides,
  }
}

function page<T>(items: T[], overrides: Partial<Page<T>> = {}): Page<T> {
  return {
    items,
    total: items.length,
    limit: 100,
    offset: 0,
    ...overrides,
  }
}

function scanHandler(
  build: (url: URL) => Page<ScanItem>,
  requests?: URL[],
) {
  return http.get('/api/v1/scan', ({ request }) => {
    const url = new URL(request.url)
    requests?.push(url)
    return HttpResponse.json(build(url))
  })
}

function setValue(label: string, value: string) {
  fireEvent.change(screen.getByLabelText(label), { target: { value } })
}

function renderScanner() {
  return renderWithProviders(<ScannerPanel />)
}

async function runScan() {
  const user = userEvent.setup()
  await user.click(screen.getByRole('button', { name: 'Skanuj' }))
  return user
}

beforeEach(() => {
  useUiStore.setState(useUiStore.getInitialState(), true)
  virtualizer.items = null
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:chirp'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
    () => {},
  )
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('ScanFilters validation', () => {
  it('rejects a radius outside 1-500 km and an inverted frequency range', async () => {
    const requests: URL[] = []
    server.use(scanHandler(() => page([]), requests))
    useUiStore.setState({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()

    setValue('Promień (km)', '0')
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    expect(
      screen.getByText('Promień musi być liczbą od 1 do 500 km.'),
    ).toBeInTheDocument()

    setValue('Promień (km)', '501')
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    expect(
      screen.getByText('Promień musi być liczbą od 1 do 500 km.'),
    ).toBeInTheDocument()

    setValue('Promień (km)', '50')
    setValue('Częstotliwość od (MHz)', '500')
    setValue('Częstotliwość do (MHz)', '100')
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    expect(
      screen.getByText(
        'Częstotliwość minimalna nie może przekraczać maksymalnej.',
      ),
    ).toBeInTheDocument()

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })

    expect(requests).toHaveLength(0)
  })
})

describe('ScannerPanel', () => {
  it('sends the receiver point, radius, frequency range, filters and link budget', async () => {
    const requests: URL[] = []
    server.use(scanHandler(() => page([]), requests))
    useUiStore.setState({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    renderScanner()

    setValue('Częstotliwość od (MHz)', '430')
    setValue('Częstotliwość do (MHz)', '440')
    setValue('Modulacja', 'FM')
    fireEvent.change(screen.getByLabelText('Status kanału'), {
      target: { value: 'ACTIVE' },
    })
    fireEvent.change(screen.getByLabelText('Źródło'), {
      target: { value: 'RRL' },
    })
    setValue('Czułość (dBm)', '-95')
    setValue('Zysk (dBi)', '2.5')
    setValue('Straty (dB)', '1.5')

    await runScan()

    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })

    const url = requests[0]!
    expect(url.searchParams.get('lat')).toBe('52.2297')
    expect(url.searchParams.get('lon')).toBe('21.0122')
    expect(url.searchParams.get('radius_km')).toBe('50')
    expect(url.searchParams.get('freq_min_hz')).toBe('430000000')
    expect(url.searchParams.get('freq_max_hz')).toBe('440000000')
    expect(url.searchParams.get('modulation')).toBe('FM')
    expect(url.searchParams.get('status')).toBe('ACTIVE')
    expect(url.searchParams.get('source_type')).toBe('RRL')
    expect(url.searchParams.get('as_of')).toBe('2026-09-30')
    expect(url.searchParams.get('sensitivity_dbm')).toBe('-95')
    expect(url.searchParams.get('gain_dbi')).toBe('2.5')
    expect(url.searchParams.get('loss_db')).toBe('1.5')
    expect(url.searchParams.get('limit')).toBe('100')
    expect(url.searchParams.get('offset')).toBe('0')
  })

  it('renders audibility badges and link-budget values, and selects a station', async () => {
    server.use(
      scanHandler(() =>
        page([
          makeScanItem({
            station: makeStation({
              id: 'station-1',
              station_name: 'Alpha FM',
            }),
            channel: makeChannel({ freq_tx_hz: 145_500_000 }),
          }),
          makeScanItem({
            audibility: 'MARGINAL',
            station: makeStation({
              id: 'station-2',
              station_name: 'Beta FM',
            }),
            channel: makeChannel({ freq_tx_hz: 433_000_000 }),
            distance_km: 20,
            bearing_deg: 90,
            eirp_dbm: 10,
            path_loss_db: 120,
            received_power_dbm: -105,
          }),
          makeScanItem({
            audibility: 'OUT_OF_RANGE',
            station: makeStation({
              id: 'station-3',
              station_name: 'Gamma FM',
            }),
            channel: makeChannel({ freq_tx_hz: 868_000_000 }),
            distance_km: 40,
            bearing_deg: 180,
            eirp_dbm: 5,
            path_loss_db: 130,
            received_power_dbm: -125,
          }),
        ]),
      ),
    )
    useUiStore.setState({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    expect(screen.getByText('Beta FM')).toBeInTheDocument()
    expect(screen.getByText('Gamma FM')).toBeInTheDocument()

    expect(screen.getByText('AUDIBLE')).toBeInTheDocument()
    expect(screen.getByText('MARGINAL')).toBeInTheDocument()
    expect(screen.getByText('OUT_OF_RANGE')).toBeInTheDocument()

    expect(screen.getByText('145,500 MHz')).toBeInTheDocument()
    expect(screen.getByText('12,3 km')).toBeInTheDocument()
    expect(screen.getByText('45,0°')).toBeInTheDocument()
    expect(screen.getByText('20,0 dBm')).toBeInTheDocument()
    expect(screen.getByText('110,0 dB')).toBeInTheDocument()
    expect(screen.getByText('-60,0 dBm')).toBeInTheDocument()

    const rows = screen.getAllByTestId('scan-row')
    expect(rows).toHaveLength(3)

    await user.click(rows[0]!)

    expect(useUiStore.getState()).toMatchObject({
      selectedStationId: 'station-1',
      panelOpen: true,
      panel: 'stations',
    })
  })

  it('shows the empty state when nothing is audible', async () => {
    server.use(scanHandler(() => page([])))
    useUiStore.setState({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    renderScanner()
    await runScan()

    expect(
      await screen.findByText('Brak kanałów w tym obszarze'),
    ).toBeInTheDocument()
  })

  it('loads the next page of results', async () => {
    const requests: URL[] = []
    server.use(
      scanHandler((url) => {
        const offset = Number(url.searchParams.get('offset') ?? 0)

        return offset === 0
          ? page(
              [
                makeScanItem({
                  station: makeStation({
                    id: 'station-1',
                    station_name: 'Alpha FM',
                  }),
                }),
              ],
              { total: 101 },
            )
          : page(
              [
                makeScanItem({
                  station: makeStation({
                    id: 'station-101',
                    station_name: 'Ostatni kanał',
                  }),
                }),
              ],
              { total: 101, offset: 100 },
            )
      }, requests),
    )
    useUiStore.setState({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Wczytaj więcej' }),
    )

    expect(await screen.findByText('Ostatni kanał')).toBeInTheDocument()
    expect(screen.getAllByTestId('scan-row')).toHaveLength(2)
    expect(
      requests.some((url) => url.searchParams.get('offset') === '100'),
    ).toBe(true)
  })

  it('uses the map center by default and arms the scan tool', async () => {
    useUiStore.setState({
      mapView: { lat: 50.1, lon: 19.9, zoom: 6, bbox: '' },
    })

    const user = userEvent.setup()
    renderScanner()

    expect(
      screen.getByLabelText('Szerokość geograficzna'),
    ).toHaveValue(50.1)
    expect(screen.getByLabelText('Długość geograficzna')).toHaveValue(
      19.9,
    )

    await user.click(
      screen.getByRole('button', { name: 'Wskaż na mapie' }),
    )
    expect(useUiStore.getState().mapTool).toBe('scan')

    act(() => {
      useUiStore.getState().setScanPoint({ lat: 51.25, lon: 20.75 })
    })

    expect(
      screen.getByLabelText('Szerokość geograficzna'),
    ).toHaveValue(51.25)
    expect(screen.getByLabelText('Długość geograficzna')).toHaveValue(
      20.75,
    )

    setValue('Promień (km)', '120')
    expect(useUiStore.getState().scanRadiusKm).toBe(120)
  })

  it('exports the active scanner filters as CHIRP', async () => {
    let exportRequest: URL | null = null
    server.use(
      scanHandler(() => page([makeScanItem()])),
      http.get('/api/v1/export/chirp', ({ request }) => {
        exportRequest = new URL(request.url)
        return new HttpResponse('csv', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition':
              'attachment; filename="rf-chirp-20260930.csv"',
          },
        })
      }),
    )
    useUiStore.setState({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    const user = userEvent.setup()
    renderScanner()

    setValue('Częstotliwość od (MHz)', '430')
    setValue('Częstotliwość do (MHz)', '440')
    setValue('Modulacja', 'FM')
    fireEvent.change(screen.getByLabelText('Status kanału'), {
      target: { value: 'ACTIVE' },
    })
    fireEvent.change(screen.getByLabelText('Źródło'), {
      target: { value: 'RRL' },
    })

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    await screen.findByText('Alpha FM')

    await user.click(
      screen.getByRole('button', { name: 'Eksport CHIRP' }),
    )

    await waitFor(() => {
      expect(exportRequest).not.toBeNull()
    })

    const params = exportRequest!.searchParams
    expect(params.get('lat')).toBe('52.2297')
    expect(params.get('lon')).toBe('21.0122')
    expect(params.get('radius_km')).toBe('50')
    expect(params.get('freq_min_hz')).toBe('430000000')
    expect(params.get('freq_max_hz')).toBe('440000000')
    expect(params.get('modulation')).toBe('FM')
    expect(params.get('status')).toBe('ACTIVE')
    expect(params.get('source_type')).toBe('RRL')
    expect(params.get('as_of')).toBe('2026-09-30')
    expect(params.get('limit')).toBe('5000')
    expect(toast.success).toHaveBeenCalled()
  })
})

describe('MapPage scan tool', () => {
  it('sets the scan point and resets the tool after a map click', async () => {
    useUiStore.setState({ mapTool: 'scan' })

    const user = userEvent.setup()
    renderWithProviders(<MapPage />)

    await user.click(screen.getByTestId('mock-map-point'))

    expect(useUiStore.getState().scanPoint).toEqual({
      lat: 51.5,
      lon: 20.5,
    })
    expect(useUiStore.getState().mapTool).toBe('none')
  })
})
