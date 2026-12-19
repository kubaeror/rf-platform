import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { AnalysisPanel } from '@/features/map/AnalysisPanel'
import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { MapPage } from '@/routes/MapPage'
import { server } from '@/test/msw'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
  seedRenderedMapUi,
} from '@/test/render'
import type {
  ChannelSummary,
  GeoPoint,
  Page,
  ScanItem,
  StationDetail,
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
  scrollToIndex: vi.fn(),
}))

// jsdom has no layout engine, so the real TanStack Virtual cannot measure rows
// or maintain a scroll window here. The mock below renders every row unless a
// test supplies an explicit window via `virtualizer.items`; the scroll-reset
// test therefore covers the component's own scroll container behaviour, while
// roving-focus tests exercise both mounted and unmounted active rows.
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
    scrollToIndex: virtualizer.scrollToIndex,
  }),
}))

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const mapProps = vi.hoisted(() => ({
  current: null as null | {
    scanArea: { lat: number; lon: number; radiusKm: number } | null
    tool: string
    onMapPoint: (point: GeoPoint) => void
  },
}))

vi.mock('@/features/map/MapView', () => ({
  MapView: (props: {
    scanArea: { lat: number; lon: number; radiusKm: number } | null
    tool: string
    onMapPoint: (point: GeoPoint) => void
  }) => {
    mapProps.current = props

    return (
      <button
        type="button"
        data-testid="mock-map-point"
        onClick={() => props.onMapPoint({ lat: 51.5, lon: 20.5 })}
      >
        Mapa
      </button>
    )
  },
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

function makeDetail(
  overrides: Partial<StationDetail> = {},
): StationDetail {
  return {
    ...makeStation(),
    permit_number: null,
    permit_status: null,
    operator_name: null,
    teryt_code: null,
    coverage_radius_km: null,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: null,
    last_seen_snapshot: null,
    channels: [makeChannel()],
    sources: [],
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

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

async function chooseOption(
  user: ReturnType<typeof userEvent.setup>,
  label: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: label }))
  await user.click(await screen.findByRole('option', { name: option }))
  await waitFor(() => {
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })
}

beforeEach(() => {
  resetRenderedMapUi()
  virtualizer.items = null
  virtualizer.scrollToIndex.mockClear()
  mapProps.current = null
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
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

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

  it('submits with Enter and focuses the first invalid field', async () => {
    const requests: URL[] = []
    server.use(scanHandler(() => page([]), requests))
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()

    const radius = screen.getByLabelText('Promień (km)')
    fireEvent.change(radius, { target: { value: '0' } })
    radius.focus()
    await user.keyboard('{Enter}')

    expect(
      await screen.findByText('Promień musi być liczbą od 1 do 500 km.'),
    ).toBeInTheDocument()
    expect(radius).toHaveFocus()
    expect(radius).toHaveAttribute('aria-invalid', 'true')
    expect(requests).toHaveLength(0)
  })
})

describe('ScannerPanel', () => {
  it('sends the receiver point, radius, frequency range, filters and link budget', async () => {
    const requests: URL[] = []
    server.use(scanHandler(() => page([]), requests))
    seedRenderedMapUi({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    renderScanner()
    const user = userEvent.setup()

    setValue('Częstotliwość od (MHz)', '430')
    setValue('Częstotliwość do (MHz)', '440')
    setValue('Modulacja', 'FM')
    await chooseOption(user, 'Status kanału', 'Aktywna')
    await chooseOption(user, 'Źródło', 'Rejestr RRL (UKE)')
    setValue('Czułość (dBm)', '-95')
    setValue('Zysk (dBi)', '2.5')
    setValue('Straty (dB)', '1.5')

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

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
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    expect(screen.getByText('Beta FM')).toBeInTheDocument()
    expect(screen.getByText('Gamma FM')).toBeInTheDocument()

    expect(screen.getByText('W zasięgu')).toBeInTheDocument()
    expect(screen.getByText('Na granicy zasięgu')).toBeInTheDocument()
    expect(screen.getByText('Poza zasięgiem')).toBeInTheDocument()

    expect(screen.getByText('145,500 MHz')).toBeInTheDocument()
    expect(screen.getByText('12,3 km')).toBeInTheDocument()
    expect(screen.getByText('45,0°')).toBeInTheDocument()
    expect(screen.getByText('20,0 dBm')).toBeInTheDocument()
    expect(screen.getByText('110,0 dB')).toBeInTheDocument()
    expect(screen.getByText('-60,0 dBm')).toBeInTheDocument()

    const rows = screen.getAllByTestId('scan-row')
    expect(rows).toHaveLength(3)

    await user.click(rows[0]!)

    expect(getRenderedMapUi()).toMatchObject({
      selectedStationId: 'station-1',
      panelOpen: true,
      panel: 'stations',
    })
  })

  it('renders scan result frequencies in GHz and distances in miles from preferences', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        HttpResponse.json({
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'ghz',
          distance_unit: 'mi',
          updated_at: '2026-12-14T12:00:00Z',
        }),
      ),
      scanHandler(() =>
        page([
          makeScanItem({
            station: makeStation({ station_name: 'Alpha FM' }),
            channel: makeChannel({ freq_tx_hz: 2_400_000_000 }),
            distance_km: 12.34,
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderWithProviders(
      <PreferencesProvider>
        <ScannerPanel />
      </PreferencesProvider>,
    )

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

    await waitFor(() => {
      expect(screen.getByText('2,4 GHz')).toBeInTheDocument()
      expect(screen.getByText('7,7 mi')).toBeInTheDocument()
    })
  })

  it('uses roving tabindex and keyboard activation on result rows', async () => {
    server.use(
      scanHandler(() =>
        page([
          makeScanItem({
            station: makeStation({
              id: 'station-1',
              station_name: 'Alpha FM',
            }),
          }),
          makeScanItem({
            station: makeStation({
              id: 'station-2',
              station_name: 'Beta FM',
            }),
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    renderScanner()
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))

    const rows = await screen.findAllByTestId('scan-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveAttribute('tabindex', '0')
    expect(rows[1]).toHaveAttribute('tabindex', '-1')

    rows[0]!.focus()
    await user.keyboard('{ArrowDown}')
    expect(virtualizer.scrollToIndex).toHaveBeenLastCalledWith(1, {
      align: 'auto',
    })
    expect(rows[1]).toHaveFocus()
    expect(rows[1]).toHaveAttribute('tabindex', '0')
    expect(rows[0]).toHaveAttribute('tabindex', '-1')

    await user.keyboard('{Enter}')
    expect(getRenderedMapUi()).toMatchObject({
      selectedStationId: 'station-2',
      panel: 'stations',
    })
  })

  it('scrolls Home/End through virtualized rows and keeps a rendered fallback tab stop', async () => {
    const items = Array.from({ length: 30 }, (_, index) =>
      makeScanItem({
        station: makeStation({
          id: `station-${index}`,
          station_name: `Station ${index}`,
        }),
        channel: makeChannel({ channel_key: `chan-${index}` }),
      }),
    )
    server.use(scanHandler(() => page(items)))
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    const user = userEvent.setup()
    const view = renderScanner()
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    expect(await screen.findByText('Station 0')).toBeInTheDocument()

    // Simulate the virtual window scrolling past the active row (index 0):
    // the first rendered row must become the fallback tab stop.
    virtualizer.items = Array.from({ length: 5 }, (_, offset) => {
      const index = offset + 10
      return { index, start: index * 64, size: 64, key: index }
    })
    view.rerender(<ScannerPanel />)

    let rows = screen.getAllByTestId('scan-row')
    expect(rows.map((row) => row.getAttribute('data-index'))).toEqual([
      '10',
      '11',
      '12',
      '13',
      '14',
    ])
    expect(rows[0]).toHaveAttribute('tabindex', '0')
    expect(rows[1]).toHaveAttribute('tabindex', '-1')

    // End from a rendered row scrolls to the last item even while it is not
    // mounted; the logical active index stays on item 29.
    rows[0]!.focus()
    await user.keyboard('{End}')
    expect(virtualizer.scrollToIndex).toHaveBeenLastCalledWith(29, {
      align: 'auto',
    })

    rows = screen.getAllByTestId('scan-row')
    expect(rows[0]).toHaveAttribute('tabindex', '0')

    // Once the window brings the active row into view it owns the tab stop.
    virtualizer.items = Array.from({ length: 5 }, (_, offset) => {
      const index = offset + 25
      return { index, start: index * 64, size: 64, key: index }
    })
    view.rerender(<ScannerPanel />)

    rows = screen.getAllByTestId('scan-row')
    expect(rows.at(-1)).toHaveAttribute('data-index', '29')
    expect(rows.at(-1)).toHaveAttribute('tabindex', '0')
    expect(rows[0]).toHaveAttribute('tabindex', '-1')

    rows.at(-1)!.focus()
    await user.keyboard('{Home}')
    expect(virtualizer.scrollToIndex).toHaveBeenLastCalledWith(0, {
      align: 'auto',
    })

    virtualizer.items = Array.from({ length: 5 }, (_, offset) => ({
      index: offset,
      start: offset * 64,
      size: 64,
      key: offset,
    }))
    view.rerender(<ScannerPanel />)

    rows = screen.getAllByTestId('scan-row')
    expect(rows[0]).toHaveAttribute('data-index', '0')
    expect(rows[0]).toHaveAttribute('tabindex', '0')
    expect(rows[1]).toHaveAttribute('tabindex', '-1')

    rows[0]!.focus()
    await user.keyboard('{Enter}')
    expect(getRenderedMapUi().selectedStationId).toBe('station-0')

    await user.keyboard('{ArrowDown}')
    expect(virtualizer.scrollToIndex).toHaveBeenLastCalledWith(1, {
      align: 'auto',
    })
    await user.keyboard(' ')
    expect(getRenderedMapUi().selectedStationId).toBe('station-1')
  })

  it('shows the empty state when nothing is audible', async () => {
    server.use(scanHandler(() => page([])))
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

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
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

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
    seedRenderedMapUi({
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
    expect(getRenderedMapUi().mapTool).toBe('scan')

    act(() => {
      getRenderedMapUi().setScanPoint({ lat: 51.25, lon: 20.75 })
    })

    expect(
      screen.getByLabelText('Szerokość geograficzna'),
    ).toHaveValue(51.25)
    expect(screen.getByLabelText('Długość geograficzna')).toHaveValue(
      20.75,
    )

    setValue('Promień (km)', '120')
    expect(getRenderedMapUi().scanRadiusKm).toBe(120)
  })

  it('exposes grid roles with associated column headers and cells', async () => {
    server.use(scanHandler(() => page([makeScanItem()])))
    seedRenderedMapUi({ scanPoint: { lat: 52.2297, lon: 21.0122 } })

    renderScanner()
    await runScan()

    const grid = await screen.findByRole('grid', {
      name: 'Wyniki skanowania',
    })
    expect(grid).toHaveAttribute('aria-colcount', '8')

    const headers = within(grid).getAllByRole('columnheader')
    expect(headers.map((header) => header.textContent)).toEqual([
      'Słyszalność',
      'Stacja',
      'Częstotliwość',
      'Dystans',
      'Azymut',
      'EIRP',
      'Straty',
      'Odbiór',
    ])
    headers.forEach((header, index) => {
      expect(header).toHaveAttribute('id', `scan-col-${index + 1}`)
      expect(header).toHaveAttribute(
        'aria-colindex',
        String(index + 1),
      )
    })

    const rows = within(grid).getAllByRole('row')
    expect(rows).toHaveLength(2)
    expect(rows[1]).toHaveAttribute('aria-rowindex', '2')

    const cells = within(rows[1]!).getAllByRole('gridcell')
    expect(cells).toHaveLength(8)
    cells.forEach((cell, index) => {
      expect(cell).toHaveAttribute(
        'aria-colindex',
        String(index + 1),
      )
      expect(cell).toHaveAttribute(
        'aria-describedby',
        `scan-col-${index + 1}`,
      )
    })
  })

  it('draws the scan area for a default-centre scan and a manual point edit', async () => {
    server.use(scanHandler(() => page([])))

    const user = userEvent.setup()
    renderWithProviders(<MapPage />, {
      route: '/map?panel=scanner&lat=50.1&lon=19.9&z=6',
    })

    await screen.findByRole('heading', { name: 'Skaner kanałów' })
    expect(mapProps.current?.scanArea).toBeNull()

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    await waitFor(() => {
      expect(mapProps.current?.scanArea).toEqual({
        lat: 50.1,
        lon: 19.9,
        radiusKm: 50,
      })
    })

    setValue('Szerokość geograficzna', '51.5')
    setValue('Długość geograficzna', '20.5')
    setValue('Promień (km)', '120')

    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    await waitFor(() => {
      expect(mapProps.current?.scanArea).toEqual({
        lat: 51.5,
        lon: 20.5,
        radiusKm: 120,
      })
    })
  })

  it('keeps scanner filters and results after opening a station detail', async () => {
    const scanRequests: URL[] = []
    server.use(
      scanHandler(() => page([makeScanItem()]), scanRequests),
      http.get('/api/v1/stations/:id', () =>
        HttpResponse.json(makeDetail()),
      ),
      http.get('/api/v1/stations/:id/history', () =>
        HttpResponse.json(page([])),
      ),
    )
    seedRenderedMapUi({
      panel: 'scanner',
      scanPoint: { lat: 52.2297, lon: 21.0122 },
    })

    const user = userEvent.setup()
    renderWithProviders(<AnalysisPanel open onOpenChange={() => {}} />)

    setValue('Częstotliwość od (MHz)', '430')
    await user.click(screen.getByRole('button', { name: 'Skanuj' }))
    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()

    // With Skaner active, the inactive Stations and LOS tabpanels must stay
    // out of the accessibility tree (Radix renders empty hidden divs for them).
    expect(
      screen.queryByRole('tabpanel', { name: 'Stacje' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('tabpanel', { name: 'LOS' }),
    ).not.toBeInTheDocument()

    await user.click(screen.getAllByTestId('scan-row')[0]!)

    expect(getRenderedMapUi().selectedStationId).toBe('station-1')
    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()

    // The scanner stays mounted for state retention but must not be visible
    // on the Stations or LOS tabs.
    expect(
      screen.queryByRole('tabpanel', { name: 'Skaner' }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('tabpanel', { name: 'Stacje' }),
    ).toBeVisible()

    await user.click(screen.getByRole('tab', { name: 'LOS' }))
    expect(
      screen.queryByRole('tabpanel', { name: 'Skaner' }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('tabpanel', { name: 'LOS' }),
    ).toBeVisible()

    await user.click(screen.getByRole('tab', { name: 'Skaner' }))

    const scannerPanel = screen.getByRole('tabpanel', {
      name: 'Skaner',
    })
    expect(scannerPanel).toBeVisible()
    expect(
      within(scannerPanel).getByText('Alpha FM'),
    ).toBeInTheDocument()
    expect(
      within(scannerPanel).getByLabelText('Częstotliwość od (MHz)'),
    ).toHaveValue(430)
    expect(
      screen.queryByRole('tabpanel', { name: 'Stacje' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('tabpanel', { name: 'LOS' }),
    ).not.toBeInTheDocument()
    expect(scanRequests).toHaveLength(1)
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
    seedRenderedMapUi({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    const user = userEvent.setup()
    renderScanner()

    setValue('Częstotliwość od (MHz)', '430')
    setValue('Częstotliwość do (MHz)', '440')
    setValue('Modulacja', 'FM')
    await chooseOption(user, 'Status kanału', 'Aktywna')
    await chooseOption(user, 'Źródło', 'Rejestr RRL (UKE)')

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

  it('re-runs the scan and export for the current as-of after time travel', async () => {
    const scanRequests: URL[] = []
    let exportRequest: URL | null = null

    server.use(
      scanHandler((url) => {
        const scanAsOf = url.searchParams.get('as_of')

        return page([
          makeScanItem({
            station: makeStation({
              id: `station-${scanAsOf}`,
              station_name:
                scanAsOf === '2026-08-31' ? 'Beta FM' : 'Alpha FM',
            }),
          }),
        ])
      }, scanRequests),
      http.get('/api/v1/export/chirp', ({ request }) => {
        exportRequest = new URL(request.url)
        return new HttpResponse('csv', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition':
              'attachment; filename="rf-chirp-20260831.csv"',
          },
        })
      }),
    )
    seedRenderedMapUi({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    renderScanner()
    const user = await runScan()

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    expect(scanRequests[0]?.searchParams.get('as_of')).toBe('2026-09-30')

    act(() => {
      getRenderedMapUi().setAsOf('2026-08-31')
    })

    await waitFor(() => {
      expect(scanRequests).toHaveLength(2)
    })
    expect(scanRequests[1]!.searchParams.get('as_of')).toBe('2026-08-31')

    expect(await screen.findByText('Beta FM')).toBeInTheDocument()
    expect(screen.queryByText('Alpha FM')).not.toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Eksport CHIRP' }),
    )

    await waitFor(() => {
      expect(exportRequest).not.toBeNull()
    })

    const exportParams = exportRequest!.searchParams
    expect(exportParams.get('as_of')).toBe('2026-08-31')
    expect(exportParams.get('lat')).toBe('52.2297')
    expect(exportParams.get('radius_km')).toBe('50')
  })

  it('scanner_scroll_resets_on_as_of_change', async () => {
    const scanRequests: URL[] = []
    let releaseSecondScan!: () => void
    const secondScanGate = new Promise<void>((resolve) => {
      releaseSecondScan = resolve
    })

    server.use(
      http.get('/api/v1/scan', async ({ request }) => {
        const url = new URL(request.url)
        scanRequests.push(url)

        if (url.searchParams.get('as_of') === '2026-08-31') {
          // Keep the new scan pending so the old rows must stay visible.
          await secondScanGate
          return HttpResponse.json(
            page([
              makeScanItem({
                station: makeStation({
                  id: 'station-2026-08-31',
                  station_name: 'Beta FM',
                }),
              }),
            ]),
          )
        }

        return HttpResponse.json(page([makeScanItem()]))
      }),
    )
    seedRenderedMapUi({
      scanPoint: { lat: 52.2297, lon: 21.0122 },
      asOf: '2026-09-30',
    })

    renderScanner()
    await runScan()

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()

    const scroll = screen.getByTestId('scan-results-scroll')
    scroll.scrollTop = 240
    expect(scroll.scrollTop).toBe(240)

    act(() => {
      getRenderedMapUi().setAsOf('2026-08-31')
    })

    await waitFor(() => {
      expect(scanRequests).toHaveLength(2)
    })
    expect(scanRequests[1]!.searchParams.get('as_of')).toBe('2026-08-31')

    // The new date starts at the top while the previous rows stay on screen
    // until the replacement page resolves.
    expect(scroll.scrollTop).toBe(0)
    expect(screen.getByText('Alpha FM')).toBeInTheDocument()

    await act(async () => {
      releaseSecondScan()
    })

    expect(await screen.findByText('Beta FM')).toBeInTheDocument()
    expect(scroll.scrollTop).toBe(0)
  })
})

describe('MapPage scan tool', () => {
  it('sets the scan point and resets the tool after a map click', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapPage />)

    await user.click(screen.getByRole('button', { name: 'Skan obszaru' }))
    expect(mapProps.current?.tool).toBe('scan')

    fireEvent.click(screen.getByTestId('mock-map-point'))

    await waitFor(() => {
      expect(mapProps.current?.scanArea).toEqual({
        lat: 51.5,
        lon: 20.5,
        radiusKm: 50,
      })
    })
    expect(mapProps.current?.tool).toBe('none')
  })
})
