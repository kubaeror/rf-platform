import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  AuthUser,
  NetworkAdminOverview,
  NetworkCurationRule,
  NetworkImportRunSummary,
  NetworkSourceHealth,
} from '@/types/api'

import { NetworkAdminPage } from './NetworkAdminPage'
import { defaultNetworkExportFilename } from './useNetworkAdmin'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const ADMIN: AuthUser = { id: 'admin-1', username: 'anna', role: 'admin' }
const USER: AuthUser = { id: 'user-1', username: 'marek', role: 'user' }

const CITY_KEY = 'aa11'.repeat(16)
const FACILITY_KEY = 'bb22'.repeat(16)
const ROUTE_KEY = 'cc33'.repeat(16)

function makeSource(
  overrides: Partial<NetworkSourceHealth> = {},
): NetworkSourceHealth {
  return {
    key: 'GEONAMES',
    name: 'GeoNames',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution: '© GeoNames',
    terms_url: 'https://www.geonames.org/',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-14T03:00:00Z',
    stale_after_secs: 604_800,
    freshness_status: 'FRESH',
    age_seconds: 32_400,
    record_count: 1200,
    data_available: true,
    notes: null,
    ...overrides,
  }
}

function makeRun(
  overrides: Partial<NetworkImportRunSummary> = {},
): NetworkImportRunSummary {
  return {
    id: 101,
    source_key: 'OSM',
    import_kind: 'INGEST',
    dataset_name: 'osm-routes',
    dataset_version: '2026-12-14',
    file_sha256: 'a'.repeat(64),
    record_counts: { routes: 3, landings: 3 },
    status: 'SUCCEEDED',
    started_at: '2026-12-14T03:00:00Z',
    finished_at: '2026-12-14T03:02:00Z',
    ...overrides,
  }
}

function makeCandidate(
  overrides: Partial<{
    conflict_key: string
    entity_type: string
    reason: string
    entities: Array<Record<string, unknown>>
  }> = {},
) {
  return {
    conflict_key: CITY_KEY,
    entity_type: 'CITY',
    reason: 'SAME_COUNTRY_NORMALIZED_NAME',
    entities: [
      {
        entity_type: 'CITY',
        id: 901,
        name: 'Testowo',
        country_code: 'PL',
        city_name: null,
        location_precision: null,
        status: null,
        source_key: 'GEONAMES',
        facility_type: null,
        route_type: null,
        distance_m: 1200.5,
      },
      {
        entity_type: 'CITY',
        id: 902,
        name: 'Testowo',
        country_code: 'PL',
        city_name: null,
        location_precision: null,
        status: null,
        source_key: 'OSM',
        facility_type: null,
        route_type: null,
        distance_m: 1200.5,
      },
    ],
    ...overrides,
  }
}

const FACILITY_CANDIDATE = makeCandidate({
  conflict_key: FACILITY_KEY,
  entity_type: 'FACILITY',
  reason: 'SAME_COUNTRY_NORMALIZED_NAME_AND_CITY',
  entities: [
    {
      entity_type: 'FACILITY',
      id: 910,
      name: 'Test Data Center A',
      country_code: 'PL',
      city_name: 'Testowo',
      location_precision: 'EXACT_PUBLIC',
      status: 'ACTIVE',
      source_key: 'PEERINGDB',
      facility_type: 'DATACENTER',
      route_type: null,
      distance_m: null,
    },
    {
      entity_type: 'FACILITY',
      id: 911,
      name: 'Test Data Center A',
      country_code: 'PL',
      city_name: 'Testowo',
      location_precision: 'CITY',
      status: 'ACTIVE',
      source_key: 'OSM',
      facility_type: 'DATACENTER',
      route_type: null,
      distance_m: 42.5,
    },
  ],
})

const ROUTE_CANDIDATE = makeCandidate({
  conflict_key: ROUTE_KEY,
  entity_type: 'ROUTE',
  reason: 'SAME_NORMALIZED_NAME_AND_TYPE',
  entities: [
    {
      entity_type: 'ROUTE',
      id: 920,
      name: 'TEST-CABLE-1',
      country_code: null,
      city_name: null,
      location_precision: null,
      status: 'ACTIVE',
      source_key: 'OSM',
      facility_type: null,
      route_type: 'SUBMARINE_CABLE',
      distance_m: null,
    },
    {
      entity_type: 'ROUTE',
      id: 921,
      name: 'TEST-CABLE-1',
      country_code: null,
      city_name: null,
      location_precision: null,
      status: 'UNDER_CONSTRUCTION',
      source_key: 'EMODNET_HA',
      facility_type: null,
      route_type: 'SUBMARINE_CABLE',
      distance_m: null,
    },
  ],
})

function makeRule(
  overrides: Partial<NetworkCurationRule> = {},
): NetworkCurationRule {
  return {
    id: 1,
    action: 'SUPPRESS',
    entity_type: 'FACILITY',
    entity_id: 910,
    target_id: null,
    conflict_key: null,
    reason: 'Duplikat obiektu (dane syntetyczne)',
    actor_user_id: '00000000-0000-4000-8000-000000000001',
    active: true,
    created_at: '2026-12-10T10:00:00Z',
    updated_at: '2026-12-10T10:00:00Z',
    ...overrides,
  }
}

function makeOverview(
  overrides: Partial<NetworkAdminOverview> = {},
): NetworkAdminOverview {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    sources: [
      makeSource(),
      makeSource({
        key: 'OSM',
        name: 'OpenStreetMap',
        license: 'ODbL',
        attribution: '© OpenStreetMap contributors',
        terms_url: 'https://www.openstreetmap.org/copyright',
        freshness_status: 'STALE',
        last_success_at: '2026-11-01T03:00:00Z',
        age_seconds: 3_718_800,
        record_count: 800,
      }),
      makeSource({
        key: 'OPEN_FIBRE_DATA',
        name: 'Open Fibre Data Standard',
        license: null,
        attribution: null,
        terms_url: 'https://example.test/open-fibre-terms',
        enabled: false,
        license_status: 'pending',
        consent_required: true,
        freshness_status: 'UNKNOWN',
        last_success_at: null,
        stale_after_secs: null,
        age_seconds: null,
        record_count: 0,
        data_available: false,
        notes: 'Wymagana pisemna zgoda — brak danych.',
      }),
    ],
    import_runs_recent: [makeRun()],
    conflicts_count: 3,
    rules_count: 1,
    ...overrides,
  }
}

const requests: {
  overview: URL[]
  imports: URL[]
  conflicts: URL[]
  rules: URL[]
  curationPosts: Array<Record<string, unknown>>
  curationDeletes: string[]
  exports: Array<{ url: URL; headers: Headers }>
} = {
  overview: [],
  imports: [],
  conflicts: [],
  rules: [],
  curationPosts: [],
  curationDeletes: [],
  exports: [],
}

interface FixtureState {
  overview?: NetworkAdminOverview
  runs?: NetworkImportRunSummary[]
  conflicts?: ReturnType<typeof makeCandidate>[]
  rules?: NetworkCurationRule[]
}

function installHandlers(state: FixtureState = {}) {
  const overview = state.overview ?? makeOverview()
  const runs = state.runs ?? [
    makeRun(),
    makeRun({
      id: 102,
      source_key: 'PEERINGDB',
      dataset_name: 'peeringdb.dump',
      dataset_version: '2026-12-14',
      file_sha256: 'b'.repeat(64),
      record_counts: { facilities: 1, ixps: 1 },
      status: 'SUCCEEDED',
    }),
    makeRun({
      id: 103,
      source_key: 'OSM',
      dataset_name: 'osm-fiber',
      dataset_version: '2026-12-13',
      file_sha256: 'c'.repeat(64),
      record_counts: { routes: 12 },
      status: 'FAILED',
      error: 'upstream timeout after 30s (sanitized token=***)',
    }),
  ]
  let conflicts = state.conflicts ?? [
    makeCandidate(),
    FACILITY_CANDIDATE,
    ROUTE_CANDIDATE,
  ]
  let rules = state.rules ?? [makeRule()]

  server.use(
    http.get('/api/admin/network/overview', ({ request }) => {
      requests.overview.push(new URL(request.url))
      return HttpResponse.json({
        ...overview,
        conflicts_count: conflicts.length,
        rules_count: rules.filter((rule) => rule.active).length,
      })
    }),
    http.get('/api/admin/network/import-runs', ({ request }) => {
      const url = new URL(request.url)
      requests.imports.push(url)
      const source = url.searchParams.get('source')?.toUpperCase()
      const status = url.searchParams.get('status')?.toUpperCase()
      const limit = Number(url.searchParams.get('limit') ?? 50)
      const offset = Number(url.searchParams.get('offset') ?? 0)
      const filtered = runs.filter(
        (run) =>
          (!source || run.source_key === source) &&
          (!status || run.status === status),
      )
      return HttpResponse.json({
        items: filtered.slice(offset, offset + limit),
        total: filtered.length,
        limit,
        offset,
      })
    }),
    http.get('/api/admin/network/conflicts', () => {
      requests.conflicts.push(new URL('http://localhost/api/admin/network/conflicts'))
      return HttpResponse.json(conflicts)
    }),
    http.get('/api/admin/network/rules', () => {
      requests.rules.push(new URL('http://localhost/api/admin/network/rules'))
      return HttpResponse.json(rules.filter((rule) => rule.active))
    }),
    http.post('/api/admin/network/curation', async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>
      requests.curationPosts.push(body)
      const action = String(body.action)
      if (action === 'DISMISS_CONFLICT') {
        conflicts = conflicts.filter(
          (candidate) => candidate.conflict_key !== body.conflict_key,
        )
      } else if (action === 'SUPPRESS' || action === 'MERGE') {
        conflicts = conflicts.filter(
          (candidate) =>
            !candidate.entities.some(
              (entity) =>
                entity.entity_type === body.entity_type &&
                entity.id === body.entity_id,
            ),
        )
      }
      const created = makeRule({
        id: Math.max(0, ...rules.map((rule) => rule.id)) + 1,
        action,
        entity_type: String(body.entity_type),
        entity_id:
          typeof body.entity_id === 'number' ? body.entity_id : null,
        target_id:
          typeof body.target_id === 'number' ? body.target_id : null,
        conflict_key:
          typeof body.conflict_key === 'string' ? body.conflict_key : null,
        reason: String(body.reason),
      })
      rules = [created, ...rules]
      return HttpResponse.json(created, { status: 201 })
    }),
    http.delete('/api/admin/network/curation/:id', ({ params }) => {
      const id = String(params.id)
      requests.curationDeletes.push(id)
      const rule = rules.find((item) => String(item.id) === id && item.active)
      if (!rule) {
        return HttpResponse.json(
          { error: { code: 'not_found', message: 'curation rule not found' } },
          { status: 404 },
        )
      }
      const deactivated = {
        ...rule,
        active: false,
        updated_at: '2026-12-14T12:00:00Z',
      }
      rules = rules.map((item) => (item.id === rule.id ? deactivated : item))
      return HttpResponse.json(deactivated)
    }),
    http.get('/api/admin/network/export', ({ request }) => {
      const url = new URL(request.url)
      requests.exports.push({ url, headers: request.headers })
      const dataset = url.searchParams.get('dataset')
      const format = url.searchParams.get('format')
      if (dataset === 'coverage' && format === 'csv') {
        return HttpResponse.json(
          {
            error: {
              code: 'export_too_large',
              message: 'export exceeds 100000 rows',
            },
          },
          { status: 400 },
        )
      }
      const extension = format === 'geojson' ? 'geojson' : 'csv'
      const contentType =
        format === 'geojson' ? 'application/geo+json' : 'text/csv; charset=utf-8'
      if (dataset === 'operators') {
        return new HttpResponse('id,name\n', {
          status: 200,
          headers: { 'Content-Type': contentType },
        })
      }
      return new HttpResponse(format === 'geojson' ? '{"type":"FeatureCollection","features":[]}' : 'id,name\n1,Test\n', {
        status: 200,
        headers: {
          'Content-Type': contentType,
          'Content-Disposition': `attachment; filename="rf-network-${dataset}-20261214.${extension}"`,
        },
      })
    }),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
  requests.overview.length = 0
  requests.imports.length = 0
  requests.conflicts.length = 0
  requests.rules.length = 0
  requests.curationPosts.length = 0
  requests.curationDeletes.length = 0
  requests.exports.length = 0
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:network-export'),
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
})

function renderPage(route = '/admin/network') {
  return renderWithProviders(<NetworkAdminPage />, { route })
}

describe('NetworkAdminPage sources and freshness', () => {
  it('renders the five tabs, overview freshness rows, badges, progress and terms links without raw data', async () => {
    installHandlers({
      overview: makeOverview({
        sources: [
          ...makeOverview().sources,
          makeSource({
            key: 'SECRET_SOURCE',
            name: 'Secret source',
            notes: 'notatka bezpieczna',
          }),
        ],
      }),
    })

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Dane sieci' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()
    for (const tab of [
      'Źródła i świeżość',
      'Importy',
      'Konflikty',
      'Reguły',
      'Eksport',
    ]) {
      expect(screen.getByRole('tab', { name: tab })).toBeInTheDocument()
    }
    await waitFor(() => {
      expect(
        screen.getByTestId('network-source-health-GEONAMES'),
      ).toBeInTheDocument()
    })

    const fresh = screen.getByTestId('network-source-health-GEONAMES')
    expect(within(fresh).getByText('Świeże')).toBeInTheDocument()
    expect(within(fresh).getByText('Włączone')).toBeInTheDocument()
    expect(within(fresh).getByText('Infrastruktura sieciowa')).toBeInTheDocument()
    expect(within(fresh).getByText(/odświeżanie: Tygodniowa/)).toBeInTheDocument()
    expect(within(fresh).getByText(/CC BY 4\.0/)).toBeInTheDocument()
    expect(within(fresh).getByText(/© GeoNames/)).toBeInTheDocument()
    expect(fresh).not.toHaveTextContent('NETWORK_INFRA')
    expect(fresh).not.toHaveTextContent('WEEKLY')
    expect(
      within(fresh).getByRole('link', { name: 'Warunki użycia: GeoNames' }),
    ).toHaveAttribute('href', 'https://www.geonames.org/')
    expect(
      within(fresh).getByRole('progressbar', { name: 'Świeżość GeoNames' }),
    ).toHaveAttribute('aria-valuenow', '95')

    const stale = screen.getByTestId('network-source-health-OSM')
    expect(within(stale).getByText('Nieaktualne')).toBeInTheDocument()
    expect(
      within(stale).getByRole('progressbar', { name: 'Świeżość OpenStreetMap' }),
    ).toHaveAttribute('aria-valuenow', '0')

    const unknown = screen.getByTestId('network-source-health-OPEN_FIBRE_DATA')
    expect(within(unknown).getByText('Nieznane')).toBeInTheDocument()
    expect(within(unknown).getByText('Wyłączone')).toBeInTheDocument()
    expect(within(unknown).getByText('Wymagana zgoda')).toBeInTheDocument()
    expect(within(unknown).getByText('Brak danych')).toBeInTheDocument()
    expect(within(unknown).getByText('Wymagana pisemna zgoda — brak danych.')).toBeInTheDocument()

    expect(screen.getByTestId('network-admin-conflicts-count')).toHaveTextContent('3')
    expect(screen.getByTestId('network-admin-rules-count')).toHaveTextContent('1')
  })

  it('localizes unknown source categories, freshness and license status safely', async () => {
    installHandlers({
      overview: makeOverview({
        sources: [
          makeSource({
            key: 'MYSTERY_SOURCE',
            name: 'Mystery source',
            category: 'MYSTERY_CATEGORY',
            data_freshness: 'MYSTERY_FRESHNESS',
            freshness_status:
              'MYSTERY_STATUS' as unknown as NetworkSourceHealth['freshness_status'],
            license_status: 'mystery-license',
          }),
        ],
      }),
    })
    renderPage()

    const row = await screen.findByTestId(
      'network-source-health-MYSTERY_SOURCE',
    )
    expect(row).toHaveTextContent('Nieznana wartość')
    expect(within(row).getByText('Nieznany')).toBeInTheDocument()
    expect(row).toHaveTextContent('Licencja: Nieznana')
    expect(row).toHaveTextContent(/odświeżanie: Nieznana wartość/)
    expect(row).not.toHaveTextContent('MYSTERY_CATEGORY')
    expect(row).not.toHaveTextContent('MYSTERY_FRESHNESS')
    expect(row).not.toHaveTextContent('MYSTERY_STATUS')
    expect(row).not.toHaveTextContent('mystery-license')
  })

  it('shows a Polish error and retries the overview request', async () => {
    let calls = 0
    installHandlers()
    // installHandlers replaces handlers; install the flaky overview after it.
    server.use(
      http.get('/api/admin/network/overview', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw overview failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeOverview())
      }),
    )
    const user = userEvent.setup()
    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('raw overview failure')
    await user.click(within(alert).getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(await screen.findByTestId('network-source-health-GEONAMES')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('never renders raw source payloads or contact fields', async () => {
    installHandlers()
    server.use(
      http.get('/api/admin/network/overview', () =>
        HttpResponse.json({
          ...makeOverview(),
          raw: { email: 'secret@example.test', contact_phone: '+48 500 000 000' },
          email: 'secret@example.test',
          notes: 'raw-secret-note',
        }),
      ),
    )
    renderPage()

    expect(
      await screen.findByTestId('network-source-health-GEONAMES'),
    ).toBeInTheDocument()
    const text = document.body.textContent ?? ''
    expect(text).not.toContain('secret@example.test')
    expect(text).not.toContain('raw-secret-note')
    expect(text).not.toContain('contact_phone')
    expect(text).not.toContain('+48 500 000 000')
  })
})

describe('NetworkAdminPage imports', () => {
  it('lists runs, filters by source and status, resets filters and paginates', async () => {
    const manyRuns = Array.from({ length: 55 }, (_, index) =>
      makeRun({
        id: 200 - index,
        source_key: index === 0 ? 'PEERINGDB' : 'OSM',
        status: index === 0 ? 'FAILED' : 'SUCCEEDED',
        error: index === 0 ? 'upstream timeout (sanitized)' : undefined,
        file_sha256: index === 0 ? 'a'.repeat(64) : null,
      }),
    )
    installHandlers({ runs: manyRuns })
    renderPage('/admin/network?tab=imports')

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Historia importów' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Strona 1 z 2')).toBeInTheDocument()
    expect(screen.getByTestId('network-import-run-200')).toHaveTextContent(
      'PEERINGDB',
    )
    expect(screen.getByTestId('network-import-run-200')).toHaveTextContent(
      'Nieudany',
    )
    expect(screen.getByTestId('network-import-run-200')).toHaveTextContent(
      'upstream timeout (sanitized)',
    )
    expect(screen.getByTestId('network-import-run-200')).toHaveTextContent(
      'aaaaaaaaaaaa…',
    )
    const firstRun = screen.getByTestId('network-import-run-200')
    expect(firstRun).toHaveTextContent('Import danych')
    expect(firstRun).toHaveTextContent('Trasy: 3')
    expect(firstRun).toHaveTextContent('Punkty lądowania: 3')
    expect(firstRun).not.toHaveTextContent('INGEST')
    expect(firstRun).not.toHaveTextContent('routes:')
    expect(firstRun).not.toHaveTextContent('landings:')

    const user = userEvent.setup()
    await user.type(screen.getByLabelText('Źródło'), ' peeringdb ')
    await user.click(screen.getByRole('combobox', { name: 'Status' }))
    await user.click(await screen.findByRole('option', { name: 'Nieudany' }))
    await user.click(screen.getByRole('button', { name: 'Filtruj' }))

    await waitFor(() => {
      const last = requests.imports.at(-1)
      expect(last?.searchParams.get('source')).toBe('PEERINGDB')
      expect(last?.searchParams.get('status')).toBe('FAILED')
      expect(last?.searchParams.get('limit')).toBe('50')
      expect(last?.searchParams.get('offset')).toBe('0')
    })
    await waitFor(() => {
      expect(screen.getAllByTestId(/network-import-run-/)).toHaveLength(1)
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      expect(screen.getByText('Strona 1 z 2')).toBeInTheDocument()
    })
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      const last = requests.imports.at(-1)
      expect(last?.searchParams.get('offset')).toBe('50')
    })
    await waitFor(() => {
      expect(screen.getByText('Strona 2 z 2')).toBeInTheDocument()
    })
  })

  it('maps unknown import kind, status and record count keys to Polish fallbacks', async () => {
    installHandlers({
      runs: [
        makeRun({
          id: 900,
          import_kind: 'MYSTERY_KIND',
          status: 'MYSTERY_STATUS',
          record_counts: {
            mystery_key: { secret: 'raw-json-value' },
            accepted: 42,
          },
        }),
      ],
    })
    renderPage('/admin/network?tab=imports')

    const row = await screen.findByTestId('network-import-run-900')
    expect(row).toHaveTextContent('Nieznany import')
    expect(row).toHaveTextContent('Nieznany status')
    expect(row).toHaveTextContent('Nieznany wskaźnik')
    expect(row).toHaveTextContent('Zaakceptowane: 42')
    expect(row).not.toHaveTextContent('MYSTERY_KIND')
    expect(row).not.toHaveTextContent('MYSTERY_STATUS')
    expect(row).not.toHaveTextContent('mystery_key')
    expect(row).not.toHaveTextContent('raw-json-value')
  })

  it('shows an empty state when no import runs match', async () => {
    installHandlers({ runs: [] })
    renderPage('/admin/network?tab=imports')

    expect(
      await screen.findByText('Brak przebiegów importu'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
  })
})

describe('NetworkAdminPage conflicts and curation actions', () => {
  it('posts DISMISS_CONFLICT, updates the list and shows success', async () => {
    installHandlers()
    renderPage('/admin/network?tab=conflicts')

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Konflikty danych' }),
    ).toBeInTheDocument()
    const candidates = await screen.findAllByTestId('conflict-candidate')
    expect(candidates).toHaveLength(3)
    const city = candidates.find((node) => node.dataset.conflictKey === CITY_KEY)
    expect(city).toBeDefined()
    expect(within(city!).getByText('Miasto')).toBeInTheDocument()
    expect(
      within(city!).getByText('Ta sama nazwa po normalizacji w kraju'),
    ).toBeInTheDocument()
    expect(within(city!).getAllByText('Testowo').length).toBeGreaterThan(0)
    expect(city).not.toHaveTextContent('CITY')
    expect(city).not.toHaveTextContent('SAME_COUNTRY_NORMALIZED_NAME')

    const facility = candidates.find(
      (node) => node.dataset.conflictKey === FACILITY_KEY,
    )
    expect(facility).toBeDefined()
    expect(facility).toHaveTextContent('Obiekt')
    expect(facility).toHaveTextContent('Precyzja: Dokładna publiczna')
    expect(facility).toHaveTextContent('Status: Aktywne')
    expect(facility).toHaveTextContent('Typ: Centrum danych')
    expect(facility).not.toHaveTextContent('FACILITY')
    expect(facility).not.toHaveTextContent('EXACT_PUBLIC')
    expect(facility).not.toHaveTextContent('ACTIVE')
    expect(facility).not.toHaveTextContent('DATACENTER')
    expect(facility).not.toHaveTextContent('SAME_COUNTRY_NORMALIZED_NAME_AND_CITY')

    const route = candidates.find(
      (node) => node.dataset.conflictKey === ROUTE_KEY,
    )
    expect(route).toBeDefined()
    expect(route).toHaveTextContent('Trasa')
    expect(route).toHaveTextContent('Kabel podmorski')
    expect(route).toHaveTextContent('Status: W budowie')
    expect(route).not.toHaveTextContent('ROUTE')
    expect(route).not.toHaveTextContent('SUBMARINE_CABLE')
    expect(route).not.toHaveTextContent('UNDER_CONSTRUCTION')
    expect(route).not.toHaveTextContent('SAME_NORMALIZED_NAME_AND_TYPE')

    const user = userEvent.setup()
    await user.click(within(city!).getByRole('button', { name: 'Odrzuć' }))
    const dialog = await screen.findByRole('dialog', { name: 'Odrzuć konflikt' })
    expect(dialog).toHaveTextContent('Miasto')
    expect(dialog).toHaveTextContent(
      'Ta sama nazwa po normalizacji w kraju',
    )
    expect(dialog).not.toHaveTextContent('SAME_COUNTRY_NORMALIZED_NAME')
    const submit = within(dialog).getByRole('button', { name: 'Zapisz regułę' })
    expect(submit).toBeDisabled()
    const reason = within(dialog).getByLabelText('Powód')
    await user.type(reason, '   ')
    expect(await within(dialog).findByText('Powód musi mieć od 1 do 500 znaków.')).toBeInTheDocument()
    expect(submit).toBeDisabled()

    await user.clear(reason)
    await user.type(reason, 'Ten sam podmiot w dwóch źródłach')
    expect(submit).toBeEnabled()
    await user.click(submit)

    await waitFor(() => {
      expect(requests.curationPosts).toHaveLength(1)
    })
    expect(requests.curationPosts[0]).toEqual({
      action: 'DISMISS_CONFLICT',
      entity_type: 'CITY',
      conflict_key: CITY_KEY,
      reason: 'Ten sam podmiot w dwóch źródłach',
    })
    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith('Zapisano regułę korekty.')
    })
    await waitFor(() => {
      const remaining = screen.getAllByTestId('conflict-candidate')
      expect(remaining).toHaveLength(2)
      expect(
        remaining.some((node) => node.dataset.conflictKey === CITY_KEY),
      ).toBe(false)
    })
  })

  it('counts reason length in Unicode code points for astral characters', async () => {
    installHandlers()
    renderPage('/admin/network?tab=conflicts')
    const user = userEvent.setup()
    const city = (await screen.findAllByTestId('conflict-candidate')).find(
      (node) => node.dataset.conflictKey === CITY_KEY,
    )
    await user.click(within(city!).getByRole('button', { name: 'Odrzuć' }))
    const dialog = await screen.findByRole('dialog', { name: 'Odrzuć konflikt' })
    const submit = within(dialog).getByRole('button', { name: 'Zapisz regułę' })
    const reason = within(dialog).getByLabelText('Powód')

    fireEvent.change(reason, { target: { value: '😀'.repeat(300) } })
    expect(
      await within(dialog).findByText('300/500 znaków'),
    ).toBeInTheDocument()
    expect(submit).toBeEnabled()

    fireEvent.change(reason, { target: { value: '😀'.repeat(501) } })
    expect(
      await within(dialog).findByText('501/500 znaków'),
    ).toBeInTheDocument()
    expect(submit).toBeDisabled()
  })

  it('posts MERGE with selected source and target and no confirmation checkbox', async () => {
    installHandlers()
    renderPage('/admin/network?tab=conflicts')
    const user = userEvent.setup()
    const routeCandidate = (await screen.findAllByTestId('conflict-candidate')).find(
      (node) => node.dataset.conflictKey === ROUTE_KEY,
    )
    expect(routeCandidate).toBeDefined()
    await user.click(
      within(routeCandidate!).getByRole('button', { name: 'Scal' }),
    )
    const dialog = await screen.findByRole('dialog', { name: 'Scal duplikaty' })
    expect(
      within(dialog).queryByText(/wrażliwej infrastruktury krytycznej/i),
    ).not.toBeInTheDocument()

    await user.click(within(dialog).getByRole('combobox', { name: 'Encja docelowa' }))
    await user.click(
      await screen.findByRole('option', {
        name: ['TEST-CABLE-1 (#', '921, EMODNET_HA)'].join(''),
      }),
    )
    await user.type(within(dialog).getByLabelText('Powód'), 'Łączenie tras')
    await user.click(within(dialog).getByRole('button', { name: 'Zapisz regułę' }))

    await waitFor(() => expect(requests.curationPosts).toHaveLength(1))
    expect(requests.curationPosts[0]).toEqual({
      action: 'MERGE',
      entity_type: 'ROUTE',
      entity_id: 920,
      target_id: 921,
      reason: 'Łączenie tras',
    })
  })

  it('requires critical-infrastructure confirmation for SUPPRESS and posts the selected entity', async () => {
    installHandlers()
    renderPage('/admin/network?tab=conflicts')
    const user = userEvent.setup()
    const city = (await screen.findAllByTestId('conflict-candidate')).find(
      (node) => node.dataset.conflictKey === CITY_KEY,
    )
    await user.click(within(city!).getByRole('button', { name: 'Ukryj' }))
    const dialog = await screen.findByRole('dialog', { name: 'Ukryj encję' })
    expect(
      within(dialog).getByTestId('curation-sensitivity-warning'),
    ).toHaveTextContent('krytycznej')
    await user.type(within(dialog).getByLabelText('Powód'), 'Duplikat encji')
    const submit = within(dialog).getByRole('button', { name: 'Zapisz regułę' })
    expect(submit).toBeDisabled()
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: /Potwierdzam decyzję dla wrażliwej infrastruktury krytycznej/i,
      }),
    )
    expect(submit).toBeEnabled()
    await user.click(submit)
    await waitFor(() => expect(requests.curationPosts).toHaveLength(1))
    expect(requests.curationPosts[0]).toEqual({
      action: 'SUPPRESS',
      entity_type: 'CITY',
      entity_id: 901,
      reason: 'Duplikat encji',
    })
  })

  it('requires critical-infrastructure confirmation for APPROXIMATE and posts the selected entity', async () => {
    installHandlers()
    renderPage('/admin/network?tab=conflicts')
    const user = userEvent.setup()
    const facility = (await screen.findAllByTestId('conflict-candidate')).find(
      (node) => node.dataset.conflictKey === FACILITY_KEY,
    )
    await user.click(within(facility!).getByRole('button', { name: 'Przybliż' }))
    const dialog = await screen.findByRole('dialog', { name: 'Przybliż lokalizację' })
    expect(
      within(dialog).getByTestId('curation-sensitivity-warning'),
    ).toHaveTextContent('krytycznej')
    await user.type(within(dialog).getByLabelText('Powód'), 'Ukrycie dokładnej lokalizacji')
    const submit = within(dialog).getByRole('button', { name: 'Zapisz regułę' })
    expect(submit).toBeDisabled()
    await user.click(
      within(dialog).getByRole('checkbox', {
        name: /Potwierdzam decyzję dla wrażliwej infrastruktury krytycznej/i,
      }),
    )
    await user.click(submit)
    await waitFor(() => expect(requests.curationPosts).toHaveLength(1))
    expect(requests.curationPosts[0]).toEqual({
      action: 'APPROXIMATE',
      entity_type: 'FACILITY',
      entity_id: 910,
      reason: 'Ukrycie dokładnej lokalizacji',
    })
  })

  it('keeps the dialog open and shows Polish errors for 409 and 403 responses', async () => {
    installHandlers()
    let attempt = 0
    server.use(
      http.post('/api/admin/network/curation', async ({ request }) => {
        attempt += 1
        requests.curationPosts.push(
          (await request.json()) as Record<string, unknown>,
        )
        if (attempt === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'conflict',
                message: 'an active curation rule already exists',
              },
            },
            { status: 409 },
          )
        }
        return HttpResponse.json(
          { error: { code: 'forbidden', message: 'admin required' } },
          { status: 403 },
        )
      }),
    )
    renderPage('/admin/network?tab=conflicts')
    const user = userEvent.setup()
    const city = (await screen.findAllByTestId('conflict-candidate')).find(
      (node) => node.dataset.conflictKey === CITY_KEY,
    )
    await user.click(within(city!).getByRole('button', { name: 'Odrzuć' }))
    const dialog = await screen.findByRole('dialog', { name: 'Odrzuć konflikt' })
    await user.type(within(dialog).getByLabelText('Powód'), 'Próba')
    const submit = within(dialog).getByRole('button', { name: 'Zapisz regułę' })
    await user.click(submit)
    await waitFor(() => {
      expect(within(dialog).getByRole('alert')).toHaveTextContent(
        'Operacja nie może zostać wykonana z powodu konfliktu danych.',
      )
    })
    expect(dialog).not.toHaveTextContent('an active curation rule already exists')
    expect(toast.error).toHaveBeenCalled()

    await user.click(submit)
    await waitFor(() => {
      expect(within(dialog).getByRole('alert')).toHaveTextContent(
        'Brak uprawnień do wykonania tej operacji.',
      )
    })
    expect(dialog).toBeInTheDocument()
  })
})

describe('NetworkAdminPage curation rules', () => {
  it('lists active rules, confirms deactivation with loading state, and removes the rule', async () => {
    installHandlers()
    renderPage('/admin/network?tab=rules')

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Aktywne reguły korekty' }),
    ).toBeInTheDocument()
    const row = await screen.findByTestId('network-rule-1')
    expect(within(row).getByText('Ukryj')).toBeInTheDocument()
    expect(within(row).getByText('Obiekt')).toBeInTheDocument()
    expect(within(row).getByText('910')).toBeInTheDocument()
    expect(within(row).getByText('Duplikat obiektu (dane syntetyczne)')).toBeInTheDocument()
    expect(
      within(row).getByText('Administrator (00000000…)'),
    ).toBeInTheDocument()
    expect(row).not.toHaveTextContent('SUPPRESS')
    expect(row).not.toHaveTextContent('FACILITY')
    expect(row).not.toHaveTextContent('0000-0000-4000-8000-000000000001')

    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    // After delete succeeds, refetch active rules as empty.
    let deleted = false
    server.use(
      http.get('/api/admin/network/rules', () => {
        requests.rules.push(new URL('http://localhost/api/admin/network/rules'))
        return HttpResponse.json(deleted ? [] : [makeRule()])
      }),
      http.delete('/api/admin/network/curation/:id', async ({ params }) => {
        await pending
        deleted = true
        requests.curationDeletes.push(String(params.id))
        return HttpResponse.json({ ...makeRule(), active: false })
      }),
    )

    const user = userEvent.setup()
    await user.click(within(row).getByRole('button', { name: 'Dezaktywuj' }))
    const confirm = await screen.findByRole('alertdialog', {
      name: 'Dezaktywować regułę?',
    })
    expect(confirm).toHaveTextContent('Ukryj')
    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))
    expect(requests.curationDeletes).toHaveLength(0)

    await user.click(within(row).getByRole('button', { name: 'Dezaktywuj' }))
    const second = await screen.findByRole('alertdialog', {
      name: 'Dezaktywować regułę?',
    })
    const action = within(second).getByRole('button', { name: 'Dezaktywuj' })
    await user.click(action)
    expect(action).toBeDisabled()
    expect(action).toHaveAttribute('aria-busy', 'true')
    await act(async () => {
      release()
    })
    await waitFor(() => {
      expect(requests.curationDeletes).toEqual(['1'])
    })
    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith('Dezaktywowano regułę korekty.')
    })
    await waitFor(() => {
      expect(screen.queryByTestId('network-rule-1')).not.toBeInTheDocument()
    })
    expect(await screen.findByText('Brak aktywnych reguł korekty')).toBeInTheDocument()
  })

  it('shows an empty state when there are no active rules', async () => {
    installHandlers({ rules: [] })
    renderPage('/admin/network?tab=rules')
    expect(await screen.findByText('Brak aktywnych reguł korekty')).toBeInTheDocument()
    expect(screen.queryByTestId('network-rule-row')).not.toBeInTheDocument()
  })
})

describe('NetworkAdminPage export', () => {
  it('validates filters and downloads with the selected dataset/format and filters', async () => {
    installHandlers()
    renderPage('/admin/network?tab=export')
    const user = userEvent.setup()

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Eksport danych sieciowych' }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('network-export-policy')).toHaveTextContent(
      /krytycznej/i,
    )
    expect(screen.getByTestId('network-export-policy')).toHaveTextContent(/PII/)
    expect(screen.getByTestId('network-export-policy')).toHaveTextContent(/licencj/i)

    await user.type(screen.getByLabelText('Kraj (opcjonalnie, ISO2)'), 'P')
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    expect(
      await screen.findByText('Kraj musi mieć kod ISO2 (2 litery).'),
    ).toBeInTheDocument()
    expect(requests.exports).toHaveLength(0)

    await user.clear(screen.getByLabelText('Kraj (opcjonalnie, ISO2)'))
    await user.type(screen.getByLabelText('Źródło (opcjonalnie)'), 'bad source!')
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    expect(
      await screen.findByText(
        'Źródło może zawierać maks. 64 znaki: litery, cyfry, _ lub -.',
      ),
    ).toBeInTheDocument()
    expect(requests.exports).toHaveLength(0)

    await user.clear(screen.getByLabelText('Źródło (opcjonalnie)'))
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    await waitFor(() => expect(requests.exports).toHaveLength(1))
    expect(requests.exports[0].url.pathname).toBe('/api/admin/network/export')
    expect(requests.exports[0].url.searchParams.get('dataset')).toBe('routes')
    expect(requests.exports[0].url.searchParams.get('format')).toBe('csv')
    expect(requests.exports[0].url.searchParams.has('source')).toBe(false)
    expect(requests.exports[0].url.searchParams.has('country')).toBe(false)
    expect(requests.exports[0].headers.get('accept')).toBe('text/csv')
    expect(URL.createObjectURL).toHaveBeenCalled()
    expect(toast.success).toHaveBeenCalledWith(
      'Pobrano plik rf-network-routes-20261214.csv.',
    )
    expect(screen.getByTestId('network-export-status')).toHaveTextContent(
      'rf-network-routes-20261214.csv',
    )

    await user.click(screen.getByRole('combobox', { name: 'Zbiór danych' }))
    await user.click(await screen.findByRole('option', { name: 'Obiekty' }))
    await user.click(screen.getByRole('combobox', { name: 'Format' }))
    await user.click(await screen.findByRole('option', { name: 'GeoJSON' }))
    await user.type(screen.getByLabelText('Źródło (opcjonalnie)'), ' peeringdb ')
    await user.type(screen.getByLabelText('Kraj (opcjonalnie, ISO2)'), 'pl')
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    await waitFor(() => expect(requests.exports).toHaveLength(2))
    const second = requests.exports[1]
    expect(second.url.searchParams.get('dataset')).toBe('facilities')
    expect(second.url.searchParams.get('format')).toBe('geojson')
    expect(second.url.searchParams.get('source')).toBe('PEERINGDB')
    expect(second.url.searchParams.get('country')).toBe('PL')
    expect(second.headers.get('accept')).toBe('application/geo+json')
  })

  it('uses the default filename when Content-Disposition is absent and maps export_too_large to Polish', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true })
    vi.setSystemTime(new Date('2026-12-14T12:03:00Z'))
    installHandlers()
    renderPage('/admin/network?tab=export')
    const user = userEvent.setup()

    await user.click(screen.getByRole('combobox', { name: 'Zbiór danych' }))
    await user.click(await screen.findByRole('option', { name: 'Operatorzy' }))
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Pobrano plik rf-network-operators-20261214.csv.',
      )
    })
    expect(screen.getByTestId('network-export-status')).toHaveTextContent(
      'rf-network-operators-20261214.csv',
    )

    await user.click(screen.getByRole('combobox', { name: 'Zbiór danych' }))
    await user.click(await screen.findByRole('option', { name: 'Pokrycie' }))
    await user.click(screen.getByRole('button', { name: 'Pobierz eksport' }))
    await waitFor(() => {
      expect(screen.getByTestId('network-export-status')).toHaveTextContent(
        'Eksport przekracza limit 100 000 wierszy. Zawęź filtry i spróbuj ponownie.',
      )
    })
    expect(screen.getByTestId('network-export-status')).not.toHaveTextContent(
      'export exceeds 100000 rows',
    )
    expect(toast.error).toHaveBeenCalledWith(
      'Eksport przekracza limit 100 000 wierszy. Zawęź filtry i spróbuj ponownie.',
    )
    expect(defaultNetworkExportFilename('facilities', 'geojson', new Date('2026-12-14T12:00:00Z'))).toBe(
      'rf-network-facilities-20261214.geojson',
    )
  })
})

describe('NetworkAdminPage routing and permissions', () => {
  it('is lazy-routed at /admin/network with title, breadcrumb and admin navigation', async () => {
    installHandlers()
    renderApp({ route: '/admin/network', user: ADMIN })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Dane sieci' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(document.title).toBe('Dane sieci — RF Platform')
    })
    const breadcrumb = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    expect(within(breadcrumb).getByText('Administracja')).toBeInTheDocument()
    expect(within(breadcrumb).getByText('Dane sieci')).toBeInTheDocument()
    const nav = await screen.findByRole('navigation', { name: 'Menu główne' })
    const link = within(nav).getByRole('link', { name: 'Dane sieci' })
    expect(link).toHaveAttribute('href', '/admin/network')
    expect(link).toHaveAttribute('aria-current', 'page')
  })

  it('opens the tab requested by the URL and denies access to regular users without fetching admin data', async () => {
    installHandlers()
    renderApp({ route: '/admin/network?tab=conflicts', user: ADMIN })
    expect(
      await screen.findByRole('tab', { name: 'Konflikty' }),
    ).toHaveAttribute('aria-selected', 'true')

    server.resetHandlers()
    requests.overview.length = 0
    renderApp({ route: '/admin/network', user: USER })
    expect(await screen.findByTestId('access-denied')).toHaveTextContent(
      'Brak dostępu',
    )
    expect(requests.overview).toHaveLength(0)
  })
})
