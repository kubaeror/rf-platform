import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useState } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { mapHref } from '@/features/map/mapLinks'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { StationDiffItem, StationDiffResponse } from '@/types/api'

import { StationDiffTab } from './StationDiffTab'
import { CHANGES_DATE_ERROR, CHANGES_RANGE_ERROR } from './changesSearch'

const requests: URL[] = []

afterEach(() => {
  requests.length = 0
  vi.unstubAllGlobals()
})

function makeItem(overrides: Partial<StationDiffItem> = {}): StationDiffItem {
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

function makeResponse(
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

function stationDiffHandler(response: StationDiffResponse) {
  return http.get('/api/v1/stations/diff', ({ request }) => {
    requests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

function renderTab(
  props: Partial<{
    from: string
    to: string
    page: number
    onChange: (next: { from: string; to: string; page: number }) => void
  }> = {},
) {
  return renderWithProviders(
    <StationDiffTab
      from={props.from ?? '2026-11-14'}
      to={props.to ?? '2026-12-14'}
      page={props.page ?? 1}
      onChange={props.onChange ?? vi.fn()}
    />,
  )
}

function StatefulTab({ initialPage = 1 }: { initialPage?: number }) {
  const [state, setState] = useState({
    from: '2026-11-14',
    to: '2026-12-14',
    page: initialPage,
  })

  return <StationDiffTab {...state} onChange={setState} />
}

function installMobileMatchMedia() {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: query === '(max-width: 767px)',
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  )
}

describe('StationDiffTab', () => {
  it('renders date inputs, summary totals, diff rows and map links with snapshot dates', async () => {
    const items = [
      makeItem({
        station_id: 'station-added',
        station_name: 'Gdańsk RRL',
        change_kind: 'ADDED',
        changed_fields: [],
        from_status: null,
        to_status: 'ACTIVE',
        from_location: null,
        to_location: { lat: 54.352, lon: 18.6466 },
        teryt_code: '226101',
        operator_id: 7,
        source_type: 'GSM',
      }),
      makeItem({
        station_id: 'station-changed',
        station_name: 'Warszawa RRL',
        change_kind: 'CHANGED',
        changed_fields: ['status', 'location'],
        from_status: 'ACTIVE',
        to_status: 'EXPIRED',
      }),
      makeItem({
        station_id: 'station-removed',
        station_name: 'Kraków RRL',
        change_kind: 'REMOVED',
        changed_fields: [],
        from_status: 'ACTIVE',
        to_status: 'EXPIRED',
        teryt_code: '126101',
        operator_id: 11,
        source_type: 'BROADCAST_TV',
      }),
    ]

    server.use(
      stationDiffHandler(
        makeResponse(items, {
          totals: { added: 1, removed: 1, changed: 1, unchanged: 12 },
          total: 3,
        }),
      ),
    )

    renderTab()

    const addedRow = await screen.findByTestId(
      'station-diff-row-station-added',
    )
    const changedRow = screen.getByTestId('station-diff-row-station-changed')
    const removedRow = screen.getByTestId('station-diff-row-station-removed')

    expect(screen.getByLabelText('Data od')).toHaveAttribute('type', 'date')
    expect(screen.getByLabelText('Data od')).toHaveValue('2026-11-14')
    expect(screen.getByLabelText('Data do')).toHaveAttribute('type', 'date')
    expect(screen.getByLabelText('Data do')).toHaveValue('2026-12-14')

    expect(
      within(screen.getByTestId('station-diff-total-added')).getByText(
        'Dodane',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByTestId('station-diff-total-added'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('station-diff-total-removed'),
    ).toHaveTextContent('1')
    expect(
      screen.getByTestId('station-diff-total-changed'),
    ).toHaveTextContent('1')
    expect(
      within(screen.getByTestId('station-diff-total-unchanged')).getByText(
        'Bez zmian',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByTestId('station-diff-total-unchanged'),
    ).toHaveTextContent('12')

    expect(within(addedRow).getByText('Gdańsk RRL')).toBeInTheDocument()
    expect(within(addedRow).getByText('Dodana')).toBeInTheDocument()
    expect(within(addedRow).getByText('— → Aktywna')).toBeInTheDocument()
    expect(within(addedRow).getByText('226101')).toBeInTheDocument()
    expect(within(addedRow).getByText('7')).toBeInTheDocument()

    expect(within(changedRow).getByText('Zmieniona')).toBeInTheDocument()
    expect(
      within(changedRow).getByText('Status, Lokalizacja'),
    ).toBeInTheDocument()
    expect(
      within(changedRow).getByText('Aktywna → Wygasła'),
    ).toBeInTheDocument()

    expect(within(removedRow).getByText('Usunięta')).toBeInTheDocument()

    const addedHref = within(addedRow).getByRole('link', {
      name: 'Pokaż na mapie',
    })
    expect(addedHref).toHaveAttribute(
      'href',
      mapHref({
        station: 'station-added',
        asOf: '2026-12-14',
        layers: ['stations'],
      }),
    )
    const changedHref = within(changedRow).getByRole('link', {
      name: 'Pokaż na mapie',
    })
    expect(changedHref).toHaveAttribute(
      'href',
      mapHref({
        station: 'station-changed',
        asOf: '2026-12-14',
        layers: ['stations'],
      }),
    )
    const removedHref = within(removedRow).getByRole('link', {
      name: 'Pokaż na mapie',
    })
    expect(removedHref).toHaveAttribute(
      'href',
      mapHref({
        station: 'station-removed',
        asOf: '2026-11-14',
        layers: ['stations'],
      }),
    )
    expect(removedHref.getAttribute('href')).not.toContain(
      'as_of=2026-12-14',
    )

    const params = requests.at(-1)?.searchParams
    expect(params?.get('from')).toBe('2026-11-14')
    expect(params?.get('to')).toBe('2026-12-14')
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('does not show raw enum codes for unknown values', async () => {
    server.use(
      stationDiffHandler(
        makeResponse([
          makeItem({
            change_kind: 'MYSTERY',
            changed_fields: ['mystery_field'],
            from_status: 'WEIRD',
            to_status: 'OTHER',
          }),
        ]),
      ),
    )

    renderTab()

    const row = await screen.findByTestId('station-diff-row-station-1')
    expect(within(row).getAllByText('Nieznana wartość').length).toBeGreaterThanOrEqual(
      2,
    )
    expect(
      within(row).getByText('Nieznana wartość → Nieznana wartość'),
    ).toBeInTheDocument()
    expect(within(row).queryByText('MYSTERY')).not.toBeInTheDocument()
    expect(within(row).queryByText('mystery_field')).not.toBeInTheDocument()
    expect(within(row).queryByText('WEIRD')).not.toBeInTheDocument()
    expect(within(row).queryByText('OTHER')).not.toBeInTheDocument()
  })

  it('validates the date range locally and resets to page 1 only for valid changes', async () => {
    const onChange = vi.fn()
    server.use(stationDiffHandler(makeResponse([makeItem()])))

    renderTab({ page: 2, onChange })

    await screen.findByTestId('station-diff-row-station-1')
    expect(requests).toHaveLength(1)
    expect(requests[0]?.searchParams.get('offset')).toBe('50')

    const fromInput = screen.getByLabelText('Data od')
    const toInput = screen.getByLabelText('Data do')

    fireEvent.change(fromInput, { target: { value: '2026-12-20' } })

    const error = screen.getByTestId('changes-date-error')
    expect(error).toHaveTextContent(CHANGES_RANGE_ERROR)
    expect(error).toHaveAttribute('role', 'alert')
    expect(fromInput).toHaveValue('2026-12-20')
    expect(fromInput).toHaveAttribute('aria-invalid', 'true')
    expect(toInput).toHaveAttribute('aria-invalid', 'true')
    expect(onChange).not.toHaveBeenCalled()
    expect(requests).toHaveLength(1)

    fireEvent.change(toInput, { target: { value: '2026-12-25' } })

    expect(screen.queryByTestId('changes-date-error')).not.toBeInTheDocument()
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith({
      from: '2026-12-20',
      to: '2026-12-25',
      page: 1,
    })

    fireEvent.change(fromInput, { target: { value: '' } })
    expect(screen.getByTestId('changes-date-error')).toHaveTextContent(
      CHANGES_DATE_ERROR,
    )
    expect(onChange).toHaveBeenCalledTimes(1)
  })

  it('shows the empty diff state and zero totals without pagination', async () => {
    server.use(
      stationDiffHandler(
        makeResponse([], {
          totals: { added: 0, removed: 0, changed: 0, unchanged: 0 },
          total: 0,
        }),
      ),
    )

    renderTab()

    expect(
      await screen.findByText('Brak różnic między wybranymi datami'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('station-diff-row-station-1'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByTestId('station-diff-total-added'),
    ).toHaveTextContent('0')
  })

  it('keeps previous rows while the next page loads and links pagination to the URL state', async () => {
    const user = userEvent.setup()
    let releaseSecond!: () => void
    const secondPage = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })

    server.use(
      http.get('/api/v1/stations/diff', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? '0')

        if (offset === 0) {
          return HttpResponse.json(
            makeResponse(
              [makeItem({ station_id: 'page-1', station_name: 'Strona pierwsza' })],
              { total: 120, offset: 0 },
            ),
          )
        }

        await secondPage
        return HttpResponse.json(
          makeResponse(
            [makeItem({ station_id: 'page-2', station_name: 'Strona druga' })],
            { total: 120, offset: 50 },
          ),
        )
      }),
    )

    renderWithProviders(<StatefulTab />)

    await screen.findByTestId('station-diff-row-page-1')
    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 120')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests).toHaveLength(2)
    })
    expect(requests[1]?.searchParams.get('offset')).toBe('50')
    expect(screen.getByTestId('station-diff-row-page-1')).toBeInTheDocument()
    expect(screen.getByTestId('station-diff-refreshing')).toBeInTheDocument()

    releaseSecond()

    expect(
      await screen.findByTestId('station-diff-row-page-2'),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('station-diff-row-page-1'),
    ).not.toBeInTheDocument()
    expect(screen.getByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('shows an error state and retries the request', async () => {
    const user = userEvent.setup()
    let calls = 0

    server.use(
      http.get('/api/v1/stations/diff', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }

        return HttpResponse.json(makeResponse([makeItem()]))
      }),
    )

    renderTab()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom')
    expect(screen.queryByTestId('station-diff-totals')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(
      await screen.findByTestId('station-diff-row-station-1'),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('renders rows as mobile cards with visible labels and actions', async () => {
    installMobileMatchMedia()
    server.use(stationDiffHandler(makeResponse([makeItem()])))

    renderTab()

    const row = await screen.findByTestId('station-diff-row-station-1')
    expect(row.tagName).toBe('LI')
    expect(row.closest('[data-slot="data-table"]')).toHaveAttribute(
      'data-mode',
      'cards',
    )
    expect(within(row).getByText('Zmienione pola')).toBeInTheDocument()
    expect(
      within(row).getByRole('link', { name: 'Pokaż na mapie' }),
    ).toBeInTheDocument()
  })
})
