import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { AuditLogPage } from '@/features/admin/audit/AuditLogPage'
import { AUDIT_LOG_PAGE_SIZE } from '@/features/admin/audit/AuditLogPage'
import { AUDIT_RANGE_ERROR } from '@/features/admin/audit/auditSearch'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { AdminAuditEntry, Role } from '@/types/api'

const requests: URL[] = []

beforeAll(() => {
  // Radix Dialog and Select use pointer-capture and scroll APIs that jsdom does
  // not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeEntry(
  overrides: Partial<AdminAuditEntry> = {},
): AdminAuditEntry {
  return {
    id: 1,
    actor_user_id: 'admin-1',
    actor_username: 'anna',
    action: 'POST /api/v1/admin/users',
    target_type: 'users',
    target_id: null,
    outcome: 'SUCCESS',
    detail: { method: 'POST', path: '/api/v1/admin/users' },
    source_ip: '203.0.113.10',
    created_at: '2026-12-14T11:45:00Z',
    ...overrides,
  }
}

const sampleEntries: AdminAuditEntry[] = [
  makeEntry(),
  makeEntry({
    id: 2,
    actor_user_id: 'admin-2',
    actor_username: 'marek',
    action: 'DELETE /api/v1/admin/web-sdrs/:id',
    target_type: 'web-sdrs',
    target_id: '7',
    outcome: 'DENIED',
    detail: { method: 'DELETE', path: '/api/v1/admin/web-sdrs/7' },
    source_ip: null,
    created_at: '2026-12-13T16:30:00Z',
  }),
  makeEntry({
    id: 3,
    actor_username: 'anna',
    action: 'PATCH /api/v1/admin/users/:id',
    target_type: 'users',
    target_id: '550e8400-e29b-41d4-a716-446655440000',
    outcome: 'ERROR',
    detail: {
      method: 'PATCH',
      path: '/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000',
    },
    source_ip: '203.0.113.11',
    created_at: '2026-12-12T09:00:00Z',
  }),
]

function meHandler(role: Role) {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'admin-1', username: 'admin', role },
    }),
  )
}

function auditHandler(entries: AdminAuditEntry[] = sampleEntries) {
  return http.get('/api/v1/admin/audit', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)

    const action = (url.searchParams.get('action') ?? '').trim()
    const actor = (url.searchParams.get('actor') ?? '').trim()
    const fromRaw = (url.searchParams.get('from') ?? '').trim()
    const toRaw = (url.searchParams.get('to') ?? '').trim()
    const from = fromRaw ? Date.parse(fromRaw) : null
    const to = toRaw ? Date.parse(toRaw) : null

    const filtered = entries.filter((entry) => {
      if (action && entry.action !== action) return false
      if (actor && entry.actor_username !== actor) return false
      const created = Date.parse(entry.created_at)
      if (from !== null && created < from) return false
      if (to !== null && created > to) return false
      return true
    })

    const limit = Number(url.searchParams.get('limit') ?? AUDIT_LOG_PAGE_SIZE)
    const offset = Number(url.searchParams.get('offset') ?? 0)

    return HttpResponse.json({
      items: filtered.slice(offset, offset + limit),
      total: filtered.length,
      limit,
      offset,
    })
  })
}

function renderPage(route = '/admin/audit') {
  return renderWithProviders(
    <Routes>
      <Route element={<RequireAuth />}>
        <Route element={<RequireAdmin />}>
          <Route path="*" element={<AuditLogPage />} />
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

describe('AuditLogPage', () => {
  it('shows audit entries with Polish outcome labels, target, IP and safe fields', async () => {
    server.use(auditHandler())

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Dziennik audytu' }),
    ).toBeInTheDocument()
    expect(screen.getByText(/Widok tylko do odczytu/)).toBeInTheDocument()
    expect(await screen.findByTestId('audit-log-table')).toBeInTheDocument()

    for (const column of [
      'Czas',
      'Aktor',
      'Akcja',
      'Cel',
      'Wynik',
      'IP',
      'Akcje',
    ]) {
      expect(
        screen.getByRole('columnheader', { name: column }),
      ).toBeInTheDocument()
    }

    const rows = screen.getAllByTestId('audit-entry-row')
    expect(rows).toHaveLength(3)

    const first = rows[0]
    expect(within(first).getByText(/14\.12\.2026/)).toBeInTheDocument()
    expect(within(first).getByText('anna')).toBeInTheDocument()
    expect(
      within(first).getByText('POST /api/v1/admin/users').tagName,
    ).toBe('CODE')
    expect(within(first).getByText('users')).toBeInTheDocument()
    expect(within(first).getByText('Sukces')).toBeInTheDocument()
    expect(within(first).queryByText('SUCCESS')).not.toBeInTheDocument()
    expect(within(first).getByText('203.0.113.10')).toBeInTheDocument()
    expect(
      within(first).getByRole('button', { name: 'Szczegóły' }),
    ).toBeInTheDocument()

    const second = rows[1]
    expect(within(second).getByText('Odmowa')).toBeInTheDocument()
    expect(within(second).getByText('web-sdrs')).toBeInTheDocument()
    expect(within(second).getByText('7')).toBeInTheDocument()
    expect(within(second).getByText('—')).toBeInTheDocument()
    expect(within(second).queryByText('DENIED')).not.toBeInTheDocument()

    const third = rows[2]
    expect(within(third).getByText('Błąd')).toBeInTheDocument()
    expect(
      within(third).getByText('550e8400-e29b-41d4-a716-446655440000'),
    ).toBeInTheDocument()
  })

  it('keeps unknown outcome codes secondary with a Polish fallback label', async () => {
    server.use(auditHandler([makeEntry({ id: 9, outcome: 'WEIRD' })]))

    renderPage()

    const row = await screen.findByTestId('audit-entry-row')
    expect(within(row).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(row).getByText('WEIRD')).toBeInTheDocument()
  })

  it('opens the detail dialog with pretty-printed JSON as plain text and closes it', async () => {
    const detail = {
      method: 'POST',
      path: '/api/v1/admin/users',
      note: '<img src=x onerror=alert(1)> <script>alert(1)</script>',
    }
    server.use(auditHandler([makeEntry({ detail })]))
    const user = userEvent.setup()

    renderPage()

    const row = await screen.findByTestId('audit-entry-row')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByText(/"method"/)).not.toBeInTheDocument()

    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const dialog = await screen.findByRole('dialog', {
      name: 'Szczegóły wpisu audytu',
    })
    const pre = within(dialog).getByTestId('audit-detail-json')
    expect(pre.tagName).toBe('PRE')
    expect(pre).toHaveClass('overflow-auto', 'break-all')
    expect(pre.textContent).toContain('"method": "POST"')
    expect(pre.textContent).toContain('"path": "/api/v1/admin/users"')
    expect(pre.textContent).toContain('<script>alert(1)</script>')
    expect(dialog.querySelector('img')).toBeNull()
    expect(dialog.querySelector('script')).toBeNull()

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('sends action, actor and UTC date range filters to the API', async () => {
    server.use(auditHandler())

    const { router } = renderApp({ route: '/admin/audit' })

    expect(await screen.findByTestId('audit-log-table')).toBeInTheDocument()
    expect(requests.at(-1)?.searchParams.get('limit')).toBe(
      String(AUDIT_LOG_PAGE_SIZE),
    )
    expect(requests.at(-1)?.searchParams.get('offset')).toBe('0')

    fireEvent.change(screen.getByRole('textbox', { name: 'Akcja' }), {
      target: { value: 'PATCH /api/v1/admin/users/:id' },
    })
    fireEvent.change(screen.getByRole('textbox', { name: 'Aktor' }), {
      target: { value: 'anna' },
    })
    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-12-01' },
    })
    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-12-14' },
    })

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('action')).toBe(
        'PATCH /api/v1/admin/users/:id',
      )
      expect(last?.searchParams.get('actor')).toBe('anna')
      expect(last?.searchParams.get('from')).toBe('2026-12-01T00:00:00Z')
      expect(last?.searchParams.get('to')).toBe('2026-12-14T23:59:59Z')
      expect(last?.searchParams.get('offset')).toBe('0')
    })

    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(Array.from(params.keys())).toEqual([
        'action',
        'actor',
        'from',
        'to',
      ])
      expect(params.get('from')).toBe('2026-12-01')
      expect(params.get('to')).toBe('2026-12-14')
    })

    expect(screen.getAllByTestId('audit-entry-row')).toHaveLength(1)
  })

  it('restores filters from the URL and canonicalizes invalid params with replace', async () => {
    server.use(auditHandler())

    const { router } = renderApp({
      route:
        '/admin/audit?action=PATCH%20%2Fapi%2Fv1%2Fadmin%2Fusers%2F%3Aid&actor=anna&from=2026-12-01&to=2026-12-14&page=1',
    })

    expect(
      await screen.findByRole('textbox', { name: 'Akcja' }),
    ).toHaveValue('PATCH /api/v1/admin/users/:id')
    expect(screen.getByRole('textbox', { name: 'Aktor' })).toHaveValue('anna')
    expect(screen.getByLabelText('Data od')).toHaveValue('2026-12-01')
    expect(screen.getByLabelText('Data do')).toHaveValue('2026-12-14')

    await waitFor(() => {
      const params = new URLSearchParams(router.state.location.search)
      expect(Array.from(params.keys())).toEqual([
        'action',
        'actor',
        'from',
        'to',
      ])
      expect(params.get('page')).toBeNull()
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('from')).toBe('2026-12-01T00:00:00Z')
      expect(last?.searchParams.get('to')).toBe('2026-12-14T23:59:59Z')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
  })

  it('drops invalid and reversed params with replace on the canonical URL', async () => {
    server.use(auditHandler([]))

    const { router } = renderApp({
      route:
        '/admin/audit?action=%20&from=2026-02-01&to=2026-01-01&page=0&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('action')).toBeNull()
      expect(last?.searchParams.get('from')).toBeNull()
      expect(last?.searchParams.get('to')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(await screen.findByText('Brak wpisów audytu')).toBeInTheDocument()
  })

  it('clears all filters and resets the page to 1', async () => {
    server.use(auditHandler())
    const user = userEvent.setup()

    const { router } = renderApp({
      route:
        '/admin/audit?action=POST%20%2Fapi%2Fv1%2Fadmin%2Fusers&actor=anna&from=2020-01-01&to=2020-01-02&page=2',
    })

    expect(
      await screen.findByRole('textbox', { name: 'Akcja' }),
    ).toHaveValue('POST /api/v1/admin/users')
    expect(screen.getByRole('textbox', { name: 'Aktor' })).toHaveValue('anna')
    expect(screen.getByLabelText('Data od')).toHaveValue('2020-01-01')
    expect(screen.getByLabelText('Data do')).toHaveValue('2020-01-02')

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(screen.getByRole('textbox', { name: 'Akcja' })).toHaveValue('')
    expect(screen.getByRole('textbox', { name: 'Aktor' })).toHaveValue('')
    expect(screen.getByLabelText('Data od')).toHaveValue('')
    expect(screen.getByLabelText('Data do')).toHaveValue('')
    expect(
      screen.queryByRole('button', { name: 'Wyczyść filtry' }),
    ).not.toBeInTheDocument()

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('action')).toBeNull()
      expect(last?.searchParams.get('actor')).toBeNull()
      expect(last?.searchParams.get('from')).toBeNull()
      expect(last?.searchParams.get('to')).toBeNull()
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    expect(screen.getAllByTestId('audit-entry-row')).toHaveLength(3)
  })

  it('resets an invalid date draft on history navigation even when dates are unchanged', async () => {
    server.use(auditHandler())

    const { router } = renderApp({
      route: '/admin/audit?from=2026-12-01&to=2026-12-14',
    })

    await screen.findByLabelText('Data od')
    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })
    const initialKey = router.state.location.key
    await act(async () => {
      await router.navigate('/admin/audit?from=2026-12-01&to=2026-12-14')
    })
    await waitFor(() => {
      expect(router.state.location.key).not.toBe(initialKey)
    })
    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-12-20' },
    })
    expect(await screen.findByTestId('audit-date-error')).toHaveTextContent(
      AUDIT_RANGE_ERROR,
    )
    expect(screen.getByLabelText('Data od')).toHaveValue('2026-12-20')

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(screen.getByLabelText('Data od')).toHaveValue('2026-12-01')
    })
    expect(
      screen.queryByTestId('audit-date-error'),
    ).not.toBeInTheDocument()
  })

  it('shows a refresh error banner while keeping cached audit rows', async () => {
    server.use(auditHandler())

    const { queryClient } = renderPage()
    expect(await screen.findByTestId('audit-log-table')).toBeInTheDocument()
    expect(screen.getAllByTestId('audit-entry-row')).toHaveLength(3)

    server.use(
      http.get('/api/v1/admin/audit', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'raw refetch failure' } },
          { status: 500 },
        ),
      ),
    )
    await act(async () => {
      await queryClient.refetchQueries({ queryKey: ['admin', 'audit'] })
    })

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć dziennika audytu. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('audit-log-table')).toBeInTheDocument()
    expect(screen.getAllByTestId('audit-entry-row')).toHaveLength(3)
    expect(screen.queryByText('raw refetch failure')).not.toBeInTheDocument()
  })

  it('blocks reversed date ranges with a Polish error until the range is valid', async () => {
    server.use(auditHandler())

    const { router } = renderApp({
      route: '/admin/audit?from=2026-12-01&to=2026-12-14',
    })

    const fromInput = await screen.findByLabelText('Data od')
    const toInput = screen.getByLabelText('Data do')
    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })
    const countBefore = requests.length

    fireEvent.change(fromInput, { target: { value: '2026-12-20' } })

    expect(await screen.findByTestId('audit-date-error')).toHaveTextContent(
      AUDIT_RANGE_ERROR,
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
        screen.queryByTestId('audit-date-error'),
      ).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?from=2026-12-20&to=2026-12-25',
      )
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('from')).toBe('2026-12-20T00:00:00Z')
      expect(last?.searchParams.get('to')).toBe('2026-12-25T23:59:59Z')
    })
  })

  it('shows a Polish error without raw details and retries the request', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/admin/audit', ({ request }) => {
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
          limit: 20,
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
    expect(screen.queryByTestId('audit-log-table')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('audit-log-table')).toBeInTheDocument()
    expect(screen.getByText('Sukces')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows an empty state when there are no audit entries', async () => {
    server.use(auditHandler([]))

    renderPage()

    expect(await screen.findByText('Brak wpisów audytu')).toBeInTheDocument()
    expect(screen.queryByTestId('audit-log-table')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })

  it('shows access denied to a regular user', async () => {
    server.use(meHandler('user'), auditHandler())

    renderPage()

    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(screen.queryByTestId('audit-log-table')).not.toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

  it('paginates and keeps previous rows visible while the next page loads', async () => {
    const pageOne = Array.from({ length: AUDIT_LOG_PAGE_SIZE }, (_, index) =>
      makeEntry({
        id: 100 - index,
        action: 'POST /api/v1/admin/users',
      }),
    )
    const pageTwo = Array.from({ length: AUDIT_LOG_PAGE_SIZE }, (_, index) =>
      makeEntry({
        id: 80 - index,
        action: 'PATCH /api/v1/admin/users/:id',
      }),
    )
    let release!: () => void
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.get('/api/v1/admin/audit', async ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        if (offset === AUDIT_LOG_PAGE_SIZE) {
          await gate
        }
        return HttpResponse.json({
          items: offset === AUDIT_LOG_PAGE_SIZE ? pageTwo : pageOne,
          total: 45,
          limit: AUDIT_LOG_PAGE_SIZE,
          offset,
        })
      }),
    )
    const user = userEvent.setup()

    const { router } = renderApp({ route: '/admin/audit' })

    expect(await screen.findByText('Strona 1 z 3')).toBeInTheDocument()
    expect(
      screen.getAllByText('POST /api/v1/admin/users').length,
    ).toBeGreaterThan(0)

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('offset')).toBe(
        String(AUDIT_LOG_PAGE_SIZE),
      )
    })
    expect(router.state.location.search).toBe('?page=2')
    expect(
      screen.getAllByText('POST /api/v1/admin/users').length,
    ).toBeGreaterThan(0)
    expect(
      screen.queryByText('PATCH /api/v1/admin/users/:id'),
    ).not.toBeInTheDocument()

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(
        screen.getAllByText('PATCH /api/v1/admin/users/:id').length,
      ).toBeGreaterThan(0)
    })
    expect(
      screen.queryByText('POST /api/v1/admin/users'),
    ).not.toBeInTheDocument()
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('replaces an out-of-range page with the last valid page preserving filters', async () => {
    const entries = Array.from({ length: 45 }, (_, index) =>
      makeEntry({ id: 45 - index }),
    )
    server.use(
      http.get('/api/v1/admin/audit', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)
        const offset = Number(url.searchParams.get('offset') ?? 0)
        const limit = Number(url.searchParams.get('limit') ?? AUDIT_LOG_PAGE_SIZE)
        return HttpResponse.json({
          items: entries.slice(offset, offset + limit),
          total: entries.length,
          limit,
          offset,
        })
      }),
    )

    const { router } = renderApp({
      route: '/admin/audit?action=POST%20%2Fapi%2Fv1%2Fadmin%2Fusers&page=99',
    })

    expect(await screen.findByText('Strona 3 z 3')).toBeInTheDocument()
    expect(router.state.location.search).toBe(
      '?action=POST+%2Fapi%2Fv1%2Fadmin%2Fusers&page=3',
    )
    expect(
      screen.queryByText('Brak wpisów audytu'),
    ).not.toBeInTheDocument()
  })

  it('renders entries as mobile cards with Polish labels and a working detail action', async () => {
    installMobileMatchMedia()
    server.use(auditHandler())
    const user = userEvent.setup()

    renderPage()

    const wrapper = await screen.findByTestId('audit-log-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const cards = screen.getAllByTestId('audit-entry-row')
    expect(cards).toHaveLength(3)
    expect(within(cards[0]).getByText('Sukces')).toBeInTheDocument()
    expect(within(cards[0]).getByText('users')).toBeInTheDocument()
    expect(within(cards[0]).getByText('203.0.113.10')).toBeInTheDocument()

    await user.click(
      within(cards[0]).getByRole('button', { name: 'Szczegóły' }),
    )
    expect(
      await screen.findByRole('dialog', {
        name: 'Szczegóły wpisu audytu',
      }),
    ).toBeInTheDocument()
  })

  it('loads through the guarded /admin/audit route with title and breadcrumb', async () => {
    server.use(auditHandler())

    renderApp({ route: '/admin/audit' })

    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Dziennik audytu',
      }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('audit-log-table')).toBeInTheDocument()

    await waitFor(() => {
      expect(document.title).toBe('Dziennik audytu — RF Platform')
    })
    const breadcrumbs = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    expect(within(breadcrumbs).getByText('Dziennik audytu')).toHaveAttribute(
      'aria-current',
      'page',
    )
  })
})
