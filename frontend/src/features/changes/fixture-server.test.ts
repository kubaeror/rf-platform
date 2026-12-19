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

describe('fixture changes routes', () => {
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

  it('validates /stations/diff date parameters and paginates results', async () => {
    for (const path of [
      '/api/v1/stations/diff',
      '/api/v1/stations/diff?from=2026-11-01',
      '/api/v1/stations/diff?to=2026-12-01',
      '/api/v1/stations/diff?from=2026-02-30&to=2026-12-01',
      '/api/v1/stations/diff?from=2026-11-01&to=abc',
      '/api/v1/stations/diff?from=2026-12-01&to=2026-11-01',
    ]) {
      const response = await fixtureGet(port, path)
      expect(response.status, path).toBe(400)
      expect(response.body).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    const firstPage = await fixtureGet(
      port,
      '/api/v1/stations/diff?from=2026-11-01&to=2026-12-01&limit=1&offset=0',
    )
    expect(firstPage.status).toBe(200)
    expect(firstPage.body).toMatchObject({
      from: '2026-11-01',
      to: '2026-12-01',
      total: 3,
      limit: 1,
      offset: 0,
    })
    expect(firstPage.body.items).toEqual([
      expect.objectContaining({ station_id: 'station-1' }),
    ])

    const secondPage = await fixtureGet(
      port,
      '/api/v1/stations/diff?from=2026-11-01&to=2026-12-01&limit=1&offset=1',
    )
    expect(secondPage.status).toBe(200)
    expect(secondPage.body).toMatchObject({ total: 3, limit: 1, offset: 1 })
    expect(secondPage.body.items).toEqual([
      expect.objectContaining({ station_id: 'station-2' }),
    ])

    const pastEnd = await fixtureGet(
      port,
      '/api/v1/stations/diff?from=2026-11-01&to=2026-12-01&limit=2&offset=10',
    )
    expect(pastEnd.status).toBe(200)
    expect(pastEnd.body).toMatchObject({ total: 3, limit: 2, offset: 10 })
    expect(pastEnd.body.items).toEqual([])
  })

  it('validates /bts/events filters and paginates results', async () => {
    for (const path of [
      '/api/v1/bts/events?event_type=UNKNOWN',
      '/api/v1/bts/events?event_type=bts_changed',
      '/api/v1/bts/events?event_type=Bts_New',
      '/api/v1/bts/events?site_key=office%3A12',
    ]) {
      const response = await fixtureGet(port, path)
      expect(response.status, path).toBe(400)
      expect(response.body).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    for (const query of ['event_type=', 'event_type=%20%20']) {
      const response = await fixtureGet(port, `/api/v1/bts/events?${query}`)
      expect(response.status, query).toBe(200)
      expect(response.body).toMatchObject({ total: 5 })
    }

    const changed = await fixtureGet(
      port,
      '/api/v1/bts/events?event_type=BTS_CHANGED&limit=1&offset=0',
    )
    expect(changed.status).toBe(200)
    expect(changed.body).toMatchObject({ total: 2, limit: 1, offset: 0 })
    expect(changed.body.items).toEqual([
      expect.objectContaining({
        id: 3,
        event_type: 'BTS_CHANGED',
      }),
    ])

    const filteredBySite = await fixtureGet(
      port,
      '/api/v1/bts/events?site_key=cell%3A42&limit=1&offset=1',
    )
    expect(filteredBySite.status).toBe(200)
    expect(filteredBySite.body).toMatchObject({
      total: 2,
      limit: 1,
      offset: 1,
    })
    expect(filteredBySite.body.items).toEqual([
      expect.objectContaining({
        id: 2,
        site_key: 'cell:42',
      }),
    ])

    const full = await fixtureGet(
      port,
      '/api/v1/bts/events?limit=2&offset=1',
    )
    expect(full.status).toBe(200)
    expect(full.body).toMatchObject({ total: 5, limit: 2, offset: 1 })
    expect(
      (full.body.items as Array<{ id: number }>).map((item) => item.id),
    ).toEqual([4, 3])
  })
})
