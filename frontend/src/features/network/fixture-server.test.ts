import { spawn, type ChildProcess } from 'node:child_process'
import { request as httpRequest } from 'node:http'
import { createServer } from 'node:net'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'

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

const WATCHDOG_ID = '11111111-1111-4111-8111-111111111111'
const MISSING_WATCHDOG_ID = '99999999-9999-4999-8999-999999999999'

const COVERAGE_UNIT_KEYS = [
  'country_code',
  'geography_type',
  'has_geometry',
  'level',
  'metric',
  'period_date',
  'source_key',
  'technology',
  'unit',
  'unit_code',
  'unit_id',
  'unit_name',
  'value',
]

const COVERAGE_PACK_KEYS = [
  'attribution',
  'country_code',
  'data_available',
  'dataset_version',
  'latest_period',
  'license',
  'source_key',
  'terms_url',
  'unit_count',
]

const COVERAGE_TECH_STATS_KEYS = [
  'max_value',
  'median_value',
  'metric',
  'min_value',
  'period_max',
  'source_key',
  'technology',
  'unit',
  'units',
]

const COVERAGE_SOURCE_KEYS = [
  'ANACOM_COVERAGE',
  'ARCEP_COVERAGE',
  'OFCOM_CONNECTED_NATIONS',
  'RTR_BROADBAND_ATLAS',
]

function sortedKeys(value: Record<string, unknown>): string[] {
  return Object.keys(value).sort()
}

function serializedForbiddenCoverageKeys(value: unknown): string[] {
  const serialized = JSON.stringify(value)
  return [
    'address',
    'address1',
    'postcode',
    'postal_code',
    'lat',
    'lon',
    'latitude',
    'longitude',
    'raw',
    'raw_payload',
    'email',
    'phone',
    'contact',
    'contact_email',
    'contact_phone',
    'ip',
    'ip_address',
    'ipaddr',
    'ipaddr4',
    'ipaddr6',
    'operator_customer',
    'notes',
    'consent_reference',
    'consent_date',
    'privacy_review',
    'geom',
    'geometry',
  ].filter((key) => serialized.includes(`"${key}"`))
}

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
    expect(sources).toHaveLength(40)
    for (const [key, recordCount] of [
      ['ARCEP_COVERAGE', 11],
      ['OFCOM_CONNECTED_NATIONS', 6],
      ['RTR_BROADBAND_ATLAS', 5],
      ['ANACOM_COVERAGE', 4],
    ] as const) {
      expect(sources.find((source) => source.key === key)).toEqual(
        expect.objectContaining({
          enabled: true,
          license_status: 'approved',
          consent_required: false,
          record_count: recordCount,
          data_available: true,
        }),
      )
    }
    expect(sources.find((source) => source.key === 'IT_AGCOM_COVERAGE')).toEqual(
      expect.objectContaining({
        enabled: false,
        license_status: 'approved',
        record_count: 0,
        data_available: false,
      }),
    )
    for (const key of [
      'EU_BROADBAND_COVERAGE',
      'EU_DESI_DIGITAL_DECADE',
      'EU_NATIONAL_COVERAGE',
    ]) {
      expect(sources.find((source) => source.key === key)).toEqual(
        expect.objectContaining({
          enabled: false,
          license_status: 'pending',
          consent_required: false,
          record_count: 0,
          data_available: false,
        }),
      )
    }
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
      sources.find((source) => source.key === 'ITU_DATAHUB_BANDWIDTH'),
    ).toEqual(
      expect.objectContaining({
        enabled: true,
        license_status: 'approved',
        consent_required: false,
        terms_url: 'https://datahub.itu.int/about/',
        data_available: true,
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
    for (const [key, recordCount] of [
      ['WRI_AQUEDUCT', 1],
      ['GLOBAL_SOLAR_ATLAS', 1],
      ['GLOBAL_WIND_ATLAS', 1],
      ['WRI_POWER_PLANTS', 1],
      ['TEST_ENERGY_DISCLOSURE', 3],
    ] as const) {
      expect(sources.find((source) => source.key === key), key).toEqual(
        expect.objectContaining({
          enabled: true,
          license_status: 'approved',
          consent_required: false,
          record_count: recordCount,
          data_available: true,
        }),
      )
    }
  })

  it('serves synthetic facility energy/context detail with 400/404/as_of errors and no forbidden keys', async () => {
    const detail = await fixtureGet(
      port,
      '/api/infra/v1/network/facilities/100',
    )
    expect(detail.status).toBe(200)
    expect(
      (detail.body.facility as { id: number; name: string }).id,
    ).toBe(100)
    expect(
      (detail.body.facility as { name: string }).name,
    ).toBe('Test Data Center A')
    const energy = detail.body.energy as Array<Record<string, unknown>>
    expect(energy).toHaveLength(3)
    expect(energy.find((row) => row.metric === 'PUE')).toEqual(
      expect.objectContaining({
        value: 1.4,
        unit: 'ratio',
        period_year: 2024,
        provenance: 'SOURCE',
        source_key: 'TEST_ENERGY_DISCLOSURE',
        source_url: 'https://example.test/disclosures/test-facility-pue-2024',
      }),
    )
    expect(energy.find((row) => row.metric === 'IT_POWER_KW')).toEqual(
      expect.objectContaining({
        value: 500,
        unit: 'kW',
        provenance: 'SELF_REPORTED',
      }),
    )
    const context = detail.body.context as Array<Record<string, unknown>>
    expect(context).toHaveLength(5)
    expect(context.find((row) => row.context_type === 'GRID_PROXIMITY')).toEqual(
      expect.objectContaining({
        value: 1.2,
        unit: 'km',
        period_year: 2024,
        provenance: 'DERIVED',
        source_key: 'OSM',
      }),
    )
    expect(
      context.find((row) => row.context_type === 'POWER_PLANT_PROXIMITY'),
    ).toEqual(
      expect.objectContaining({
        value: 8.4,
        unit: 'km',
        period_year: 2021,
        provenance: 'DERIVED',
        source_key: 'WRI_POWER_PLANTS',
      }),
    )
    expect(context.find((row) => row.context_type === 'WATER_RISK')).toEqual(
      expect.objectContaining({
        value: 2.1,
        unit: 'score',
        provenance: 'SOURCE',
        source_key: 'WRI_AQUEDUCT',
      }),
    )
    expect(context.find((row) => row.context_type === 'SOLAR_PVOUT')).toEqual(
      expect.objectContaining({ value: 3.2, source_key: 'GLOBAL_SOLAR_ATLAS' }),
    )
    expect(
      context.find((row) => row.context_type === 'WIND_POWER_DENSITY'),
    ).toEqual(
      expect.objectContaining({ value: 420, source_key: 'GLOBAL_WIND_ATLAS' }),
    )
    expect(detail.body.notices).toEqual([
      'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.',
      'Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.',
    ])
    const attributions = detail.body.attributions as Array<
      Record<string, unknown>
    >
    expect(attributions.map((row) => row.source_key)).toEqual([
      'GLOBAL_SOLAR_ATLAS',
      'GLOBAL_WIND_ATLAS',
      'OSM',
      'PEERINGDB',
      'TEST_ENERGY_DISCLOSURE',
      'WRI_AQUEDUCT',
      'WRI_POWER_PLANTS',
    ])
    expect(attributions.find((row) => row.source_key === 'OSM')).toEqual(
      expect.objectContaining({
        license: 'ODbL',
        attribution: '© OpenStreetMap contributors',
        terms_url: 'https://www.openstreetmap.org/copyright',
      }),
    )
    expect(collectForbiddenKeys(detail.body)).toEqual([])

    const empty = await fixtureGet(
      port,
      '/api/infra/v1/network/facilities/101',
    )
    expect(empty.status).toBe(200)
    expect((empty.body.facility as { id: number }).id).toBe(101)
    expect(empty.body.energy).toEqual([])
    expect(empty.body.context).toEqual([])
    expect(empty.body.notices).toEqual([
      'Brak danych energii/PUE — nie szacujemy.',
    ])
    expect(collectForbiddenKeys(empty.body)).toEqual([])

    const list = await fixtureGet(
      port,
      '/api/infra/v1/network/facilities',
    )
    expect(list.status).toBe(200)
    expect(list.body.total).toBe(1)
    expect(
      (list.body.items as Array<{ id: number }>).map((item) => item.id),
    ).toEqual([100])

    const missing = await fixtureGet(
      port,
      '/api/infra/v1/network/facilities/999999',
    )
    expect(missing.status).toBe(404)
    for (const path of [
      '/api/infra/v1/network/facilities/0',
      '/api/infra/v1/network/facilities/abc',
    ]) {
      expect((await fixtureGet(port, path)).status, path).toBe(400)
    }
    const asOf = await fixtureGet(
      port,
      '/api/infra/v1/network/facilities/100?as_of=2026-01-01',
    )
    expect(asOf.status).toBe(400)
    expect(
      (asOf.body.error as { message?: string }).message,
    ).toBe('as_of is not supported for current data')
    expect(asOf.headers['cache-control']).toBe('no-store')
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

describe('fixture server country coverage endpoints', () => {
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

  it('keeps the static networkCoverageAnalytics fixture equal to the computed default response', async () => {
    const fixtureModule = (await import(
      pathToFileURL(resolve(process.cwd(), 'scripts/fixtures/data.mjs')).href
    )) as { networkCoverageAnalytics: unknown }
    const response = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage',
    )
    expect(response.status).toBe(200)
    expect(response.body).toEqual(fixtureModule.networkCoverageAnalytics)
  })

  it('returns empty data and hides an allowlisted coverage pack when its source is gated inactive', async () => {
    const disabledPort = await getFreePort()
    const disabledChild = spawn(
      process.execPath,
      [FIXTURE_SERVER, '--port', String(disabledPort)],
      {
        stdio: 'ignore',
        env: {
          ...process.env,
          FIXTURE_DISABLED_COVERAGE_SOURCE: 'ARCEP_COVERAGE',
        },
      },
    )
    try {
      await waitForHealth(disabledPort)

      const filtered = await fixtureGet(
        disabledPort,
        '/api/infra/v1/network/coverage?source=ARCEP_COVERAGE',
      )
      expect(filtered.status).toBe(200)
      expect(filtered.body.total).toBe(0)
      expect(filtered.body.items).toEqual([])

      const unfiltered = await fixtureGet(
        disabledPort,
        '/api/infra/v1/network/coverage?limit=200',
      )
      expect(unfiltered.status).toBe(200)
      expect(unfiltered.body.total).toBe(9)
      expect(JSON.stringify(unfiltered.body)).not.toContain('ARCEP_COVERAGE')
      expect(
        (
          unfiltered.body.items as Array<{ country_code: string }>
        ).some((item) => item.country_code === 'FR'),
      ).toBe(false)

      const ofcom = await fixtureGet(
        disabledPort,
        '/api/infra/v1/network/coverage?source=OFCOM_CONNECTED_NATIONS',
      )
      expect(ofcom.status).toBe(200)
      expect(ofcom.body.total).toBe(3)

      const packs = await fixtureGet(
        disabledPort,
        '/api/infra/v1/network/coverage/packs',
      )
      expect(packs.status).toBe(200)
      const expectedKeys = [
        'ANACOM_COVERAGE',
        'OFCOM_CONNECTED_NATIONS',
        'RTR_BROADBAND_ATLAS',
      ]
      expect(
        (packs.body as unknown as Array<{ source_key: string }>).map(
          (pack) => pack.source_key,
        ),
      ).toEqual(expectedKeys)

      const analytics = await fixtureGet(
        disabledPort,
        '/api/v1/analytics/network/coverage',
      )
      expect(analytics.status).toBe(200)
      expect(analytics.body.available).toBe(true)
      expect(analytics.body.gated).toBe(false)
      expect(
        (analytics.body.packs as Array<{ source_key: string }>).map(
          (pack) => pack.source_key,
        ),
      ).toEqual(expectedKeys)
      expect(
        (
          analytics.body.by_country as Array<{ country_code: string }>
        ).map((row) => row.country_code),
      ).toEqual(['AT', 'GB', 'PT'])
      expect(
        (
          analytics.body.by_source as Array<Record<string, unknown>>
        ).find((row) => row.source_key === 'ARCEP_COVERAGE'),
      ).toEqual({
        source_key: 'ARCEP_COVERAGE',
        units: 0,
        stats: 0,
        latest_period: null,
        data_available: false,
      })
    } finally {
      if (disabledChild.exitCode === null) {
        const exited = new Promise<void>((resolveExit) => {
          disabledChild.once('exit', () => resolveExit())
        })
        disabledChild.kill('SIGTERM')
        await exited
      }
    }
  })

  it('serves latest-period coverage units with filters, sorting, pagination and validation', async () => {
    const list = await fixtureGet(port, '/api/infra/v1/network/coverage')
    expect(list.status).toBe(200)
    expect(list.body.total).toBe(14)
    expect(list.body.limit).toBe(50)
    expect(list.body.offset).toBe(0)
    const items = list.body.items as Array<Record<string, unknown>>
    expect(items).toHaveLength(14)
    for (const item of items) {
      expect(sortedKeys(item)).toEqual(COVERAGE_UNIT_KEYS)
      expect(item.period_date).toBe('2026-09-30')
    }
    expect(items[0]).toEqual(
      expect.objectContaining({
        unit_code: 'PT-LAU-1',
        unit_name: 'Testópolis',
        country_code: 'PT',
        level: 'LAU',
        technology: 'FIXED',
        metric: 'MAX_DOWNLOAD_MBPS',
        value: 940.5,
        unit: 'Mbps',
        geography_type: 'PREMISES',
        source_key: 'ANACOM_COVERAGE',
        has_geometry: true,
      }),
    )
    const values = items.map((item) => item.value as number)
    expect(values.every((value, index) => index === 0 || values[index - 1]! >= value)).toBe(true)
    const serialized = JSON.stringify(list.body)
    expect(serialized).not.toContain('PL-LAU-1')
    expect(serialized).not.toContain('Testowo')
    expect(serialized).not.toContain('IT-LAU-1')
    expect(serialized).not.toContain('Test Italia')
    expect(serializedForbiddenCoverageKeys(list.body)).toEqual([])

    const frFttH = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?country=FR&technology=FTTH&metric=COVERAGE_PCT',
    )
    expect(frFttH.status).toBe(200)
    expect(frFttH.body.total).toBe(4)
    const frItems = frFttH.body.items as Array<Record<string, unknown>>
    expect(frItems.map((item) => item.unit_name)).toEqual([
      'Testbourg Delta',
      'Testbourg Alpha',
      'Testbourg Region',
      'Testbourg Beta',
    ])
    expect(frItems.map((item) => item.value)).toEqual([90, 80, 80, 60])
    expect(
      frItems.find((item) => item.unit_code === 'FR-LAU-1')?.has_geometry,
    ).toBe(true)
    expect(
      frItems.find((item) => item.unit_code === 'FR-LAU-2')?.has_geometry,
    ).toBe(false)

    const older = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?country=FR&technology=FTTH&metric=COVERAGE_PCT&period_date=2026-06-30',
    )
    expect(older.status).toBe(200)
    expect(older.body.total).toBe(2)
    expect(
      (older.body.items as Array<Record<string, unknown>>).map((item) => [
        item.unit_code,
        item.value,
        item.period_date,
      ]),
    ).toEqual([
      ['FR-LAU-1', 65, '2026-06-30'],
      ['FR-LAU-2', 50, '2026-06-30'],
    ])

    const gb = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?country=gb',
    )
    expect(gb.status).toBe(200)
    expect(gb.body.total).toBe(3)
    expect(
      (gb.body.items as Array<Record<string, unknown>>).every(
        (item) =>
          item.country_code === 'GB' &&
          item.source_key === 'OFCOM_CONNECTED_NATIONS',
      ),
    ).toBe(true)

    const gigabit = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?technology=GIGABIT',
    )
    expect(gigabit.status).toBe(200)
    expect(
      (gigabit.body.items as Array<Record<string, unknown>>).map(
        (item) => item.value,
      ),
    ).toEqual([88.5, 66.5])

    const nuts = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?level=NUTS',
    )
    expect(nuts.body.total).toBe(1)
    expect(
      (nuts.body.items as Array<Record<string, unknown>>)[0]?.unit_code,
    ).toBe('FR-NUTS-1')

    const outdoor = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?geography_type=OUTDOOR',
    )
    expect(outdoor.body.total).toBe(1)
    expect(
      (outdoor.body.items as Array<Record<string, unknown>>)[0],
    ).toEqual(
      expect.objectContaining({
        unit_code: 'PT-LAU-1',
        technology: '5G',
        geography_type: 'OUTDOOR',
      }),
    )

    for (const [sourceKey, countryCode, total] of [
      ['ARCEP_COVERAGE', 'FR', 5],
      ['OFCOM_CONNECTED_NATIONS', 'GB', 3],
      ['RTR_BROADBAND_ATLAS', 'AT', 3],
      ['ANACOM_COVERAGE', 'PT', 3],
    ] as const) {
      const filtered = await fixtureGet(
        port,
        `/api/infra/v1/network/coverage?source=${sourceKey}&limit=200`,
      )
      expect(filtered.status, sourceKey).toBe(200)
      expect(filtered.body.total, sourceKey).toBe(total)
      expect(
        (filtered.body.items as Array<Record<string, unknown>>).every(
          (item) =>
            item.source_key === sourceKey &&
            item.country_code === countryCode,
        ),
      ).toBe(true)
    }

    const page = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?country=FR&technology=FTTH&metric=COVERAGE_PCT&limit=2&offset=1',
    )
    expect(page.status).toBe(200)
    expect(page.body.total).toBe(4)
    expect(page.body.limit).toBe(2)
    expect(page.body.offset).toBe(1)
    expect(
      (page.body.items as Array<Record<string, unknown>>).map(
        (item) => item.unit_name,
      ),
    ).toEqual(['Testbourg Alpha', 'Testbourg Region'])

    const unknownCountry = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage?country=ZZ',
    )
    expect(unknownCountry.status).toBe(200)
    expect(unknownCountry.body.total).toBe(0)
    expect(unknownCountry.body.items).toEqual([])

    for (const query of [
      'country=pl!',
      'country=POL',
      'technology=NOPE',
      'metric=AVG',
      'level=REGION',
      'geography_type=INDOORX',
      'source=IT_AGCOM_COVERAGE',
      'source=EU_BROADBAND_COVERAGE',
      'source=TEST_PENDING',
      'period_date=not-a-date',
      'period_date=2026-13-01',
      'period_date=20260930',
      'limit=0',
      'limit=201',
      'limit=abc',
      'offset=-1',
      'offset=abc',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/infra/v1/network/coverage?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }
  })

  it('serves four approved coverage packs with licences, attributions and nullable metadata safe', async () => {
    const packs = await fixtureGet(
      port,
      '/api/infra/v1/network/coverage/packs',
    )
    expect(packs.status).toBe(200)
    const rows = packs.body as unknown as Array<Record<string, unknown>>
    expect(rows).toHaveLength(4)
    expect(rows.map((row) => row.source_key)).toEqual(COVERAGE_SOURCE_KEYS)
    for (const row of rows) {
      expect(sortedKeys(row)).toEqual(COVERAGE_PACK_KEYS)
      expect(row.latest_period).toBe('2026-09-30')
      expect(row.data_available).toBe(true)
      expect(typeof row.dataset_version).toBe('string')
    }
    expect(serializedForbiddenCoverageKeys(packs.body)).toEqual([])
    const byKey = (key: string) =>
      rows.find((row) => row.source_key === key)!
    expect(byKey('ANACOM_COVERAGE')).toMatchObject({
      country_code: 'PT',
      license: 'CC BY 4.0',
      attribution:
        'ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)',
      terms_url:
        'https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas',
      dataset_version: 'anacom-2026-q3',
      unit_count: 1,
    })
    expect(byKey('ARCEP_COVERAGE')).toMatchObject({
      country_code: 'FR',
      license: 'Licence Ouverte / Open Licence (Etalab)',
      attribution:
        'ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)',
      terms_url: 'https://www.data.gouv.fr/datasets/mon-reseau-mobile',
      dataset_version: 'arcep-2026-q3',
      unit_count: 4,
    })
    expect(byKey('OFCOM_CONNECTED_NATIONS')).toMatchObject({
      country_code: 'GB',
      license: 'Open Government Licence v3.0',
      attribution: '© Ofcom — Connected Nations (Open Government Licence v3.0)',
      terms_url:
        'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
      dataset_version: 'ofcom-2026-q3',
      unit_count: 3,
    })
    expect(byKey('RTR_BROADBAND_ATLAS')).toMatchObject({
      country_code: 'AT',
      license: 'CC BY 3.0 AT',
      attribution:
        'Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)',
      terms_url: 'https://www.data.gv.at/breitbandatlas',
      dataset_version: 'rtr-2026-q3',
      unit_count: 2,
    })
  })

  it('recomputes coverage analytics with SQL-style min, median, max and filters but no average', async () => {
    const analytics = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage',
    )
    expect(analytics.status).toBe(200)
    expect(analytics.body).toMatchObject({
      gated: false,
      available: true,
      country_code: null,
    })
    const serialized = JSON.stringify(analytics.body)
    for (const forbidden of ['"average"', '"avg"', '"mean"']) {
      expect(serialized).not.toContain(forbidden)
    }
    expect(serializedForbiddenCoverageKeys(analytics.body)).toEqual([])
    expect(analytics.body.packs).toHaveLength(4)
    const countries = analytics.body.by_country as Array<
      Record<string, unknown>
    >
    expect(
      countries.map((row) => [
        row.country_code,
        row.country_name_pl,
        row.units,
        row.latest_period,
      ]),
    ).toEqual([
      ['AT', 'Austria', 2, '2026-09-30'],
      ['FR', 'Francja', 4, '2026-09-30'],
      ['GB', 'Wielka Brytania', 3, '2026-09-30'],
      ['PT', 'Portugalia', 1, '2026-09-30'],
    ])
    const byTech = analytics.body.by_technology as Array<
      Record<string, unknown>
    >
    expect(byTech).toHaveLength(8)
    for (const row of byTech) {
      expect(sortedKeys(row)).toEqual(COVERAGE_TECH_STATS_KEYS)
    }
    const techRow = (
      rows: Array<Record<string, unknown>>,
      technology: string,
      metric: string,
      sourceKey: string,
    ) =>
      rows.find(
        (row) =>
          row.technology === technology &&
          row.metric === metric &&
          row.source_key === sourceKey,
      )
    expect(
      techRow(byTech, 'FTTH', 'COVERAGE_PCT', 'ARCEP_COVERAGE'),
    ).toMatchObject({
      unit: 'percent',
      units: 4,
      min_value: 60,
      median_value: 80,
      max_value: 90,
      period_max: '2026-09-30',
    })
    expect(
      techRow(byTech, 'GIGABIT', 'COVERAGE_PCT', 'RTR_BROADBAND_ATLAS'),
    ).toMatchObject({
      unit: 'percent',
      units: 2,
      min_value: 66.5,
      median_value: 77.5,
      max_value: 88.5,
    })
    expect(
      techRow(byTech, 'FIXED', 'MAX_DOWNLOAD_MBPS', 'ANACOM_COVERAGE'),
    ).toMatchObject({
      unit: 'Mbps',
      units: 1,
      min_value: 940.5,
      median_value: 940.5,
      max_value: 940.5,
    })
    const frBreakdown = (
      countries.find((row) => row.country_code === 'FR')
        ?.technology_breakdown as Array<Record<string, unknown>>
    )
    expect(techRow(frBreakdown, 'FTTH', 'COVERAGE_PCT', 'ARCEP_COVERAGE')).toMatchObject({
      median_value: 80,
    })

    const bySource = analytics.body.by_source as Array<Record<string, unknown>>
    expect(bySource.map((row) => row.source_key)).toEqual(COVERAGE_SOURCE_KEYS)
    expect(bySource).toEqual([
      expect.objectContaining({
        source_key: 'ANACOM_COVERAGE',
        units: 1,
        stats: 3,
        latest_period: '2026-09-30',
        data_available: true,
      }),
      expect.objectContaining({
        source_key: 'ARCEP_COVERAGE',
        units: 4,
        stats: 5,
        latest_period: '2026-09-30',
        data_available: true,
      }),
      expect.objectContaining({
        source_key: 'OFCOM_CONNECTED_NATIONS',
        units: 3,
        stats: 3,
        latest_period: '2026-09-30',
        data_available: true,
      }),
      expect.objectContaining({
        source_key: 'RTR_BROADBAND_ATLAS',
        units: 2,
        stats: 3,
        latest_period: '2026-09-30',
        data_available: true,
      }),
    ])

    const fr = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage?country=fr',
    )
    expect(fr.status).toBe(200)
    expect(fr.body.country_code).toBe('FR')
    expect(fr.body.packs).toHaveLength(4)
    expect(fr.body.by_country).toHaveLength(1)
    expect(
      (fr.body.by_technology as Array<{ technology: string }>).map(
        (row) => row.technology,
      ),
    ).toEqual(['5G', 'FTTH'])
    const frSources = fr.body.by_source as Array<Record<string, unknown>>
    expect(
      frSources.find((row) => row.source_key === 'ARCEP_COVERAGE'),
    ).toMatchObject({ units: 4, stats: 5, data_available: true })
    for (const key of [
      'ANACOM_COVERAGE',
      'OFCOM_CONNECTED_NATIONS',
      'RTR_BROADBAND_ATLAS',
    ]) {
      expect(frSources.find((row) => row.source_key === key)).toEqual({
        source_key: key,
        units: 0,
        stats: 0,
        latest_period: null,
        data_available: false,
      })
    }

    const frFtth = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage?country=FR&technology=ftth',
    )
    expect(frFtth.body.by_technology).toEqual([
      expect.objectContaining({
        technology: 'FTTH',
        metric: 'COVERAGE_PCT',
        units: 4,
        median_value: 80,
      }),
    ])
    expect(
      (frFtth.body.by_source as Array<Record<string, unknown>>).find(
        (row) => row.source_key === 'ARCEP_COVERAGE',
      ),
    ).toMatchObject({ units: 4, stats: 4, data_available: true })

    const gigabit = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage?technology=GIGABIT',
    )
    expect(
      (gigabit.body.by_country as Array<{ country_code: string }>).map(
        (row) => row.country_code,
      ),
    ).toEqual(['AT'])
    expect(
      (gigabit.body.by_source as Array<Record<string, unknown>>).find(
        (row) => row.source_key === 'RTR_BROADBAND_ATLAS',
      ),
    ).toMatchObject({ units: 2, stats: 2, data_available: true })

    const empty = await fixtureGet(
      port,
      '/api/v1/analytics/network/coverage?country=ZZ',
    )
    expect(empty.status).toBe(200)
    expect(empty.body.available).toBe(true)
    expect(empty.body.gated).toBe(false)
    expect(empty.body.packs).toHaveLength(4)
    expect(empty.body.by_country).toEqual([])
    expect(empty.body.by_technology).toEqual([])
    expect(empty.body.by_source).toEqual(
      COVERAGE_SOURCE_KEYS.map((key) => ({
        source_key: key,
        units: 0,
        stats: 0,
        latest_period: null,
        data_available: false,
      })),
    )

    for (const query of [
      'country=pl!',
      'country=POL',
      'technology=SATELLITE',
      'technology=5G-SA',
    ]) {
      const invalid = await fixtureGet(
        port,
        `/api/v1/analytics/network/coverage?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }

    const coveragePaths = [
      '/api/infra/v1/network/coverage?as_of=2026-01-01',
      '/api/infra/v1/network/coverage/packs?as_of=2026-01-01',
      '/api/v1/analytics/network/coverage?as_of=2026-01-01',
    ]
    for (const path of coveragePaths) {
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

interface FixtureCallOptions {
  method?: string
  cookie?: string | null
  csrf?: string | null
  csrfCookie?: string | null
  body?: unknown
}

interface FixtureCallResponse {
  status: number
  headers: Record<string, string | string[] | undefined>
  body: Record<string, unknown> | unknown[] | null
}

function fixtureCall(
  port: number,
  path: string,
  options: FixtureCallOptions = {},
): Promise<FixtureCallResponse> {
  const method = options.method ?? 'GET'
  const headers: Record<string, string> = { Accept: 'application/json' }
  const cookies: string[] = []
  if (options.cookie !== null) {
    cookies.push(options.cookie ?? 'rf_fixture_auth=admin')
  }
  if (options.csrf !== null && options.csrf !== undefined) {
    cookies.push(`rf_csrf=${options.csrfCookie ?? options.csrf}`)
    headers['X-CSRF-Token'] = options.csrf
  }
  if (cookies.length > 0) {
    headers.Cookie = cookies.join('; ')
  }
  let payload: string | undefined
  if (options.body !== undefined) {
    headers['Content-Type'] = 'application/json'
    payload = JSON.stringify(options.body)
  }

  return new Promise((resolveRequest, reject) => {
    const request = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method,
        path,
        headers,
      },
      (response) => {
        let raw = ''
        response.setEncoding('utf8')
        response.on('data', (chunk) => {
          raw += chunk
        })
        response.on('end', () => {
          let parsed: Record<string, unknown> | unknown[] | null = null
          if (raw) {
            try {
              parsed = JSON.parse(raw) as Record<string, unknown> | unknown[]
            } catch {
              parsed = { raw }
            }
          }
          resolveRequest({
            status: response.statusCode ?? 0,
            headers: response.headers,
            body: parsed,
          })
        })
      },
    )
    request.on('error', reject)
    if (payload !== undefined) {
      request.write(payload)
    }
    request.end()
  })
}

const HISTORY_AS_OF_MESSAGE =
  'as_of is not supported for history data; use from and to'
const FIXTURE_HISTORY_NOTICE =
  'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.'
const FIXTURE_COVERAGE_MEDIAN_NOTICE =
  'Metryki pokrycia (coverage_*_pct) to mediana udziału jednostek LAU (COVERAGE_PCT, percent_median_units) bez ważenia liczbą lokali — brak danych nie oznacza braku pokrycia.'

describe('fixture server network history, trends and watchlist endpoints', () => {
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

  it('requires auth and serves source-gated history changes with filters and pagination', async () => {
    const anonymous = await fixtureCall(port, '/api/infra/v1/network/changes', {
      cookie: null,
    })
    expect(anonymous.status).toBe(401)
    expect((anonymous.body as Record<string, unknown>).error).toMatchObject({
      code: 'unauthorized',
    })

    const response = await fixtureCall(port, '/api/infra/v1/network/changes')
    expect(response.status).toBe(200)
    expect(response.headers['cache-control']).toBe('no-store')
    const body = response.body as Record<string, unknown>
    expect(body).toMatchObject({ total: 7, limit: 50, offset: 0 })
    const items = body.items as Array<Record<string, unknown>>
    expect(items).toHaveLength(7)
    expect(items.map((item) => item.snapshot_date)).toEqual([
      '2026-12-12',
      '2026-12-11',
      '2026-12-10',
      '2026-12-08',
      '2026-12-05',
      '2026-12-01',
      '2026-11-20',
    ])
    expect(new Set(items.map((item) => item.change_kind))).toEqual(
      new Set(['CREATED', 'UPDATED', 'DEACTIVATED', 'REACTIVATED']),
    )
    // Pending and disabled source rows are hidden by source gating.
    expect(JSON.stringify(items)).not.toContain('FUTURE_SOURCE')
    expect(JSON.stringify(items)).not.toContain('IT_AGCOM_COVERAGE')
    expect(collectForbiddenKeys(items)).toEqual([])
    const route = items.find(
      (item) => item.entity_type === 'ROUTE' && item.entity_key === '32',
    )
    expect(route).toMatchObject({
      source_key: 'OSM',
      change_kind: 'UPDATED',
      changed_fields: ['capacity_gbps', 'fiber_pairs'],
    })
    expect(route?.before).toEqual({
      capacity_gbps: 800,
      fiber_pairs: 12,
      active: true,
    })

    const filtered = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?entity_type=%20route%20&entity_key=%2032%20',
    )
    expect(filtered.status).toBe(200)
    expect(filtered.body).toMatchObject({ total: 2, limit: 50, offset: 0 })
    expect(
      (filtered.body as { items: Array<Record<string, unknown>> }).items.map(
        (item) => item.change_kind,
      ),
    ).toEqual(['UPDATED', 'DEACTIVATED'])

    const paged = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?limit=2&offset=1',
    )
    expect(paged.status).toBe(200)
    expect(paged.body).toMatchObject({ total: 7, limit: 2, offset: 1 })
    expect(
      (paged.body as { items: Array<Record<string, unknown>> }).items.map(
        (item) => item.id,
      ),
    ).toEqual([7, 1])

    const exact2y = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?from=2024-12-14&to=2026-12-14',
    )
    expect(exact2y.status).toBe(200)
    expect(exact2y.body).toMatchObject({ total: 8, limit: 50, offset: 0 })

    const wider = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?from=2025-12-14&to=2026-12-14',
    )
    expect(wider.status).toBe(200)
    expect(wider.body).toMatchObject({ total: 8 })
    expect(
      (wider.body as { items: Array<Record<string, unknown>> }).items.some(
        (item) => item.id === 8 && item.change_kind === 'CREATED',
      ),
    ).toBe(true)

    const beyond = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?offset=100',
    )
    expect(beyond.status).toBe(200)
    expect(beyond.body).toMatchObject({ items: [], total: 7, offset: 100 })

    for (const query of [
      'entity_type=BOGUS',
      'entity_key=bad%40key',
      'limit=0',
      'limit=201',
      'offset=-1',
      'from=2026-12-31&to=2026-01-01',
      'from=2024-12-13&to=2026-12-14',
      'from=not-a-date',
    ]) {
      const invalid = await fixtureCall(
        port,
        `/api/infra/v1/network/changes?${query}`,
      )
      expect(invalid.status, query).toBe(400)
      expect(
        (invalid.body as { error: { code: string } }).error.code,
        query,
      ).toBe('bad_request')
    }

    const asOf = await fixtureCall(
      port,
      '/api/infra/v1/network/changes?as_of=2026-01-01',
    )
    expect(asOf.status).toBe(400)
    expect(asOf.headers['cache-control']).toBe('no-store')
    expect(
      (asOf.body as { error: { code: string; message: string } }).error,
    ).toEqual({ code: 'bad_request', message: HISTORY_AS_OF_MESSAGE })
  })

  it('serves validated trend series with units, notices and source gating', async () => {
    const anonymous = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends',
      { cookie: null },
    )
    expect(anonymous.status).toBe(401)

    const response = await fixtureCall(port, '/api/v1/analytics/network/trends')
    expect(response.status).toBe(200)
    expect(response.headers['cache-control']).toBe('no-store')
    const body = response.body as Record<string, unknown>
    expect(body).toMatchObject({
      generated_at: '2026-12-14T12:00:00Z',
      from: '2026-09-15',
      to: '2026-12-14',
      available: true,
      gated: false,
    })
    const notices = body.notices as string[]
    expect(notices).toContain(FIXTURE_HISTORY_NOTICE)
    expect(notices).toContain(FIXTURE_COVERAGE_MEDIAN_NOTICE)
    const series = body.metrics as Array<Record<string, unknown>>
    expect(series.length).toBeLessThanOrEqual(20)
    expect(series.map((item) => item.metric)).toEqual([
      'coverage_5g_pct',
      'coverage_ftth_pct',
      'coverage_gigabit_pct',
      'declared_ixp_port_count',
      'declared_ixp_speed_mbps',
      'landings_active',
      'landings_external',
      'measured_median_download_mbps',
      'measured_median_latency_ms',
      'operational_ixp_speed_mbps',
      'routes_active',
    ])
    for (const entry of series) {
      expect(Object.keys(entry).sort()).toEqual([
        'entity_key',
        'entity_type',
        'metric',
        'points',
        'unit',
      ])
      const points = entry.points as Array<Record<string, unknown>>
      expect(points.length).toBeGreaterThan(0)
      expect(points.length).toBeLessThanOrEqual(730)
      expect(Object.keys(points[0]!).sort()).toEqual(['period_date', 'value'])
      const dates = points.map((point) => String(point.period_date))
      expect([...dates].sort()).toEqual(dates)
      expect(dates.every((date) => date >= '2026-09-15' && date <= '2026-12-14')).toBe(
        true,
      )
    }
    // Pending-source series are hidden.
    expect(JSON.stringify(body)).not.toContain('RIPE_RIS')
    expect(JSON.stringify(body)).not.toContain('FUTURE_SOURCE')

    const filtered = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?metric=declared_ixp_speed_mbps&entity_type=ixp&entity_key=10',
    )
    expect(filtered.status).toBe(200)
    const filteredBody = filtered.body as Record<string, unknown>
    expect(filteredBody.metrics).toEqual([
      {
        metric: 'declared_ixp_speed_mbps',
        entity_type: 'IXP',
        entity_key: '10',
        unit: 'Mbps',
        points: [
          { period_date: '2026-10-01', value: 120000 },
          { period_date: '2026-11-01', value: 130000 },
          { period_date: '2026-12-01', value: 140000 },
        ],
      },
    ])
    expect(filteredBody.notices).toEqual([FIXTURE_HISTORY_NOTICE])

    const exact2y = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?from=2024-12-14&to=2026-12-14',
    )
    expect(exact2y.status).toBe(200)
    expect(exact2y.body).toMatchObject({
      from: '2024-12-14',
      to: '2026-12-14',
      available: true,
      gated: false,
    })
    expect(
      (exact2y.body as { metrics: Array<Record<string, unknown>> }).metrics,
    ).toHaveLength(13)
    expect(
      (
        (exact2y.body as { metrics: Array<Record<string, unknown>> }).metrics
      ).map((entry) => `${entry.metric}:${entry.entity_type}:${entry.entity_key}`),
    ).toEqual([
      'country_bandwidth_bps_per_user:COUNTRY:PL',
      'country_bandwidth_mbps:COUNTRY:PL',
      'coverage_5g_pct:COVERAGE:PL',
      'coverage_ftth_pct:COVERAGE:FR',
      'coverage_gigabit_pct:COVERAGE:PL',
      'declared_ixp_port_count:IXP:10',
      'declared_ixp_speed_mbps:IXP:10',
      'landings_active:COUNTRY:PL',
      'landings_external:COUNTRY:PL',
      'measured_median_download_mbps:COUNTRY:PL',
      'measured_median_latency_ms:COUNTRY:PL',
      'operational_ixp_speed_mbps:IXP:10',
      'routes_active:SOURCE:ROUTEVIEWS',
    ])

    const annual = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?metric=country_bandwidth_mbps&from=2025-12-14&to=2026-12-14',
    )
    expect(annual.status).toBe(200)
    expect(
      (annual.body as { metrics: Array<Record<string, unknown>> }).metrics,
    ).toEqual([
      {
        metric: 'country_bandwidth_mbps',
        entity_type: 'COUNTRY',
        entity_key: 'PL',
        unit: 'Mbps',
        points: [{ period_date: '2026-01-01', value: 920000 }],
      },
    ])

    const latency = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?metric=measured_median_latency_ms&entity_type=COUNTRY&entity_key=PL',
    )
    expect(latency.status).toBe(200)
    expect(
      (latency.body as { metrics: Array<Record<string, unknown>> }).metrics[0],
    ).toMatchObject({ unit: 'ms', entity_key: 'PL' })

    const empty = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?entity_key=UNKNOWN',
    )
    expect(empty.status).toBe(200)
    expect(empty.body).toMatchObject({
      metrics: [],
      available: false,
      gated: false,
      notices: [FIXTURE_HISTORY_NOTICE],
    })

    const pendingOnly = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?metric=routes_active&entity_type=SOURCE&entity_key=RIPE_RIS',
    )
    expect(pendingOnly.status).toBe(200)
    expect(pendingOnly.body).toMatchObject({
      metrics: [],
      available: false,
      gated: false,
    })

    for (const query of [
      'metric=BOGUS',
      'entity_type=ASN',
      'entity_key=bad%40key',
      'from=2026-12-31&to=2026-01-01',
      'from=2024-12-13&to=2026-12-14',
    ]) {
      const invalid = await fixtureCall(
        port,
        `/api/v1/analytics/network/trends?${query}`,
      )
      expect(invalid.status, query).toBe(400)
    }

    const asOf = await fixtureCall(
      port,
      '/api/v1/analytics/network/trends?as_of=2026-01-01',
    )
    expect(asOf.status).toBe(400)
    expect(
      (asOf.body as { error: { code: string; message: string } }).error,
    ).toEqual({ code: 'bad_request', message: HISTORY_AS_OF_MESSAGE })
  })

  it('serves owner-scoped watchlist CRUD with CSRF, validation and limits', async () => {
    const reset = await fixtureCall(port, '/__fixtures/network-watchlist/reset', {
      method: 'POST',
      cookie: null,
    })
    expect(reset.status).toBe(204)

    const anonymous = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      { cookie: null },
    )
    expect(anonymous.status).toBe(401)

    const initial = await fixtureCall(port, '/api/infra/v1/network/watchlist')
    expect(initial.status).toBe(200)
    expect(initial.headers['cache-control']).toBe('no-store')
    expect(Array.isArray(initial.body)).toBe(true)
    const initialItems = initial.body as Array<Record<string, unknown>>
    expect(initialItems).toHaveLength(1)
    expect(initialItems[0]).toMatchObject({
      id: 1,
      watchdog_id: WATCHDOG_ID,
      entity_type: 'COUNTRY',
      entity_key: 'PL',
      change_filter: 'ANY',
      active: true,
    })
    expect(WATCHDOG_ID).toMatch(
      /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/,
    )
    expect(Object.keys(initialItems[0]!).sort()).toEqual([
      'active',
      'change_filter',
      'created_at',
      'entity_key',
      'entity_type',
      'id',
      'updated_at',
      'watchdog_id',
    ])

    // Watchlist entries are owner-scoped: the regular user starts empty and
    // cannot delete/manage the admin's seeded entry.
    const userInitial = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      { cookie: 'rf_fixture_auth=user' },
    )
    expect(userInitial.status).toBe(200)
    expect(userInitial.body).toEqual([])
    const userDeleteAdmin = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist/1',
      {
        method: 'DELETE',
        cookie: 'rf_fixture_auth=user',
        csrf: 'fixture-csrf',
      },
    )
    expect(userDeleteAdmin.status).toBe(404)
    const userCreated = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        cookie: 'rf_fixture_auth=user',
        csrf: 'fixture-csrf',
        body: {
          watchdog_id: WATCHDOG_ID,
          entity_type: 'COUNTRY',
          entity_key: 'DE',
          change_filter: 'ANY',
        },
      },
    )
    expect(userCreated.status).toBe(201)
    const userCreatedItem = userCreated.body as Record<string, unknown>
    const userList = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      { cookie: 'rf_fixture_auth=user' },
    )
    expect(userList.body as Array<Record<string, unknown>>).toHaveLength(1)
    expect((userList.body as Array<Record<string, unknown>>)[0]).toMatchObject({
      entity_key: 'DE',
      watchdog_id: WATCHDOG_ID,
    })
    const adminStillInitial = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
    )
    expect(adminStillInitial.body as Array<Record<string, unknown>>).toHaveLength(
      1,
    )
    const userDeleted = await fixtureCall(
      port,
      `/api/infra/v1/network/watchlist/${String(userCreatedItem.id)}`,
      {
        method: 'DELETE',
        cookie: 'rf_fixture_auth=user',
        csrf: 'fixture-csrf',
      },
    )
    expect(userDeleted.status).toBe(204)

    const missingCsrf = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        csrf: null,
        body: {
          watchdog_id: WATCHDOG_ID,
          entity_type: 'ROUTE',
          entity_key: '32',
          change_filter: 'ROUTE_CHANGED',
        },
      },
    )
    expect(missingCsrf.status).toBe(403)
    expect(
      (missingCsrf.body as { error: { code: string } }).error.code,
    ).toBe('forbidden')

    const wrongCsrf = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        csrf: 'wrong-csrf',
        csrfCookie: 'fixture-csrf',
        body: {
          watchdog_id: WATCHDOG_ID,
          entity_type: 'ROUTE',
          entity_key: '32',
          change_filter: 'ROUTE_CHANGED',
        },
      },
    )
    expect(wrongCsrf.status).toBe(403)

    const created = await fixtureCall(port, '/api/infra/v1/network/watchlist', {
      method: 'POST',
      csrf: 'fixture-csrf',
      body: {
        watchdog_id: WATCHDOG_ID,
        entity_type: ' route ',
        entity_key: ' 32 ',
        change_filter: 'route_changed',
      },
    })
    expect(created.status).toBe(201)
    const createdItem = created.body as Record<string, unknown>
    expect(createdItem).toMatchObject({
      watchdog_id: WATCHDOG_ID,
      entity_type: 'ROUTE',
      entity_key: '32',
      change_filter: 'ROUTE_CHANGED',
      active: true,
    })
    expect(typeof createdItem.id).toBe('number')

    const duplicate = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        csrf: 'fixture-csrf',
        body: {
          watchdog_id: WATCHDOG_ID,
          entity_type: 'ROUTE',
          entity_key: '32',
          change_filter: 'ROUTE_CHANGED',
        },
      },
    )
    expect(duplicate.status).toBe(409)
    expect(
      (duplicate.body as { error: { code: string } }).error.code,
    ).toBe('conflict')

    const foreign = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        csrf: 'fixture-csrf',
        body: {
          watchdog_id: MISSING_WATCHDOG_ID,
          entity_type: 'ROUTE',
          entity_key: '32',
          change_filter: 'ROUTE_CHANGED',
        },
      },
    )
    expect(foreign.status).toBe(404)
    expect((foreign.body as { error: { code: string } }).error.code).toBe(
      'not_found',
    )

    for (const body of [
      {
        watchdog_id: 'watchdog-1',
        entity_type: 'ROUTE',
        entity_key: '32',
        change_filter: 'ROUTE_CHANGED',
      },
      {
        watchdog_id: WATCHDOG_ID,
        entity_type: 'BOGUS',
        entity_key: '32',
        change_filter: 'ROUTE_CHANGED',
      },
      {
        watchdog_id: WATCHDOG_ID,
        entity_type: 'ROUTE',
        entity_key: 'bad@key',
        change_filter: 'ROUTE_CHANGED',
      },
      {
        watchdog_id: WATCHDOG_ID,
        entity_type: 'ROUTE',
        entity_key: '32',
        change_filter: 'BOGUS',
      },
      {
        watchdog_id: '',
        entity_type: 'ROUTE',
        entity_key: '32',
        change_filter: 'ANY',
      },
    ]) {
      const invalid = await fixtureCall(
        port,
        '/api/infra/v1/network/watchlist',
        { method: 'POST', csrf: 'fixture-csrf', body },
      )
      expect(invalid.status).toBe(400)
      expect(
        (invalid.body as { error: { code: string } }).error.code,
      ).toBe('bad_request')
    }

    const afterCreate = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
    )
    expect(afterCreate.body as Array<Record<string, unknown>>).toHaveLength(2)

    const deleteMissingCsrf = await fixtureCall(
      port,
      `/api/infra/v1/network/watchlist/${String(createdItem.id)}`,
      { method: 'DELETE', csrf: null },
    )
    expect(deleteMissingCsrf.status).toBe(403)

    const deleteBadId = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist/0',
      { method: 'DELETE', csrf: 'fixture-csrf' },
    )
    expect(deleteBadId.status).toBe(400)
    const deleteNonNumeric = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist/abc',
      { method: 'DELETE', csrf: 'fixture-csrf' },
    )
    expect(deleteNonNumeric.status).toBe(400)
    const deleteUnknown = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist/9999',
      { method: 'DELETE', csrf: 'fixture-csrf' },
    )
    expect(deleteUnknown.status).toBe(404)

    const deleted = await fixtureCall(
      port,
      `/api/infra/v1/network/watchlist/${String(createdItem.id)}`,
      { method: 'DELETE', csrf: 'fixture-csrf' },
    )
    expect(deleted.status).toBe(204)
    expect(deleted.body).toBeNull()
    const deletedAgain = await fixtureCall(
      port,
      `/api/infra/v1/network/watchlist/${String(createdItem.id)}`,
      { method: 'DELETE', csrf: 'fixture-csrf' },
    )
    expect(deletedAgain.status).toBe(404)

    const afterDelete = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
    )
    expect(afterDelete.body as Array<Record<string, unknown>>).toHaveLength(1)

    // 49 more unique active entries reach the 50-entry cap; the next is 409.
    for (let index = 0; index < 49; index += 1) {
      const seeded = await fixtureCall(
        port,
        '/api/infra/v1/network/watchlist',
        {
          method: 'POST',
          csrf: 'fixture-csrf',
          body: {
            watchdog_id: WATCHDOG_ID,
            entity_type: 'ROUTE',
            entity_key: String(1000 + index),
            change_filter: 'ANY',
          },
        },
      )
      expect(seeded.status, String(index)).toBe(201)
    }
    const overLimit = await fixtureCall(
      port,
      '/api/infra/v1/network/watchlist',
      {
        method: 'POST',
        csrf: 'fixture-csrf',
        body: {
          watchdog_id: WATCHDOG_ID,
          entity_type: 'ROUTE',
          entity_key: '2000',
          change_filter: 'ANY',
        },
      },
    )
    expect(overLimit.status).toBe(409)
    expect((overLimit.body as { error: { code: string } }).error.code).toBe(
      'conflict',
    )

    const resetAfter = await fixtureCall(
      port,
      '/__fixtures/network-watchlist/reset',
      { method: 'POST', cookie: null },
    )
    expect(resetAfter.status).toBe(204)
  })
})

describe('fixture server network graph paths and resilience endpoints', () => {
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

  it('requires auth, rejects as_of and validates path query parameters', async () => {
    const anonymous = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2',
      { cookie: null },
    )
    expect(anonymous.status).toBe(401)

    for (const path of [
      '/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2&as_of=2026-01-01',
      '/api/infra/v1/network/graph/resilience?fail_city_id=1&as_of=2026-01-01',
    ]) {
      const response = await fixtureCall(port, path)
      expect(response.status, path).toBe(400)
      expect(
        (response.body as { error: { message: string } }).error.message,
        path,
      ).toBe('as_of is not supported for current data')
      expect(response.headers['cache-control'], path).toBe('no-store')
    }

    for (const query of [
      '',
      'from_city_id=1',
      'to_city_id=2',
      'from_city_id=0&to_city_id=2',
      'from_city_id=1&to_city_id=1',
      'from_city_id=999&to_city_id=2',
      'from_city_id=1&to_city_id=2&max_hops=0',
      'from_city_id=1&to_city_id=2&max_hops=7',
      'from_city_id=1&to_city_id=2&limit=0',
      'from_city_id=1&to_city_id=2&limit=11',
      'from_city_id=1&to_city_id=2&offset=-1',
      'from_city_id=1&from_city_id=2&to_city_id=2',
      'from_city_id=1&to_city_id=2&to_city_id=1',
      'from_city_id=1&to_city_id=2&max_hops=4&max_hops=5',
      'from_city_id=1&to_city_id=2&limit=1&limit=2',
      'from_city_id=1&to_city_id=2&offset=0&offset=1',
      'from_city_id=1&to_city_id=2&avoid_country=POL',
      'from_city_id=1&to_city_id=2&avoid_route_id=0',
      'from_city_id=1&to_city_id=2&avoid_landing_id=abc',
    ]) {
      const response = await fixtureCall(
        port,
        `/api/infra/v1/network/graph/paths?${query}`,
      )
      expect(response.status, query).toBe(400)
      expect(
        (response.body as { error: { code: string } }).error.code,
        query,
      ).toBe('bad_request')
    }

    const tooManyCountries = Array.from(
      { length: 21 },
      (_, index) => `A${String.fromCharCode(65 + index)}`,
    ).join(',')
    const overCap = await fixtureCall(
      port,
      `/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2&avoid_country=${tooManyCountries}`,
    )
    expect(overCap.status).toBe(400)
  })

  it('serves synthetic complete and approximate path fixtures with exact contract keys', async () => {
    const response = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2',
    )
    expect(response.status).toBe(200)
    expect(response.headers['cache-control']).toBe('no-store')
    const body = response.body as Record<string, unknown> & {
      paths: Array<Record<string, unknown>>
    }
    expect(body).toMatchObject({
      generated_at: '2026-12-14T12:00:00Z',
      gated: false,
      from_city_id: 1,
      to_city_id: 2,
      max_hops: 4,
      logical_notice:
        'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.',
    })
    expect(body.paths).toHaveLength(2)
    const [complete, approximate] = body.paths
    expect(complete).toMatchObject({
      hops: 1,
      total_length_km: 123.4,
      bottleneck_capacity_gbps: 1.2,
      has_approximate_segment: false,
      complete_capacity: true,
      source_keys: ['GEONAMES', 'OSM'],
    })
    expect(approximate).toMatchObject({
      hops: 2,
      total_length_km: null,
      bottleneck_capacity_gbps: null,
      has_approximate_segment: true,
      complete_capacity: false,
      source_keys: ['EMODNET_HA', 'GEONAMES', 'OSM'],
    })
    const approxSegments = approximate!.segments as Array<
      Record<string, unknown>
    >
    expect(approxSegments).toHaveLength(2)
    expect(approxSegments[0]).toMatchObject({
      route_id: 32,
      route_name: 'TEST-EMODNET-1',
      is_approximate: true,
      length_km: null,
      capacity_gbps: null,
      fiber_pairs: null,
      from_city_id: 1,
      to_landing_id: 42,
    })
    expect(approxSegments[0]!.geometry).toMatchObject({
      type: 'LineString',
      coordinates: [
        [21.0122, 52.2297],
        [10.0, 54.0],
      ],
    })
    expect(JSON.stringify(body)).not.toMatch(
      /"(raw|email|phone|contact|ipaddr4?|ipaddr6|consent_reference)"/,
    )
  })

  it('filters paths deterministically by max_hops, limit, offset and avoid parameters', async () => {
    const get = async (query: string) => {
      const response = await fixtureCall(
        port,
        `/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2&${query}`,
      )
      expect(response.status, query).toBe(200)
      return (response.body as { paths: Array<{ hops: number }> }).paths
    }

    expect(await get('max_hops=1')).toHaveLength(1)
    expect((await get('max_hops=1'))[0]!.hops).toBe(1)
    expect(await get('limit=1&offset=0')).toHaveLength(1)
    expect((await get('limit=1&offset=1'))[0]!.hops).toBe(2)
    expect(await get('avoid_country=PL')).toHaveLength(0)
    expect(await get('avoid_country=DE')).toHaveLength(0)
    expect(await get('avoid_country=FR')).toHaveLength(2)
    expect((await get('avoid_route_id=31'))[0]!.hops).toBe(2)
    expect(await get('avoid_route_id=31&avoid_route_id=32')).toHaveLength(0)
    expect(await get('avoid_route_id=31,32')).toHaveLength(0)
    expect(await get('avoid_landing_id=42')).toHaveLength(1)
    expect((await get('avoid_landing_id=42'))[0]!.hops).toBe(1)
    expect(await get('avoid_country=fr,BE&avoid_landing_id=41')).toHaveLength(2)

    const reversed = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/paths?from_city_id=2&to_city_id=1',
    )
    expect(reversed.status).toBe(200)
    expect((reversed.body as { from_city_id: number }).from_city_id).toBe(2)
    expect(
      (reversed.body as { paths: Array<{ segments: Array<{ from_name: string }> }> })
        .paths[0]!.segments[0]!.from_name,
    ).toBe('Testburg')
  })

  it('validates resilience targets, serves scenarios and returns 404 for unknown targets', async () => {
    const anonymous = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/resilience?fail_city_id=1',
      { cookie: null },
    )
    expect(anonymous.status).toBe(401)

    for (const query of [
      '',
      'fail_city_id=1&fail_route_id=31',
      'fail_city_id=0',
      'fail_city_id=1&fail_city_id=2',
      'fail_route_id=abc',
      'fail_country=POL',
      'fail_country=',
    ]) {
      const response = await fixtureCall(
        port,
        `/api/infra/v1/network/graph/resilience?${query}`,
      )
      expect(response.status, query).toBe(400)
    }
    for (const query of [
      'fail_city_id=999',
      'fail_route_id=999',
      'fail_landing_id=999',
      'fail_country=ZZ',
    ]) {
      const response = await fixtureCall(
        port,
        `/api/infra/v1/network/graph/resilience?${query}`,
      )
      expect(response.status, query).toBe(404)
    }

    const city = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/resilience?fail_city_id=1',
    )
    expect(city.status).toBe(200)
    expect(city.headers['cache-control']).toBe('no-store')
    expect(city.body).toMatchObject({
      generated_at: '2026-12-14T12:00:00Z',
      gated: false,
      removed: { kind: 'CITY', id_code: '1', name: 'Testowo' },
      before: { routes: 3, landings: 3, connected_pairs: 1 },
      after: {
        routes: 1,
        landings: 2,
        affected_routes: 2,
        affected_landings: 1,
      },
      affected_routes: [
        { route_id: 31, name: 'TEST-CABLE-1', reason: 'CITY_REMOVED' },
        { route_id: 33, name: 'Test Fiber A–B', reason: 'CITY_REMOVED' },
      ],
      isolated_cities: [
        { city_id: 2, city_name: 'Testburg', country_code: 'DE' },
      ],
      logical_notice:
        'To symulacja logiczna, nie przewidywanie rzeczywistej awarii.',
    })

    const route = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/resilience?fail_route_id=31',
    )
    expect(route.body).toMatchObject({
      removed: { kind: 'ROUTE', id_code: '31', name: 'TEST-CABLE-1' },
      affected_routes: [
        { route_id: 31, name: 'TEST-CABLE-1', reason: 'ROUTE_REMOVED' },
      ],
    })

    const landing = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/resilience?fail_landing_id=41',
    )
    expect(landing.body).toMatchObject({
      removed: {
        kind: 'LANDING',
        id_code: '41',
        name: 'Test Landing A',
      },
      affected_routes: [
        { route_id: 31, name: 'TEST-CABLE-1', reason: 'LANDING_REMOVED' },
      ],
    })

    const country = await fixtureCall(
      port,
      '/api/infra/v1/network/graph/resilience?fail_country=pl',
    )
    expect(country.body).toMatchObject({
      removed: { kind: 'COUNTRY', id_code: 'PL', name: 'Polska' },
      affected_routes: [
        { route_id: 33, name: 'Test Fiber A–B', reason: 'COUNTRY_REMOVED' },
      ],
    })
  })

  it('serves gated empty graph variants and exports gated fixture data', async () => {
    const gatedPort = await getFreePort()
    const gatedChild = spawn(
      process.execPath,
      [FIXTURE_SERVER, '--port', String(gatedPort)],
      {
        stdio: 'ignore',
        env: { ...process.env, FIXTURE_GRAPH_GATED: '1' },
      },
    )
    try {
      await waitForHealth(gatedPort)
      const paths = await fixtureCall(
        gatedPort,
        '/api/infra/v1/network/graph/paths?from_city_id=1&to_city_id=2',
      )
      expect(paths.status).toBe(200)
      expect(paths.body).toMatchObject({ gated: true, paths: [] })

      const unknownCity = await fixtureCall(
        gatedPort,
        '/api/infra/v1/network/graph/paths?from_city_id=999&to_city_id=2',
      )
      expect(unknownCity.status).toBe(200)
      expect(unknownCity.body).toMatchObject({
        gated: true,
        from_city_id: 999,
        to_city_id: 2,
        paths: [],
      })

      const resilience = await fixtureCall(
        gatedPort,
        '/api/infra/v1/network/graph/resilience?fail_country=PL',
      )
      expect(resilience.status).toBe(200)
      expect(resilience.body).toMatchObject({
        gated: true,
        removed: { kind: 'COUNTRY', id_code: 'PL', name: 'Polska' },
        affected_routes: [],
        isolated_cities: [],
        before: { routes: 0, landings: 0, connected_pairs: 0 },
        after: {
          routes: 0,
          landings: 0,
          affected_routes: 0,
          affected_landings: 0,
        },
      })
    } finally {
      if (gatedChild.exitCode === null) {
        const exited = new Promise<void>((resolveExit) => {
          gatedChild.once('exit', () => resolveExit())
        })
        gatedChild.kill('SIGTERM')
        await exited
      }
    }

    const fixtureModule = (await import(
      pathToFileURL(resolve(process.cwd(), 'scripts/fixtures/data.mjs')).href
    )) as {
      networkGraphPaths: {
        logical_notice: string
        paths: Array<Record<string, unknown>>
      }
      networkResilience: Record<string, Record<string, unknown>>
      networkResilienceGated: Record<string, unknown>
    }
    expect(fixtureModule.networkGraphPaths.paths).toHaveLength(2)
    expect(Object.keys(fixtureModule.networkResilience).sort()).toEqual([
      'city',
      'country',
      'landing',
      'route',
    ])
    expect(fixtureModule.networkResilienceGated).toMatchObject({
      gated: true,
      affected_routes: [],
      isolated_cities: [],
    })
  })
})

describe('fixture server network analytics, pages and backbone parity', () => {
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

  it('canonicalizes mapped IPv6 and zero-padded prefix lengths like the API parser', async () => {
    const prefixModule = (await import(
      pathToFileURL(
        resolve(process.cwd(), 'scripts/fixtures/network-prefix.mjs'),
      ).href
    )) as {
      canonicalizeFixturePrefix: (raw: unknown) => string | null
      formatFixtureIpv6: (groups: number[]) => string
    }
    expect(
      prefixModule.canonicalizeFixturePrefix('::ffff:c000:201/128'),
    ).toBe('::ffff:192.0.2.1/128')
    expect(
      prefixModule.canonicalizeFixturePrefix('::ffff:192.0.2.1/128'),
    ).toBe('::ffff:192.0.2.1/128')
    expect(prefixModule.canonicalizeFixturePrefix('198.51.100.5/0024')).toBe(
      '198.51.100.0/24',
    )
    expect(prefixModule.canonicalizeFixturePrefix('2001:db8::1/0032')).toBe(
      '2001:db8::/32',
    )
    expect(prefixModule.canonicalizeFixturePrefix('2001:db8::/000129')).toBe(
      null,
    )
    expect(prefixModule.canonicalizeFixturePrefix('::c000:201/128')).toBe(
      '::c000:201/128',
    )
    expect(
      prefixModule.formatFixtureIpv6([0, 0, 0, 0, 0, 0xffff, 0xc000, 0x201]),
    ).toBe('::ffff:192.0.2.1')
    expect(prefixModule.formatFixtureIpv6([0, 0, 0, 0, 0, 0, 0, 1])).toBe(
      '::1',
    )

    const padded = await fixtureCall(
      port,
      `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent('198.51.100.5/0024')}`,
    )
    expect(padded.status).toBe(200)
    const paddedBody = padded.body as Record<string, unknown>
    expect(paddedBody.total).toBe(1)
    expect(
      (paddedBody.items as Array<{ prefix: string }>)[0]?.prefix,
    ).toBe('198.51.100.0/24')
  })

  it('derives country analytics totals from fixture entities and additive totals', async () => {
    const unfiltered = await fixtureCall(port, '/api/v1/analytics/network')
    expect(unfiltered.status).toBe(200)

    const pl = await fixtureCall(
      port,
      '/api/v1/analytics/network?country=pl',
    )
    expect(pl.status).toBe(200)
    const plBody = pl.body as Record<string, unknown>
    expect(plBody.totals).toEqual({
      cities: 1,
      boundaries: 1,
      facilities: 1,
      ixps: 1,
      operators: 1,
      facility_operators: 1,
      ixp_members: 120,
      declared_ixp_speed_mbps: 140000,
      operational_ixp_speed_mbps: 100000,
      declared_ixp_port_count: 2,
    })
    expect(plBody.by_country).toEqual([
      {
        country_code: 'PL',
        country_name_pl: 'Polska',
        cities: 1,
        boundaries: 1,
        facilities: 1,
        ixps: 1,
        operators: 1,
        declared_ixp_speed_mbps: 140000,
      },
    ])
    expect(plBody.top_cities).toEqual([
      expect.objectContaining({ id: 1, country_code: 'PL' }),
    ])

    const de = await fixtureCall(
      port,
      '/api/v1/analytics/network?country=DE',
    )
    expect(de.status).toBe(200)
    expect((de.body as Record<string, unknown>).totals).toEqual({
      cities: 1,
      boundaries: 1,
      facilities: 0,
      ixps: 0,
      operators: 0,
      facility_operators: 0,
      ixp_members: 0,
      declared_ixp_speed_mbps: 0,
      operational_ixp_speed_mbps: 0,
      declared_ixp_port_count: 0,
    })

    const fr = await fixtureCall(
      port,
      '/api/v1/analytics/network?country=FR',
    )
    expect(fr.status).toBe(200)
    const frBody = fr.body as Record<string, unknown>
    expect(frBody.totals).toEqual({
      cities: 0,
      boundaries: 0,
      facilities: 0,
      ixps: 0,
      operators: 0,
      facility_operators: 0,
      ixp_members: 0,
      declared_ixp_speed_mbps: 0,
      operational_ixp_speed_mbps: 0,
      declared_ixp_port_count: 0,
    })
    expect(frBody.by_country).toEqual([])
    expect(frBody.top_cities).toEqual([])

    const invalidCountry = await fixtureCall(
      port,
      '/api/v1/analytics/network?country=pl!',
    )
    expect(invalidCountry.status).toBe(400)

    const fixtureData = (await import(
      pathToFileURL(resolve(process.cwd(), 'scripts/fixtures/data.mjs')).href
    )) as {
      networkCities: Array<{ country_code?: string | null }>
      networkFacilities: Array<{ country_code?: string | null }>
      networkIxps: Array<{ country_code?: string | null }>
      networkOperators: Array<{ country_code?: string | null }>
      networkAnalytics: { totals: Record<string, number> }
    }
    const countryCodes = [
      ...new Set(
        [
          ...fixtureData.networkCities,
          ...fixtureData.networkFacilities,
          ...fixtureData.networkIxps,
          ...fixtureData.networkOperators,
        ]
          .map((item) => item.country_code)
          .filter(
            (code): code is string =>
              typeof code === 'string' && code.length === 2,
          ),
      ),
    ].sort()
    expect(countryCodes.length).toBeGreaterThan(0)
    const additiveFields = [
      'cities',
      'boundaries',
      'facilities',
      'ixps',
      'operators',
      'facility_operators',
      'ixp_members',
      'declared_ixp_speed_mbps',
      'operational_ixp_speed_mbps',
      'declared_ixp_port_count',
    ]
    const summed: Record<string, number> = {}
    for (const field of additiveFields) summed[field] = 0
    for (const code of countryCodes) {
      const response = await fixtureCall(
        port,
        `/api/v1/analytics/network?country=${code}`,
      )
      expect(response.status, code).toBe(200)
      const totals = (response.body as { totals: Record<string, number> })
        .totals
      for (const field of additiveFields) {
        summed[field] = (summed[field] ?? 0) + (totals[field] ?? 0)
      }
    }
    for (const field of additiveFields) {
      expect(summed[field], field).toBe(
        fixtureData.networkAnalytics.totals[field],
      )
    }
  })

  it('filters backbone analytics with API semantics for countries, landings and by_source', async () => {
    const us = await fixtureCall(
      port,
      '/api/v1/analytics/network/backbone?country=US',
    )
    expect(us.status).toBe(200)
    const usBody = us.body as Record<string, unknown>
    expect(usBody).toMatchObject({
      totals: {
        routes: 0,
        active_routes: 0,
        cross_border_routes: 0,
        submarine_cables: 0,
        terrestrial_fiber: 0,
        landing_points: 0,
        segments: 0,
        approximate_segments: 0,
      },
      known_length_km: null,
      by_country: [],
      by_status: [],
      by_type: [],
      top_owners: [],
    })
    expect(
      usBody.by_source as Array<{
        source_key: string
        routes: number
        landings: number
      }>,
    ).toEqual([
      { source_key: 'OSM', routes: 0, landings: 0, data_available: true },
      { source_key: 'EMODNET_HA', routes: 0, landings: 0, data_available: true },
      { source_key: 'WIKIDATA', routes: 0, landings: 0, data_available: true },
      {
        source_key: 'OPEN_FIBRE_DATA',
        routes: 0,
        landings: 0,
        data_available: false,
      },
    ])

    const pl = await fixtureCall(
      port,
      '/api/v1/analytics/network/backbone?country=pl',
    )
    expect(pl.status).toBe(200)
    const backbonePlBody = pl.body as Record<string, unknown>
    expect(backbonePlBody).toMatchObject({
      totals: {
        routes: 3,
        active_routes: 1,
        cross_border_routes: 2,
        submarine_cables: 2,
        terrestrial_fiber: 1,
        landing_points: 1,
        segments: 4,
        approximate_segments: 1,
      },
      known_length_km: 580.1,
      by_country: [
        {
          country_code: 'PL',
          country_name_pl: 'Polska',
          routes: 3,
          submarine_cables: 2,
          cross_border_routes: 2,
          landings: 1,
        },
      ],
    })
    expect(backbonePlBody.by_source).toEqual([
      { source_key: 'OSM', routes: 2, landings: 1, data_available: true },
      { source_key: 'EMODNET_HA', routes: 1, landings: 0, data_available: true },
      { source_key: 'WIKIDATA', routes: 0, landings: 0, data_available: true },
      {
        source_key: 'OPEN_FIBRE_DATA',
        routes: 0,
        landings: 0,
        data_available: false,
      },
    ])

    const submarine = await fixtureCall(
      port,
      '/api/v1/analytics/network/backbone?route_type=SUBMARINE_CABLE',
    )
    expect(submarine.status).toBe(200)
    const submarineBody = submarine.body as Record<string, unknown>
    expect(submarineBody).toMatchObject({
      totals: {
        routes: 2,
        landing_points: 3,
        segments: 3,
        approximate_segments: 1,
      },
      by_country: [
        {
          country_code: 'DE',
          country_name_pl: 'Niemcy',
          routes: 2,
          submarine_cables: 2,
          cross_border_routes: 2,
          landings: 1,
        },
        {
          country_code: 'PL',
          country_name_pl: 'Polska',
          routes: 2,
          submarine_cables: 2,
          cross_border_routes: 2,
          landings: 1,
        },
      ],
    })
    expect(submarineBody.by_source).toEqual([
      { source_key: 'OSM', routes: 1, landings: 1, data_available: true },
      { source_key: 'EMODNET_HA', routes: 1, landings: 1, data_available: true },
      { source_key: 'WIKIDATA', routes: 0, landings: 1, data_available: true },
      {
        source_key: 'OPEN_FIBRE_DATA',
        routes: 0,
        landings: 0,
        data_available: false,
      },
    ])
  })

  it('clamps and validates generic filterPage pagination to match the API', async () => {
    const clampedLow = await fixtureCall(
      port,
      '/api/infra/v1/network/routes?limit=0',
    )
    expect(clampedLow.status).toBe(200)
    const clampedLowBody = clampedLow.body as Record<string, unknown>
    expect(clampedLowBody).toMatchObject({
      total: 3,
      limit: 1,
      offset: 0,
    })
    expect(
      clampedLowBody.items as Array<{ id: number }>,
    ).toHaveLength(1)

    const clampedHigh = await fixtureCall(
      port,
      '/api/infra/v1/network/routes?limit=999',
    )
    expect(clampedHigh.status).toBe(200)
    const clampedHighBody = clampedHigh.body as Record<string, unknown>
    expect(clampedHighBody).toMatchObject({ limit: 200, offset: 0 })
    expect(
      clampedHighBody.items as Array<{ id: number }>,
    ).toHaveLength(3)

    const paged = await fixtureCall(
      port,
      '/api/infra/v1/network/routes?limit=1&offset=1',
    )
    const pagedBody = paged.body as Record<string, unknown>
    expect(
      (pagedBody.items as Array<{ id: number; source_key: string }>).map(
        (item) => item.id,
      ),
    ).toEqual([32])

    for (const path of [
      '/api/infra/v1/network/routes?limit=abc',
      '/api/infra/v1/network/routes?limit=-1',
      '/api/infra/v1/network/routes?offset=-1',
      '/api/infra/v1/network/routes?offset=abc',
      '/api/infra/v1/network/landings?limit=abc',
      '/api/infra/v1/network/landings?offset=-1',
    ]) {
      const invalid = await fixtureCall(port, path)
      expect(invalid.status, path).toBe(400)
      expect(
        (invalid.body as { error: { code: string } }).error.code,
        path,
      ).toBe('bad_request')
    }
  })

  it('rejects as_of with the exact message on routes, landings, connectivity, backbone and bandwidth', async () => {
    for (const path of [
      '/api/infra/v1/network/routes?as_of=2026-01-01',
      '/api/infra/v1/network/routes/31?as_of=2026-01-01',
      '/api/infra/v1/network/landings?as_of=2026-01-01',
      '/api/infra/v1/network/cities/1/connectivity?as_of=2026-01-01',
      '/api/v1/analytics/network/backbone?as_of=2026-01-01',
      '/api/v1/analytics/network/bandwidth?as_of=2026-01-01',
      '/api/v1/analytics/network?as_of=2026-01-01',
    ]) {
      const response = await fixtureCall(port, path)
      expect(response.status, path).toBe(400)
      expect(response.headers['cache-control'], path).toBe('no-store')
      expect(
        (response.body as { error: { code: string; message: string } }).error,
        path,
      ).toEqual({
        code: 'bad_request',
        message: 'as_of is not supported for current data',
      })
    }
  })
})
