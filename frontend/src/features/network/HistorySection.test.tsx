import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'

import { HistorySection } from './HistorySection'
import {
  HISTORY_ATTRIBUTION,
  HISTORY_GATED_NOTE,
  HISTORY_NOTICE,
} from './network'
import {
  makeChangeEvent,
  makeChangePage,
  makeTrendSeries,
  makeTrendsResponse,
  makeWatchdogSummary,
  makeWatchlistItem,
} from './testFixtures'

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  comboboxName: string,
  optionName: string,
) {
  await user.click(
    screen.getByRole('combobox', { name: comboboxName }),
  )
  await user.click(
    await screen.findByRole('option', { name: optionName }),
  )
}

const coverageTrendSeries = [
  makeTrendSeries(),
  makeTrendSeries({
    metric: 'routes_active',
    entity_type: 'SOURCE',
    entity_key: 'ROUTEVIEWS',
    unit: 'count',
    points: [
      { period_date: '2026-10-01', value: 120 },
      { period_date: '2026-11-01', value: 124 },
      { period_date: '2026-12-01', value: 128 },
    ],
  }),
  makeTrendSeries({
    metric: 'coverage_5g_pct',
    entity_type: 'COVERAGE',
    entity_key: 'PL',
    unit: 'percent_median_units',
    points: [
      { period_date: '2026-10-01', value: 70 },
      { period_date: '2026-12-01', value: 75 },
    ],
  }),
  makeTrendSeries({
    metric: 'coverage_ftth_pct',
    entity_type: 'COVERAGE',
    entity_key: 'FR',
    unit: 'percent_median_units',
  }),
  makeTrendSeries({
    metric: 'measured_median_latency_ms',
    entity_type: 'COUNTRY',
    entity_key: 'PL',
    unit: 'ms',
    points: [
      { period_date: '2026-10-01', value: 14.2 },
      { period_date: '2026-12-01', value: 13.5 },
    ],
  }),
  makeTrendSeries({
    metric: 'measured_median_download_mbps',
    entity_type: 'COUNTRY',
    entity_key: 'PL',
    unit: 'Mbps',
    points: [
      { period_date: '2026-10-01', value: 310 },
      { period_date: '2026-12-01', value: 325 },
    ],
  }),
  makeTrendSeries({
    metric: 'landings_active',
    entity_type: 'COUNTRY',
    entity_key: 'PL',
    unit: 'count',
    points: [
      { period_date: '2026-10-01', value: 4 },
      { period_date: '2026-12-01', value: 18 },
    ],
  }),
]

function defaultTrends(overrides = {}) {
  return makeTrendsResponse({
    from: '2026-09-15',
    to: '2026-12-14',
    metrics: coverageTrendSeries,
    notices: [HISTORY_NOTICE, 'Dodatkowa nota historii.'],
    ...overrides,
  })
}

function defaultChanges() {
  return makeChangePage(
    [
      makeChangeEvent({
        id: 1,
        entity_type: 'ROUTE',
        entity_id: 32,
        entity_key: '32',
        change_kind: 'UPDATED',
        changed_fields: ['capacity_gbps', 'fiber_pairs'],
        before: {
          capacity_gbps: 800,
          fiber_pairs: 12,
          email: 'raw@example.test',
        },
        after: {
          capacity_gbps: 1200,
          fiber_pairs: 16,
          raw_payload: { secret: 'hidden' },
        },
        snapshot_date: '2026-12-10',
      }),
      makeChangeEvent({
        id: 2,
        entity_type: 'CITY',
        entity_id: 1,
        entity_key: '1',
        change_kind: 'CREATED',
        changed_fields: ['population'],
        before: {},
        after: { population: 100500 },
        snapshot_date: '2026-12-05',
      }),
      makeChangeEvent({
        id: 3,
        entity_type: 'ROUTE',
        entity_id: 31,
        entity_key: '31',
        change_kind: 'DEACTIVATED',
        changed_fields: ['active'],
        before: { active: true },
        after: { active: false },
        snapshot_date: '2026-12-01',
      }),
      makeChangeEvent({
        id: 4,
        entity_type: 'ASN',
        entity_id: 2,
        entity_key: '2',
        change_kind: 'REACTIVATED',
        changed_fields: ['active'],
        before: { active: false },
        after: { active: true },
        snapshot_date: '2026-11-20',
      }),
    ],
    4,
    0,
  )
}

function HistoryLocationProbe() {
  const location = useLocation()
  return <div data-testid="history-test-location">{location.search}</div>
}

function baseHandlers() {
  return [
    http.get('/api/v1/watchdogs', () =>
      HttpResponse.json({
        items: [makeWatchdogSummary()],
        total: 1,
        limit: 50,
        offset: 0,
      }),
    ),
    http.get('/api/infra/v1/network/watchlist', () =>
      HttpResponse.json([makeWatchlistItem()]),
    ),
  ]
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date('2026-12-14T12:00:00Z'))
  document.cookie = 'rf_csrf=csrf-history; path=/'
})

afterEach(() => {
  vi.useRealTimers()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

describe('HistorySection', () => {
  it('renders heading, notes, capped trend charts, changes table with safe details and watchlist', async () => {
    const user = userEvent.setup()
    const trendRequests: URL[] = []
    const changeRequests: URL[] = []
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        return HttpResponse.json(defaultTrends())
      }),
      http.get('/api/infra/v1/network/changes', ({ request }) => {
        changeRequests.push(new URL(request.url))
        return HttpResponse.json(defaultChanges())
      }),
    )

    renderWithProviders(<HistorySection />, {
      route: '/network?tab=history',
    })

    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Historia i trendy',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Trendy' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 3, name: 'Zmiany w sieci' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Watchlista powiadomień',
      }),
    ).toBeInTheDocument()

    expect(screen.getByTestId('network-history-notice')).toHaveTextContent(
      HISTORY_NOTICE,
    )
    expect(screen.getAllByText(HISTORY_NOTICE)).toHaveLength(1)
    expect(screen.getByTestId('network-history-attribution')).toHaveTextContent(
      HISTORY_ATTRIBUTION,
    )
    expect(screen.getByTestId('network-history-effective-range')).toHaveTextContent(
      'Okres: 15.09.2026 – 14.12.2026',
    )
    expect(
      await screen.findByText('Dodatkowa nota historii.'),
    ).toBeInTheDocument()

    // Seven returned series render at most five deterministic charts.
    await waitFor(() =>
      expect(
        document.querySelectorAll('figure[data-testid="trend-chart"]'),
      ).toHaveLength(5),
    )
    expect(screen.getAllByRole('img', { name: /—/ })).toHaveLength(5)
    expect(
      screen.getByTestId('network-history-more-series'),
    ).toHaveTextContent(
      'Wyświetlono pierwsze 5 z 7 serii — zawęź metrykę lub typ encji, aby zobaczyć pozostałe.',
    )
    expect(trendRequests).toHaveLength(1)
    expect(Object.fromEntries(trendRequests[0]!.searchParams)).toEqual({
      from: '2026-09-15',
      to: '2026-12-14',
    })

    const rows = await screen.findAllByTestId('network-history-change-row')
    expect(rows).toHaveLength(4)
    expect(changeRequests).toHaveLength(1)
    expect(Object.fromEntries(changeRequests[0]!.searchParams)).toEqual({
      from: '2026-09-15',
      to: '2026-12-14',
      limit: '50',
      offset: '0',
    })

    const updatedRow = rows.find((row) => row.textContent?.includes('32'))
    expect(updatedRow).toBeDefined()
    expect(updatedRow).toHaveTextContent('10.12.2026')
    expect(updatedRow).toHaveTextContent('Trasa')
    expect(updatedRow).toHaveTextContent('Zaktualizowano')
    expect(updatedRow).toHaveTextContent('capacity_gbps, fiber_pairs')
    expect(rows[1]).toHaveTextContent('Utworzono')
    expect(rows[2]).toHaveTextContent('Wyłączono')
    expect(rows[3]).toHaveTextContent('Ponownie aktywowano')
    expect(screen.getByText('Łącznie: 4')).toBeInTheDocument()

    // Safe before/after details disclosure omits PII/raw nested payloads.
    await user.click(within(updatedRow!).getByText('Pokaż szczegóły'))
    const details = updatedRow!.querySelector('details')
    expect(details).not.toBeNull()
    expect(details).toHaveAttribute('open')
    const detailsText = details!.textContent ?? ''
    expect(detailsText).toContain('Przed')
    expect(detailsText).toContain('Po')
    expect(detailsText).toContain('capacity_gbps: 800')
    expect(detailsText).toContain('capacity_gbps: 1200')
    expect(detailsText).not.toContain('raw@example.test')
    expect(detailsText).not.toContain('raw_payload')
    expect(detailsText).not.toContain('hidden')

    expect(await screen.findByTestId('network-watchlist-count')).toHaveTextContent(
      'Aktywnych wpisów: 1 / 50',
    )
    expect(await screen.findByTestId('network-watchlist-row')).toHaveTextContent(
      'Watchdog Warszawa (Discord)',
    )

    const bodyText = document.body.textContent ?? ''
    for (const raw of [
      'declared_ixp_speed_mbps',
      'measured_median_latency_ms',
      'percent_median_units',
      'UPDATED',
      'CREATED',
      'DEACTIVATED',
      'REACTIVATED',
      'ROUTE_CHANGED',
      'DISCORD_WEBHOOK',
    ]) {
      expect(bodyText, raw).not.toContain(raw)
    }
  })

  it('updates URL and requests for range, custom dates and trend filters', async () => {
    const user = userEvent.setup()
    const trendRequests: URL[] = []
    const changeRequests: URL[] = []
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        return HttpResponse.json(defaultTrends())
      }),
      http.get('/api/infra/v1/network/changes', ({ request }) => {
        changeRequests.push(new URL(request.url))
        return HttpResponse.json(defaultChanges())
      }),
    )

    renderWithProviders(
      <>
        <HistorySection />
        <HistoryLocationProbe />
      </>,
      {
        route:
          '/network?tab=history&history_range=30d&history_metric=declared_ixp_speed_mbps&history_entity_type=IXP&history_entity_key=10',
      },
    )
    const params = () =>
      new URLSearchParams(
        screen.getByTestId('history-test-location').textContent ?? '',
      )

    await screen.findAllByTestId('network-history-change-row')
    await waitFor(() => expect(trendRequests).toHaveLength(1))
    expect(Object.fromEntries(trendRequests[0]!.searchParams)).toEqual({
      metric: 'declared_ixp_speed_mbps',
      entity_type: 'IXP',
      entity_key: '10',
      from: '2026-11-14',
      to: '2026-12-14',
    })
    expect(changeRequests).toHaveLength(1)
    expect(changeRequests[0]!.searchParams.get('from')).toBe('2026-11-14')
    expect(changeRequests[0]!.searchParams.get('to')).toBe('2026-12-14')

    // Range segment updates URL and both requests.
    await user.click(screen.getByRole('radio', { name: '7 dni' }))
    await waitFor(() => expect(params().get('history_range')).toBe('7d'))
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe('2026-12-07'),
    )
    expect(changeRequests.at(-1)?.searchParams.get('from')).toBe('2026-12-07')

    // Custom from/to dates override the selected range.
    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-11-01' },
    })
    await waitFor(() =>
      expect(params().get('history_from')).toBe('2026-11-01'),
    )
    expect(params().get('history_to')).toBeNull()
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe(
        '2026-11-01',
      ),
    )
    expect(trendRequests.at(-1)?.searchParams.get('to')).toBe('2026-12-14')
    expect(
      screen.getByTestId('network-history-effective-range'),
    ).toHaveTextContent('Zakres własny: 01.11.2026 – 14.12.2026')

    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-11-15' },
    })
    await waitFor(() => expect(params().get('history_to')).toBe('2026-11-15'))
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('to')).toBe('2026-11-15'),
    )
    expect(changeRequests.at(-1)?.searchParams.get('from')).toBe('2026-11-01')
    expect(
      screen.getByTestId('network-history-effective-range'),
    ).toHaveTextContent('Zakres własny: 01.11.2026 – 15.11.2026')

    // Inverted range shows a Polish error, keeps the draft and does not commit.
    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-10-01' },
    })
    expect(
      await screen.findByTestId('network-history-date-error'),
    ).toHaveTextContent(
      'Zakres dat jest nieprawidłowy — data „Od” nie może być późniejsza niż „Do”, a zakres nie może przekraczać 730 dni.',
    )
    expect(params().get('history_to')).toBe('2026-11-15')
    expect(screen.getByLabelText('Data do')).toHaveValue('2026-10-01')

    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-11-20' },
    })
    await waitFor(() => expect(params().get('history_to')).toBe('2026-11-20'))
    expect(
      screen.queryByTestId('network-history-date-error'),
    ).not.toBeInTheDocument()

    // Selecting a range clears custom dates; default 90d is omitted from URL.
    await user.click(screen.getByRole('radio', { name: '90 dni' }))
    await waitFor(() => expect(params().get('history_from')).toBeNull())
    expect(params().get('history_to')).toBeNull()
    expect(params().get('history_range')).toBeNull()
    expect(params().get('tab')).toBe('history')
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe(
        '2026-09-15',
      ),
    )
    expect(
      screen.getByTestId('network-history-effective-range'),
    ).toHaveTextContent('Okres: 15.09.2026 – 14.12.2026')

    // Trend metric, entity type and entity key filters sync to the URL/request.
    await selectOption(user, 'Metryka trendu', 'Aktywne trasy (liczba)')
    await waitFor(() => expect(params().get('history_metric')).toBe('routes_active'))
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('metric')).toBe(
        'routes_active',
      ),
    )

    await selectOption(user, 'Typ encji trendu', 'Źródło')
    await waitFor(() =>
      expect(params().get('history_entity_type')).toBe('SOURCE'),
    )
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('entity_type')).toBe(
        'SOURCE',
      ),
    )

    const entityKeyInput = screen.getByLabelText('Klucz encji trendu')
    await user.clear(entityKeyInput)
    await waitFor(() => expect(params().get('history_entity_key')).toBeNull())
    await user.type(entityKeyInput, 'ROUTEVIEWS')
    await waitFor(() =>
      expect(params().get('history_entity_key')).toBe('ROUTEVIEWS'),
    )
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('entity_key')).toBe(
        'ROUTEVIEWS',
      ),
    )

    await user.clear(entityKeyInput)
    await waitFor(() => expect(params().get('history_entity_key')).toBeNull())
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('entity_key')).toBeNull(),
    )

    // Invalid entity key stays local with a validation message.
    await user.type(entityKeyInput, 'bad@key')
    expect(
      await screen.findByText(
        'Podaj klucz encji (1–128 znaków, bez @ i znaków sterujących).',
      ),
    ).toBeInTheDocument()
    expect(params().get('history_entity_key')).toBeNull()
  })

  it('shows gated, unavailable and empty states without fabricated charts', async () => {
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', () =>
        HttpResponse.json(
          makeTrendsResponse({
            from: '2026-09-15',
            to: '2026-12-14',
            metrics: [],
            available: false,
            gated: true,
            notices: [HISTORY_NOTICE],
          }),
        ),
      ),
      http.get('/api/infra/v1/network/changes', () =>
        HttpResponse.json(makeChangePage([], 0, 0)),
      ),
    )

    const { unmount } = renderWithProviders(<HistorySection />, {
      route: '/network?tab=history',
    })

    expect(
      await screen.findByText('Dane historii są niedostępne'),
    ).toBeInTheDocument()
    expect(screen.getByText(HISTORY_GATED_NOTE)).toBeInTheDocument()
    expect(document.querySelectorAll('figure[data-testid="trend-chart"]')).toHaveLength(
      0,
    )
    expect(screen.queryByRole('img')).not.toBeInTheDocument()
    expect(
      await screen.findByText('Brak zmian w wybranych filtrach.'),
    ).toBeInTheDocument()

    unmount()
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', () =>
        HttpResponse.json(
          makeTrendsResponse({
            from: '2026-09-15',
            to: '2026-12-14',
            metrics: [],
            available: false,
            gated: false,
            notices: [HISTORY_NOTICE],
          }),
        ),
      ),
      http.get('/api/infra/v1/network/changes', () =>
        HttpResponse.json(makeChangePage([], 0, 0)),
      ),
    )
    renderWithProviders(<HistorySection />, {
      route: '/network?tab=history',
    })
    expect(
      await screen.findByText('Brak serii trendów w wybranych filtrach'),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Zmień okres, metrykę lub encję — brak danych nie oznacza braku zmian.',
      ),
    ).toBeInTheDocument()
  })

  it('shows Polish error states with independent retry for trends and changes', async () => {
    const user = userEvent.setup()
    let trendCalls = 0
    let changeCalls = 0
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', () => {
        trendCalls += 1
        if (trendCalls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'server error' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(defaultTrends())
      }),
      http.get('/api/infra/v1/network/changes', () => {
        changeCalls += 1
        if (changeCalls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'server error' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(defaultChanges())
      }),
    )

    renderWithProviders(<HistorySection />, {
      route: '/network?tab=history',
    })

    const trendsSection = screen.getByTestId('network-history-trends')
    const changesSection = screen.getByTestId('network-history-changes')
    await waitFor(() =>
      expect(
        within(trendsSection).getByText(
          'Wystąpił błąd serwera. Spróbuj ponownie później.',
        ),
      ).toBeInTheDocument(),
    )
    await waitFor(() =>
      expect(
        within(changesSection).getByText(
          'Wystąpił błąd serwera. Spróbuj ponownie później.',
        ),
      ).toBeInTheDocument(),
    )

    await user.click(
      within(trendsSection).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() =>
      expect(trendCalls).toBe(2),
    )
    await waitFor(() =>
      expect(
        document.querySelectorAll('figure[data-testid="trend-chart"]'),
      ).toHaveLength(5),
    )

    await user.click(
      within(changesSection).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() => expect(changeCalls).toBe(2))
    expect(
      await screen.findAllByTestId('network-history-change-row'),
    ).toHaveLength(4)
  })

  it('filters and paginates changes via URL page and resets page on filter change', async () => {
    const user = userEvent.setup()
    const changeRequests: URL[] = []
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', () =>
        HttpResponse.json(
          makeTrendsResponse({ metrics: [], available: false, gated: false }),
        ),
      ),
      http.get('/api/infra/v1/network/changes', ({ request }) => {
        const url = new URL(request.url)
        changeRequests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        return HttpResponse.json(
          makeChangePage(
            [
              makeChangeEvent({
                id: Math.floor(offset / 50) + 1,
                entity_type: 'ROUTE',
                entity_key: '32',
              }),
            ],
            120,
            offset,
          ),
        )
      }),
    )

    renderWithProviders(
      <>
        <HistorySection />
        <HistoryLocationProbe />
      </>,
      { route: '/network?tab=history&page=2' },
    )
    const params = () =>
      new URLSearchParams(
        screen.getByTestId('history-test-location').textContent ?? '',
      )

    expect(
      await screen.findByText('Strona 2 z 3'),
    ).toBeInTheDocument()
    expect(screen.getByText('Łącznie: 120')).toBeInTheDocument()
    await waitFor(() => expect(changeRequests).toHaveLength(1))
    expect(changeRequests[0]!.searchParams.get('offset')).toBe('50')
    expect(changeRequests[0]!.searchParams.get('limit')).toBe('50')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => expect(params().get('page')).toBe('3'))
    await waitFor(() =>
      expect(changeRequests.at(-1)?.searchParams.get('offset')).toBe('100'),
    )
    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Poprzednia strona' }))
    await waitFor(() => expect(params().get('page')).toBe('2'))
    await waitFor(() =>
      expect(changeRequests.at(-1)?.searchParams.get('offset')).toBe('50'),
    )

    await selectOption(user, 'Typ encji zmian', 'Jednostka pokrycia')
    await waitFor(() => expect(params().get('page')).toBeNull())
    await waitFor(() =>
      expect(changeRequests.at(-1)?.searchParams.get('entity_type')).toBe(
        'COVERAGE_UNIT',
      ),
    )
    expect(changeRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    const keyInput = screen.getByLabelText('Klucz encji zmian')
    await user.type(keyInput, '101')
    await waitFor(() =>
      expect(changeRequests.at(-1)?.searchParams.get('entity_key')).toBe(
        '101',
      ),
    )
    expect(changeRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    expect(changeRequests.at(-1)?.searchParams.get('entity_type')).toBe(
      'COVERAGE_UNIT',
    )
    expect(params().get('page')).toBeNull()
  })

  it('rejects invalid single-bound custom dates inline and keeps valid lone bounds', async () => {
    const trendRequests: URL[] = []
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        return HttpResponse.json(defaultTrends())
      }),
      http.get('/api/infra/v1/network/changes', () =>
        HttpResponse.json(defaultChanges()),
      ),
    )

    renderWithProviders(
      <>
        <HistorySection />
        <HistoryLocationProbe />
      </>,
      { route: '/network?tab=history' },
    )
    const params = () =>
      new URLSearchParams(
        screen.getByTestId('history-test-location').textContent ?? '',
      )

    await screen.findAllByTestId('network-history-change-row')
    await waitFor(() => expect(trendRequests).toHaveLength(1))
    expect(trendRequests[0]!.searchParams.get('from')).toBe('2026-09-15')
    expect(trendRequests[0]!.searchParams.get('to')).toBe('2026-12-14')

    const fromInput = screen.getByLabelText('Data od')
    const toInput = screen.getByLabelText('Data do')

    // Lone from older than 730 days from effective today is rejected inline.
    fireEvent.change(fromInput, { target: { value: '2020-01-01' } })
    expect(
      await screen.findByTestId('network-history-date-error'),
    ).toHaveTextContent(
      'Zakres dat jest nieprawidłowy — data „Od” nie może być późniejsza niż „Do”, a zakres nie może przekraczać 730 dni.',
    )
    expect(fromInput).toHaveValue('2020-01-01')
    expect(params().get('history_from')).toBeNull()
    expect(trendRequests).toHaveLength(1)

    // A valid lone from within 730 days commits and resolves against today.
    fireEvent.change(fromInput, { target: { value: '2025-06-01' } })
    await waitFor(() => expect(params().get('history_from')).toBe('2025-06-01'))
    expect(
      screen.queryByTestId('network-history-date-error'),
    ).not.toBeInTheDocument()
    expect(params().get('history_to')).toBeNull()
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe(
        '2025-06-01',
      ),
    )
    expect(trendRequests.at(-1)?.searchParams.get('to')).toBe('2026-12-14')
    expect(
      screen.getByTestId('network-history-effective-range'),
    ).toHaveTextContent('Zakres własny: 01.06.2025 – 14.12.2026')

    // Future lone from is rejected without overwriting the committed URL.
    fireEvent.change(fromInput, { target: { value: '2026-12-15' } })
    expect(
      await screen.findByTestId('network-history-date-error'),
    ).toBeInTheDocument()
    expect(fromInput).toHaveValue('2026-12-15')
    expect(params().get('history_from')).toBe('2025-06-01')
    expect(trendRequests.at(-1)?.searchParams.get('from')).toBe('2025-06-01')

    // Today as lone from is valid (same-day custom range).
    fireEvent.change(fromInput, { target: { value: '2026-12-14' } })
    await waitFor(() => expect(params().get('history_from')).toBe('2026-12-14'))
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe(
        '2026-12-14',
      ),
    )
    expect(trendRequests.at(-1)?.searchParams.get('to')).toBe('2026-12-14')

    // Clearing from falls back to the range; a valid lone to resolves against
    // the selected range offset.
    fireEvent.change(fromInput, { target: { value: '' } })
    await waitFor(() => expect(params().get('history_from')).toBeNull())
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('from')).toBe(
        '2026-09-15',
      ),
    )
    fireEvent.change(toInput, { target: { value: '2026-03-10' } })
    await waitFor(() => expect(params().get('history_to')).toBe('2026-03-10'))
    expect(params().get('history_from')).toBeNull()
    await waitFor(() =>
      expect(trendRequests.at(-1)?.searchParams.get('to')).toBe('2026-03-10'),
    )
    expect(trendRequests.at(-1)?.searchParams.get('from')).toBe('2025-12-10')
    expect(
      screen.getByTestId('network-history-effective-range'),
    ).toHaveTextContent('Zakres własny: 10.12.2025 – 10.03.2026')
  })

  it('re-syncs the date error when invalidKeys change through history navigation', async () => {
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', () =>
        HttpResponse.json(defaultTrends()),
      ),
      http.get('/api/infra/v1/network/changes', () =>
        HttpResponse.json(defaultChanges()),
      ),
    )

    const { router } = renderApp({
      route: '/network?tab=history&history_range=7d',
    })

    await screen.findAllByTestId('network-history-change-row')
    expect(
      screen.queryByTestId('network-history-date-error'),
    ).not.toBeInTheDocument()

    await act(async () => {
      await router.navigate('/network?tab=history&history_from=2020-01-01')
    })
    expect(
      await screen.findByTestId('network-history-date-error'),
    ).toHaveTextContent('730 dni')

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() =>
      expect(
        screen.queryByTestId('network-history-date-error'),
      ).not.toBeInTheDocument(),
    )
    expect(screen.getByLabelText('Data od')).toHaveValue('')
  })

  it('shows inline validation for an invalid single-bound deep link without querying it', async () => {
    const trendRequests: URL[] = []
    server.use(
      ...baseHandlers(),
      http.get('/api/v1/analytics/network/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        return HttpResponse.json(defaultTrends())
      }),
      http.get('/api/infra/v1/network/changes', () =>
        HttpResponse.json(defaultChanges()),
      ),
    )

    renderWithProviders(
      <>
        <HistorySection />
        <HistoryLocationProbe />
      </>,
      { route: '/network?tab=history&history_from=2020-01-01' },
    )
    const params = () =>
      new URLSearchParams(
        screen.getByTestId('history-test-location').textContent ?? '',
      )

    expect(
      await screen.findByTestId('network-history-date-error'),
    ).toHaveTextContent('730 dni')
    await waitFor(() => expect(trendRequests).toHaveLength(1))
    expect(trendRequests[0]!.searchParams.get('from')).toBe('2026-09-15')
    expect(trendRequests[0]!.searchParams.get('to')).toBe('2026-12-14')
    expect(params().get('history_from')).toBeNull()
    expect(screen.getByLabelText('Data od')).toHaveValue('')
  })
})
