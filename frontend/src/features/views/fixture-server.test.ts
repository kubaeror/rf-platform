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
  raw: string
  json: unknown
}

function fixtureRequest(
  port: number,
  method: string,
  path: string,
  body?: unknown,
  options: { auth?: boolean } = {},
): Promise<FixtureResponse> {
  const rawBody = body === undefined ? undefined : JSON.stringify(body)
  const headers: Record<string, string> = { Accept: 'application/json' }
  if (options.auth !== false) {
    headers.Cookie = 'rf_fixture_auth=admin; rf_csrf=fixture-csrf'
    headers['X-CSRF-Token'] = 'fixture-csrf'
  }
  if (rawBody !== undefined) {
    headers['Content-Type'] = 'application/json'
    headers['Content-Length'] = String(Buffer.byteLength(rawBody))
  }

  return new Promise((resolveRequest, reject) => {
    const request = httpRequest(
      { host: '127.0.0.1', port, method, path, headers },
      (response) => {
        let raw = ''
        response.setEncoding('utf8')
        response.on('data', (chunk) => {
          raw += chunk
        })
        response.on('end', () => {
          let json: unknown = null
          if (raw) {
            try {
              json = JSON.parse(raw)
            } catch {
              json = null
            }
          }
          resolveRequest({
            status: response.statusCode ?? 0,
            headers: response.headers,
            raw,
            json,
          })
        })
      },
    )
    request.on('error', reject)
    if (rawBody !== undefined) {
      request.write(rawBody)
    }
    request.end()
  })
}

async function waitForHealth(port: number): Promise<void> {
  let lastError: unknown = null
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fixtureRequest(port, 'GET', '/health', undefined, {
        auth: false,
      })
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

describe('fixture server Wave 7 map tiles and saved map views', () => {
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

  it('serves empty 200 MVT for the new layers and validates coverageMetric/category/source/as_of', async () => {
    for (const layer of [
      'network_performance',
      'network_coverage',
      'network_asn_presence',
      'network_outage_events',
    ]) {
      const response = await fixtureRequest(
        port,
        'GET',
        `/api/v1/map/tiles/${layer}/5/17/10.mvt`,
      )
      expect(response.status, layer).toBe(200)
      expect(response.headers['content-type'], layer).toBe(
        'application/vnd.mapbox-vector-tile',
      )
      expect(response.raw.length, layer).toBe(0)
    }

    const validMetric = await fixtureRequest(
      port,
      'GET',
      '/api/v1/map/tiles/network_coverage/5/17/10.mvt?coverageMetric=ftth',
    )
    expect(validMetric.status).toBe(200)
    const blankMetric = await fixtureRequest(
      port,
      'GET',
      '/api/v1/map/tiles/network_coverage/5/17/10.mvt?coverageMetric=%20',
    )
    expect(blankMetric.status).toBe(200)

    const invalidMetric = await fixtureRequest(
      port,
      'GET',
      '/api/v1/map/tiles/network_coverage/5/17/10.mvt?coverageMetric=bogus',
    )
    expect(invalidMetric.status).toBe(400)
    expect(invalidMetric.json).toMatchObject({
      error: {
        message: 'coverageMetric must be one of gigabit, ftth, 5g, fwa',
      },
    })

    for (const [param, value, layer] of [
      ['category', 'HOTSPOT', 'network_performance'],
      ['source', 'OSM', 'network_outage_events'],
      ['as_of', '2026-09-30', 'network_asn_presence'],
    ] as const) {
      const response = await fixtureRequest(
        port,
        'GET',
        `/api/v1/map/tiles/${layer}/5/17/10.mvt?${param}=${value}`,
      )
      expect(response.status, `${param}:${layer}`).toBe(400)
      expect(
        (response.json as { error: { message: string } }).error.message,
        `${param}:${layer}`,
      ).toBe(
        param === 'as_of'
          ? 'as_of is not supported for current data'
          : `${param} is not supported for ${layer} tiles`,
      )
    }
  })

  it('lists a Wave 7 saved view fixture and accepts canonical new query keys', async () => {
    const listed = await fixtureRequest(port, 'GET', '/api/v1/me/map-views')
    expect(listed.status).toBe(200)
    const items = (
      listed.json as { items: Array<{ id: string; query: string }> }
    ).items
    const wave7 = items.find((item) => item.id === 'view-wave7-enriched')
    expect(wave7?.query).toContain('layers=network-performance')
    expect(wave7?.query).toContain('coverageMetric=ftth')
    expect(wave7?.query).toContain('pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=0')

    const query =
      'layers=network-performance,network-coverage,network-asn-presence,network-outage-events,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0'
    const created = await fixtureRequest(port, 'POST', '/api/v1/me/map-views', {
      name: 'Wave 7 test view',
      query,
    })
    expect(created.status).toBe(201)
    expect(created.json).toMatchObject({ name: 'Wave 7 test view', query })

    const invalid = await fixtureRequest(port, 'POST', '/api/v1/me/map-views', {
      name: 'Invalid metric view',
      query: 'coverageMetric=bogus',
    })
    expect(invalid.status).toBe(422)
    expect(invalid.json).toMatchObject({
      error: {
        code: 'invalid_view_query',
        message: 'coverageMetric must be one of gigabit, ftth, 5g, fwa',
      },
    })

    const pref = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { default_map_query: query },
    )
    expect(pref.status).toBe(200)
    expect(pref.json).toMatchObject({ default_map_query: query })
    const badPref = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { default_map_query: 'coverageMetric=GIGABIT' },
    )
    expect(badPref.status).toBe(422)
    expect(badPref.json).toMatchObject({
      error: {
        code: 'invalid_default_map_query',
        message: 'coverageMetric must be one of gigabit, ftth, 5g, fwa',
      },
    })
  })
})
