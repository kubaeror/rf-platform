import { spawn, type ChildProcess } from 'node:child_process'
import { request as httpRequest } from 'node:http'
import { createServer } from 'node:net'
import { resolve } from 'node:path'

import { afterAll, beforeAll, describe, expect, it } from 'vitest'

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
  body: Record<string, unknown>
}

function fixtureGet(port: number, path: string): Promise<FixtureResponse> {
  return new Promise((resolveRequest, reject) => {
    const request = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method: 'GET',
        path,
        headers: { Accept: 'application/json' },
      },
      (response) => {
        let raw = ''
        response.setEncoding('utf8')
        response.on('data', (chunk) => {
          raw += chunk
        })
        response.on('end', () => {
          resolveRequest({
            status: response.statusCode ?? 0,
            headers: response.headers,
            body: raw ? JSON.parse(raw) : {},
          })
        })
      },
    )
    request.on('error', reject)
    request.end()
  })
}

async function waitForHealth(port: number): Promise<void> {
  let lastError: unknown = null
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fixtureGet(port, '/health')
      if (response.status === 200) {
        return
      }
    } catch (error) {
      lastError = error
    }
    await new Promise((resolveWait) => setTimeout(resolveWait, 50))
  }
  throw new Error(`fixture server did not start: ${String(lastError)}`)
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
          'as_path',
          'peer_ip',
          'next_hop',
          'raw',
          'ip',
          'ipaddr',
          'ipaddr4',
          'ipaddr6',
          'uuid',
          'probe',
          'probe_id',
          'measurement_id',
          'contact',
          'email',
          'phone',
          'notes',
          'consent_reference',
          'consent_date',
        ].includes(key)
      ) {
        found.push(key)
      }
      collectForbiddenKeys(nested, found)
    }
  }
  return found
}

const LOGICAL_NOTICE =
  'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.'

const CLOUDFLARE_RADAR_SAMPLE_NOTE =
  'Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.'
const OONI_ANOMALY_NOTE =
  'Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.'
const PCH_TRAFFIC_UNIT_NOTE =
  'PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.'
const IXP_TRAFFIC_PENDING_NOTE =
  'Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.'

describe('fixture server logical routing endpoints', () => {
  let port = 0
  let child: ChildProcess | null = null

  beforeAll(async () => {
    port = await getFreePort()
    child = spawn(process.execPath, [FIXTURE_SERVER, '--port', String(port)], {
      stdio: 'ignore',
    })
    await waitForHealth(port)
  }, 15_000)

  afterAll(async () => {
    if (!child || child.exitCode !== null) {
      return
    }
    const exited = new Promise<void>((resolveExit) => {
      child?.once('exit', () => resolveExit())
    })
    child.kill('SIGTERM')
    await exited
  })

  it('serves sources with ROUTEVIEWS active and RIPE_RIS/RIPESTAT pending', async () => {
    const response = await fixtureGet(port, '/api/infra/v1/network/sources')
    expect(response.status).toBe(200)
    const sources = response.body.sources as Array<Record<string, unknown>>
    expect(sources).toHaveLength(26)
    expect(sources.find((source) => source.key === 'ROUTEVIEWS')).toEqual(
      expect.objectContaining({
        enabled: true,
        license_status: 'approved',
        data_available: true,
      }),
    )
    expect(sources.find((source) => source.key === 'CLOUDFLARE_RADAR')).toEqual(
      expect.objectContaining({
        enabled: true,
        license_status: 'approved',
        consent_required: false,
        data_available: true,
        record_count: 8,
      }),
    )
    expect(sources.find((source) => source.key === 'OONI')).toEqual(
      expect.objectContaining({
        enabled: true,
        license_status: 'approved',
        data_available: true,
        record_count: 1,
      }),
    )
    expect(
      sources.find((source) => source.key === 'PCH_IXP_DIRECTORY'),
    ).toEqual(
      expect.objectContaining({
        enabled: true,
        license_status: 'approved',
        data_available: true,
        record_count: 2,
      }),
    )
    for (const key of ['RIPE_RIS', 'RIPESTAT', 'IODA', 'IXP_TRAFFIC_OPTIONAL']) {
      expect(sources.find((source) => source.key === key)).toEqual(
        expect.objectContaining({
          enabled: false,
          license_status: 'pending',
          data_available: false,
          record_count: 0,
        }),
      )
    }
    expect(sources.find((source) => source.key === 'IODA')).toEqual(
      expect.objectContaining({ consent_required: true }),
    )
    expect(
      sources.find((source) => source.key === 'IXP_TRAFFIC_OPTIONAL'),
    ).toEqual(expect.objectContaining({ consent_required: true }))
    expect(sources.find((source) => source.key === 'ISOC_PULSE')).toEqual(
      expect.objectContaining({
        enabled: false,
        license_status: 'pending',
        consent_required: false,
        data_available: false,
        record_count: 0,
      }),
    )
  })

  it('serves ASNs with filters, pagination, notice and no forbidden keys', async () => {
    const list = await fixtureGet(port, '/api/infra/v1/network/asns')
    expect(list.status).toBe(200)
    expect(list.body.total).toBe(2)
    expect(list.body.limit).toBe(50)
    expect(list.body.offset).toBe(0)
    expect(list.body.logical_notice).toBe(LOGICAL_NOTICE)
    expect(
      (list.body.items as Array<{ asn: number }>).map((item) => item.asn),
    ).toEqual([64500, 64501])
    expect(collectForbiddenKeys(list.body)).toEqual([])

    const pl = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?country=pl',
    )
    expect(pl.body.total).toBe(1)
    expect((pl.body.items as Array<{ asn: number }>)[0]?.asn).toBe(64500)

    const search = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?q=peer',
    )
    expect(search.body.total).toBe(1)
    expect((search.body.items as Array<{ asn: number }>)[0]?.asn).toBe(64501)

    const peers = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?relationship=PEER',
    )
    expect(peers.body.total).toBe(2)

    const withIxp = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?has_ixp=true',
    )
    expect(withIxp.body.total).toBe(1)
    const withoutPrefix = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?has_prefix=false',
    )
    expect(withoutPrefix.body.total).toBe(1)
    expect(
      (withoutPrefix.body.items as Array<{ asn: number }>)[0]?.asn,
    ).toBe(64501)

    const page = await fixtureGet(
      port,
      '/api/infra/v1/network/asns?limit=1&offset=1',
    )
    expect(page.body.total).toBe(2)
    expect(page.body.limit).toBe(1)
    expect(page.body.offset).toBe(1)
    expect(
      (page.body.items as Array<{ asn: number }>).map((item) => item.asn),
    ).toEqual([64501])

    for (const query of [
      'country=pl!',
      'relationship=BOGUS',
      `q=${'x'.repeat(121)}`,
      'has_ixp=1',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/infra/v1/network/asns?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }
  })

  it('serves ASN detail and 404/400 errors without raw fields', async () => {
    const detail = await fixtureGet(
      port,
      '/api/infra/v1/network/asns/64500',
    )
    expect(detail.status).toBe(200)
    expect(detail.body.logical_notice).toBe(LOGICAL_NOTICE)
    expect((detail.body.asn as { asn: number }).asn).toBe(64500)
    expect(
      (
        detail.body.prefixes as Array<{ prefix: string }>
      ).map((prefix) => prefix.prefix),
    ).toEqual(['198.51.100.0/24', '2001:db8::/32'])
    expect(
      (detail.body.ixps as Array<{ ix_name: string }>)[0]?.ix_name,
    ).toBe('TEST-IX-A')
    expect(detail.body.edges).toHaveLength(3)
    expect(collectForbiddenKeys(detail.body)).toEqual([])

    const missing = await fixtureGet(
      port,
      '/api/infra/v1/network/asns/64599',
    )
    expect(missing.status).toBe(404)
    const invalid = await fixtureGet(
      port,
      '/api/infra/v1/network/asns/not-a-number',
    )
    expect(invalid.status).toBe(400)
  })

  it('serves prefixes and peering with canonical filters, sorting and no injection', async () => {
    const prefixes = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes',
    )
    expect(prefixes.status).toBe(200)
    expect(prefixes.body.total).toBe(2)
    expect(prefixes.body.logical_notice).toBe(LOGICAL_NOTICE)
    expect(
      (prefixes.body.items as Array<{ prefix: string }>).map(
        (item) => item.prefix,
      ),
    ).toEqual(['198.51.100.0/24', '2001:db8::/32'])
    expect(collectForbiddenKeys(prefixes.body)).toEqual([])

    const canonical = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes?prefix=198.51.100.5/24',
    )
    expect(canonical.body.total).toBe(1)
    expect(
      (canonical.body.items as Array<{ prefix: string }>)[0]?.prefix,
    ).toBe('198.51.100.0/24')

    for (const query of [
      '2001:db8:0::/32',
      '2001:db8::1/32',
      '2001:DB8:0:0:0:0:0:0/32',
      '2001:db8:abcd:1::1/32',
    ]) {
      const canonicalV6 = await fixtureGet(
        port,
        `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent(query)}`,
      )
      expect(canonicalV6.status, query).toBe(200)
      expect(canonicalV6.body.total, query).toBe(1)
      expect(
        (canonicalV6.body.items as Array<{ prefix: string }>)[0]?.prefix,
        query,
      ).toBe('2001:db8::/32')
    }
    const nonMatchingV6 = await fixtureGet(
      port,
      `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent('2001:db8::/48')}`,
    )
    expect(nonMatchingV6.status).toBe(200)
    expect(nonMatchingV6.body.total).toBe(0)
    const embeddedIpv4 = await fixtureGet(
      port,
      `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent('::ffff:192.0.2.1/128')}`,
    )
    expect(embeddedIpv4.status).toBe(200)
    expect(embeddedIpv4.body.total).toBe(0)

    const byOrigin = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes?origin_asn=64500&rpki_status=unknown',
    )
    expect(byOrigin.body.total).toBe(2)
    const byCountry = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes?country=PL',
    )
    expect(byCountry.body.total).toBe(2)
    const valid = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes?rpki_status=VALID',
    )
    expect(valid.body.total).toBe(0)
    const invalidInjection = await fixtureGet(
      port,
      `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent("198.51.100.0/24' OR 1=1")}`,
    )
    expect(invalidInjection.status).toBe(400)
    const invalidPrefix = await fixtureGet(
      port,
      '/api/infra/v1/network/prefixes?prefix=not-a-prefix',
    )
    expect(invalidPrefix.status).toBe(400)
    for (const query of [
      '2001:db8::/129',
      '2001:db8::/',
      '2001:db8:::1/32',
      '2001:db8::1::/32',
      "2001:db8::/32' OR 1=1",
      'gggg::/32',
      '2001:db8::/-1',
    ]) {
      const invalidV6 = await fixtureGet(
        port,
        `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent(query)}`,
      )
      expect(invalidV6.status, query).toBe(400)
    }

    const peering = await fixtureGet(port, '/api/infra/v1/network/peering')
    expect(peering.status).toBe(200)
    expect(peering.body.total).toBe(3)
    expect(peering.body.logical_notice).toBe(LOGICAL_NOTICE)
    const edges = peering.body.items as Array<{
      from_asn: number
      relationship: string
      collectors_count: number
    }>
    expect(edges[0]).toEqual(
      expect.objectContaining({
        from_asn: 64500,
        relationship: 'UPSTREAM',
        collectors_count: 5,
      }),
    )
    expect(edges.map((edge) => edge.collectors_count)).toEqual([5, 2, 1])
    expect(collectForbiddenKeys(peering.body)).toEqual([])

    const upstream = await fixtureGet(
      port,
      '/api/infra/v1/network/peering?relationship=upstream',
    )
    expect(upstream.body.total).toBe(1)
    const downstream = await fixtureGet(
      port,
      '/api/infra/v1/network/peering?relationship=DOWNSTREAM',
    )
    expect(downstream.body.total).toBe(1)
    const byAsn = await fixtureGet(
      port,
      '/api/infra/v1/network/peering?asn=64501',
    )
    expect(byAsn.body.total).toBe(3)
    const badRelationship = await fixtureGet(
      port,
      '/api/infra/v1/network/peering?relationship=BOGUS',
    )
    expect(badRelationship.status).toBe(400)
    const badAsn = await fixtureGet(
      port,
      '/api/infra/v1/network/peering?asn=0',
    )
    expect(badAsn.status).toBe(400)
  })

  it('serves routing analytics with source statuses, country filter and as_of 400s', async () => {
    const analytics = await fixtureGet(
      port,
      '/api/v1/analytics/network/routing',
    )
    expect(analytics.status).toBe(200)
    expect(analytics.body.gated).toBe(false)
    expect(analytics.body.logical_notice).toBe(LOGICAL_NOTICE)
    expect(analytics.body.totals).toMatchObject({
      asns: 2,
      prefixes_v4: 1,
      prefixes_v6: 1,
      edges: 2,
      peering_edges: 3,
      observations: 2,
      collectors: 2,
    })
    expect(analytics.body.by_country).toEqual([
      expect.objectContaining({
        country_code: 'PL',
        asns: 1,
        prefixes_v4: 1,
        prefixes_v6: 1,
        edges: 2,
        observations: 2,
      }),
      expect.objectContaining({
        country_code: 'DE',
        asns: 1,
        prefixes_v4: 0,
        prefixes_v6: 0,
        edges: 2,
        observations: 0,
      }),
    ])
    expect(analytics.body.by_relationship).toEqual([
      { relationship: 'DOWNSTREAM', edges: 1 },
      { relationship: 'PEER', edges: 1 },
      { relationship: 'UPSTREAM', edges: 1 },
    ])
    const bySource = analytics.body.by_source as Array<
      Record<string, unknown>
    >
    const freshness = analytics.body.freshness as Array<Record<string, unknown>>
    expect(bySource).toHaveLength(8)
    expect(freshness).toHaveLength(8)
    expect(bySource.find((row) => row.source_key === 'ROUTEVIEWS')).toEqual(
      expect.objectContaining({
        asns: 2,
        prefixes: 2,
        edges: 3,
        observations: 2,
        data_available: true,
      }),
    )
    expect(bySource.find((row) => row.source_key === 'RIPE_RIS')).toEqual(
      expect.objectContaining({ data_available: false }),
    )
    expect(freshness.find((row) => row.key === 'ROUTEVIEWS')).toEqual(
      expect.objectContaining({ enabled: true, license_status: 'approved' }),
    )
    expect(freshness.find((row) => row.key === 'RIPE_RIS')).toEqual(
      expect.objectContaining({
        enabled: false,
        license_status: 'pending',
        data_available: false,
      }),
    )
    expect(collectForbiddenKeys(analytics.body)).toEqual([])

    const pl = await fixtureGet(
      port,
      '/api/v1/analytics/network/routing?country=PL',
    )
    expect(pl.status).toBe(200)
    expect(pl.body.totals).toMatchObject({
      asns: 1,
      prefixes_v4: 1,
      prefixes_v6: 1,
      edges: 2,
      peering_edges: 3,
      observations: 2,
      collectors: 2,
    })
    expect(pl.body.by_country).toEqual([
      expect.objectContaining({
        country_code: 'PL',
        asns: 1,
        prefixes_v4: 1,
        prefixes_v6: 1,
        edges: 2,
        observations: 2,
      }),
    ])
    expect(pl.body.by_relationship).toEqual([
      { relationship: 'DOWNSTREAM', edges: 1 },
      { relationship: 'PEER', edges: 1 },
      { relationship: 'UPSTREAM', edges: 1 },
    ])
    expect(
      (
        pl.body.by_source as Array<Record<string, unknown>>
      ).find((row) => row.source_key === 'ROUTEVIEWS'),
    ).toEqual(
      expect.objectContaining({
        asns: 1,
        prefixes: 2,
        edges: 3,
        observations: 2,
        data_available: true,
      }),
    )
    expect(pl.body.by_source).toHaveLength(8)
    expect(pl.body.freshness).toHaveLength(8)

    const de = await fixtureGet(
      port,
      '/api/v1/analytics/network/routing?country=DE',
    )
    expect(de.status).toBe(200)
    expect(de.body.totals).toMatchObject({
      asns: 1,
      prefixes_v4: 0,
      prefixes_v6: 0,
      edges: 2,
      peering_edges: 3,
      observations: 0,
      collectors: 0,
    })
    expect(de.body.by_country).toEqual([
      expect.objectContaining({
        country_code: 'DE',
        asns: 1,
        prefixes_v4: 0,
        prefixes_v6: 0,
        edges: 2,
        observations: 0,
      }),
    ])
    expect(de.body.by_relationship).toEqual([
      { relationship: 'DOWNSTREAM', edges: 1 },
      { relationship: 'PEER', edges: 1 },
      { relationship: 'UPSTREAM', edges: 1 },
    ])
    expect(
      (
        de.body.by_source as Array<Record<string, unknown>>
      ).find((row) => row.source_key === 'ROUTEVIEWS'),
    ).toEqual(
      expect.objectContaining({
        asns: 1,
        prefixes: 0,
        edges: 3,
        observations: 0,
        data_available: true,
      }),
    )

    const fr = await fixtureGet(
      port,
      '/api/v1/analytics/network/routing?country=FR',
    )
    expect(fr.status).toBe(200)
    expect(fr.body.totals).toMatchObject({
      asns: 0,
      prefixes_v4: 0,
      prefixes_v6: 0,
      edges: 0,
      peering_edges: 0,
      observations: 0,
      collectors: 0,
    })
    expect(fr.body.by_country).toEqual([])
    expect(fr.body.by_relationship).toEqual([])
    expect(fr.body.by_source).toHaveLength(8)
    expect(
      (fr.body.by_source as Array<{ source_key: string; data_available: boolean }>).find(
        (row) => row.source_key === 'ROUTEVIEWS',
      ),
    ).toEqual(expect.objectContaining({ data_available: true }))

    const badCountry = await fixtureGet(
      port,
      '/api/v1/analytics/network/routing?country=pl!',
    )
    expect(badCountry.status).toBe(400)

    const routingPaths = [
      '/api/infra/v1/network/asns?as_of=2026-01-01',
      '/api/infra/v1/network/asns/64500?as_of=2026-01-01',
      '/api/infra/v1/network/prefixes?as_of=2026-01-01',
      '/api/infra/v1/network/peering?as_of=2026-01-01',
      '/api/v1/analytics/network/routing?as_of=2026-01-01',
    ]
    for (const path of routingPaths) {
      const response = await fixtureGet(port, path)
      expect(response.status, path).toBe(400)
      expect(
        (response.body.error as { message?: string }).message,
        path,
      ).toBe('as_of is not supported for current data')
      expect(response.headers['cache-control']).toBe('no-store')
    }
  })
})

describe('fixture server outages, quality and IXP traffic endpoints', () => {
  let port = 0
  let child: ChildProcess | null = null

  beforeAll(async () => {
    port = await getFreePort()
    child = spawn(process.execPath, [FIXTURE_SERVER, '--port', String(port)], {
      stdio: 'ignore',
    })
    await waitForHealth(port)
  }, 15_000)

  afterAll(async () => {
    if (!child || child.exitCode !== null) {
      return
    }
    const exited = new Promise<void>((resolveExit) => {
      child?.once('exit', () => resolveExit())
    })
    child.kill('SIGTERM')
    await exited
  })

  it('serves synthetic outages with filters, pagination, validation and no forbidden keys', async () => {
    const list = await fixtureGet(port, '/api/infra/v1/network/outages')
    expect(list.status).toBe(200)
    expect(list.body.total).toBe(3)
    expect(list.body.limit).toBe(50)
    expect(list.body.offset).toBe(0)
    const items = list.body.items as Array<Record<string, unknown>>
    expect(items.map((item) => item.id)).toEqual([901, 902, 903])
    expect(items[0]).toEqual(
      expect.objectContaining({
        source_key: 'CLOUDFLARE_RADAR',
        scope: 'COUNTRY',
        country_code: 'PL',
        severity: 'HIGH',
        source_url: 'https://example.test/radar/outages/synthetic-pl-001',
      }),
    )
    expect(items[1]).toEqual(
      expect.objectContaining({
        scope: 'ASN',
        asn: 64500,
        source_url: null,
      }),
    )
    expect(collectForbiddenKeys(list.body)).toEqual([])

    const pl = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?country=pl',
    )
    expect(pl.body.total).toBe(2)
    const de = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?country=DE',
    )
    expect(de.body.total).toBe(1)
    expect(
      (de.body.items as Array<{ country_code: string }>)[0]?.country_code,
    ).toBe('DE')

    const asn = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?asn=64500',
    )
    expect(asn.body.total).toBe(1)
    expect((asn.body.items as Array<{ asn: number }>)[0]?.asn).toBe(64500)
    const scope = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?scope=COUNTRY',
    )
    expect(scope.body.total).toBe(2)
    const range = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?from=2026-12-12&to=2026-12-12',
    )
    expect(
      (range.body.items as Array<{ id: number }>).map((item) => item.id),
    ).toEqual([902])

    const page = await fixtureGet(
      port,
      '/api/infra/v1/network/outages?limit=1&offset=1',
    )
    expect(page.body.total).toBe(3)
    expect(page.body.limit).toBe(1)
    expect(page.body.offset).toBe(1)
    expect(
      (page.body.items as Array<{ id: number }>).map((item) => item.id),
    ).toEqual([902])

    for (const query of [
      'country=pl!',
      'asn=0',
      'asn=abc',
      'scope=REGION',
      'from=2026-02-30',
      'from=2026-12-31&to=2026-12-01',
      'from=2024-12-31&to=2026-01-01',
      'from=2024-01-01',
      'from=2026-12-31',
      'limit=0',
      'limit=201',
      'limit=abc',
      'offset=-1',
      'offset=abc',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/infra/v1/network/outages?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }
  })

  it('serves outage analytics with canonical sources, notices, filters and as_of 400s', async () => {
    const analytics = await fixtureGet(
      port,
      '/api/v1/analytics/network/outages',
    )
    expect(analytics.status).toBe(200)
    expect(analytics.body).toMatchObject({
      gated: false,
      outages_available: true,
      metrics_available: true,
      ixp_traffic_available: true,
      totals: { outages: 3, countries: 2, asns: 1, metric_points: 14 },
      notices: [
        CLOUDFLARE_RADAR_SAMPLE_NOTE,
        OONI_ANOMALY_NOTE,
        PCH_TRAFFIC_UNIT_NOTE,
        IXP_TRAFFIC_PENDING_NOTE,
      ],
    })
    const byCountry = analytics.body.by_country as Array<
      Record<string, unknown>
    >
    expect(byCountry).toEqual([
      expect.objectContaining({
        country_code: 'PL',
        country_name_pl: 'Polska',
        outages: 2,
        asns: 1,
        metric_points: 14,
      }),
      expect.objectContaining({
        country_code: 'DE',
        country_name_pl: 'Niemcy',
        outages: 1,
        asns: 0,
        metric_points: 0,
      }),
    ])
    const byMetric = analytics.body.by_metric as Array<Record<string, unknown>>
    expect(byMetric.map((row) => row.metric)).toEqual([
      'ANOMALY_INDEX',
      'JITTER_MS',
      'LATENCY_MS',
      'PACKET_LOSS_PCT',
      'QUALITY_INDEX',
      'TRAFFIC_INDEX',
    ])
    expect(
      byMetric.find((row) => row.metric === 'ANOMALY_INDEX'),
    ).toEqual(
      expect.objectContaining({ unit: 'percent', points: 2, latest_value: 12.5 }),
    )
    const bySource = analytics.body.by_source as Array<Record<string, unknown>>
    expect(bySource.map((row) => row.source_key)).toEqual([
      'CLOUDFLARE_RADAR',
      'OONI',
      'PCH_IXP_DIRECTORY',
      'IODA',
      'IXP_TRAFFIC_OPTIONAL',
      'ISOC_PULSE',
    ])
    expect(bySource[0]).toEqual(
      expect.objectContaining({ outages: 3, metrics: 5, data_available: true }),
    )
    expect(bySource[2]).toEqual(
      expect.objectContaining({ ixp_samples: 2, data_available: true }),
    )
    expect(bySource[3]).toEqual(
      expect.objectContaining({ data_available: false }),
    )
    const freshness = analytics.body.freshness as Array<Record<string, unknown>>
    expect(freshness.map((row) => row.key)).toEqual(
      bySource.map((row) => row.source_key),
    )
    expect(freshness.find((row) => row.key === 'IODA')).toEqual(
      expect.objectContaining({ license_status: 'pending', enabled: false }),
    )
    expect(collectForbiddenKeys(analytics.body)).toEqual([])

    const pl = await fixtureGet(
      port,
      '/api/v1/analytics/network/outages?country=pl&from=2026-12-01&to=2026-12-31',
    )
    expect(pl.status).toBe(200)
    expect(pl.body.totals).toMatchObject({
      outages: 2,
      countries: 1,
      asns: 1,
      metric_points: 14,
    })
    expect((pl.body.outages as Array<{ id: number }>).map((row) => row.id)).toEqual([
      901, 902,
    ])
    expect(pl.body.by_country).toHaveLength(1)
    expect(pl.body.by_metric).toHaveLength(6)
    expect(pl.body.by_source).toHaveLength(6)
    expect(pl.body.freshness).toHaveLength(6)

    const de = await fixtureGet(
      port,
      '/api/v1/analytics/network/outages?country=DE',
    )
    expect(de.body.totals).toMatchObject({
      outages: 1,
      countries: 1,
      asns: 0,
      metric_points: 0,
    })
    expect(de.body.by_metric).toEqual([])
    expect(de.body.ixp_samples).toEqual([])

    const range = await fixtureGet(
      port,
      '/api/v1/analytics/network/outages?from=2026-12-12&to=2026-12-12',
    )
    expect((range.body.totals as { outages: number }).outages).toBe(1)
    expect(
      (range.body.outages as Array<{ id: number }>).map((row) => row.id),
    ).toEqual([902])

    for (const query of [
      'country=pl!',
      'from=2026-02-30',
      'from=2026-12-31&to=2026-12-01',
      'from=2024-12-31&to=2026-01-01',
      'from=2024-01-01',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/v1/analytics/network/outages?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }
  })

  it('serves IXP traffic samples with filters, limits, combined notice and as_of 400s', async () => {
    const traffic = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic',
    )
    expect(traffic.status).toBe(200)
    expect(traffic.body).toMatchObject({
      available: true,
      gated: false,
      notice: `${PCH_TRAFFIC_UNIT_NOTE} ${IXP_TRAFFIC_PENDING_NOTE}`,
    })
    const samples = traffic.body.samples as Array<Record<string, unknown>>
    expect(samples).toHaveLength(2)
    expect(samples[0]).toEqual(
      expect.objectContaining({
        source_key: 'PCH_IXP_DIRECTORY',
        ixp_name: 'TEST-IX-A',
        ixp_external_id: 'ix:pl-test-a',
        metric: 'TRAFFIC_GBPS_AVG',
        unit: 'Gbps',
        sample_kind: 'PUBLIC_STATS',
        value: 120.5,
      }),
    )
    expect(samples[1]).toEqual(
      expect.objectContaining({
        metric: 'TRAFFIC_GBPS_PEAK',
        value: 180.25,
      }),
    )
    expect(collectForbiddenKeys(traffic.body)).toEqual([])

    const byIxp = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic?ixp_id=200',
    )
    expect(byIxp.body.samples).toHaveLength(2)
    const missingIxp = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic?ixp_id=999',
    )
    expect(missingIxp.body.available).toBe(true)
    expect(missingIxp.body.samples).toEqual([])
    const limit = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic?limit=1',
    )
    expect(limit.body.samples).toHaveLength(1)
    const inRange = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic?from=2026-12-02&to=2026-12-02',
    )
    expect(inRange.body.samples).toHaveLength(2)
    const outOfRange = await fixtureGet(
      port,
      '/api/v1/analytics/network/ixp-traffic?from=2026-01-01&to=2026-01-31',
    )
    expect(outOfRange.body.samples).toEqual([])

    for (const query of [
      'ixp_id=0',
      'ixp_id=-1',
      'ixp_id=abc',
      'limit=0',
      'limit=201',
      'limit=abc',
      'from=bad',
      'from=2026-12-31&to=2026-12-01',
      'from=2024-12-31&to=2026-01-01',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/v1/analytics/network/ixp-traffic?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }

    const outagePaths = [
      '/api/infra/v1/network/outages?as_of=2026-01-01',
      '/api/v1/analytics/network/outages?as_of=2026-01-01',
      '/api/v1/analytics/network/ixp-traffic?as_of=2026-01-01',
    ]
    for (const path of outagePaths) {
      const response = await fixtureGet(port, path)
      expect(response.status, path).toBe(400)
      expect(
        (response.body.error as { message?: string }).message,
        path,
      ).toBe('as_of is not supported for current data')
      expect(response.headers['cache-control']).toBe('no-store')
    }
  })
})
