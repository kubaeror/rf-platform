import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { useUiStore } from '@/stores/ui'
import type { CellSite } from '@/types/api'

import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_DEFAULT_BBOX,
  CELLS_EMPTY_AREA,
  CELLS_SCOPE_NOTE,
} from './cells'
import { CellsPage } from './CellsPage'

const requests: URL[] = []
const MAP_BBOX = '19.8,50,20.1,50.1'

function makeCellSite(overrides: Partial<CellSite> = {}): CellSite {
  return {
    id: 1,
    source: 'OPENCELLID',
    external_id: 'LTE:260:6:123:456',
    radio: 'LTE',
    mcc: 260,
    mnc: 6,
    lac: 123,
    cid: 456,
    pci_psc: 17,
    range_m: 1500,
    samples: 42,
    first_seen_at: '2024-01-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
    fetched_at: '2026-12-05T03:15:00Z',
    precision: 'estimated',
    license: 'CC BY-SA 4.0',
    attribution: CELLS_ATTRIBUTION,
    lat: 52.2297,
    lon: 21.0122,
    geometry: { type: 'Point', coordinates: [21.0122, 52.2297] },
    bbox: [21.0122, 52.2297, 21.0122, 52.2297],
    ...overrides,
  }
}

function page<T>(items: T[], total = items.length, offset = 0) {
  return { items, total, limit: 50, offset }
}

function cellsHandler(
  getItems: (offset: number) => CellSite[] = () => [makeCellSite()],
  total = 1,
) {
  return http.get('/api/v1/cell-sites', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)
    const offset = Number(url.searchParams.get('offset') ?? 0)
    return HttpResponse.json(page(getItems(offset), total, offset))
  })
}

function renderPage() {
  return renderWithProviders(<CellsPage />)
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  useUiStore.setState(useUiStore.getInitialState(), true)
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('CellsPage', () => {
  it('renders cells, the exact CC BY-SA attribution and the Poland default bbox', async () => {
    server.use(cellsHandler())

    renderPage()

    expect(await screen.findByTestId('cells-table')).toBeInTheDocument()
    expect(
      screen.getByRole('table', { name: 'Stacje bazowe OpenCelliD' }),
    ).toBeInTheDocument()
    const row = screen.getByTestId('cell-site-row')
    expect(within(row).getByText('LTE')).toBeInTheDocument()
    expect(within(row).getByText('260')).toBeInTheDocument()
    expect(within(row).getByText('6')).toBeInTheDocument()
    expect(within(row).getByText('123')).toBeInTheDocument()
    expect(within(row).getByText('456')).toBeInTheDocument()
    expect(within(row).getByText('1500 m')).toBeInTheDocument()
    expect(within(row).getByText('42')).toBeInTheDocument()
    expect(within(row).getByText('52.23, 21.01')).toBeInTheDocument()

    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      CELLS_ATTRIBUTION,
    )
    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      'CC BY-SA 4.0',
    )
    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      'OpenCellID',
    )
    expect(screen.getByTestId('cells-scope-note')).toHaveTextContent(
      CELLS_SCOPE_NOTE,
    )
    expect(screen.getByTestId('cells-scope-note')).toHaveTextContent('MCC 260')
    expect(screen.getByTestId('cells-estimated-note')).toHaveTextContent(
      CELLS_APPROXIMATE_NOTE,
    )
    expect(screen.getByTestId('cells-estimated-note')).toHaveTextContent(
      'Pozycja szacowana',
    )
    expect(screen.getByTestId('cells-bbox')).toHaveTextContent(
      'Polska (domyślny',
    )

    expect(requests).toHaveLength(1)
    const params = requests[0]?.searchParams
    expect(params?.get('bbox')).toBe(CELLS_DEFAULT_BBOX)
    expect(params?.get('radio')).toBeNull()
    expect(params?.get('mnc')).toBeNull()
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('uses the current map bbox when the map has reported one', async () => {
    useUiStore.getState().setMapView({
      lat: 50.05,
      lon: 19.95,
      zoom: 11,
      bbox: MAP_BBOX,
    })
    server.use(cellsHandler())

    renderPage()

    await screen.findByTestId('cells-table')
    expect(requests[0]?.searchParams.get('bbox')).toBe(MAP_BBOX)
    expect(screen.getByTestId('cells-bbox')).toHaveTextContent(
      'bieżący widok mapy',
    )
  })

  it('sends the radio and MNC filters and resets the offset', async () => {
    const user = userEvent.setup()
    server.use(cellsHandler())

    renderPage()
    await screen.findByTestId('cells-table')

    await selectOption(
      user,
      'Filtr radio stacji bazowych',
      '5G NR',
    )
    await user.type(
      screen.getByRole('textbox', { name: 'Filtr MNC stacji bazowych' }),
      '6',
    )

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.get('radio')).toBe('NR')
      expect(params?.get('mnc')).toBe('6')
      expect(params?.get('offset')).toBe('0')
    })
  })

  it.each(['1000', 'abc'])(
    'rejects invalid MNC %s without querying and marks the input invalid',
    async (invalidMnc) => {
      const user = userEvent.setup()
      server.use(cellsHandler())

      renderPage()
      await screen.findByTestId('cells-table')

      const input = screen.getByRole('textbox', {
        name: 'Filtr MNC stacji bazowych',
      })
      const requestsBefore = requests.length

      await user.type(input, invalidMnc)

      const alert = await screen.findByRole('alert')
      expect(alert).toHaveTextContent('MNC musi być liczbą całkowitą')
      expect(alert).toHaveTextContent('0–999')
      expect(input).toHaveAttribute('aria-invalid', 'true')
      expect(input).toHaveAttribute('aria-describedby', 'cells-mnc-error')
      expect(screen.queryByTestId('cells-table')).not.toBeInTheDocument()

      await new Promise((resolve) => setTimeout(resolve, 350))

      expect(requests).toHaveLength(requestsBefore)
      expect(
        requests.some((url) => url.searchParams.get('mnc') === invalidMnc),
      ).toBe(false)
    },
  )

  it('pages through cells with offset pagination', async () => {
    const user = userEvent.setup()
    server.use(
      cellsHandler(
        (offset) => [makeCellSite({ id: offset + 1, cid: offset + 1 })],
        120,
      ),
    )

    renderPage()
    await screen.findByTestId('cells-table')

    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe('50')
    })
    expect(await screen.findByText('51')).toBeInTheDocument()
  })

  it('shows a pending state while the first page loads', () => {
    server.use(cellsHandler())

    renderPage()

    expect(screen.getByRole('status')).toHaveTextContent(
      'Ładowanie stacji bazowych…',
    )
  })

  it('shows the empty state when there is no data or no filter match', async () => {
    const user = userEvent.setup()
    server.use(cellsHandler(() => []))

    renderPage()

    expect(
      await screen.findByText('Brak danych — worker nie uruchomił się jeszcze.'),
    ).toBeInTheDocument()

    await selectOption(user, 'Filtr radio stacji bazowych', 'GSM')

    expect(
      await screen.findByText('Brak wyników spełniających wybrane filtry.'),
    ).toBeInTheDocument()
  })

  it('says the visible area is empty when the map is outside Poland', async () => {
    useUiStore.getState().setMapView({
      lat: 40.5,
      lon: 20.5,
      zoom: 10,
      bbox: '20,40,21,41',
    })
    server.use(cellsHandler(() => []))

    renderPage()

    expect(await screen.findByText(CELLS_EMPTY_AREA)).toBeInTheDocument()
    expect(
      screen.queryByText('Brak danych — worker nie uruchomił się jeszcze.'),
    ).not.toBeInTheDocument()
  })

  it('shows a retry state when the cell request fails', async () => {
    server.use(
      http.get(
        '/api/v1/cell-sites',
        () => new HttpResponse('boom', { status: 500 }),
      ),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Nie udało się pobrać stacji bazowych')
    expect(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      CELLS_ATTRIBUTION,
    )
  })

  it('keeps a null-location row in the list without inventing coordinates', async () => {
    server.use(
      cellsHandler(() => [
        makeCellSite({
          id: 2,
          cid: 789,
          lat: null,
          lon: null,
          geometry: null,
          bbox: null,
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByTestId('cells-table')).toBeInTheDocument()
    const row = screen.getByTestId('cell-site-row')
    expect(within(row).getByText('789')).toBeInTheDocument()
    expect(within(row).getAllByText('—').length).toBeGreaterThan(0)
    expect(screen.queryByText(/NaN/)).not.toBeInTheDocument()
    expect(screen.queryByText(/null/)).not.toBeInTheDocument()
  })

  it('never renders a raw payload even if one is returned', async () => {
    server.use(
      cellsHandler(
        () => [
          {
            ...makeCellSite(),
            raw: { secret: 'do-not-render' },
          } as CellSite,
        ],
      ),
    )

    renderPage()

    await screen.findByTestId('cells-table')
    expect(screen.queryByText(/do-not-render/)).not.toBeInTheDocument()
    expect(screen.queryByText(/raw/i)).not.toBeInTheDocument()
  })
})
