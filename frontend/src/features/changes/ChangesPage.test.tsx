import { fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  BtsSiteEventSummary,
  StationDiffItem,
  StationDiffResponse,
} from '@/types/api'

import { ChangesPage } from './ChangesPage'

const stationRequests: URL[] = []
const eventRequests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  stationRequests.length = 0
  eventRequests.length = 0
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date(2026, 11, 14, 12, 0, 0))
})

afterEach(() => {
  vi.useRealTimers()
  stationRequests.length = 0
  eventRequests.length = 0
})

function makeDiffItem(
  overrides: Partial<StationDiffItem> = {},
): StationDiffItem {
  return {
    station_id: 'station-1',
    station_name: 'Warszawa RRL',
    change_kind: 'CHANGED',
    changed_fields: ['status'],
    from_status: 'ACTIVE',
    to_status: 'EXPIRED',
    from_location: { lat: 52.2297, lon: 21.0122 },
    to_location: { lat: 52.2297, lon: 21.0122 },
    teryt_code: '146501',
    operator_id: 42,
    source_type: 'RRL',
    ...overrides,
  }
}

function makeDiffResponse(
  items: StationDiffItem[],
  overrides: Partial<StationDiffResponse> = {},
): StationDiffResponse {
  return {
    from: '2026-11-14',
    to: '2026-12-14',
    totals: {
      added: 0,
      removed: 0,
      changed: items.length,
      unchanged: 0,
    },
    items,
    total: items.length,
    limit: 50,
    offset: 0,
    ...overrides,
  }
}

function makeEvent(
  overrides: Partial<BtsSiteEventSummary> = {},
): BtsSiteEventSummary {
  return {
    id: 1,
    event_type: 'BTS_NEW',
    site_key: 'uke:0123456789abcdef',
    operator_key: 'orange',
    match_state: 'UKE_ONLY',
    confidence: 100,
    match_method: 'uke_only',
    location: { lat: 52.2, lon: 21.0 },
    created_at: '2026-12-14T10:15:00Z',
    ...overrides,
  }
}

function makeEventsPage(
  items: BtsSiteEventSummary[],
  overrides: Partial<{ total: number; limit: number; offset: number }> = {},
) {
  return {
    items,
    total: items.length,
    limit: 50,
    offset: 0,
    ...overrides,
  }
}

function stationDiffHandler(response: StationDiffResponse) {
  return http.get('/api/v1/stations/diff', ({ request }) => {
    stationRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

function btsEventsHandler(page: ReturnType<typeof makeEventsPage>) {
  return http.get('/api/v1/bts/events', ({ request }) => {
    eventRequests.push(new URL(request.url))
    return HttpResponse.json(page)
  })
}

function LocationDisplay() {
  const location = useLocation()

  return (
    <div data-testid="location">{`${location.pathname}${location.search}`}</div>
  )
}

function renderPage(route = '/changes') {
  return renderWithProviders(
    <>
      <ChangesPage />
      <LocationDisplay />
    </>,
    { route },
  )
}

describe('ChangesPage', () => {
  it('renders the lazy /changes route with title, breadcrumb, tabs and default station diff', async () => {
    server.use(
      stationDiffHandler(
        makeDiffResponse([makeDiffItem()], {
          totals: { added: 0, removed: 0, changed: 1, unchanged: 4 },
          total: 1,
        }),
      ),
      btsEventsHandler(makeEventsPage([makeEvent()])),
    )

    const { router } = renderApp({ route: '/changes' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Zmiany' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(document.title).toBe('Zmiany — RF Platform')
      expect(router.state.location.pathname).toBe('/changes')
    })
    expect(screen.getByTestId('changes-page')).toBeInTheDocument()
    expect(
      screen.getByRole('navigation', { name: 'Ścieżka nawigacji' }),
    ).toHaveTextContent('Dane')
    expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByRole('tab', { name: 'BTS' })).toHaveAttribute(
      'aria-selected',
      'false',
    )

    expect(
      await screen.findByTestId('station-diff-row-station-1'),
    ).toBeInTheDocument()
    expect(eventRequests).toHaveLength(0)

    const params = stationRequests.at(-1)?.searchParams
    expect(params?.get('from')).toBe('2026-11-14')
    expect(params?.get('to')).toBe('2026-12-14')
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('canonicalizes invalid and unknown URL parameters with history replace', async () => {
    server.use(
      stationDiffHandler(makeDiffResponse([makeDiffItem()])),
      btsEventsHandler(makeEventsPage([makeEvent()])),
    )

    const { router } = renderApp({
      route:
        '/changes?unknown=1&tab=bogus&from=2026-02-30&to=abc&page=0&eventType=NOPE&siteKey=bad',
    })

    await screen.findByTestId('station-diff-row-station-1')
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/changes')
      expect(router.state.location.search).toBe('')
    })
    expect(router.state.historyAction).toBe('REPLACE')
    const params = stationRequests.at(-1)?.searchParams
    expect(params?.get('from')).toBe('2026-11-14')
    expect(params?.get('to')).toBe('2026-12-14')
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
    expect(eventRequests).toHaveLength(0)
  })

  it('switches between the stations and BTS tabs through the URL', async () => {
    const user = userEvent.setup()
    server.use(
      stationDiffHandler(makeDiffResponse([makeDiffItem()])),
      btsEventsHandler(makeEventsPage([makeEvent()])),
    )

    renderPage('/changes')

    await screen.findByTestId('station-diff-row-station-1')

    await user.click(screen.getByRole('tab', { name: 'BTS' }))

    expect(await screen.findByTestId('bts-event-row-1')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/changes?tab=bts',
      )
    })
    expect(screen.getByRole('tab', { name: 'BTS' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(
      screen.queryByTestId('station-diff-row-station-1'),
    ).not.toBeInTheDocument()

    const params = eventRequests.at(-1)?.searchParams
    expect(params?.has('event_type')).toBe(false)
    expect(params?.has('site_key')).toBe(false)
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')

    await user.click(screen.getByRole('tab', { name: 'Stacje' }))

    expect(await screen.findByTestId('station-diff-row-station-1')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe('/changes')
    })
  })

  it('restores station diff dates and page from the URL and writes valid date changes back', async () => {
    server.use(
      stationDiffHandler(
        makeDiffResponse([makeDiffItem()], {
          total: 120,
          offset: 50,
        }),
      ),
      btsEventsHandler(makeEventsPage([makeEvent()])),
    )

    renderPage('/changes?from=2026-01-01&to=2026-02-01&page=2')

    await screen.findByTestId('station-diff-row-station-1')
    await waitFor(() => {
      const params = stationRequests.at(-1)?.searchParams
      expect(params?.get('from')).toBe('2026-01-01')
      expect(params?.get('to')).toBe('2026-02-01')
      expect(params?.get('offset')).toBe('50')
    })
    expect(screen.getByLabelText('Data od')).toHaveValue('2026-01-01')
    expect(screen.getByLabelText('Data do')).toHaveValue('2026-02-01')
    expect(screen.getByText('Strona 2 z 3')).toBeInTheDocument()

    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-01-15' },
    })

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/changes?from=2026-01-15&to=2026-02-01',
      )
      const params = stationRequests.at(-1)?.searchParams
      expect(params?.get('from')).toBe('2026-01-15')
      expect(params?.get('to')).toBe('2026-02-01')
      expect(params?.get('offset')).toBe('0')
    })
  })

  it('restores BTS event filters and page from the URL and writes changes back', async () => {
    const user = userEvent.setup()
    server.use(
      stationDiffHandler(makeDiffResponse([makeDiffItem()])),
      btsEventsHandler(
        makeEventsPage([makeEvent()], { total: 120, offset: 50 }),
      ),
    )

    renderPage(
      '/changes?tab=bts&page=2&eventType=BTS_CHANGED&siteKey=cell%3A42',
    )

    const row = await screen.findByTestId('bts-event-row-1')
    expect(row).toBeInTheDocument()
    await waitFor(() => {
      const params = eventRequests.at(-1)?.searchParams
      expect(params?.get('event_type')).toBe('BTS_CHANGED')
      expect(params?.get('site_key')).toBe('cell:42')
      expect(params?.get('offset')).toBe('50')
    })
    expect(
      screen.getByRole('combobox', { name: 'Typ zdarzenia' }),
    ).toHaveTextContent('Zmiana BTS')
    expect(
      screen.getByLabelText('Klucz stacji (site_key)'),
    ).toHaveValue('cell:42')
    expect(screen.getByText('Strona 2 z 3')).toBeInTheDocument()

    await user.click(
      screen.getByRole('combobox', { name: 'Typ zdarzenia' }),
    )
    await user.click(
      await screen.findByRole('option', { name: 'Wszystkie' }),
    )

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/changes?tab=bts&siteKey=cell%3A42',
      )
      const params = eventRequests.at(-1)?.searchParams
      expect(params?.has('event_type')).toBe(false)
      expect(params?.get('site_key')).toBe('cell:42')
      expect(params?.get('offset')).toBe('0')
    })

    fireEvent.change(
      screen.getByLabelText('Klucz stacji (site_key)'),
      { target: { value: 'uke:0123456789abcdef' } },
    )

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/changes?tab=bts&siteKey=uke%3A0123456789abcdef',
      )
      const params = eventRequests.at(-1)?.searchParams
      expect(params?.get('site_key')).toBe('uke:0123456789abcdef')
      expect(params?.get('offset')).toBe('0')
    })
  })

  it('resets filters and pagination when switching tabs', async () => {
    const user = userEvent.setup()
    server.use(
      stationDiffHandler(makeDiffResponse([makeDiffItem()])),
      btsEventsHandler(makeEventsPage([makeEvent()])),
    )

    renderPage(
      '/changes?tab=bts&page=2&eventType=BTS_NEW&siteKey=cell%3A42',
    )

    await screen.findByTestId('bts-event-row-1')
    await waitFor(() => {
      expect(eventRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await user.click(screen.getByRole('tab', { name: 'Stacje' }))

    expect(
      await screen.findByTestId('station-diff-row-station-1'),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe('/changes')
      const params = stationRequests.at(-1)?.searchParams
      expect(params?.get('from')).toBe('2026-11-14')
      expect(params?.get('to')).toBe('2026-12-14')
      expect(params?.get('offset')).toBe('0')
    })
    expect(
      screen.queryByTestId('bts-event-row-1'),
    ).not.toBeInTheDocument()
  })
})
