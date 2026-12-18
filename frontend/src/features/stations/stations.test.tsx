import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse, delay } from 'msw'
import { flushSync } from 'react-dom'
import { toast } from 'sonner'
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import {
  formatDate,
  formatDateTime,
  formatDbm,
  formatFrequencyHz,
  formatKm,
  kindLabel,
  statusLabel,
} from '@/lib/format'
import { server } from '@/test/msw'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
  seedRenderedMapUi,
} from '@/test/render'
import type {
  ChannelSummary,
  HistoryItem,
  Page,
  SourceSummary,
  StationDetail,
  StationSummary,
} from '@/types/api'

import { exportChirp } from '../chirp/exportChirp'
import { AnalysisPanel } from '../map/AnalysisPanel'
import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { StationPanel } from './StationPanel'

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

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom does not
  // implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function makeStation(overrides: Partial<StationSummary> = {}): StationSummary {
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
    ...makeStation(),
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

function makeHistory(overrides: Partial<HistoryItem> = {}): HistoryItem {
  return {
    id: 1,
    snapshot_date: '2026-10-05',
    action: 'MODIFIED',
    diff: {},
    created_at: '2026-10-05T08:30:00Z',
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

function stationListHandler(
  build: (url: URL) => Page<StationSummary>,
  requests?: URL[],
) {
  return http.get('/api/v1/stations', ({ request }) => {
    const url = new URL(request.url)
    requests?.push(url)
    return HttpResponse.json(build(url))
  })
}

type StationDetailResult =
  | StationDetail
  | Response
  | Promise<StationDetail | Response>

function stationDetailHandler(
  build: (url: URL) => StationDetailResult,
  requests?: URL[],
) {
  return http.get('/api/v1/stations/:id', async ({ request }) => {
    const url = new URL(request.url)
    requests?.push(url)
    const result = await build(url)
    return result instanceof Response ? result : HttpResponse.json(result)
  })
}

function stationHistoryHandler(
  build: (url: URL) => Page<HistoryItem> | Response,
  requests?: URL[],
) {
  return http.get('/api/v1/stations/:id/history', ({ request }) => {
    const url = new URL(request.url)
    requests?.push(url)
    const result = build(url)
    return result instanceof Response ? result : HttpResponse.json(result)
  })
}

function notFound() {
  return HttpResponse.json(
    { error: { code: 'not_found', message: 'station not found' } },
    { status: 404 },
  )
}

function renderStationPanel(onFlyTo = vi.fn()) {
  return {
    onFlyTo,
    ...renderWithProviders(<StationPanel onFlyTo={onFlyTo} />),
  }
}

function stubViewportWidth(width: number) {
  const matchMedia = vi.fn((query: string) => {
    const match = /max-width:\s*(\d+)px/.exec(query)

    return {
      matches: match ? width <= Number(match[1]) : false,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }
  })
  vi.stubGlobal('matchMedia', matchMedia)
  return matchMedia
}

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

/**
 * Records DOM insertions of a specific text so tests can prove an empty
 * state was never painted, even for a single frame.
 */
function watchForText(text: string) {
  const matches: string[] = []
  const observer = new MutationObserver((records) => {
    for (const record of records) {
      if (
        record.type === 'characterData' &&
        record.target.textContent?.includes(text)
      ) {
        matches.push(record.target.textContent)
      }

      for (const node of Array.from(record.addedNodes)) {
        if (node.textContent?.includes(text)) {
          matches.push(node.textContent)
        }
      }
    }
  })

  observer.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
  })

  return {
    matches,
    stop: () => observer.disconnect(),
  }
}

/**
 * Records every DOM mutation snapshot where both texts are present. Used to
 * prove a station switch never commits a new header with the old timeline.
 */
function watchForCombination(required: string, forbidden: string) {
  const matches: string[] = []

  const check = () => {
    const text = document.body.textContent ?? ''
    if (text.includes(required) && text.includes(forbidden)) {
      matches.push(text)
    }
  }

  const observer = new MutationObserver(check)
  observer.observe(document.body, {
    childList: true,
    subtree: true,
    characterData: true,
  })
  check()

  return {
    matches,
    stop: () => observer.disconnect(),
  }
}

beforeEach(() => {
  resetRenderedMapUi()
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
  resetRenderedMapUi()
  vi.restoreAllMocks()
})

describe('format helpers', () => {
  it('formats Polish frequencies, dates, power, distance and labels', () => {
    expect(formatFrequencyHz(145_850_000)).toBe('145,850 MHz')
    expect(formatFrequencyHz(448_687_500)).toBe('448,6875 MHz')
    expect(formatFrequencyHz(null)).toBe('—')
    expect(formatDate('2026-09-30')).toBe('30.09.2026')
    expect(formatDate(null)).toBe('—')
    expect(formatDateTime('2026-09-30T12:34:56')).toBe(
      '30.09.2026 12:34',
    )
    expect(formatDbm(20)).toBe('20,0 dBm')
    expect(formatDbm(null)).toBe('—')
    expect(formatKm(12.34)).toBe('12,3 km')
    expect(formatKm(null)).toBe('—')
    expect(statusLabel('ACTIVE')).toBe('Aktywna')
    expect(statusLabel('EXPIRED')).toBe('Wygasła')
    expect(statusLabel('CONFIRMED_DEAD')).toBe('Potwierdzona likwidacja')
    expect(kindLabel('FB')).toBe('FB')
    expect(kindLabel(null)).toBe('—')
  })
})

describe('StationList', () => {
  it('renders station rows and applies search, kind, status, source, bbox and as_of', async () => {
    const requests: URL[] = []
    server.use(
      stationListHandler(
        () =>
          page([
            makeStation(),
            makeStation({
              id: 'station-2',
              station_name: 'Beta Repeater',
              station_kind: 'REPEATER',
              status: 'EXPIRED',
              source_type: 'AMATEUR',
              location: null,
            }),
          ]),
        requests,
      ),
    )

    seedRenderedMapUi({
      asOf: '2026-09-30',
      mapView: {
        lat: 52,
        lon: 19,
        zoom: 6,
        bbox: '14,49,24.2,54.9',
      },
    })

    renderStationPanel()

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    expect(screen.getByText('Beta Repeater')).toBeInTheDocument()

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('as_of')).toBe('2026-09-30')
      expect(last?.searchParams.get('bbox')).toBe('14,49,24.2,54.9')
      expect(last?.searchParams.get('limit')).toBe('100')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    const user = userEvent.setup()
    await chooseOption(user, 'Rodzaj stacji', 'Stacja bazowa')
    await chooseOption(user, 'Status', 'Aktywna')
    await chooseOption(user, 'Źródło', 'Rejestr RRL (UKE)')

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('kind')).toBe('FB')
      expect(last?.searchParams.get('status')).toBe('ACTIVE')
      expect(last?.searchParams.get('source_type')).toBe('RRL')
    })
  })

  it('always sends the default name sort', async () => {
    const requests: URL[] = []
    server.use(stationListHandler(() => page([makeStation()]), requests))

    renderStationPanel()

    await screen.findByText('Alpha FM')
    expect(
      screen.getByRole('combobox', { name: 'Sortowanie stacji' }),
    ).toHaveTextContent('Nazwa A–Z')
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('sort')).toBe('name')
    })
  })

  it('sorts by name descending, resets offset, and clears prefetched pages', async () => {
    const requests: URL[] = []
    const firstPage = Array.from({ length: 100 }, (_, index) =>
      makeStation({
        id: `station-${index + 1}`,
        station_name: `Stacja ${index + 1}`,
      }),
    )

    server.use(
      stationListHandler((url) => {
        const sort = url.searchParams.get('sort')
        const offset = Number(url.searchParams.get('offset') ?? 0)

        if (offset === 100) {
          return page(
            [
              makeStation({
                id: 'station-101',
                station_name: 'Ostatnia stacja',
              }),
            ],
            { total: 101, offset: 100 },
          )
        }

        if (sort === 'name_desc') {
          return page(
            [
              makeStation({
                id: 'station-z',
                station_name: 'Żuraw',
              }),
            ],
            { total: 1 },
          )
        }

        return page(firstPage, { total: 101 })
      }, requests),
    )

    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByText('Stacja 1')
    await user.click(screen.getByRole('button', { name: 'Wczytaj więcej' }))
    await screen.findByText('Ostatnia stacja')
    expect(screen.getAllByTestId('station-row')).toHaveLength(101)

    await user.click(
      screen.getByRole('combobox', { name: 'Sortowanie stacji' }),
    )

    for (const label of [
      'Nazwa A–Z',
      'Nazwa Z–A',
      'Status',
      'Źródło',
      'Rodzaj',
      'Ważne do',
    ]) {
      expect(
        await screen.findByRole('option', { name: label }),
      ).toBeInTheDocument()
    }

    await user.click(screen.getByRole('option', { name: 'Nazwa Z–A' }))

    expect(await screen.findByText('Żuraw')).toBeInTheDocument()
    expect(
      screen.getByRole('combobox', { name: 'Sortowanie stacji' }),
    ).toHaveTextContent('Nazwa Z–A')
    expect(screen.getAllByTestId('station-row')).toHaveLength(1)
    expect(screen.queryByText('Stacja 1')).not.toBeInTheDocument()
    expect(screen.queryByText('Ostatnia stacja')).not.toBeInTheDocument()

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('name_desc')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('debounces search by 250ms and drops the bbox while searching', async () => {
    const requests: URL[] = []
    server.use(
      stationListHandler(() => page([makeStation()]), requests),
    )

    seedRenderedMapUi({
      mapView: { lat: 52, lon: 19, zoom: 6, bbox: '14,49,24.2,54.9' },
    })

    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByText('Alpha FM')
    requests.length = 0

    await user.type(screen.getByLabelText('Szukaj stacji'), 'Alpha')

    expect(
      requests.some((url) => url.searchParams.get('q') === 'Alpha'),
    ).toBe(false)

    await waitFor(
      () => {
        const last = requests.at(-1)
        expect(last?.searchParams.get('q')).toBe('Alpha')
        expect(last?.searchParams.get('bbox')).toBeNull()
      },
      { timeout: 1500 },
    )
  })

  it('shows an empty state', async () => {
    server.use(stationListHandler(() => page([])))

    renderStationPanel()

    expect(
      await screen.findByText(/Brak stacji do wyświetlenia/),
    ).toBeInTheDocument()
  })

  it('never flashes the empty state on the first successful list render', async () => {
    server.use(stationListHandler(() => page([makeStation()])))

    const watcher = watchForText('Brak stacji do wyświetlenia.')

    try {
      renderStationPanel()
      expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    } finally {
      watcher.stop()
    }

    expect(watcher.matches).toHaveLength(0)
  })

  it('never flashes the empty state when returning to a cached list', async () => {
    server.use(
      stationListHandler(() => page([makeStation()])),
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )

    const user = userEvent.setup()
    renderStationPanel()

    await user.click(
      await screen.findByRole('button', { name: /Alpha FM/ }),
    )
    await screen.findByRole('heading', { name: 'Alpha FM' })

    const watcher = watchForText('Brak stacji do wyświetlenia.')

    try {
      flushSync(() => {
        getRenderedMapUi().setSelectedStationId(null)
      })
      expect(
        screen.getByRole('button', { name: /Alpha FM/ }),
      ).toBeInTheDocument()
      expect(
        screen.queryByText('Brak stacji do wyświetlenia.'),
      ).not.toBeInTheDocument()
    } finally {
      watcher.stop()
    }

    expect(watcher.matches).toHaveLength(0)
  })

  it('loads the next page and appends its rows', async () => {
    const requests: URL[] = []
    const firstPage = Array.from({ length: 100 }, (_, index) =>
      makeStation({
        id: `station-${index + 1}`,
        station_name: `Stacja ${index + 1}`,
      }),
    )

    server.use(
      stationListHandler((url) => {
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return offset === 0
          ? page(firstPage, { total: 101 })
          : page(
              [
                makeStation({
                  id: 'station-101',
                  station_name: 'Ostatnia stacja',
                }),
              ],
              { total: 101, offset: 100 },
            )
      }, requests),
    )

    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByText('Stacja 1')
    expect(screen.getAllByTestId('station-row')).toHaveLength(100)

    await user.click(
      screen.getByRole('button', { name: 'Wczytaj więcej' }),
    )

    expect(await screen.findByText('Ostatnia stacja')).toBeInTheDocument()
    expect(screen.getAllByTestId('station-row')).toHaveLength(101)
    await waitFor(() => {
      expect(
        requests.some(
          (url) => url.searchParams.get('offset') === '100',
        ),
      ).toBe(true)
    })
  })

  it('renders only the virtual items for a 100-item page', async () => {
    virtualizer.items = [
      { index: 0, start: 0, size: 64, key: 0 },
      { index: 1, start: 64, size: 64, key: 1 },
    ]
    server.use(
      stationListHandler(() =>
        page(
          Array.from({ length: 100 }, (_, index) =>
            makeStation({
              id: `station-${index + 1}`,
              station_name: `Stacja ${index + 1}`,
            }),
          ),
        ),
      ),
    )

    renderStationPanel()

    expect(await screen.findByText('Stacja 1')).toBeInTheDocument()
    expect(screen.getByText('Stacja 2')).toBeInTheDocument()
    expect(screen.queryByText('Stacja 3')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('station-row')).toHaveLength(2)
  })

  it('selects a station and opens its detail when a row is clicked', async () => {
    server.use(
      stationListHandler(() => page([makeStation()])),
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )

    const user = userEvent.setup()
    renderStationPanel()

    await user.click(
      await screen.findByRole('button', { name: /Alpha FM/ }),
    )

    expect(getRenderedMapUi().selectedStationId).toBe('station-1')
    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
  })

  it('exports the current list filters, map bbox and as_of', async () => {
    const exportRequests: URL[] = []
    server.use(
      stationListHandler(() => page([makeStation()])),
      http.get('/api/v1/export/stations', ({ request }) => {
        exportRequests.push(new URL(request.url))
        return new HttpResponse('{"type":"FeatureCollection","features":[]}', {
          headers: {
            'content-type': 'application/geo+json',
            'content-disposition':
              'attachment; filename="rf-stations-20260930.geojson"',
          },
        })
      }),
    )
    seedRenderedMapUi({
      asOf: '2026-09-30',
      mapView: {
        lat: 52,
        lon: 19,
        zoom: 6,
        bbox: '14,49,24.2,54.9',
      },
    })
    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByText('Alpha FM')
    await chooseOption(user, 'Rodzaj stacji', 'Stacja bazowa')
    await chooseOption(user, 'Status', 'Aktywna')
    await chooseOption(user, 'Źródło', 'Rejestr RRL (UKE)')

    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'GeoJSON' }))

    await waitFor(() => {
      expect(exportRequests).toHaveLength(1)
    })
    const params = exportRequests[0]!.searchParams
    expect(params.get('format')).toBe('geojson')
    expect(params.get('kind')).toBe('FB')
    expect(params.get('status')).toBe('ACTIVE')
    expect(params.get('source_type')).toBe('RRL')
    expect(params.get('bbox')).toBe('14,49,24.2,54.9')
    expect(params.get('as_of')).toBe('2026-09-30')
    expect(toast.success).toHaveBeenCalledWith('Wyeksportowano plik GeoJSON')
  })

  it('falls back to Poland bounds and drops bbox while searching', async () => {
    const listRequests: URL[] = []
    const exportRequests: URL[] = []
    server.use(
      stationListHandler(() => page([makeStation()]), listRequests),
      http.get('/api/v1/export/stations', ({ request }) => {
        exportRequests.push(new URL(request.url))
        return new HttpResponse('id,station_name\n', {
          headers: {
            'content-type': 'text/csv; charset=utf-8',
            'content-disposition':
              'attachment; filename="rf-stations-20261214.csv"',
          },
        })
      }),
    )
    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByText('Alpha FM')
    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'CSV' }))

    await waitFor(() => {
      expect(exportRequests).toHaveLength(1)
    })
    expect(exportRequests[0]!.searchParams.get('bbox')).toBe(
      '14.1,49,24.2,54.9',
    )

    await user.type(screen.getByLabelText('Szukaj stacji'), 'Alpha')
    await waitFor(
      () => {
        expect(
          listRequests.some(
            (url) => url.searchParams.get('q') === 'Alpha',
          ),
        ).toBe(true)
      },
      { timeout: 1500 },
    )
    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'CSV' }))

    await waitFor(() => {
      expect(exportRequests).toHaveLength(2)
    })
    const params = exportRequests[1]!.searchParams
    expect(params.get('q')).toBe('Alpha')
    expect(params.has('bbox')).toBe(false)
    expect(params.get('format')).toBe('csv')
  })
})

describe('StationDetailPanel', () => {
  it('renders channels and sources, hides raw data, and shows Brak lokalizacji', async () => {
    server.use(
      stationDetailHandler(() =>
        makeDetail({
          location: null,
          location_name: null,
          sources: [
            {
              ...makeSource(),
              raw: { secret: 'raw-secret-value' },
            } as unknown as SourceSummary,
          ],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Brak lokalizacji')).toBeInTheDocument()
    expect(screen.getByText('Pierwsza migawka')).toBeInTheDocument()
    expect(screen.getByText('Ostatnia migawka')).toBeInTheDocument()
    expect(screen.queryByText('Ostatni snapshot')).not.toBeInTheDocument()
    expect(screen.getByText('chan-a')).toBeInTheDocument()
    expect(screen.getByText('448,6875 MHz')).toBeInTheDocument()
    expect(screen.getByText('11K0F3E')).toBeInTheDocument()
    expect(screen.getAllByText(/rrl\.xlsx/).length).toBeGreaterThan(0)
    expect(screen.getByText(/CC BY 4\.0/)).toBeInTheDocument()
    expect(screen.queryByText(/raw-secret-value/)).not.toBeInTheDocument()
    expect(screen.queryByText(/raw/)).not.toBeInTheDocument()
  })

  it('translates station and channel enums and keeps raw IDs secondary', async () => {
    server.use(
      stationDetailHandler(() =>
        makeDetail({
          channels: [
            makeChannel({
              channel_role: 'RX',
              status: 'EXPIRED',
            }),
          ],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(screen.getAllByText('Rejestr RRL (UKE)').length).toBeGreaterThan(
      0,
    )
    expect(screen.getByText('Wysoka')).toBeInTheDocument()
    expect(screen.getByText('Odbiorcza')).toBeInTheDocument()
    expect(screen.getByText('Wygasła')).toBeInTheDocument()
    expect(screen.getAllByText('RRL').length).toBeGreaterThan(0)
  })

  it('applies frequency and distance preferences to channel frequency and coverage radius', async () => {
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
      stationDetailHandler(() =>
        makeDetail({
          coverage_radius_km: 5,
          channels: [
            makeChannel({
              freq_tx_hz: 2_400_000_000,
              freq_rx_hz: 2_400_000_000,
            }),
          ],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderWithProviders(
      <PreferencesProvider>
        <StationPanel onFlyTo={vi.fn()} />
      </PreferencesProvider>,
    )

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getAllByText('2,4 GHz').length).toBeGreaterThan(0)
      expect(screen.getAllByText('3,1 mi').length).toBeGreaterThan(0)
    })
  })

  it('shows external context links for a station with coordinates and hides them without a location', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    const { unmount } = renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    const section = screen.getByTestId('context-links')
    expect(
      within(section).getByRole('heading', {
        level: 3,
        name: 'Linki zewnętrzne',
      }),
    ).toBeInTheDocument()
    const gpsjam = within(section).getByRole('link', {
      name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
    })
    expect(gpsjam).toHaveAttribute(
      'href',
      'https://gpsjam.org/?lat=52.22970&lon=21.01220&z=10',
    )
    expect(gpsjam).toHaveAttribute('target', '_blank')
    expect(gpsjam).toHaveAttribute('rel', 'noopener noreferrer')
    for (const link of within(section).getAllByRole('link')) {
      expect(link.getAttribute('href')).toMatch(/^https:\/\//)
    }
    unmount()

    server.use(
      stationDetailHandler(() =>
        makeDetail({ location: null, location_name: null }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })
    renderStationPanel()
    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
  })

  it('uses DataTable cards for channels on narrow panels and keeps LOS accessible', async () => {
    const matchMedia = stubViewportWidth(390)
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    try {
      renderStationPanel()

      expect(
        await screen.findByRole('heading', { name: 'Alpha FM' }),
      ).toBeInTheDocument()
      expect(matchMedia).toHaveBeenCalledWith('(max-width: 639px)')
      const table = document.querySelector(
        '[data-slot="data-table"]',
      ) as HTMLElement | null
      expect(table).not.toBeNull()
      expect(table).toHaveAttribute('data-mode', 'cards')
      expect(screen.getByText('Modulacja:')).toBeInTheDocument()
      expect(screen.getByText('Rola:')).toBeInTheDocument()
      expect(
        screen.getByRole('button', { name: 'LOS dla chan-a' }),
      ).toBeInTheDocument()
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('uses DataTable cards for channels in a narrow desktop analysis panel', async () => {
    const matchMedia = vi.fn((query: string) => ({
      matches: false,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }))
    vi.stubGlobal('matchMedia', matchMedia)
    const rectSpy = vi
      .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
      .mockReturnValue({
        x: 0,
        y: 0,
        top: 0,
        left: 0,
        right: 368,
        bottom: 400,
        width: 368,
        height: 400,
        toJSON: () => ({}),
      } as DOMRect)
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    try {
      renderStationPanel()

      expect(
        await screen.findByRole('heading', { name: 'Alpha FM' }),
      ).toBeInTheDocument()
      expect(matchMedia).toHaveBeenCalledWith('(max-width: 767px)')
      expect(matchMedia).toHaveBeenCalledWith('(max-width: 639px)')

      const wrapper = document.querySelector(
        '[data-slot="data-table"]',
      ) as HTMLElement | null
      expect(wrapper).not.toBeNull()
      expect(wrapper).toHaveAttribute('data-mode', 'cards')
      expect(wrapper).toHaveClass('min-w-0', 'max-w-full')
      expect(screen.queryByRole('table')).not.toBeInTheDocument()

      const list = screen.getByRole('list', { name: 'Kanały stacji' })
      const card = within(list).getByRole('listitem')
      expect(card).toHaveClass('min-w-0')
      expect(
        card.querySelector('[data-slot="data-table-card-title"]'),
      ).toHaveTextContent('chan-a')
      expect(
        card.querySelector('[data-slot="data-table-card-title"]'),
      ).toHaveTextContent('448,6875 MHz')
      expect(
        card.querySelector('[data-slot="data-table-card-title"]'),
      ).toHaveTextContent('11K0F3E')
      expect(within(card).getByText('Aktywna')).toBeInTheDocument()
      expect(within(card).getByText('Modulacja:')).toBeInTheDocument()
      expect(within(card).getByText('Rola:')).toBeInTheDocument()
      expect(within(card).getByText('EIRP:')).toBeInTheDocument()
      expect(
        within(card).getByRole('button', { name: 'LOS dla chan-a' }),
      ).toBeInTheDocument()
    } finally {
      rectSpy.mockRestore()
      vi.unstubAllGlobals()
    }
  })

  it('keeps long source URLs wrapping inside the panel', async () => {
    const longUrl = `https://example.test/${'segment/'.repeat(40)}rrl.xlsx`
    server.use(
      stationDetailHandler(() =>
        makeDetail({
          sources: [makeSource({ source_url: longUrl })],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const link = await screen.findByRole('link', { name: longUrl })
    expect(link).toHaveClass(
      'break-all',
      'max-w-full',
      'pointer-coarse:inline-flex',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
      'pointer-coarse:items-center',
    )
  })

  it('city_precision_is_labelled_as_an_approximate_centroid', async () => {
    server.use(
      stationDetailHandler(() =>
        makeDetail({ location_precision: 'CITY' }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Centroid miejscowości')).toBeInTheDocument()
    expect(
      screen.getByText('Lokalizacja przybliżona — centroid miejscowości.'),
    ).toBeInTheDocument()
  })

  it('exact_precision_does_not_show_the_approximate_note', async () => {
    server.use(
      stationDetailHandler(() =>
        makeDetail({ location_precision: 'EXACT' }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Dokładna')).toBeInTheDocument()
    expect(
      screen.queryByText('Lokalizacja przybliżona — centroid miejscowości.'),
    ).not.toBeInTheDocument()
  })

  it('station_detail_never_links_unsafe_source_urls', async () => {
    const unsafeUrls = [
      'javascript:alert(1)',
      'data:text/html,<p>x</p>',
      '//evil.example',
      'not a url',
    ]

    server.use(
      stationDetailHandler(() =>
        makeDetail({
          sources: unsafeUrls.map((sourceUrl, index) =>
            makeSource({
              source_record_id: `RRL/${index + 1}`,
              source_url: sourceUrl,
            }),
          ),
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()

    const anchors = Array.from(document.querySelectorAll('a'))

    for (const anchor of anchors) {
      expect(['http:', 'https:']).toContain(new URL(anchor.href).protocol)
    }

    for (const unsafeUrl of unsafeUrls) {
      expect(
        anchors.some((anchor) => anchor.getAttribute('href') === unsafeUrl),
      ).toBe(false)
      expect(
        screen.queryByRole('link', { name: unsafeUrl }),
      ).not.toBeInTheDocument()
      expect(screen.getByText(unsafeUrl)).toBeInTheDocument()
    }
  })

  it('station_detail_links_safe_https_source_urls', async () => {
    const safeUrl = 'https://example.test/rrl.xlsx'

    server.use(
      stationDetailHandler(() =>
        makeDetail({
          sources: [makeSource({ source_url: safeUrl })],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const link = (await screen.findByRole('link', {
      name: safeUrl,
    })) as HTMLAnchorElement

    expect(link).toHaveAttribute('href', safeUrl)
    expect(link).toHaveAttribute('target', '_blank')
    expect(link).toHaveAttribute('rel', 'noreferrer')
    expect(new URL(link.href).protocol).toBe('https:')
  })

  it('station_detail_links_safe_http_source_urls', async () => {
    const safeUrl = 'http://example.test/rrl.xlsx'

    server.use(
      stationDetailHandler(() =>
        makeDetail({
          sources: [makeSource({ source_url: safeUrl })],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const link = (await screen.findByRole('link', {
      name: safeUrl,
    })) as HTMLAnchorElement

    expect(link).toHaveAttribute('href', safeUrl)
    expect(new URL(link.href).protocol).toBe('http:')
  })

  it('station_detail_renders_nothing_for_whitespace_source_url', async () => {
    const whitespaceUrl = '   '

    server.use(
      stationDetailHandler(() =>
        makeDetail({
          sources: [makeSource({ source_url: whitespaceUrl })],
        }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const heading = await screen.findByRole('heading', {
      name: 'Źródła danych',
    })
    const sourceSection = heading.closest('section') as HTMLElement

    expect(within(sourceSection).queryByRole('link')).not.toBeInTheDocument()

    // Old rows rendered the raw whitespace as a text node; nothing should
    // survive as visible source URL text now.
    const whitespaceTextNodes = Array.from(
      sourceSection.querySelectorAll('*'),
    ).filter((element) =>
      Array.from(element.childNodes).some(
        (node) =>
          node.nodeType === Node.TEXT_NODE &&
          node.textContent === whitespaceUrl,
      ),
    )

    expect(whitespaceTextNodes).toHaveLength(0)
  })

  it('emits fly, LOS and CHIRP actions', async () => {
    let exportRequest: URL | null = null
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
      http.get('/api/v1/export/chirp', ({ request }) => {
        exportRequest = new URL(request.url)
        return new HttpResponse('csv', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition': 'attachment; filename="stations.chirp.csv"',
          },
        })
      }),
    )
    seedRenderedMapUi({
      selectedStationId: 'station-1',
      asOf: '2026-09-30',
    })

    const user = userEvent.setup()
    const { onFlyTo } = renderStationPanel()

    await screen.findByRole('heading', { name: 'Alpha FM' })

    await user.click(
      screen.getByRole('button', { name: 'Pokaż na mapie' }),
    )
    expect(onFlyTo).toHaveBeenCalledWith({ lat: 52.2297, lon: 21.0122 })

    await user.click(
      screen.getByRole('button', { name: 'LOS dla chan-a' }),
    )
    expect(getRenderedMapUi()).toMatchObject({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      panel: 'los',
    })

    await user.click(
      screen.getByRole('button', { name: 'Eksport CHIRP' }),
    )

    await waitFor(() => {
      expect(exportRequest?.searchParams.get('station_ids')).toBe(
        'station-1',
      )
      expect(exportRequest?.searchParams.get('as_of')).toBe('2026-09-30')
    })
    expect(toast.success).toHaveBeenCalled()
  })

  it('links to the printable report with as_of and exports the single station', async () => {
    const exportRequests: URL[] = []
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
      http.get('/api/v1/export/stations', ({ request }) => {
        exportRequests.push(new URL(request.url))
        return new HttpResponse('<kml/>', {
          headers: {
            'content-type': 'application/vnd.google-earth.kml+xml',
            'content-disposition':
              'attachment; filename="rf-stations-20260930.kml"',
          },
        })
      }),
    )
    seedRenderedMapUi({
      selectedStationId: 'station-1',
      asOf: '2026-09-30',
    })
    const user = userEvent.setup()
    renderStationPanel()

    await screen.findByRole('heading', { name: 'Alpha FM' })
    expect(
      screen.getByRole('link', { name: 'Raport do druku' }),
    ).toHaveAttribute(
      'href',
      '/stations/station-1/print?as_of=2026-09-30',
    )

    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'KML' }))

    await waitFor(() => {
      expect(exportRequests).toHaveLength(1)
    })
    const params = exportRequests[0]!.searchParams
    expect(params.get('format')).toBe('kml')
    expect(params.get('q')).toBe('Alpha FM')
    expect(params.get('as_of')).toBe('2026-09-30')
    expect(toast.success).toHaveBeenCalledWith('Wyeksportowano plik KML')
  })

  it('shows a not-found state when the detail returns 404', async () => {
    server.use(
      stationDetailHandler(() => notFound()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'missing' })

    renderStationPanel()

    expect(
      await screen.findByText('Stacja nie znaleziona'),
    ).toBeInTheDocument()
  })

  it('uses a new query key for asOf and ignores a stale old response', async () => {
    const detailRequests: URL[] = []
    server.use(
      stationDetailHandler(async (url) => {
        const asOf = url.searchParams.get('as_of')
        if (asOf === '2026-09-30') {
          await delay(200)
          return makeDetail({ station_name: 'Old Snapshot' })
        }
        return makeDetail({ station_name: 'New Snapshot' })
      }, detailRequests),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({
      selectedStationId: 'station-1',
      asOf: '2026-09-30',
    })

    renderStationPanel()

    await waitFor(() => {
      expect(
        detailRequests.some(
          (url) => url.searchParams.get('as_of') === '2026-09-30',
        ),
      ).toBe(true)
    })

    act(() => {
      getRenderedMapUi().setAsOf('2026-10-05')
    })

    expect(
      await screen.findByRole('heading', { name: 'New Snapshot' }),
    ).toBeInTheDocument()
    expect(
      detailRequests.some(
        (url) => url.searchParams.get('as_of') === '2026-10-05',
      ),
    ).toBe(true)

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 300))
    })

    expect(screen.queryByText('Old Snapshot')).not.toBeInTheDocument()
    expect(
      screen.getByRole('heading', { name: 'New Snapshot' }),
    ).toBeInTheDocument()
  })

  it('renders the channel spectrum section alongside the textual channel table', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Widmo kanałów' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('img', {
        name: 'Widmo kanałów: liczba kanałów 1, zakres 448,6875 MHz – 448,6875 MHz',
      }),
    ).toBeInTheDocument()
    expect(screen.getByText('chan-a')).toBeInTheDocument()
  })

  it('copies the formatted coordinates and as_of permalink with toast feedback', async () => {
    const user = userEvent.setup()
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    })
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({
      selectedStationId: 'station-1',
      asOf: '2026-09-30',
    })

    try {
      renderStationPanel()

      await screen.findByRole('heading', { name: 'Alpha FM' })
      await user.click(
        screen.getByRole('button', { name: 'Kopiuj współrzędne' }),
      )
      await waitFor(() => {
        expect(writeText).toHaveBeenCalledWith(
          '52.2297, 21.0122 · KO02mf',
        )
        expect(toast.success).toHaveBeenCalledWith(
          'Skopiowano współrzędne.',
        )
      })

      await user.click(screen.getByRole('button', { name: 'Kopiuj link' }))
      await waitFor(() => {
        expect(writeText).toHaveBeenLastCalledWith(
          `${window.location.origin}/map?as_of=2026-09-30&station=station-1&layers=stations`,
        )
        expect(toast.success).toHaveBeenCalledWith('Skopiowano link.')
      })
    } finally {
      Reflect.deleteProperty(navigator, 'clipboard')
    }
  })

  it('reports clipboard failures with a Polish error toast', async () => {
    const user = userEvent.setup()
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: {
        writeText: vi.fn().mockRejectedValue(new Error('denied')),
      },
    })
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    try {
      renderStationPanel()

      await screen.findByRole('heading', { name: 'Alpha FM' })
      await user.click(screen.getByRole('button', { name: 'Kopiuj link' }))
      await waitFor(() => {
        expect(toast.error).toHaveBeenCalledWith(
          'Nie udało się skopiować linku.',
        )
      })
    } finally {
      Reflect.deleteProperty(navigator, 'clipboard')
    }
  })

  it('disables coordinate copying when the station has no location', async () => {
    server.use(
      stationDetailHandler(() =>
        makeDetail({ location: null, location_name: null }),
      ),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    await screen.findByRole('heading', { name: 'Alpha FM' })
    expect(
      screen.getByRole('button', { name: 'Kopiuj współrzędne' }),
    ).toBeDisabled()
  })

  it('adds and removes the station from the comparison with aria-pressed and a counter', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })
    const user = userEvent.setup()

    renderStationPanel()

    await screen.findByRole('heading', { name: 'Alpha FM' })
    const addButton = screen.getByRole('button', {
      name: 'Dodaj do porównania',
    })
    expect(addButton).toHaveAttribute('aria-pressed', 'false')
    expect(screen.getByTestId('compare-count')).toHaveTextContent(
      'W porównaniu: 0/3',
    )

    await user.click(addButton)
    expect(getRenderedMapUi().compareStationIds).toEqual(['station-1'])
    expect(getRenderedMapUi().compareStationLabels).toEqual({
      'station-1': 'Alpha FM',
    })
    const removeButton = screen.getByRole('button', {
      name: 'Usuń z porównania',
    })
    expect(removeButton).toHaveAttribute('aria-pressed', 'true')
    expect(screen.getByTestId('compare-count')).toHaveTextContent(
      'W porównaniu: 1/3',
    )

    await user.click(removeButton)
    expect(getRenderedMapUi().compareStationIds).toEqual([])
    expect(
      screen.getByRole('button', { name: 'Dodaj do porównania' }),
    ).toHaveAttribute('aria-pressed', 'false')
  })

  it('links each history snapshot date to the map at that date', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page(
          [
            makeHistory({ id: 2, snapshot_date: '2026-10-05' }),
            makeHistory({ id: 1, snapshot_date: '2026-09-30' }),
          ],
          { total: 3 },
        ),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    const links = await within(history).findAllByRole('link', {
      name: 'Mapa z tego dnia',
    })
    expect(links).toHaveLength(2)
    expect(links[0]).toHaveAttribute(
      'href',
      '/map?as_of=2026-10-05&station=station-1&layers=stations',
    )
    expect(links[1]).toHaveAttribute(
      'href',
      '/map?as_of=2026-09-30&station=station-1&layers=stations',
    )
    expect(
      within(history).getByRole('button', {
        name: 'Wczytaj starsze zmiany',
      }),
    ).toBeInTheDocument()
  })

  it('opens the watchdog dialog from station detail and creates a station watchdog', async () => {
    let posted: Record<string, unknown> | null = null
    const webhook =
      'https://discord.com/api/webhooks/123456789012345678/token'

    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          { id: 'watchdog-new', name: 'Obserwuj Alpha FM' },
          { status: 201 },
        )
      }),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    const user = userEvent.setup()
    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    await user.click(
      screen.getByRole('button', { name: 'Obserwuj stację' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(within(dialog).getByTestId('watchdog-station-target')).toHaveTextContent(
      'Alpha FM',
    )

    for (const label of [
      'Nowa stacja',
      'Zmiana stacji',
      'Wygaśnięcie stacji',
      'Nowy kanał',
      'Zmiana kanału',
      'Wygaśnięcie kanału',
    ]) {
      expect(
        within(dialog).getByRole('checkbox', { name: label }),
      ).toBeChecked()
    }
    expect(
      within(dialog).getByRole('checkbox', { name: 'Nowy BTS' }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', { name: 'Nowy przemiennik' }),
    ).not.toBeChecked()

    await user.click(
      within(dialog).getByRole('checkbox', { name: 'Wygaśnięcie kanału' }),
    )
    await user.type(within(dialog).getByLabelText('Nazwa'), 'Obserwuj Alpha FM')
    await user.type(within(dialog).getByLabelText('Adres docelowy'), webhook)
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Obserwuj Alpha FM',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: webhook,
        center: null,
        radius_meters: null,
        teryt_code: null,
        station_id: 'station-1',
        bts_site_key: null,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [
          'STATION_NEW',
          'STATION_CHANGED',
          'STATION_EXPIRED',
          'CHANNEL_NEW',
          'CHANNEL_CHANGED',
        ],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
    expect(toast.success).toHaveBeenCalledWith(
      'Utworzono watchdog',
      expect.objectContaining({
        action: expect.objectContaining({
          label: 'Przejdź do watchdogów',
        }),
      }),
    )
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Nowy watchdog' }),
      ).not.toBeInTheDocument()
    })
  })
})

describe('StationHistory', () => {
  it('renders changed fields and channel added, removed and changed lists', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 1,
            diff: {
              status: 'EXPIRED',
              station_name: 'Alpha FM',
              channels: {
                added: ['chan-c'],
                removed: ['chan-a'],
                changed: ['chan-b'],
              },
            },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText('Status: Wygasła'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Nazwa stacji: Alpha FM'),
    ).toBeInTheDocument()
    expect(within(history).getByText('Dodane kanały')).toBeInTheDocument()
    expect(within(history).getByText('chan-c')).toBeInTheDocument()
    expect(within(history).getByText('Usunięte kanały')).toBeInTheDocument()
    expect(within(history).getByText('chan-a')).toBeInTheDocument()
    expect(within(history).getByText('Zmienione kanały')).toBeInTheDocument()
    expect(within(history).getByText('chan-b')).toBeInTheDocument()
  })

  it('never flashes the empty history state on first load', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 1,
            diff: { note: 'alpha-history' },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    const watcher = watchForText('Brak historii zmian.')

    try {
      renderStationPanel()
      expect(
        await screen.findByText('Inne pole: alpha-history'),
      ).toBeInTheDocument()
    } finally {
      watcher.stop()
    }

    expect(watcher.matches).toHaveLength(0)
  })

  it('shows only the new station history when switching between cached stations', async () => {
    server.use(
      stationDetailHandler((url) =>
        url.pathname.includes('station-b')
          ? makeDetail({ id: 'station-b', station_name: 'Beta FM' })
          : makeDetail({ id: 'station-a', station_name: 'Alpha FM' }),
      ),
      stationHistoryHandler((url) => {
        const isBeta = url.pathname.includes('station-b')

        return page([
          makeHistory({
            id: isBeta ? 2 : 1,
            diff: { note: isBeta ? 'beta-history' : 'alpha-history' },
          }),
        ])
      }),
    )
    seedRenderedMapUi({ selectedStationId: 'station-a' })

    renderStationPanel()

    expect(
      await screen.findByRole('heading', { name: 'Alpha FM' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByText('Inne pole: alpha-history'),
    ).toBeInTheDocument()

    act(() => {
      getRenderedMapUi().setSelectedStationId('station-b')
    })
    expect(
      await screen.findByRole('heading', { name: 'Beta FM' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByText('Inne pole: beta-history'),
    ).toBeInTheDocument()

    // Both details and histories are now cached; switch back and forth and
    // ensure the old station's timeline never commits under the new header.
    act(() => {
      getRenderedMapUi().setSelectedStationId('station-a')
    })
    await screen.findByRole('heading', { name: 'Alpha FM' })
    await screen.findByText('Inne pole: alpha-history')

    const watcher = watchForCombination('Beta FM', 'alpha-history')

    try {
      flushSync(() => {
        getRenderedMapUi().setSelectedStationId('station-b')
      })
      expect(
        screen.getByRole('heading', { name: 'Beta FM' }),
      ).toBeInTheDocument()
      expect(
        screen.queryByText(/alpha-history/),
      ).not.toBeInTheDocument()
      expect(
        await screen.findByText('Inne pole: beta-history'),
      ).toBeInTheDocument()
    } finally {
      watcher.stop()
    }

    expect(watcher.matches).toHaveLength(0)
    expect(
      screen.queryByText(/alpha-history/),
    ).not.toBeInTheDocument()
  })

  it('loads older history pages', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler((url) => {
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === 0) {
          return page(
            [
              makeHistory({
                id: 2,
                snapshot_date: '2026-10-05',
                diff: { status: 'EXPIRED' },
              }),
            ],
            { total: 2, limit: 20, offset: 0 },
          )
        }
        return page(
          [
            makeHistory({
              id: 1,
              snapshot_date: '2026-09-30',
              action: 'CREATED',
              diff: { station_name: 'Alpha FM' },
            }),
          ],
          { total: 2, limit: 20, offset: 20 },
        )
      }, requests),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    const user = userEvent.setup()
    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText('Status: Wygasła'),
    ).toBeInTheDocument()

    await user.click(
      within(history).getByRole('button', {
        name: 'Wczytaj starsze zmiany',
      }),
    )

    await waitFor(() => {
      expect(
        within(history).getByText('Nazwa stacji: Alpha FM'),
      ).toBeInTheDocument()
    })
    expect(
      requests.some((url) => url.searchParams.get('offset') === '20'),
    ).toBe(true)
  })

  it('shows a not-found state when the history returns 404', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => notFound()),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText('Stacja nie znaleziona'),
    ).toBeInTheDocument()
  })
})

describe('exportChirp', () => {
  it('downloads the blob with the Content-Disposition filename and toasts', async () => {
    server.use(
      http.get('/api/v1/export/chirp', () =>
        new HttpResponse('csv', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition': 'attachment; filename="stations.chirp.csv"',
          },
        }),
      ),
    )

    const anchors: HTMLAnchorElement[] = []
    const originalCreateElement = document.createElement.bind(document)
    vi.spyOn(document, 'createElement').mockImplementation(
      ((tagName: string, options?: ElementCreationOptions) => {
        const element = originalCreateElement(tagName, options)
        if (tagName === 'a') {
          anchors.push(element as HTMLAnchorElement)
        }
        return element
      }) as typeof document.createElement,
    )
    vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
      () => {},
    )

    await exportChirp({ station_ids: 'station-1' })

    expect(URL.createObjectURL).toHaveBeenCalled()
    expect(anchors[0]?.download).toBe('stations.chirp.csv')
    expect(anchors[0]?.href).toBe('blob:chirp')
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:chirp')
    expect(toast.success).toHaveBeenCalled()
  })

  it('maps an ApiError to a Polish error toast', async () => {
    server.use(
      http.get('/api/v1/export/chirp', () => notFound()),
    )

    await exportChirp({ station_ids: 'missing' })

    expect(toast.error).toHaveBeenCalledWith('Nie znaleziono zasobu.')
    expect(toast.error).not.toHaveBeenCalledWith('station not found')
    expect(URL.createObjectURL).not.toHaveBeenCalled()
  })
})

describe('tablet layout', () => {
  it('keeps the station panel usable at 820x1180 with coarse touch targets', async () => {
    window.innerWidth = 820
    window.innerHeight = 1180

    server.use(stationListHandler(() => page([makeStation()])))

    renderStationPanel()

    const search = await screen.findByLabelText('Szukaj stacji')
    expect(search).toHaveClass('pointer-coarse:min-h-11')
    expect(screen.getByLabelText('Rodzaj stacji')).toHaveClass(
      'pointer-coarse:min-h-11',
    )
    expect(screen.getByLabelText('Status')).toHaveClass(
      'pointer-coarse:min-h-11',
    )
    expect(screen.getByLabelText('Źródło')).toHaveClass(
      'pointer-coarse:min-h-11',
    )

    const row = await screen.findByTestId('station-row')
    expect(row).toHaveClass('pointer-coarse:min-h-11')
  })
})

describe('StationHistory readable diffs', () => {
  it('shows unknown actions with a Polish fallback and secondary raw code', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 7,
            action: 'SPLIT',
            diff: { status: 'ACTIVE', operator_name: null },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    const actionLabel = await within(history).findByText('Inna zmiana')
    expect(actionLabel.textContent).toBe('Inna zmiana')
    expect(actionLabel.textContent).not.toContain('SPLIT')
    const actionCode = within(history).getByText('SPLIT')
    expect(actionCode.tagName).toBe('CODE')
    expect(within(history).getByText('Status: Aktywna')).toBeInTheDocument()
    expect(within(history).getByText('Operator: brak')).toBeInTheDocument()
    expect(history.textContent).not.toContain('[object Object]')
    expect(history.textContent).not.toContain('"status"')
  })

  it('renders unknown enum values with a Polish fallback and secondary raw code', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 11,
            action: 'MODIFIED',
            diff: { status: 'SUSPENDED', custom_field: 'tajne' },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    const statusSentence = await within(history).findByText(
      'Status: Nieznana wartość',
    )
    const statusRow = statusSentence.closest(
      '[data-testid="history-field"]',
    ) as HTMLElement | null
    expect(statusRow).not.toBeNull()
    expect(statusRow?.textContent).not.toContain(
      'Nieznana wartość (SUSPENDED)',
    )
    const enumCode = within(statusRow as HTMLElement).getByText('SUSPENDED')
    expect(enumCode.tagName).toBe('CODE')

    const fieldRow = within(history)
      .getByText('Inne pole: tajne')
      .closest('[data-testid="history-field"]') as HTMLElement | null
    expect(fieldRow).not.toBeNull()
    const fieldCode = within(fieldRow as HTMLElement).getByText('custom_field')
    expect(fieldCode.tagName).toBe('CODE')
  })

  it('preserves remaining fields on defensive channel entries with only channel_key', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 12,
            action: 'MODIFIED',
            diff: {
              channels: {
                added: [],
                removed: [],
                changed: [
                  {
                    channel_key: 'chan-defensive',
                    status: 'SUSPENDED',
                    bandwidth_hz: 12_500_000,
                    mystery_field: 'tajne',
                  },
                ],
              },
            },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText(/chan-defensive \(Nieznana wartość\)/),
    ).toBeInTheDocument()
    expect(history.textContent).toContain('Szerokość pasma: 12,500 MHz')
    expect(history.textContent).toContain('Inne pole: tajne')
    expect(history.textContent).not.toContain('[object Object]')
    expect(within(history).getByText('SUSPENDED').tagName).toBe('CODE')
    expect(within(history).getByText('mystery_field').tagName).toBe('CODE')
  })

  it('renders a realistic ingestor metadata diff without raw codes or Inne pole rows', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 9,
            action: 'MODIFIED',
            diff: {
              station_name: 'Alpha FM',
              data_quality: 'HIGH',
              last_confirmed_at: '2026-10-05T08:30:00Z',
              retrieved_at: '2026-10-05T08:30:00Z',
              occurrence_count: 2,
              business_key: 'RRL:1070:ABC',
              source_record_id: 'RRL/1',
              source_dataset: '1070',
              source_file: 'rrl.xlsx',
              source_url: 'https://example.test/rrl.xlsx',
              source_license: 'CC BY 4.0',
              channels: {
                added: [],
                removed: [],
                changed: ['chan-a'],
              },
            },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText('Nazwa stacji: Alpha FM'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Jakość danych: Wysoka'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Liczba wystąpień: 2'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Klucz biznesowy: RRL:1070:ABC'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText(
        'Identyfikator rekordu źródłowego: RRL/1',
      ),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Zestaw danych źródłowych: 1070'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Plik źródłowy: rrl.xlsx'),
    ).toBeInTheDocument()
    expect(
      within(history).getByText(
        'Adres źródłowy: https://example.test/rrl.xlsx',
      ),
    ).toBeInTheDocument()
    expect(
      within(history).getByText('Licencja źródłowa: CC BY 4.0'),
    ).toBeInTheDocument()

    expect(within(history).queryByText(/Inne pole/)).not.toBeInTheDocument()
    expect(history.querySelectorAll('code')).toHaveLength(0)
    for (const rawKey of [
      'retrieved_at',
      'last_confirmed_at',
      'occurrence_count',
      'business_key',
      'source_record_id',
      'source_dataset',
      'source_file',
      'source_url',
      'source_license',
    ]) {
      expect(history.textContent, rawKey).not.toContain(rawKey)
    }
    expect(history.textContent).not.toContain('Data pobrania')
    expect(history.textContent).not.toContain('Ostatnie potwierdzenie')
  })

  it('shows Brak zmian for a diff containing only ingest bookkeeping metadata', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 10,
            action: 'MODIFIED',
            diff: {
              retrieved_at: '2026-10-05T08:30:00Z',
              last_confirmed_at: '2026-10-05T08:30:00Z',
            },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(await within(history).findByText('Brak zmian.')).toBeInTheDocument()
    expect(within(history).queryByText(/Inne pole/)).not.toBeInTheDocument()
    expect(within(history).queryByText(/Data pobrania/)).not.toBeInTheDocument()
  })

  it('formats channel diff objects without leaking raw field names', async () => {
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() =>
        page([
          makeHistory({
            id: 8,
            diff: {
              channels: {
                added: [
                  {
                    channel_key: 'chan-new',
                    freq_tx_hz: 145_500_000,
                    channel_role: 'TX',
                    status: 'ACTIVE',
                  },
                ],
                removed: ['chan-old'],
                changed: [
                  {
                    channel_key: 'chan-x',
                    before: { status: 'ACTIVE' },
                    after: { status: 'EXPIRED' },
                  },
                ],
              },
            },
          }),
        ]),
      ),
    )
    seedRenderedMapUi({ selectedStationId: 'station-1' })

    renderStationPanel()

    const history = await screen.findByTestId('station-history')
    expect(
      await within(history).findByText(
        'chan-new (145,500 MHz, Nadawcza, Aktywna)',
      ),
    ).toBeInTheDocument()
    expect(within(history).getByText('chan-old')).toBeInTheDocument()
    expect(
      within(history).getByText('chan-x: Status: Aktywna → Wygasła'),
    ).toBeInTheDocument()
    expect(history.textContent).not.toContain('freq_tx_hz')
    expect(history.textContent).not.toContain('[object Object]')
  })
})

describe('StationList mobile sheet', () => {
  it('closes the mobile sheet and flies to the station before showing detail', async () => {
    stubViewportWidth(390)
    server.use(
      stationListHandler(() => page([makeStation()])),
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({ panelOpen: true })

    try {
      const user = userEvent.setup()
      const { onFlyTo } = renderStationPanel()

      await user.click(
        await screen.findByRole('button', { name: /Alpha FM/ }),
      )

      expect(getRenderedMapUi().selectedStationId).toBe('station-1')
      expect(getRenderedMapUi().panelOpen).toBe(false)
      expect(onFlyTo).toHaveBeenCalledWith({
        lat: 52.2297,
        lon: 21.0122,
      })
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('closes the real mobile AnalysisPanel sheet from Pokaż na mapie', async () => {
    stubViewportWidth(390)
    server.use(
      stationDetailHandler(() => makeDetail()),
      stationHistoryHandler(() => page([])),
    )
    seedRenderedMapUi({
      panel: 'stations',
      panelOpen: true,
      selectedStationId: 'station-1',
      asOf: null,
    })

    try {
      const user = userEvent.setup()
      renderWithProviders(<AnalysisPanel />)

      expect(
        await screen.findByRole('heading', { name: 'Alpha FM' }),
      ).toBeInTheDocument()
      expect(screen.getByTestId('analysis-panel')).toBeInTheDocument()

      await user.click(
        screen.getByRole('button', { name: 'Pokaż na mapie' }),
      )

      expect(getRenderedMapUi().panelOpen).toBe(false)
      await waitFor(() => {
        expect(
          screen.queryByTestId('analysis-panel'),
        ).not.toBeInTheDocument()
      })
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it.each([640, 641])(
    'keeps the analysis panel open when Pokaż na mapie is clicked at %ipx',
    async (width) => {
      stubViewportWidth(width)
      server.use(
        stationDetailHandler(() => makeDetail()),
        stationHistoryHandler(() => page([])),
      )
      seedRenderedMapUi({
        panelOpen: true,
        selectedStationId: 'station-1',
        asOf: null,
      })

      try {
        const user = userEvent.setup()
        const { onFlyTo } = renderStationPanel()

        await screen.findByRole('heading', { name: 'Alpha FM' })
        await user.click(
          screen.getByRole('button', { name: 'Pokaż na mapie' }),
        )

        expect(onFlyTo).toHaveBeenCalledWith({
          lat: 52.2297,
          lon: 21.0122,
        })
        expect(getRenderedMapUi().panelOpen).toBe(true)
      } finally {
        vi.unstubAllGlobals()
      }
    },
  )
})
