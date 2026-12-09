import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { SOURCE_CATEGORIES } from '@/features/admin/sources/useSources'
import { AdminSourcesPage } from '@/routes/AdminSourcesPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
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
  vi.restoreAllMocks()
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

function renderPage() {
  return renderWithProviders(<AdminSourcesPage />, { route: '/admin/sources' })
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
    const ukeGroup = groups.find((group) => group.textContent?.includes('UKE_PL'))
    const liveGroup = groups.find((group) => group.textContent?.includes('LIVE_RF'))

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
      (candidate) => candidate.textContent?.includes('DERIVED'),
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

    await selectOption(user, 'Filtr kategorii', 'AMATEUR')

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

    await selectOption(user, 'Filtr kategorii', 'LIVE_RF')

    await waitFor(() => {
      expect(requests.at(-1)?.searchParams.get('category')).toBe('LIVE_RF')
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
    expect(screen.getByText('Licencja: pending')).toBeInTheDocument()
    expect(screen.getByText('Klucz: płatny')).toBeInTheDocument()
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
    expect(within(drawer).queryByText('super-secret')).not.toBeInTheDocument()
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
        'Źródło nie ma zatwierdzonej licencji lub nie jest darmowe.',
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

    expect(await screen.findByText('SEMI_MANUAL')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Importy ręczne' }),
    ).toHaveAttribute('href', '/admin/manual-imports')
  })
})
