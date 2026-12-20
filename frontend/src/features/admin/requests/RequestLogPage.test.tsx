import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import {
  RequestLogPage,
  REQUEST_LOG_EXPORT_LIMIT,
  REQUEST_LOG_PAGE_SIZE,
  requestLogStatusTone,
} from '@/features/admin/requests/RequestLogPage'
import {
  REQUEST_LOG_RANGE_ERROR,
  REQUEST_LOG_STATUS_ERROR,
} from '@/features/admin/requests/requestLogSearch'
import { ApiError } from '@/lib/api'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { RequestLogEntry, Role } from '@/types/api'

const apiDownloadMock = vi.hoisted(() => vi.fn())

vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ...actual, apiDownload: apiDownloadMock }
})

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const requests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  apiDownloadMock.mockReset()
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:request-log'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeEntry(
  overrides: Partial<RequestLogEntry> = {},
): RequestLogEntry {
  return {
    id: 1,
    created_at: '2026-12-14T11:45:00Z',
    user_id: 'admin-1',
    username: 'anna',
    method: 'GET',
    route: '/api/v1/bts',
    query: 'q=Warszawa',
    query_keys: ['q'],
    status: 200,
    duration_ms: 17,
    response_bytes: 1536,
    source_ip: '203.0.113.10',
    user_agent: 'fixture-agent/1.0',
    ...overrides,
  }
}

const sampleEntries: RequestLogEntry[] = [
  makeEntry(),
  makeEntry({
    id: 2,
    created_at: '2026-12-13T16:30:00Z',
    user_id: null,
    username: null,
    method: 'POST',
    route: '/api/v1/auth/login',
    query: null,
    query_keys: [],
    status: 401,
    duration_ms: 4,
    response_bytes: null,
    source_ip: null,
    user_agent: null,
  }),
  makeEntry({
    id: 3,
    created_at: '2026-12-12T09:00:00Z',
    user_id: 'user-2',
    username: 'marek',
    method: 'DELETE',
    route: '/api/v1/admin/web-sdrs/7',
    query: null,
    query_keys: [],
    status: 403,
    duration_ms: 1200,
    response_bytes: null,
    source_ip: '198.51.100.24',
    user_agent: 'fixture-agent/2.0',
  }),
  makeEntry({
    id: 4,
    created_at: '2026-12-11T08:00:00Z',
    username: 'marek',
    method: 'GET',
    route: '/api/v1/missing',
    query: null,
    query_keys: [],
    status: 404,
    duration_ms: 2,
    response_bytes: 95,
    source_ip: '2001:db8::1',
    user_agent: null,
  }),
]

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'admin', role },
    }),
  )
}

function requestLogHandler(entries: RequestLogEntry[] = sampleEntries) {
  return http.get('/api/v1/admin/request-log', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)

    const username = (url.searchParams.get('username') ?? '').trim()
    const method = (url.searchParams.get('method') ?? '').trim()
    const route = (url.searchParams.get('route') ?? '').trim()
    const status = (url.searchParams.get('status') ?? '').trim()
    const fromRaw = (url.searchParams.get('from') ?? '').trim()
    const toRaw = (url.searchParams.get('to') ?? '').trim()
    const from = fromRaw ? Date.parse(fromRaw) : null
    const to = toRaw ? Date.parse(toRaw) : null

    const filtered = entries.filter((entry) => {
      if (
        username &&
        (entry.username ?? '').toLowerCase() !== username.toLowerCase()
      ) {
        return false
      }
      if (method && entry.method !== method) return false
      if (route && !entry.route.toLowerCase().includes(route.toLowerCase())) {
        return false
      }
      if (status && String(entry.status) !== status) return false
      const created = Date.parse(entry.created_at)
      if (from !== null && created < from) return false
      if (to !== null && created > to) return false
      return true
    })

    const limit = Number(url.searchParams.get('limit') ?? REQUEST_LOG_PAGE_SIZE)
    const offset = Number(url.searchParams.get('offset') ?? 0)

    return HttpResponse.json({
      items: filtered.slice(offset, offset + limit),
      total: filtered.length,
      limit,
      offset,
    })
  })
}

function renderPage(route = '/admin/request-log') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<RequestLogPage />} />
        </Route>
      </Route>
    </Routes>,
    { route },
  )
}

function installMobileMatchMedia() {
  const mediaQuery = {
    matches: true,
    media: '(max-width: 767px)',
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => false),
  }
  vi.stubGlobal('matchMedia', vi.fn(() => mediaQuery))
}

async function chooseMethod(
  user: ReturnType<typeof userEvent.setup>,
  method: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Metoda' }))
  await user.click(await screen.findByRole('option', { name: method }))
}

describe('RequestLogPage', () => {
  it('shows request log entries with columns, anonymous fallback, sizes, IPs and about link', async () => {
    server.use(requestLogHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Log zapytań' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(
        'Log zapytań do API (kto, jaki endpoint, status, czas). Nie zapisuje ciał żądań, ciasteczek ani sekretów; retencja 30 dni.',
      ),
    ).toBeInTheDocument()
    const aboutLink = screen.getByTestId('request-log-about-link')
    expect(aboutLink).toHaveAttribute('href', '/about?sekcja=rodo')
    expect(aboutLink).toHaveTextContent('RODO i prywatność')
    expect(screen.getByTestId('request-log-export-note')).toHaveTextContent(
      '50 000',
    )
    expect(screen.getByTestId('request-log-export-note')).toHaveTextContent(
      '10 000',
    )

    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()
    for (const column of [
      'Czas',
      'Użytkownik',
      'Metoda',
      'Endpoint',
      'Status',
      'Czas (ms)',
      'Rozmiar',
      'IP',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('request-log-row')
    expect(rows).toHaveLength(4)

    const first = rows[0]
    expect(within(first).getByText(/14\.12\.2026/)).toBeInTheDocument()
    expect(within(first).getByText('anna')).toBeInTheDocument()
    expect(within(first).getByText('GET')).toBeInTheDocument()
    const route = within(first).getByText('/api/v1/bts')
    expect(route.tagName).toBe('CODE')
    expect(route).toHaveClass('break-all')
    const status = within(first).getByText('200')
    expect(status).toHaveAttribute('data-variant', 'success')
    expect(within(first).getByText('17 ms')).toBeInTheDocument()
    expect(within(first).getByText('1,5 KB')).toBeInTheDocument()
    expect(within(first).getByText('203.0.113.10')).toBeInTheDocument()

    const second = rows[1]
    expect(within(second).getByText('Anonim')).toBeInTheDocument()
    expect(within(second).getByText('401')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(within(second).getAllByText('—')).toHaveLength(2)

    const third = rows[2]
    expect(within(third).getByText('403')).toHaveAttribute(
      'data-variant',
      'destructive',
    )
    expect(within(third).getByText('1200 ms')).toBeInTheDocument()
    expect(within(third).getByText('198.51.100.24')).toBeInTheDocument()

    const fourth = rows[3]
    expect(within(fourth).getByText('404')).toHaveAttribute(
      'data-variant',
      'warning',
    )
    expect(within(fourth).getByText('2001:db8::1')).toBeInTheDocument()
    expect(
      within(first).getByRole('button', { name: 'Szczegóły' }),
    ).toBeInTheDocument()

    expect(requests.at(-1)?.searchParams.get('limit')).toBe(
      String(REQUEST_LOG_PAGE_SIZE),
    )
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')
  })

  it('maps HTTP status families to badge tones with 401/403 as danger', () => {
    expect(requestLogStatusTone(200)).toBe('success')
    expect(requestLogStatusTone(204)).toBe('success')
    expect(requestLogStatusTone(302)).toBe('success')
    expect(requestLogStatusTone(400)).toBe('warning')
    expect(requestLogStatusTone(404)).toBe('warning')
    expect(requestLogStatusTone(429)).toBe('warning')
    expect(requestLogStatusTone(401)).toBe('danger')
    expect(requestLogStatusTone(403)).toBe('danger')
    expect(requestLogStatusTone(500)).toBe('danger')
    expect(requestLogStatusTone(503)).toBe('danger')
    expect(requestLogStatusTone(101)).toBe('neutral')
  })

  it('opens the detail dialog with plain-text query, query keys and user agent and closes it', async () => {
    const detailEntry = makeEntry({
      id: 9,
      query: 'q=<img src=x onerror=alert(1)> <script>alert(1)</script>',
      query_keys: ['q', 'token'],
      user_agent: '<b>agent</b> "quoted"',
    })
    server.use(requestLogHandler([detailEntry]))
    const user = userEvent.setup()

    renderPage()

    const row = await screen.findByTestId('request-log-row')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const dialog = await screen.findByRole('dialog', {
      name: 'Szczegóły zapisu logu',
    })
    const query = within(dialog).getByTestId('request-log-detail-query')
    expect(query).toHaveClass('break-all')
    expect(query.textContent).toBe(
      'q=<img src=x onerror=alert(1)> <script>alert(1)</script>',
    )
    expect(
      within(dialog).getByTestId('request-log-detail-query-keys'),
    ).toHaveTextContent('q, token')
    const userAgent = within(dialog).getByTestId(
      'request-log-detail-user-agent',
    )
    expect(userAgent).toHaveClass('break-all')
    expect(userAgent.textContent).toBe('<b>agent</b> "quoted"')
    expect(dialog.querySelector('img')).toBeNull()
    expect(dialog.querySelector('script')).toBeNull()
    expect(dialog.querySelector('b')).toBeNull()

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('sends username, method, route, status and UTC date range filters to the API', async () => {
    server.use(requestLogHandler())

    const { router } = renderApp({ route: '/admin/request-log' })

    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()
    expect(requests.at(-1)?.searchParams.get('limit')).toBe(
      String(REQUEST_LOG_PAGE_SIZE),
    )
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')

    fireEvent.change(screen.getByRole('textbox', { name: 'Użytkownik' }), {
      target: { value: 'anna' },
    })
    fireEvent.change(screen.getByRole('textbox', { name: 'Endpoint' }), {
      target: { value: '/api/v1/bts' },
    })
    const user = userEvent.setup()
    await chooseMethod(user, 'GET')
    fireEvent.change(screen.getByRole('textbox', { name: 'Status' }), {
      target: { value: '200' },
    })
    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-12-14' },
    })
    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-12-14' },
    })

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('username')).toBe('anna')
      expect(last?.searchParams.get('method')).toBe('GET')
      expect(last?.searchParams.get('route')).toBe('/api/v1/bts')
      expect(last?.searchParams.get('status')).toBe('200')
      expect(last?.searchParams.get('from')).toBe('2026-12-14T00:00:00Z')
      expect(last?.searchParams.get('to')).toBe('2026-12-14T23:59:59Z')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(Array.from(params.keys())).toEqual([
        'username',
        'method',
        'route',
        'status',
        'from',
        'to',
      ])
      expect(params.get('username')).toBe('anna')
      expect(params.get('method')).toBe('GET')
      expect(params.get('route')).toBe('/api/v1/bts')
      expect(params.get('status')).toBe('200')
      expect(params.get('from')).toBe('2026-12-14')
      expect(params.get('to')).toBe('2026-12-14')
    })

    expect(screen.getAllByTestId('request-log-row')).toHaveLength(1)
  })

  it('restores filters from the URL and canonicalizes invalid params with replace', async () => {
    server.use(requestLogHandler())

    const { router } = renderApp({
      route:
        '/admin/request-log?method=GET&username=anna&route=%2Fapi%2Fv1%2Fbts&status=200&from=2026-12-14&to=2026-12-14&page=1&extra=1',
    })

    expect(
      await screen.findByRole('textbox', { name: 'Użytkownik' }),
    ).toHaveValue('anna')
    expect(screen.getByRole('combobox', { name: 'Metoda' })).toHaveTextContent(
      'GET',
    )
    expect(screen.getByRole('textbox', { name: 'Endpoint' })).toHaveValue(
      '/api/v1/bts',
    )
    expect(screen.getByRole('textbox', { name: 'Status' })).toHaveValue('200')
    expect(screen.getByLabelText('Data od')).toHaveValue('2026-12-14')
    expect(screen.getByLabelText('Data do')).toHaveValue('2026-12-14')

    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(Array.from(params.keys())).toEqual([
        'username',
        'method',
        'route',
        'status',
        'from',
        'to',
      ])
      expect(params.get('page')).toBeNull()
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('from')).toBe('2026-12-14T00:00:00Z')
      expect(last?.searchParams.get('to')).toBe('2026-12-14T23:59:59Z')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('drops invalid and reversed params with replace on the canonical URL', async () => {
    server.use(requestLogHandler([]))

    const { router } = renderApp({
      route:
        '/admin/request-log?username=%20&method=TRACE&route=%20&status=999&from=2026-02-01&to=2026-01-01&page=0&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('username')).toBeNull()
      expect(last?.searchParams.get('method')).toBeNull()
      expect(last?.searchParams.get('route')).toBeNull()
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('from')).toBeNull()
      expect(last?.searchParams.get('to')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(
      await screen.findByText('Brak zapisów w wybranym zakresie'),
    ).toBeInTheDocument()
  })

  it('clears all filters and resets the page to 1', async () => {
    server.use(requestLogHandler())
    const user = userEvent.setup()

    const { router } = renderApp({
      route:
        '/admin/request-log?username=anna&method=GET&route=%2Fapi%2Fv1%2Fbts&status=200&from=2020-01-01&to=2020-01-02&page=2',
    })

    expect(
      await screen.findByRole('textbox', { name: 'Użytkownik' }),
    ).toHaveValue('anna')
    expect(screen.getByRole('textbox', { name: 'Endpoint' })).toHaveValue(
      '/api/v1/bts',
    )
    expect(screen.getByRole('textbox', { name: 'Status' })).toHaveValue('200')
    expect(screen.getByLabelText('Data od')).toHaveValue('2020-01-01')
    expect(screen.getByLabelText('Data do')).toHaveValue('2020-01-02')

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(screen.getByRole('textbox', { name: 'Użytkownik' })).toHaveValue('')
    expect(screen.getByRole('textbox', { name: 'Endpoint' })).toHaveValue('')
    expect(screen.getByRole('textbox', { name: 'Status' })).toHaveValue('')
    expect(screen.getByRole('combobox', { name: 'Metoda' })).toHaveTextContent(
      'Wszystkie metody',
    )
    expect(screen.getByLabelText('Data od')).toHaveValue('')
    expect(screen.getByLabelText('Data do')).toHaveValue('')
    expect(
      screen.queryByRole('button', { name: 'Wyczyść filtry' }),
    ).not.toBeInTheDocument()

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('username')).toBeNull()
      expect(last?.searchParams.get('method')).toBeNull()
      expect(last?.searchParams.get('route')).toBeNull()
      expect(last?.searchParams.get('status')).toBeNull()
      expect(last?.searchParams.get('from')).toBeNull()
      expect(last?.searchParams.get('to')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(screen.getAllByTestId('request-log-row')).toHaveLength(4)
  })

  it('blocks reversed date ranges and invalid statuses with Polish errors until valid', async () => {
    server.use(requestLogHandler())

    const { router } = renderApp({
      route: '/admin/request-log?from=2026-12-01&to=2026-12-14',
    })

    const fromInput = await screen.findByLabelText('Data od')
    const toInput = screen.getByLabelText('Data do')
    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })
    const countBefore = requests.length

    fireEvent.change(fromInput, { target: { value: '2026-12-20' } })

    expect(await screen.findByTestId('request-log-date-error')).toHaveTextContent(
      REQUEST_LOG_RANGE_ERROR,
    )
    expect(fromInput).toHaveAttribute('aria-invalid', 'true')
    expect(toInput).toHaveAttribute('aria-invalid', 'true')
    expect(router.state.location.search).toBe(
      '?from=2026-12-01&to=2026-12-14',
    )
    expect(requests).toHaveLength(countBefore)

    fireEvent.change(toInput, { target: { value: '2026-12-25' } })

    await waitFor(() => {
      expect(
        screen.queryByTestId('request-log-date-error'),
      ).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?from=2026-12-20&to=2026-12-25',
      )
    })

    const statusInput = screen.getByRole('textbox', { name: 'Status' })
    fireEvent.change(statusInput, { target: { value: '99' } })

    expect(await screen.findByText(REQUEST_LOG_STATUS_ERROR)).toBeInTheDocument()
    expect(statusInput).toHaveAttribute('aria-invalid', 'true')
    expect(router.state.location.search).toBe(
      '?from=2026-12-20&to=2026-12-25',
    )
    const countBeforeStatus = requests.length

    fireEvent.change(statusInput, { target: { value: '404' } })

    await waitFor(() => {
      expect(screen.queryByText(REQUEST_LOG_STATUS_ERROR)).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?status=404&from=2026-12-20&to=2026-12-25',
      )
    })
    await waitFor(() => {
      expect(requests.length).toBeGreaterThan(countBeforeStatus)
      expect(requests.at(-1)?.searchParams.get('status')).toBe('404')
    })
  })

  it('shows the initial loading state while the first GET is pending', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/admin/request-log', async ({ request }) => {
        requests.push(new URL(request.url))
        await pending
        return HttpResponse.json({
          items: [makeEntry()],
          total: 1,
          limit: REQUEST_LOG_PAGE_SIZE,
          offset: 0,
        })
      }),
    )

    renderPage()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('request-log-table')).not.toBeInTheDocument()
    expect(
      screen.queryByText('Brak zapisów w wybranym zakresie'),
    ).not.toBeInTheDocument()

    await act(async () => {
      release()
    })

    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()
  })

  it('shows a Polish error without raw details and retries the request', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/admin/request-log', ({ request }) => {
        requests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'baza danych niedostępna' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({
          items: [makeEntry()],
          total: 1,
          limit: REQUEST_LOG_PAGE_SIZE,
          offset: 0,
        })
      }),
    )
    const user = userEvent.setup()

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('baza danych niedostępna')
    expect(screen.queryByTestId('request-log-table')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()
    expect(screen.getByText('/api/v1/bts')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows an empty state when there are no request log entries', async () => {
    server.use(requestLogHandler([]))

    renderPage()

    expect(
      await screen.findByText('Brak zapisów w wybranym zakresie'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('request-log-table')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })

  it('shows access denied to a regular user', async () => {
    server.use(meHandler('user'), requestLogHandler())

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('request-log-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('paginates and keeps previous rows visible while the next page loads', async () => {
    const pageOne = Array.from({ length: REQUEST_LOG_PAGE_SIZE }, (_, index) =>
      makeEntry({
        id: 200 - index,
        route: '/api/v1/page-one',
      }),
    )
    const pageTwo = Array.from({ length: REQUEST_LOG_PAGE_SIZE }, (_, index) =>
      makeEntry({
        id: 100 - index,
        route: '/api/v1/page-two',
      }),
    )
    let release!: () => void
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.get('/api/v1/admin/request-log', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === REQUEST_LOG_PAGE_SIZE) {
          await gate
        }
        return HttpResponse.json({
          items: offset === REQUEST_LOG_PAGE_SIZE ? pageTwo : pageOne,
          total: 120,
          limit: REQUEST_LOG_PAGE_SIZE,
          offset,
        })
      }),
    )
    const user = userEvent.setup()

    const { router } = renderApp({ route: '/admin/request-log' })

    expect(await screen.findByText('Strona 1 z 3')).toBeInTheDocument()
    expect(screen.getAllByText('/api/v1/page-one').length).toBeGreaterThan(0)

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe(
        String(REQUEST_LOG_PAGE_SIZE),
      )
    })
    expect(router.state.location.search).toBe('?page=2')
    expect(screen.getAllByText('/api/v1/page-one').length).toBeGreaterThan(0)
    expect(screen.queryByText('/api/v1/page-two')).not.toBeInTheDocument()

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(screen.getAllByText('/api/v1/page-two').length).toBeGreaterThan(0)
    })
    expect(screen.queryByText('/api/v1/page-one')).not.toBeInTheDocument()
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('replaces an out-of-range page with the last valid page preserving filters', async () => {
    const entries = Array.from({ length: 120 }, (_, index) =>
      makeEntry({ id: 120 - index, username: 'anna' }),
    )
    server.use(
      http.get('/api/v1/admin/request-log', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? REQUEST_LOG_PAGE_SIZE)
        return HttpResponse.json({
          items: entries.slice(offset, offset + limit),
          total: entries.length,
          limit,
          offset,
        })
      }),
    )

    const { router } = renderApp({
      route: '/admin/request-log?username=anna&page=99',
    })

    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(router.state.location.search).toBe('?username=anna&page=3')
    expect(
      screen.queryByText('Brak zapisów w wybranym zakresie'),
    ).not.toBeInTheDocument()
  })

  it('exports CSV and JSON with the current filters and limit 10000', async () => {
    server.use(requestLogHandler())
    apiDownloadMock
      .mockResolvedValueOnce({
        blob: new Blob(['csv']),
        filename: 'rf-request-log-20261214.csv',
      })
      .mockResolvedValueOnce({
        blob: new Blob(['{}']),
        filename: 'rf-request-log-20261214.json',
      })
    const user = userEvent.setup()

    renderApp({
      route:
        '/admin/request-log?username=anna&method=GET&route=%2Fapi%2Fv1%2Fbts&status=200&from=2026-12-01&to=2026-12-14',
    })

    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Eksportuj CSV' }))

    await waitFor(() => {
      expect(apiDownloadMock).toHaveBeenCalledTimes(1)
    })
    expect(apiDownloadMock).toHaveBeenNthCalledWith(
      1,
      '/api/v1/admin/request-log/export',
      {
        format: 'csv',
        username: 'anna',
        method: 'GET',
        route: '/api/v1/bts',
        status: 200,
        from: '2026-12-01T00:00:00Z',
        to: '2026-12-14T23:59:59Z',
        limit: REQUEST_LOG_EXPORT_LIMIT,
      },
    )
    expect(URL.createObjectURL).toHaveBeenCalled()
    expect(toast.success).toHaveBeenCalledWith('Pobrano eksport logu zapytań.')

    await user.click(screen.getByRole('button', { name: 'Eksportuj JSON' }))

    await waitFor(() => {
      expect(apiDownloadMock).toHaveBeenCalledTimes(2)
    })
    expect(apiDownloadMock).toHaveBeenNthCalledWith(
      2,
      '/api/v1/admin/request-log/export',
      {
        format: 'json',
        username: 'anna',
        method: 'GET',
        route: '/api/v1/bts',
        status: 200,
        from: '2026-12-01T00:00:00Z',
        to: '2026-12-14T23:59:59Z',
        limit: REQUEST_LOG_EXPORT_LIMIT,
      },
    )
    expect(toast.success).toHaveBeenCalledTimes(2)
  })

  it('exports without empty filters and shows a loading state while pending', async () => {
    server.use(requestLogHandler())
    let release!: (value: { blob: Blob; filename: string }) => void
    apiDownloadMock.mockImplementation(
      () =>
        new Promise<{ blob: Blob; filename: string }>((resolve) => {
          release = resolve
        }),
    )
    const user = userEvent.setup()

    renderApp({ route: '/admin/request-log' })
    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()

    const csvButton = screen.getByRole('button', { name: 'Eksportuj CSV' })
    const jsonButton = screen.getByRole('button', { name: 'Eksportuj JSON' })

    await user.click(csvButton)

    expect(apiDownloadMock).toHaveBeenCalledWith(
      '/api/v1/admin/request-log/export',
      { format: 'csv', limit: REQUEST_LOG_EXPORT_LIMIT },
    )
    expect(csvButton).toBeDisabled()
    expect(jsonButton).toBeDisabled()
    expect(csvButton).toHaveAttribute('aria-busy', 'true')

    await act(async () => {
      release({
        blob: new Blob(['csv']),
        filename: 'rf-request-log-20261214.csv',
      })
    })

    await waitFor(() => {
      expect(csvButton).toBeEnabled()
    })
    expect(csvButton).not.toHaveAttribute('aria-busy')
    expect(jsonButton).toBeEnabled()
  })

  it('maps export failures to a Polish toast without raw backend text', async () => {
    server.use(requestLogHandler())
    apiDownloadMock.mockRejectedValue(
      new ApiError(400, 'bad_request', 'raw backend export secret'),
    )
    const user = userEvent.setup()

    renderApp({ route: '/admin/request-log' })
    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Eksportuj CSV' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nieprawidłowe dane żądania.',
      )
    })
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('raw backend export secret'),
    )
    expect(URL.createObjectURL).not.toHaveBeenCalled()
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('maps unexpected export failures to the Polish fallback message', async () => {
    server.use(requestLogHandler())
    apiDownloadMock.mockRejectedValue(new Error('raw unexpected failure'))
    const user = userEvent.setup()

    renderApp({ route: '/admin/request-log' })
    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Eksportuj JSON' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się wyeksportować logu zapytań.',
      )
    })
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('raw unexpected failure'),
    )
  })

  it('renders entries as mobile cards with Polish labels and a working detail action', async () => {
    installMobileMatchMedia()
    server.use(requestLogHandler())
    const user = userEvent.setup()

    renderPage()

    const wrapper = await screen.findByTestId('request-log-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const cards = screen.getAllByTestId('request-log-row')
    expect(cards).toHaveLength(4)
    expect(within(cards[0]).getByText('200')).toBeInTheDocument()
    expect(within(cards[0]).getByText('/api/v1/bts')).toBeInTheDocument()
    expect(within(cards[0]).getByText('203.0.113.10')).toBeInTheDocument()

    await user.click(
      within(cards[0]).getByRole('button', { name: 'Szczegóły' }),
    )
    expect(
      await screen.findByRole('dialog', {
        name: 'Szczegóły zapisu logu',
      }),
    ).toBeInTheDocument()
  })

  it('loads through the guarded /admin/request-log route with title and breadcrumb', async () => {
    server.use(requestLogHandler())

    renderApp({ route: '/admin/request-log' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Log zapytań' }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('request-log-table')).toBeInTheDocument()

    await waitFor(() => {
      expect(document.title).toBe('Log zapytań — RF Platform')
    })
    const breadcrumbs = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    expect(within(breadcrumbs).getByText('Log zapytań')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })
})
