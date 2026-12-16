import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { SOURCE_CATEGORIES } from '@/features/admin/sources/useSources'
import { SourcesPage as AdminSourcesPage } from '@/features/admin/sources/SourcesPage'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type { SourceStatus } from '@/types/api'

const requests: URL[] = []
const patchRequests: { url: URL; body: unknown }[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.length = 0
  patchRequests.length = 0
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

function makeSource(overrides: Partial<SourceStatus> = {}): SourceStatus {
  const base: SourceStatus = {
    key: 'RRL',
    name: 'RRL registry',
    category: 'UKE_PL',
    license: 'CC BY 4.0',
    attribution: 'UKE',
    enabled: true,
    auth_mode: 'FREE_NO_KEY',
    key_free: true,
    api_key_env: 'RRL_API_KEY',
    terms_url: 'https://example.test/terms',
    license_status: 'approved',
    privacy_review: null,
    data_freshness: 'DAILY',
    refresh_interval_secs: 86_400,
    daily_budget: 10,
    bulk_source_url: null,
    stale_after_secs: 172_800,
    confidence: 'HIGH',
    acquisition_mode: 'AUTO_BULK',
    manual_file_types: null,
    manual_max_bytes: null,
    updated_at: '2026-12-01T10:00:00Z',
    last_success_at: '2026-12-02T06:00:00Z',
    last_attempt_at: '2026-12-02T06:00:00Z',
    last_error: null,
    stale: false,
    last_snapshot_key: 'source/RRL/2026-12-02/abc.zip',
    budget_used_today: 3,
    budget_daily_limit: 10,
    budget_next_allowed_at: '2026-12-02T07:00:00Z',
  }

  return Object.assign(base, overrides)
}

function sourcesHandler(getSources: () => SourceStatus[]) {
  return http.get('/api/v1/admin/sources', ({ request }) => {
    requests.push(new URL(request.url))
    return HttpResponse.json({ sources: getSources() })
  })
}

function patchHandler(getSources: () => SourceStatus[]) {
  return http.patch('/api/v1/admin/sources/:key', async ({ params, request }) => {
    const url = new URL(request.url)
    const body = await request.json()
    patchRequests.push({ url, body })

    const key = String(params.key)
    const source = getSources().find((candidate) => candidate.key === key)

    if (!source) {
      return HttpResponse.json(
        { error: { code: 'not_found', message: 'nie znaleziono źródła' } },
        { status: 404 },
      )
    }

    if (source.license_status !== 'approved' || !source.key_free) {
      return HttpResponse.json(
        {
          error: {
            code: 'conflict',
            message:
              'źródło nie ma zatwierdzonej licencji lub nie jest darmowe',
          },
        },
        { status: 409 },
      )
    }

    return HttpResponse.json({ ...source, enabled: !source.enabled })
  })
}

function renderPage(route = '/admin/sources') {
  return renderWithProviders(<AdminSourcesPage />, { route })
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

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

it('does not expose the worker-only BROADCAST category as a source filter', () => {
  expect(SOURCE_CATEGORIES).not.toContain('BROADCAST')
  expect(SOURCE_CATEGORIES).toContain('AMATEUR')
  expect(SOURCE_CATEGORIES).toContain('MARITIME')
  expect(SOURCE_CATEGORIES).toContain('SPECTRUM')
  expect(SOURCE_CATEGORIES).toContain('CELLULAR')
  expect(SOURCE_CATEGORIES).toContain('DERIVED')
})

describe('AdminSourcesPage', () => {
  it('renders seeded sources grouped by category', async () => {
    const sources = [
      makeSource(),
      makeSource({
        key: 'BRANDMEISTER',
        name: 'BrandMeister',
        category: 'LIVE_RF',
        data_freshness: 'LIVE',
      }),
    ]
    server.use(sourcesHandler(() => sources))

    renderPage()

    expect(await screen.findByTestId('admin-sources-page')).toBeInTheDocument()

    const groups = await screen.findAllByTestId('source-category-group')
    const ukeGroup = groups.find(
      (group) => group.getAttribute('data-category') === 'UKE_PL',
    )
    const liveGroup = groups.find(
      (group) => group.getAttribute('data-category') === 'LIVE_RF',
    )

    expect(ukeGroup).toBeDefined()
    expect(liveGroup).toBeDefined()
    expect(within(ukeGroup as HTMLElement).getByText('RRL')).toBeInTheDocument()
    expect(
      within(liveGroup as HTMLElement).getByText('BRANDMEISTER'),
    ).toBeInTheDocument()
  })

  it('renders the derived BTS_MATCH source under DERIVED', async () => {
    server.use(
      sourcesHandler(() => [
        makeSource({
          key: 'BTS_MATCH',
          name: 'Derived BTS sites',
          category: 'DERIVED',
          license: 'CC BY-SA 4.0',
          attribution: 'OpenCelliD',
          auth_mode: 'NO_API',
        }),
      ]),
    )

    renderPage()

    const group = (await screen.findAllByTestId('source-category-group')).find(
      (candidate) => candidate.getAttribute('data-category') === 'DERIVED',
    )
    expect(group).toBeDefined()
    expect(
      within(group as HTMLElement).getByText('BTS_MATCH'),
    ).toBeInTheDocument()
  })

  it('offers the AMATEUR category in the source category filter', async () => {
    const user = userEvent.setup()
    const sources = [
      makeSource(),
      makeSource({ key: 'PZK', name: 'PZK', category: 'AMATEUR' }),
    ]
    server.use(sourcesHandler(() => sources))

    renderPage()
    await screen.findByText('RRL')

    await selectOption(user, 'Filtr kategorii', 'Służba amatorska')

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('category')).toBe('AMATEUR')
    })
  })

  it('filters and sorts with validated query parameters', async () => {
    const user = userEvent.setup()
    const sources = [
      makeSource(),
      makeSource({ key: 'BRANDMEISTER', name: 'BrandMeister', category: 'LIVE_RF' }),
    ]
    server.use(sourcesHandler(() => sources))

    renderPage()
    await screen.findByText('RRL')

    await selectOption(user, 'Filtr kategorii', 'Dane na żywo (RF)')

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('category')).toBe('LIVE_RF')
    })

    await selectOption(
      user,
      'Filtr pozyskiwania',
      'Automatyczny zbiorczy',
    )
    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('acquisition_mode')).toBe(
        'AUTO_BULK',
      )
    })

    await user.click(screen.getByRole('button', { name: 'Nazwa — sortuj' }))

    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('sort')).toBe('name')
      expect(last?.searchParams.get('order')).toBe('asc')
    })
  })

  it('shows stale and license badges', async () => {
    server.use(
      sourcesHandler(() => [
        makeSource({
          key: 'PENDING_SOURCE',
          name: 'Pending source',
          stale: true,
          license_status: 'pending',
          key_free: false,
          auth_mode: 'FREE_KEY',
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('Nieświeże')).toBeInTheDocument()
    expect(screen.getByText('Oczekująca')).toBeInTheDocument()
    expect(screen.getByText('Klucz: płatny')).toBeInTheDocument()
    expect(screen.queryByText('Licencja: pending')).not.toBeInTheDocument()
    expect(screen.queryByText('pending')).not.toBeInTheDocument()
  })

  it('shows provenance without secret values in the detail drawer', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(() => [makeSource()]))

    renderPage()
    await user.click(
      await screen.findByRole('button', { name: 'Szczegóły źródła RRL' }),
    )

    const drawer = await screen.findByTestId('source-detail-drawer')
    expect(within(drawer).getByText('UKE')).toBeInTheDocument()
    expect(
      within(drawer).getByRole('link', { name: 'https://example.test/terms' }),
    ).toHaveAttribute('href', 'https://example.test/terms')
    expect(within(drawer).getByText('3 / 10')).toBeInTheDocument()
    expect(within(drawer).getByText('RRL_API_KEY')).toBeInTheDocument()
    expect(within(drawer).getByText('Ostatnia migawka')).toBeInTheDocument()
    expect(
      within(drawer).getByText('source/RRL/2026-12-02/abc.zip'),
    ).toBeInTheDocument()
    expect(
      within(drawer).queryByText('Ostatni snapshot'),
    ).not.toBeInTheDocument()
    expect(within(drawer).queryByText('super-secret')).not.toBeInTheDocument()
  })

  it('renders an unsafe terms URL as plain text instead of a link', async () => {
    const user = userEvent.setup()
    server.use(
      sourcesHandler(() => [
        makeSource({ terms_url: 'javascript:alert(1)' }),
      ]),
    )

    renderPage()
    await user.click(
      await screen.findByRole('button', { name: 'Szczegóły źródła RRL' }),
    )

    const drawer = await screen.findByTestId('source-detail-drawer')
    expect(
      within(drawer).getByText('javascript:alert(1)'),
    ).toBeInTheDocument()
    expect(
      within(drawer).queryByRole('link', { name: 'javascript:alert(1)' }),
    ).not.toBeInTheDocument()
    expect(drawer.querySelector('a[href^="javascript:"]')).toBeNull()
  })

  it('patches the flag and surfaces a license conflict', async () => {
    const user = userEvent.setup()
    const sources = [
      makeSource(),
      makeSource({
        key: 'PENDING_SOURCE',
        name: 'Pending source',
        license_status: 'pending',
        key_free: false,
        auth_mode: 'FREE_KEY',
      }),
    ]
    server.use(sourcesHandler(() => sources), patchHandler(() => sources))

    renderPage()
    await user.click(
      await screen.findByRole('button', { name: 'Szczegóły źródła RRL' }),
    )
    await user.click(await screen.findByRole('button', { name: 'Zmień flagę' }))
    await user.click(await screen.findByRole('button', { name: 'Zapisz flagę' }))

    await waitFor(() => {
      expect(patchRequests).toHaveLength(1)
      expect(patchRequests[0].body).toEqual({ enabled: false })
    })

    const drawer = screen.getByTestId('source-detail-drawer')
    expect(await within(drawer).findByText('Wyłączone')).toBeInTheDocument()

    await user.keyboard('{Escape}')
    await user.click(
      await screen.findByRole('button', {
        name: 'Szczegóły źródła PENDING_SOURCE',
      }),
    )
    await user.click(await screen.findByRole('button', { name: 'Zmień flagę' }))
    await user.click(await screen.findByRole('button', { name: 'Zapisz flagę' }))

    expect(
      await screen.findByText(
        'Operacja nie może zostać wykonana z powodu konfliktu danych.',
      ),
    ).toBeInTheDocument()
  })

  it('shows acquisition mode and links manual sources to the inbox', async () => {
    server.use(
      sourcesHandler(() => [
        makeSource({
          key: 'REPEATERBOOK',
          name: 'RepeaterBook',
          acquisition_mode: 'SEMI_MANUAL',
          manual_file_types: ['csv', 'json', 'zip'],
          manual_max_bytes: 67_108_864,
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('Półręczny')).toBeInTheDocument()
    expect(screen.queryByText('SEMI_MANUAL')).not.toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Importy ręczne' }),
    ).toHaveAttribute('href', '/admin/manual-imports')
  })

  it('shows AUTO_BULK as a Polish primary label and keeps unknown raw modes secondary', async () => {
    server.use(
      sourcesHandler(() => [
        makeSource(),
        makeSource({
          key: 'BRANDMEISTER',
          name: 'Mystery mode source',
          category: 'LIVE_RF',
          acquisition_mode: 'MYSTERY_MODE',
        }),
      ]),
    )

    renderPage()

    const rows = await screen.findAllByTestId('source-row')
    const auto = rows.find(
      (row) => row.getAttribute('data-source') === 'RRL',
    ) as HTMLElement
    const unknown = rows.find(
      (row) => row.getAttribute('data-source') === 'BRANDMEISTER',
    ) as HTMLElement

    expect(within(auto).getByText('Automatyczny zbiorczy')).toBeInTheDocument()
    expect(within(auto).queryByText('AUTO_BULK')).not.toBeInTheDocument()
    expect(within(unknown).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(unknown).getByText('MYSTERY_MODE').tagName).toBe('CODE')
  })

  it('cancels the catalog flag confirmation without closing the sheet or patching', async () => {
    const user = userEvent.setup()
    server.use(sourcesHandler(() => [makeSource()]))

    renderPage()
    await user.click(
      await screen.findByRole('button', { name: 'Szczegóły źródła RRL' }),
    )
    const drawer = await screen.findByTestId('source-detail-drawer')

    await user.click(within(drawer).getByRole('button', { name: 'Zmień flagę' }))
    const confirm = await within(drawer).findByTestId('source-flag-confirm')

    expect(screen.getAllByRole('dialog')).toHaveLength(1)
    expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    expect(within(drawer).queryByRole('dialog')).not.toBeInTheDocument()
    await waitFor(() => {
      expect(
        within(confirm).getByRole('button', { name: 'Anuluj' }),
      ).toHaveFocus()
    })

    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))

    expect(patchRequests).toHaveLength(0)
    expect(screen.getByTestId('source-detail-drawer')).toBeInTheDocument()
    expect(
      within(drawer).queryByTestId('source-flag-confirm'),
    ).not.toBeInTheDocument()
    await waitFor(() => {
      expect(
        within(drawer).getByRole('button', { name: 'Zmień flagę' }),
      ).toHaveFocus()
    })
  })

  it('restores filters, search and sort from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    const sources = [
      makeSource(),
      makeSource({
        key: 'BRANDMEISTER',
        name: 'BrandMeister',
        category: 'LIVE_RF',
      }),
    ]
    server.use(sourcesHandler(() => sources))

    const { router } = renderApp({
      route: '/admin/sources?q=rrl&category=LIVE_RF&auth_mode=FREE_NO_KEY&acquisition_mode=AUTO_BULK&key_free=true&license_status=approved&enabled=true&stale=false&sort=name&order=desc',
    })

    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj źródła' }),
    ).toHaveValue('rrl')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('rrl')
      expect(last?.searchParams.get('category')).toBe('LIVE_RF')
      expect(last?.searchParams.get('auth_mode')).toBe('FREE_NO_KEY')
      expect(last?.searchParams.get('acquisition_mode')).toBe('AUTO_BULK')
      expect(last?.searchParams.get('key_free')).toBe('true')
      expect(last?.searchParams.get('license_status')).toBe('approved')
      expect(last?.searchParams.get('enabled')).toBe('true')
      expect(last?.searchParams.get('stale')).toBe('false')
      expect(last?.searchParams.get('sort')).toBe('name')
      expect(last?.searchParams.get('order')).toBe('desc')
    })

    await selectOption(user, 'Filtr kategorii', 'Wszystkie kategorie')

    await waitFor(() => {
      expect(router.state.location.search).not.toContain('category=')
    })
    await waitFor(() =>
      expect(requests.at(-1)?.searchParams.get('category')).toBeNull(),
    )

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toContain('category=LIVE_RF')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('category')).toBe('LIVE_RF')
      expect(last?.searchParams.get('q')).toBe('rrl')
      expect(last?.searchParams.get('sort')).toBe('name')
    })
  })

  it('keeps a pending search draft across a sibling sort commit and commits both', async () => {
    server.use(sourcesHandler(() => [makeSource()]))
    const { router } = renderApp({ route: '/admin/sources?q=rrl' })

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj źródła',
    })
    expect(searchbox).toHaveValue('rrl')
    expect(await screen.findByText('RRL registry')).toBeInTheDocument()

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'pzk ' } })
      expect(searchbox).toHaveValue('pzk ')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(100)
      })

      await act(async () => {
        fireEvent.click(
          screen.getByRole('button', { name: 'Nazwa — sortuj' }),
        )
      })

      expect(router.state.location.search).toBe('?q=rrl&sort=name&order=asc')
      expect(searchbox).toHaveValue('pzk ')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(200)
      })

      expect(searchbox).toHaveValue('pzk ')
      expect(router.state.location.search).toBe('?q=pzk&sort=name&order=asc')
    } finally {
      vi.useRealTimers()
    }
  })

  it('cancels a pending search debounce when Back changes only sibling params', async () => {
    server.use(sourcesHandler(() => [makeSource()]))
    const { router } = renderApp({ route: '/admin/sources?q=rrl' })

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj źródła',
    })
    expect(searchbox).toHaveValue('rrl')
    expect(await screen.findByText('RRL registry')).toBeInTheDocument()

    await act(async () => {
      await router.navigate('/admin/sources?q=rrl&category=UKE_PL')
    })
    expect(router.state.location.search).toBe('?q=rrl&category=UKE_PL')

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'pzk' } })
      expect(searchbox).toHaveValue('pzk')

      await act(async () => {
        await router.navigate(-1)
      })

      expect(router.state.location.search).toBe('?q=rrl')
      expect(searchbox).toHaveValue('rrl')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(300)
      })

      expect(searchbox).toHaveValue('rrl')
      expect(router.state.location.search).toBe('?q=rrl')
      expect(
        requests.some((url) => url.searchParams.get('q') === 'pzk'),
      ).toBe(false)
    } finally {
      vi.useRealTimers()
    }
  })

  it('drops invalid params, omits defaults with replace, debounces search and clears filters', async () => {
    server.use(sourcesHandler(() => [makeSource()]))
    const user = userEvent.setup()
    const { router } = renderApp({
      route: '/admin/sources?category=NOPE&key_free=maybe&sort=bad&order=up&q=%20&extra=1',
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('category')).toBeNull()
      expect(last?.searchParams.get('key_free')).toBeNull()
      expect(last?.searchParams.get('q')).toBeNull()
      expect(last?.searchParams.get('sort')).toBeNull()
      expect(last?.searchParams.get('order')).toBeNull()
    })

    await selectOption(user, 'Filtr kategorii', 'Służba amatorska')
    await waitFor(() =>
      expect(router.state.location.search).toBe('?category=AMATEUR'),
    )

    const requestCount = requests.length
    const searchbox = screen.getByRole('searchbox', { name: 'Szukaj źródła' })
    fireEvent.change(searchbox, { target: { value: 'pzk ' } })

    expect(searchbox).toHaveValue('pzk ')
    expect(router.state.location.search).toBe('?category=AMATEUR')
    expect(requests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=pzk&category=AMATEUR')
    })
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBe('pzk')
      expect(last?.searchParams.get('category')).toBe('AMATEUR')
    })
    expect(searchbox).toHaveValue('pzk ')

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj źródła' }),
    ).toHaveValue('')
    await waitFor(() => {
      const last = requests.at(-1)
      expect(last?.searchParams.get('q')).toBeNull()
      expect(last?.searchParams.get('category')).toBeNull()
    })
  })

  it('renders sources as mobile cards with Polish labels and secondary raw codes', async () => {
    installMobileMatchMedia()
    server.use(sourcesHandler(() => [makeSource()]))

    renderPage()

    const wrapper = await screen.findByTestId('sources-table')
    expect(
      wrapper.querySelector('[data-slot="data-table"]'),
    ).toHaveAttribute('data-mode', 'cards')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const row = await screen.findByTestId('source-row')
    expect(within(row).getByText('Rejestr RRL (UKE)')).toBeInTheDocument()
    expect(within(row).getByText('RRL')).toBeInTheDocument()
    expect(within(row).getByText('Dzienna')).toBeInTheDocument()
    expect(within(row).getByText('Zatwierdzona')).toBeInTheDocument()
    expect(within(row).queryByText('DAILY')).not.toBeInTheDocument()
  })

  it('shows an exclusive error with retry and hides the empty state', async () => {
    let calls = 0
    const user = userEvent.setup()

    server.use(
      http.get('/api/v1/admin/sources', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'sources exploded' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ sources: [makeSource()] })
      }),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('sources exploded')
    expect(screen.queryByTestId('sources-table')).not.toBeInTheDocument()
    expect(screen.queryByText('Katalog źródeł jest pusty.')).not.toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('sources-table')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('disables the inline retry while a failed background refresh retries and reports a rejected retry', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0
    let releaseRetry!: () => void
    const retryPending = new Promise<void>((resolve) => {
      releaseRetry = resolve
    })
    const user = userEvent.setup()

    server.use(
      http.get('/api/v1/admin/sources', async () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json({ sources: [makeSource()] })
        }
        if (calls === 2) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'sources down' } },
            { status: 500 },
          )
        }
        if (calls === 3) {
          await retryPending
          return HttpResponse.json(
            { error: { code: 'internal', message: 'sources still down' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ sources: [makeSource()] })
      }),
    )

    renderPage()
    expect(await screen.findByTestId('sources-table')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000)
    })

    const initialAlert = await screen.findByRole('alert')
    expect(initialAlert).toHaveTextContent(
      'Nie udało się odświeżyć katalogu źródeł. Pokazuję ostatnie znane dane.',
    )
    const retry = () =>
      within(screen.getByRole('alert')).getByRole('button', {
        name: 'Spróbuj ponownie',
      })

    await user.click(retry())
    expect(calls).toBe(3)
    await waitFor(() => expect(retry()).toBeDisabled())
    expect(retry()).toHaveAttribute('aria-busy', 'true')

    await act(async () => {
      releaseRetry()
    })

    await waitFor(() => expect(retry()).toBeEnabled())
    expect(screen.getByRole('alert')).toHaveTextContent(
      'Nie udało się ponowić próby. Spróbuj ponownie.',
    )
    expect(screen.getByTestId('sources-table')).toBeInTheDocument()
    expect(calls).toBe(3)

    await user.click(retry())
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })
    expect(calls).toBe(4)
    expect(screen.getByTestId('sources-table')).toBeInTheDocument()
  })

  it('normalizes known license status case-insensitively and keeps raw codes only for unknown values', async () => {
    server.use(
      sourcesHandler(() => [
        makeSource({
          key: 'RRL',
          name: 'Mixed-case license',
          license_status: 'Approved',
        }),
        makeSource({
          key: 'UKW',
          name: 'Uppercase license',
          license_status: 'APPROVED',
        }),
        makeSource({
          key: 'PZK',
          name: 'Unknown license',
          license_status: 'mystery-license',
        }),
        makeSource({
          key: 'BRANDMEISTER',
          name: 'Canonical license',
          license_status: 'approved',
        }),
      ]),
    )

    renderPage()
    await screen.findAllByTestId('source-row')

    const rowFor = (key: string) => {
      const row = screen
        .getAllByTestId('source-row')
        .find((candidate) => candidate.getAttribute('data-source') === key)
      expect(row, `source row ${key}`).toBeDefined()
      return row as HTMLElement
    }

    const mixed = rowFor('RRL')
    expect(within(mixed).getByText('Zatwierdzona')).toBeInTheDocument()
    expect(within(mixed).queryByText('Nieznana wartość')).not.toBeInTheDocument()
    expect(within(mixed).queryByText('Approved')).not.toBeInTheDocument()

    const uppercase = rowFor('UKW')
    expect(within(uppercase).getByText('Zatwierdzona')).toBeInTheDocument()
    expect(within(uppercase).queryByText('APPROVED')).not.toBeInTheDocument()

    const unknown = rowFor('PZK')
    expect(within(unknown).getByText('Nieznana wartość')).toBeInTheDocument()
    expect(within(unknown).getByText('mystery-license').tagName).toBe('CODE')

    const canonical = rowFor('BRANDMEISTER')
    expect(within(canonical).getByText('Zatwierdzona')).toBeInTheDocument()
    expect(within(canonical).queryByText('approved')).not.toBeInTheDocument()
  })

  it('keeps the last known catalog when a background refresh fails', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    let calls = 0

    server.use(
      http.get('/api/v1/admin/sources', ({ request }) => {
        requests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json({ sources: [makeSource()] })
        }
        return HttpResponse.json(
          { error: { code: 'internal', message: 'sources down' } },
          { status: 500 },
        )
      }),
    )

    renderPage()
    expect(await screen.findByTestId('sources-table')).toBeInTheDocument()
    expect(screen.getByText('Rejestr RRL (UKE)')).toBeInTheDocument()

    await act(async () => {
      await vi.advanceTimersByTimeAsync(30_000)
    })

    expect(
      await screen.findByText(
        'Nie udało się odświeżyć katalogu źródeł. Pokazuję ostatnie znane dane.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByTestId('sources-table')).toBeInTheDocument()
    expect(screen.getByText('Rejestr RRL (UKE)')).toBeInTheDocument()
  })
})
