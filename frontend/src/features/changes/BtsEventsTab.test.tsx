import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useState } from 'react'
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import { formatDateTime } from '@/lib/format'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { BtsSiteEventSummary } from '@/types/api'

import { BtsEventsTab } from './BtsEventsTab'

const requests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
})

afterEach(() => {
  requests.length = 0
  vi.unstubAllGlobals()
})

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

function makePage(
  items: BtsSiteEventSummary[],
  overrides: Partial<{
    total: number
    limit: number
    offset: number
  }> = {},
) {
  return {
    items,
    total: items.length,
    limit: 50,
    offset: 0,
    ...overrides,
  }
}

function eventsHandler(page: ReturnType<typeof makePage>) {
  return http.get('/api/v1/bts/events', ({ request }) => {
    requests.push(new URL(request.url))
    return HttpResponse.json(page)
  })
}

function StatefulBtsEventsTab({
  initialEventType = 'all',
  initialSiteKey = '',
  initialPage = 1,
}: {
  initialEventType?: string
  initialSiteKey?: string
  initialPage?: number
}) {
  const [state, setState] = useState({
    eventType: initialEventType,
    siteKey: initialSiteKey,
    page: initialPage,
  })

  return <BtsEventsTab {...state} onChange={setState} />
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

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('BtsEventsTab', () => {
  it('renders event filters and rows with Polish labels, site links and unfiltered query params', async () => {
    const events = [
      makeEvent(),
      makeEvent({
        id: 2,
        event_type: 'BTS_MATCH_CHANGED',
        site_key: 'cell:42',
        operator_key: 'play',
        match_state: 'MATCHED',
        confidence: 92,
        match_method: 'operator_alias',
        created_at: '2026-12-14T11:30:00Z',
      }),
    ]
    server.use(eventsHandler(makePage(events)))

    renderWithProviders(<StatefulBtsEventsTab />)

    const firstRow = await screen.findByTestId('bts-event-row-1')
    const secondRow = screen.getByTestId('bts-event-row-2')

    expect(screen.getByLabelText('Typ zdarzenia')).toHaveTextContent(
      'Wszystkie',
    )
    expect(screen.getByRole('combobox', { name: 'Typ zdarzenia' })).toHaveTextContent(
      'Wszystkie',
    )
    expect(
      screen.getByLabelText('Klucz stacji (site_key)'),
    ).toHaveValue('')

    expect(within(firstRow).getByText('Nowy BTS')).toBeInTheDocument()
    expect(
      within(firstRow).getByText(formatDateTime('2026-12-14T10:15:00Z')),
    ).toBeInTheDocument()
    expect(within(firstRow).getByText('Orange')).toBeInTheDocument()
    expect(
      within(firstRow).getByText('Tylko pozwolenie (UKE)'),
    ).toBeInTheDocument()
    expect(within(firstRow).getByText('100%')).toBeInTheDocument()
    expect(
      within(firstRow).getByRole('link', {
        name: 'uke:0123456789abcdef',
      }),
    ).toHaveAttribute('href', '/bts?site=uke%3A0123456789abcdef')
    expect(within(firstRow).queryByText('BTS_NEW')).not.toBeInTheDocument()
    expect(within(firstRow).queryByText('orange')).not.toBeInTheDocument()

    expect(
      within(secondRow).getByText('Zmiana dopasowania BTS'),
    ).toBeInTheDocument()
    expect(within(secondRow).getByText('Play')).toBeInTheDocument()
    expect(within(secondRow).getByText('Połączone')).toBeInTheDocument()
    expect(within(secondRow).getByText('92%')).toBeInTheDocument()
    expect(
      within(secondRow).getByRole('link', { name: 'cell:42' }),
    ).toHaveAttribute('href', '/bts?site=cell%3A42')

    const params = requests.at(-1)?.searchParams
    expect(params?.has('event_type')).toBe(false)
    expect(params?.has('site_key')).toBe(false)
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('changes the event type filter, resets the page and sends the API value', async () => {
    const user = userEvent.setup()
    server.use(
      eventsHandler(
        makePage([makeEvent()], { total: 120, offset: 50 }),
      ),
    )

    renderWithProviders(<StatefulBtsEventsTab initialPage={2} />)

    await screen.findByTestId('bts-event-row-1')
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('50')

    await selectOption(user, 'Typ zdarzenia', 'Zmiana BTS')

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.get('event_type')).toBe('BTS_CHANGED')
      expect(params?.get('offset')).toBe('0')
    })
    expect(screen.getByRole('combobox', { name: 'Typ zdarzenia' })).toHaveTextContent(
      'Zmiana BTS',
    )

    await selectOption(user, 'Typ zdarzenia', 'Wszystkie')

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.has('event_type')).toBe(false)
      expect(params?.get('offset')).toBe('0')
    })
    expect(screen.getByRole('combobox', { name: 'Typ zdarzenia' })).toHaveTextContent(
      'Wszystkie',
    )
  })

  it('debounces site_key, blocks invalid values with a Polish message and accepts an empty value', async () => {
    server.use(eventsHandler(makePage([makeEvent()])))

    renderWithProviders(<StatefulBtsEventsTab initialPage={2} />)

    await screen.findByTestId('bts-event-row-1')
    expect(requests).toHaveLength(1)
    expect(requests[0]?.searchParams.get('offset')).toBe('50')

    const input = screen.getByLabelText('Klucz stacji (site_key)')

    fireEvent.change(input, { target: { value: 'office:12' } })
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Nieprawidłowy format klucza stacji',
    )

    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(requests).toHaveLength(1)
    await new Promise((resolve) => setTimeout(resolve, 300))
    expect(requests).toHaveLength(1)

    fireEvent.change(input, { target: { value: 'cell:42' } })
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(requests).toHaveLength(1)

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.get('site_key')).toBe('cell:42')
      expect(params?.get('offset')).toBe('0')
    })
    expect(requests).toHaveLength(2)

    fireEvent.change(input, { target: { value: '' } })
    expect(screen.queryByRole('alert')).not.toBeInTheDocument()

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.has('site_key')).toBe(false)
      expect(params?.get('offset')).toBe('0')
    })
    expect(requests).toHaveLength(3)
  })

  it('clears both filters and resets the page', async () => {
    const user = userEvent.setup()
    server.use(
      eventsHandler(
        makePage([makeEvent()], { total: 120, offset: 50 }),
      ),
    )

    renderWithProviders(
      <StatefulBtsEventsTab
        initialEventType="BTS_CHANGED"
        initialSiteKey="cell:42"
        initialPage={2}
      />,
    )

    await screen.findByTestId('bts-event-row-1')
    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.get('event_type')).toBe('BTS_CHANGED')
      expect(params?.get('site_key')).toBe('cell:42')
      expect(params?.get('offset')).toBe('50')
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      const params = requests.at(-1)?.searchParams
      expect(params?.has('event_type')).toBe(false)
      expect(params?.has('site_key')).toBe(false)
      expect(params?.get('offset')).toBe('0')
    })
    expect(
      screen.getByRole('combobox', { name: 'Typ zdarzenia' }),
    ).toHaveTextContent('Wszystkie')
    expect(
      screen.getByLabelText('Klucz stacji (site_key)'),
    ).toHaveValue('')
    expect(
      screen.queryByRole('button', { name: 'Wyczyść filtry' }),
    ).not.toBeInTheDocument()
  })

  it('shows an empty state when there are no events', async () => {
    server.use(eventsHandler(makePage([])))

    renderWithProviders(<StatefulBtsEventsTab />)

    expect(await screen.findByText('Brak zdarzeń BTS')).toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-event-row-1'),
    ).not.toBeInTheDocument()
  })

  it('shows a generic error state and retries the request', async () => {
    const user = userEvent.setup()
    let calls = 0

    server.use(
      http.get('/api/v1/bts/events', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }

        return HttpResponse.json(makePage([makeEvent()]))
      }),
    )

    renderWithProviders(<StatefulBtsEventsTab />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom')

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByTestId('bts-event-row-1')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('keeps previous rows while the next page loads and paginates with offset', async () => {
    const user = userEvent.setup()
    let releaseSecond!: () => void
    const secondPage = new Promise<void>((resolve) => {
      releaseSecond = resolve
    })

    server.use(
      http.get('/api/v1/bts/events', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? '0')

        if (offset === 0) {
          return HttpResponse.json(
            makePage(
              [makeEvent({ id: 11, site_key: 'uke:1111111111111111' })],
              { total: 120, offset: 0 },
            ),
          )
        }

        await secondPage
        return HttpResponse.json(
          makePage([makeEvent({ id: 12, site_key: 'cell:12' })], {
            total: 120,
            offset: 50,
          }),
        )
      }),
    )

    renderWithProviders(<StatefulBtsEventsTab />)

    await screen.findByTestId('bts-event-row-11')
    expect(screen.getByText('Strona 1 z 3')).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 120')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests).toHaveLength(2)
    })
    expect(requests[1]?.searchParams.get('offset')).toBe('50')
    expect(screen.getByTestId('bts-event-row-11')).toBeInTheDocument()
    expect(screen.getByTestId('bts-events-refreshing')).toBeInTheDocument()

    releaseSecond()

    expect(await screen.findByTestId('bts-event-row-12')).toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-event-row-11'),
    ).not.toBeInTheDocument()
    expect(screen.getByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('renders unknown enum values with a Polish fallback and never raw codes', async () => {
    server.use(
      eventsHandler(
        makePage([
          makeEvent({
            id: 5,
            event_type: 'MYSTERY_EVENT',
            operator_key: 'other_operator',
            match_state: 'WEIRD_STATE',
          }),
        ]),
      ),
    )

    renderWithProviders(<StatefulBtsEventsTab />)

    const row = await screen.findByTestId('bts-event-row-5')
    expect(
      within(row).getAllByText('Nieznana wartość').length,
    ).toBeGreaterThanOrEqual(3)
    expect(within(row).queryByText('MYSTERY_EVENT')).not.toBeInTheDocument()
    expect(within(row).queryByText('other_operator')).not.toBeInTheDocument()
    expect(within(row).queryByText('WEIRD_STATE')).not.toBeInTheDocument()
  })

  it('renders event rows as mobile cards and keeps the site link visible', async () => {
    installMobileMatchMedia()
    server.use(eventsHandler(makePage([makeEvent()])))

    renderWithProviders(<StatefulBtsEventsTab />)

    const row = await screen.findByTestId('bts-event-row-1')
    expect(row.tagName).toBe('LI')
    expect(row.closest('[data-slot="data-table"]')).toHaveAttribute(
      'data-mode',
      'cards',
    )
    expect(
      within(row).getByRole('link', { name: 'uke:0123456789abcdef' }),
    ).toBeInTheDocument()
    expect(within(row).getByText('Dopasowanie')).toBeInTheDocument()
  })
})
