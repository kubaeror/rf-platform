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
  body: unknown
}

function fixtureFetch(
  port: number,
  method: string,
  path: string,
): Promise<FixtureResponse> {
  return new Promise((resolveRequest, reject) => {
    const request = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method,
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
            body: raw ? JSON.parse(raw) : null,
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
      const response = await fixtureFetch(port, 'GET', '/health')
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

interface AuditPage {
  items: Array<{
    id: number
    actor_username: string
    action: string
    outcome: string
    detail: unknown
  }>
  total: number
  limit: number
  offset: number
}

describe('fixture server admin audit log', () => {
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

  it('returns the newest-first audit page in the backend shape', async () => {
    const response = await fixtureFetch(port, 'GET', '/api/v1/admin/audit')
    expect(response.status).toBe(200)
    const page = response.body as AuditPage
    expect(page.total).toBe(6)
    expect(page.limit).toBe(50)
    expect(page.offset).toBe(0)
    expect(page.items.map((item) => item.id)).toEqual([6, 5, 4, 3, 2, 1])
    expect(page.items[0]).toMatchObject({
      actor_username: 'anna',
      action: 'POST /api/v1/admin/users',
      outcome: 'SUCCESS',
      detail: { method: 'POST', path: '/api/v1/admin/users' },
    })
  })

  it('filters by exact action, actor and inclusive UTC timestamps', async () => {
    const action = await fixtureFetch(
      port,
      'GET',
      `/api/v1/admin/audit?action=${encodeURIComponent('PATCH /api/v1/admin/users/:id')}`,
    )
    expect(action.status).toBe(200)
    const actionPage = action.body as AuditPage
    expect(actionPage.total).toBe(1)
    expect(actionPage.items.map((item) => item.id)).toEqual([5])

    const actor = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?actor=marek',
    )
    expect(actor.status).toBe(200)
    const actorPage = actor.body as AuditPage
    expect(actorPage.total).toBe(1)
    expect(actorPage.items.map((item) => item.id)).toEqual([4])

    const range = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?from=2026-12-13T00%3A00%3A00Z&to=2026-12-13T23%3A59%3A59Z',
    )
    expect(range.status).toBe(200)
    const rangePage = range.body as AuditPage
    expect(rangePage.items.map((item) => item.id)).toEqual([4, 3])

    const combined = await fixtureFetch(
      port,
      'GET',
      `/api/v1/admin/audit?actor=anna&from=2026-12-14T00%3A00%3A00Z&to=2026-12-14T23%3A59%3A59Z`,
    )
    expect(combined.status).toBe(200)
    expect((combined.body as AuditPage).items.map((item) => item.id)).toEqual([
      6, 5,
    ])
  })

  it('paginates with backend limit/offset clamping', async () => {
    const response = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?limit=2&offset=2',
    )
    expect(response.status).toBe(200)
    const page = response.body as AuditPage
    expect(page.total).toBe(6)
    expect(page.limit).toBe(2)
    expect(page.offset).toBe(2)
    expect(page.items.map((item) => item.id)).toEqual([4, 3])

    const clamped = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?limit=999',
    )
    expect(clamped.status).toBe(200)
    expect((clamped.body as AuditPage).limit).toBe(200)
  })

  it('accepts lowercase RFC3339 separators, fractional seconds, and offsets', async () => {
    const range = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?from=2026-12-13t00%3A00%3A00z&to=2026-12-13%2023%3A59%3A59.999%2B00%3A00',
    )
    expect(range.status).toBe(200)
    expect((range.body as AuditPage).items.map((item) => item.id)).toEqual([
      4, 3,
    ])

    const invalidCalendar = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?from=2026-02-30T00%3A00%3A00Z',
    )
    expect(invalidCalendar.status).toBe(400)
    expect(invalidCalendar.body).toMatchObject({
      error: {
        code: 'bad_request',
        message: 'from must be an RFC3339 timestamp',
      },
    })
  })

  it('rejects malformed or empty pagination like axum Query<u32>', async () => {
    for (const path of [
      '/api/v1/admin/audit?limit=',
      '/api/v1/admin/audit?limit=abc',
      '/api/v1/admin/audit?limit=1.5',
      '/api/v1/admin/audit?offset=-1',
    ]) {
      const response = await fixtureFetch(port, 'GET', path)
      expect(response.status, path).toBe(400)
      expect(response.body, path).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    const signed = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?limit=%2B2&offset=02',
    )
    expect(signed.status).toBe(200)
    expect(signed.body).toMatchObject({ limit: 2, offset: 2 })
  })

  it('rejects malformed timestamps and reversed ranges with the API error envelope', async () => {
    const invalid = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?from=2026-12-14',
    )
    expect(invalid.status).toBe(400)
    expect(invalid.body).toMatchObject({
      error: {
        code: 'bad_request',
        message: 'from must be an RFC3339 timestamp',
      },
    })

    const reversed = await fixtureFetch(
      port,
      'GET',
      '/api/v1/admin/audit?from=2026-12-15T00%3A00%3A00Z&to=2026-12-14T00%3A00%3A00Z',
    )
    expect(reversed.status).toBe(400)
    expect(reversed.body).toMatchObject({
      error: {
        code: 'bad_request',
        message: 'from must be on or before to',
      },
    })
  })
})
