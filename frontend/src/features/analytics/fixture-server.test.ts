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

describe('fixture analytics BTS and county routes', () => {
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

  it('serves the derived BTS analytics snapshot and rejects as_of', async () => {
    const response = await fixtureGet(port, '/api/v1/analytics/bts')
    expect(response.status).toBe(200)
    expect(response.body.gated).toBe(false)
    expect(response.body.totals).toEqual({
      sites: 3,
      matched: 1,
      uke_only: 1,
      opencellid_only: 1,
      ambiguous: 0,
      uke_permits: 3,
      opencellid_cells: 2,
    })
    expect(response.body.by_operator).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          operator_key: 'orange',
          operator_name: 'Orange',
          sites: 1,
          matched: 1,
        }),
      ]),
    )
    expect(response.body.by_member_source).toEqual(
      expect.arrayContaining([
        expect.objectContaining({ source_key: 'UKE', members: 3 }),
        expect.objectContaining({ source_key: 'OPENCELLID', members: 2 }),
      ]),
    )
    expect(response.body.freshness).toEqual(
      expect.objectContaining({
        source: 'BTS_MATCH',
        data_freshness: 'HOURLY',
        stale: false,
      }),
    )

    const asOf = await fixtureGet(
      port,
      '/api/v1/analytics/bts?as_of=2026-01-01',
    )
    expect(asOf.status).toBe(400)
  })

  it('serves level 1 and level 2 region features with shared filters', async () => {
    const level1 = await fixtureGet(
      port,
      '/api/v1/analytics/coverage/regions',
    )
    expect(level1.status).toBe(200)
    expect(level1.body.level).toBe(1)
    expect(
      (level1.body.features as Array<Record<string, unknown>>).map(
        (feature) => feature.teryt_code,
      ),
    ).toEqual(['02', '14'])

    const level2 = await fixtureGet(
      port,
      '/api/v1/analytics/coverage/regions?level=2',
    )
    expect(level2.status).toBe(200)
    expect(level2.body.level).toBe(2)
    const counties = level2.body.features as Array<Record<string, unknown>>
    expect(counties.map((feature) => feature.teryt_code)).toEqual([
      '0201',
      '0221',
      '1401',
      '1465',
    ])
    expect(counties.find((feature) => feature.teryt_code === '1465')).toEqual(
      expect.objectContaining({
        name: 'Warszawa',
        stations: 4,
        geolocated: 4,
        channels: 8,
      }),
    )
    expect(
      (counties[0]?.geometry as { type?: string } | undefined)?.type,
    ).toBe('MultiPolygon')

    const filtered = await fixtureGet(
      port,
      '/api/v1/analytics/coverage/regions?level=2&region=1465',
    )
    expect(filtered.status).toBe(200)
    const filteredCounties = filtered.body.features as Array<
      Record<string, unknown>
    >
    expect(filteredCounties.find((row) => row.teryt_code === '1465')).toEqual(
      expect.objectContaining({ stations: 4, geolocated: 4, channels: 8 }),
    )
    expect(filteredCounties.find((row) => row.teryt_code === '1401')).toEqual(
      expect.objectContaining({ stations: 0, geolocated: 0, channels: 0 }),
    )
  })

  it('validates level and region values like the API', async () => {
    for (const path of [
      '/api/v1/analytics/coverage/regions?level=0',
      '/api/v1/analytics/coverage/regions?level=3',
      '/api/v1/analytics/coverage/regions?level=abc',
      '/api/v1/analytics/coverage/regions?region=146',
      '/api/v1/analytics/coverage/regions?region=12345',
      '/api/v1/analytics/coverage?region=146',
    ]) {
      const response = await fixtureGet(port, path)
      expect(response.status, path).toBe(400)
    }
    const fourDigitCoverage = await fixtureGet(
      port,
      '/api/v1/analytics/coverage?region=1465',
    )
    expect(fourDigitCoverage.status).toBe(200)
    expect(
      (fourDigitCoverage.body.totals as { stations?: number }).stations,
    ).toBe(4)
  })
})
