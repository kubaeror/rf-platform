import { spawn, type ChildProcess } from 'node:child_process'
import { request as httpRequest } from 'node:http'
import { createServer } from 'node:net'
import { resolve } from 'node:path'

import { afterAll, beforeAll, beforeEach, describe, expect, it } from 'vitest'

const FIXTURE_SERVER = resolve(
  process.cwd(),
  'scripts/fixtures/fixture-server.mjs',
)

function getFreePort(): Promise<number> {
  return new Promise((resolvePort, reject) => {
    const server = createServer()
    server.on('error', reject)
    server.listen(0, '127.0.0.1', () => {
      const address = server.address()
      const port =
        typeof address === 'object' && address !== null ? address.port : 0
      server.close((error) => {
        if (error) {
          reject(error)
        } else {
          resolvePort(port)
        }
      })
    })
  })
}

interface FixtureResponse {
  status: number
  headers: Record<string, string | string[] | undefined>
  rawBody: string
  body: unknown
}

interface RequestOptions {
  method?: string
  body?: unknown
  cookie?: string
  csrf?: boolean
}

function fixtureRequest(
  port: number,
  path: string,
  options: RequestOptions = {},
): Promise<FixtureResponse> {
  const method = options.method ?? 'GET'
  return new Promise((resolveRequest, reject) => {
    const payload =
      options.body === undefined ? null : JSON.stringify(options.body)
    const headers: Record<string, string | number> = {
      Accept: 'application/json',
    }
    if (options.cookie) headers.Cookie = options.cookie
    if (options.csrf) headers['X-CSRF-Token'] = 'fixture-csrf'
    if (payload !== null) {
      headers['Content-Type'] = 'application/json'
      headers['Content-Length'] = Buffer.byteLength(payload)
    }
    const request = httpRequest(
      { host: '127.0.0.1', port, method, path, headers },
      (response) => {
        let raw = ''
        response.setEncoding('utf8')
        response.on('data', (chunk) => {
          raw += chunk
        })
        response.on('end', () => {
          const contentType = String(response.headers['content-type'] ?? '')
          let body: unknown = null
          if (contentType.includes('application/json') && raw) {
            body = JSON.parse(raw)
          }
          resolveRequest({
            status: response.statusCode ?? 0,
            headers: response.headers,
            rawBody: raw,
            body,
          })
        })
      },
    )
    request.on('error', reject)
    if (payload !== null) request.write(payload)
    request.end()
  })
}

async function waitForHealth(port: number): Promise<void> {
  let lastError: unknown = null
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fixtureRequest(port, '/health')
      if (response.status === 200) return
    } catch (error) {
      lastError = error
    }
    await new Promise((resolveWait) => setTimeout(resolveWait, 50))
  }
  throw new Error(`fixture server did not start: ${String(lastError)}`)
}

const ADMIN_COOKIE = 'rf_fixture_auth=admin; rf_csrf=fixture-csrf'
const USER_COOKIE = 'rf_fixture_auth=user; rf_csrf=fixture-csrf'

function header(
  response: FixtureResponse,
  name: string,
): string | undefined {
  const value = response.headers[name]
  return Array.isArray(value) ? value.join(', ') : value
}

function collectForbiddenKeys(value: unknown, found: string[] = []): string[] {
  if (Array.isArray(value)) {
    for (const item of value) collectForbiddenKeys(item, found)
    return found
  }
  if (value && typeof value === 'object') {
    for (const [key, nested] of Object.entries(value)) {
      if (
        [
          'raw',
          'raw_payload',
          'email',
          'phone',
          'contact',
          'contact_email',
          'consent_reference',
          'consent_date',
          'secret',
          'api_key',
          'token',
          'password',
        ].includes(key)
      ) {
        found.push(key)
      }
      collectForbiddenKeys(nested, found)
    }
  }
  return found
}

function makeCurationBody(overrides: Record<string, unknown> = {}) {
  return {
    action: 'DISMISS_CONFLICT',
    entity_type: 'CITY',
    conflict_key: 'aa11'.repeat(16),
    reason: 'Testowa korekta (dane syntetyczne)',
    ...overrides,
  }
}

describe('fixture server admin network console endpoints', () => {
  let port = 0
  let child: ChildProcess | null = null

  beforeAll(async () => {
    port = await getFreePort()
    child = spawn(
      process.execPath,
      [FIXTURE_SERVER, '--port', String(port)],
      { stdio: 'ignore' },
    )
    await waitForHealth(port)
  }, 15_000)

  beforeEach(async () => {
    const response = await fixtureRequest(port, '/__fixtures/network-admin/reset', {
      method: 'POST',
    })
    expect(response.status).toBe(204)
  })

  afterAll(async () => {
    if (!child || child.exitCode !== null) return
    const exited = new Promise<void>((resolveExit) => {
      child?.once('exit', () => resolveExit())
    })
    child.kill('SIGTERM')
    await exited
  })

  it('guards every admin network endpoint with 401 anonymous and 403 regular user', async () => {
    for (const path of [
      '/api/admin/network/overview',
      '/api/admin/network/import-runs',
      '/api/admin/network/conflicts',
      '/api/admin/network/rules',
      '/api/admin/network/export?dataset=routes&format=csv',
      '/api/v1/admin/network/overview',
    ]) {
      const anonymous = await fixtureRequest(port, path)
      expect(anonymous.status).toBe(401)
      expect(anonymous.body).toMatchObject({ error: { code: 'unauthorized' } })
      const regular = await fixtureRequest(port, path, {
        cookie: USER_COOKIE,
      })
      expect(regular.status).toBe(403)
      expect(regular.body).toMatchObject({ error: { code: 'forbidden' } })
    }
  })

  it('returns the overview shape with fresh/stale/unknown synthetic sources and safe fields', async () => {
    const response = await fixtureRequest(port, '/api/admin/network/overview', {
      cookie: ADMIN_COOKIE,
    })
    expect(response.status).toBe(200)
    expect(header(response, 'cache-control')).toBe('no-store')
    expect(collectForbiddenKeys(response.body)).toEqual([])
    const overview = response.body as {
      generated_at: string
      sources: Array<Record<string, unknown>>
      import_runs_recent: Array<Record<string, unknown>>
      conflicts_count: number
      rules_count: number
    }
    expect(overview.generated_at).toBe('2026-12-14T12:00:00Z')
    expect(Object.keys(overview).sort()).toEqual([
      'conflicts_count',
      'generated_at',
      'import_runs_recent',
      'rules_count',
      'sources',
    ])
    expect(overview.conflicts_count).toBe(3)
    expect(overview.rules_count).toBe(1)
    expect(new Set(overview.sources.map((source) => source.freshness_status))).toEqual(
      new Set(['FRESH', 'STALE', 'UNKNOWN']),
    )
    for (const source of overview.sources) {
      expect(source).toMatchObject({
        key: expect.any(String),
        name: expect.any(String),
        category: expect.any(String),
        enabled: expect.any(Boolean),
        license_status: expect.any(String),
        consent_required: expect.any(Boolean),
      })
      expect(source).toHaveProperty('record_count')
      expect(source).toHaveProperty('data_available')
      expect(source).toHaveProperty('terms_url')
    }
    expect(overview.import_runs_recent.length).toBeGreaterThan(0)
  })

  it('filters and paginates import runs and rejects invalid query values', async () => {
    const all = await fixtureRequest(port, '/api/admin/network/import-runs', {
      cookie: ADMIN_COOKIE,
    })
    expect(all.status).toBe(200)
    const pageShape = all.body as {
      items: Array<{ id: number; status: string; source_key: string }>
      total: number
      limit: number
      offset: number
    }
    expect(pageShape.total).toBe(4)
    expect(pageShape.limit).toBe(50)
    expect(pageShape.offset).toBe(0)
    expect(collectForbiddenKeys(all.body)).toEqual([])

    const failed = await fixtureRequest(
      port,
      '/api/admin/network/import-runs?status=failed',
      { cookie: ADMIN_COOKIE },
    )
    expect(failed.status).toBe(200)
    const failedBody = failed.body as { items: Array<Record<string, unknown>>; total: number }
    expect(failedBody.total).toBe(1)
    expect(failedBody.items[0]).toMatchObject({
      source_key: 'OSM',
      status: 'FAILED',
    })
    expect(String(failedBody.items[0]?.error)).toContain('sanitized')

    const filteredPage = await fixtureRequest(
      port,
      '/api/admin/network/import-runs?source=osm&limit=1&offset=1',
      { cookie: ADMIN_COOKIE },
    )
    const filteredBody = filteredPage.body as { items: unknown[]; total: number; limit: number; offset: number }
    expect(filteredBody.total).toBe(2)
    expect(filteredBody.items).toHaveLength(1)
    expect(filteredBody.limit).toBe(1)
    expect(filteredBody.offset).toBe(1)

    for (const query of [
      'status=BAD',
      'limit=0',
      'limit=201',
      'offset=-1',
      'source=bad%20source',
    ]) {
      const invalid = await fixtureRequest(
        port,
        `/api/admin/network/import-runs?${query}`,
        { cookie: ADMIN_COOKIE },
      )
      expect(invalid.status).toBe(400)
      expect(invalid.body).toMatchObject({ error: { code: 'bad_request' } })
    }
  })

  it('returns conflict candidates, supports rules v1 alias, and validates curation mutations with CSRF', async () => {
    const conflicts = await fixtureRequest(port, '/api/admin/network/conflicts', {
      cookie: ADMIN_COOKIE,
    })
    expect(conflicts.status).toBe(200)
    const candidates = conflicts.body as Array<{
      conflict_key: string
      entity_type: string
      reason: string
      entities: Array<Record<string, unknown>>
    }>
    expect(candidates.map((candidate) => candidate.entity_type)).toEqual([
      'CITY',
      'FACILITY',
      'ROUTE',
    ])
    expect(candidates.every((candidate) => candidate.entities.length >= 2)).toBe(
      true,
    )
    expect(collectForbiddenKeys(conflicts.body)).toEqual([])

    const rules = await fixtureRequest(port, '/api/admin/network/rules', {
      cookie: ADMIN_COOKIE,
    })
    expect(rules.status).toBe(200)
    expect(rules.body).toHaveLength(1)
    const aliasRules = await fixtureRequest(
      port,
      '/api/v1/admin/network/rules',
      { cookie: ADMIN_COOKIE },
    )
    expect(aliasRules.status).toBe(200)
    expect(aliasRules.body).toEqual(rules.body)

    // Mutations require CSRF.
    const noCsrf = await fixtureRequest(port, '/api/admin/network/curation', {
      method: 'POST',
      cookie: ADMIN_COOKIE,
      body: makeCurationBody(),
    })
    expect(noCsrf.status).toBe(403)

    const invalidReason = await fixtureRequest(
      port,
      '/api/admin/network/curation',
      {
        method: 'POST',
        cookie: ADMIN_COOKIE,
        csrf: true,
        body: makeCurationBody({ reason: '   ' }),
      },
    )
    expect(invalidReason.status).toBe(400)

    const created = await fixtureRequest(port, '/api/admin/network/curation', {
      method: 'POST',
      cookie: ADMIN_COOKIE,
      csrf: true,
      body: makeCurationBody(),
    })
    expect(created.status).toBe(201)
    const rule = created.body as { id: number; action: string; active: boolean }
    expect(rule).toMatchObject({
      action: 'DISMISS_CONFLICT',
      active: true,
    })

    const duplicate = await fixtureRequest(port, '/api/admin/network/curation', {
      method: 'POST',
      cookie: ADMIN_COOKIE,
      csrf: true,
      body: makeCurationBody(),
    })
    expect(duplicate.status).toBe(409)
    expect(duplicate.body).toMatchObject({ error: { code: 'conflict' } })

    // Dismissed conflict disappears and the active rule list grows.
    const afterDismiss = await fixtureRequest(
      port,
      '/api/admin/network/conflicts',
      { cookie: ADMIN_COOKIE },
    )
    expect(afterDismiss.body).toHaveLength(2)
    const rulesAfter = await fixtureRequest(port, '/api/admin/network/rules', {
      cookie: ADMIN_COOKIE,
    })
    expect(rulesAfter.body).toHaveLength(2)
    expect((rulesAfter.body as Array<{ id: number; active: boolean }>)[0]).toMatchObject({
      id: rule.id,
      active: true,
    })

    const overview = await fixtureRequest(
      port,
      '/api/admin/network/overview',
      { cookie: ADMIN_COOKIE },
    )
    expect(overview.body).toMatchObject({ conflicts_count: 2, rules_count: 2 })

    const deleteNoCsrf = await fixtureRequest(
      port,
      `/api/admin/network/curation/${rule.id}`,
      { method: 'DELETE', cookie: ADMIN_COOKIE },
    )
    expect(deleteNoCsrf.status).toBe(403)

    const deactivated = await fixtureRequest(
      port,
      `/api/admin/network/curation/${rule.id}`,
      { method: 'DELETE', cookie: ADMIN_COOKIE, csrf: true },
    )
    expect(deactivated.status).toBe(200)
    expect(deactivated.body).toMatchObject({ id: rule.id, active: false })

    const again = await fixtureRequest(
      port,
      `/api/admin/network/curation/${rule.id}`,
      { method: 'DELETE', cookie: ADMIN_COOKIE, csrf: true },
    )
    expect(again.status).toBe(404)

    const suppress = await fixtureRequest(port, '/api/admin/network/curation', {
      method: 'POST',
      cookie: ADMIN_COOKIE,
      csrf: true,
      body: {
        action: 'SUPPRESS',
        entity_type: 'FACILITY',
        entity_id: 910,
        reason: 'Ukrycie duplikatu',
      },
    })
    expect(suppress.status).toBe(201)
    const afterSuppress = await fixtureRequest(
      port,
      '/api/admin/network/conflicts',
      { cookie: ADMIN_COOKIE },
    )
    expect(
      (afterSuppress.body as Array<{ entity_type: string }>).map(
        (candidate) => candidate.entity_type,
      ),
    ).toEqual(['CITY', 'ROUTE'])
  })

  it('exports CSV and GeoJSON with safe metadata headers, validates parameters, and rejects oversized exports', async () => {
    const csv = await fixtureRequest(
      port,
      '/api/admin/network/export?dataset=routes&format=csv&source=osm&country=pl',
      { cookie: ADMIN_COOKIE },
    )
    expect(csv.status).toBe(200)
    expect(header(csv, 'content-type')).toContain('text/csv')
    expect(header(csv, 'content-disposition')).toBe(
      'attachment; filename="rf-network-routes-20261214.csv"',
    )
    expect(header(csv, 'cache-control')).toBe('no-store')
    expect(header(csv, 'x-rf-network-license')).toBeTruthy()
    expect(header(csv, 'x-rf-network-attribution')).toBeTruthy()
    expect(header(csv, 'x-rf-network-sources')).toBe('OSM')
    expect(header(csv, 'x-rf-network-terms-url')).toBe(
      'https://example.test/network-export-terms',
    )
    expect(csv.rawBody).toContain('dataset,source_key,country_code,name')
    expect(csv.rawBody).toContain('routes,OSM,PL')
    expect(csv.rawBody).not.toContain('GEONAMES')
    expect(csv.rawBody).not.toContain('PEERINGDB')

    const geojson = await fixtureRequest(
      port,
      '/api/admin/network/export?dataset=facilities&format=geojson&country=PL',
      { cookie: ADMIN_COOKIE },
    )
    expect(geojson.status).toBe(200)
    expect(header(geojson, 'content-type')).toBe('application/geo+json')
    expect(header(geojson, 'content-disposition')).toBe(
      'attachment; filename="rf-network-facilities-20261214.geojson"',
    )
    const payload = JSON.parse(geojson.rawBody) as {
      type: string
      metadata: Record<string, unknown>
      features: unknown[]
    }
    expect(payload.type).toBe('FeatureCollection')
    expect(payload.metadata).toMatchObject({
      dataset: 'facilities',
      source_keys: ['GEONAMES', 'OSM', 'PEERINGDB'],
      terms_url: 'https://example.test/network-export-terms',
      counts: {
        rows: 3,
        total: 3,
        by_source: { GEONAMES: 1, OSM: 1, PEERINGDB: 1 },
      },
    })
    expect(payload.features).toHaveLength(3)
    expect(collectForbiddenKeys(payload)).toEqual([])

    const filteredGeo = await fixtureRequest(
      port,
      '/api/admin/network/export?dataset=facilities&format=geojson&source=peeringdb&country=PL',
      { cookie: ADMIN_COOKIE },
    )
    expect(filteredGeo.status).toBe(200)
    expect(header(filteredGeo, 'x-rf-network-sources')).toBe('PEERINGDB')
    const filteredPayload = JSON.parse(filteredGeo.rawBody) as {
      metadata: { source_keys: string[]; counts: { rows: number } }
      features: Array<{ properties: { source_key: string; country_code: string } }>
    }
    expect(filteredPayload.metadata.source_keys).toEqual(['PEERINGDB'])
    expect(filteredPayload.metadata.counts.rows).toBe(1)
    expect(filteredPayload.features).toHaveLength(1)
    expect(filteredPayload.features[0]?.properties).toMatchObject({
      source_key: 'PEERINGDB',
      country_code: 'PL',
    })

    const emptySource = await fixtureRequest(
      port,
      '/api/admin/network/export?dataset=routes&format=csv&source=NO_SUCH_SOURCE',
      { cookie: ADMIN_COOKIE },
    )
    expect(emptySource.status).toBe(200)
    expect(header(emptySource, 'x-rf-network-sources')).toBe('')
    expect(emptySource.rawBody).not.toContain('NO_SUCH_SOURCE')
    expect(emptySource.rawBody.trim()).toBe(
      'dataset,source_key,country_code,name',
    )

    for (const query of [
      'format=csv',
      'dataset=routes',
      'dataset=unknown&format=csv',
      'dataset=routes&format=xml',
      'dataset=routes&format=csv&country=P',
      'dataset=routes&format=csv&source=bad%20source',
    ]) {
      const invalid = await fixtureRequest(
        port,
        `/api/admin/network/export?${query}`,
        { cookie: ADMIN_COOKIE },
      )
      expect(invalid.status).toBe(400)
      expect(invalid.body).toMatchObject({ error: { code: 'bad_request' } })
    }

    const tooLarge = await fixtureRequest(
      port,
      '/api/admin/network/export?dataset=coverage&format=csv&country=FR',
      { cookie: ADMIN_COOKIE },
    )
    expect(tooLarge.status).toBe(400)
    expect(tooLarge.body).toMatchObject({
      error: { code: 'export_too_large' },
    })
  })
})
