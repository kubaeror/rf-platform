import { spawn, type ChildProcess } from 'node:child_process'
import { request as httpRequest } from 'node:http'
import { createServer } from 'node:net'
import { resolve } from 'node:path'

import { afterAll, beforeAll, describe, expect, it } from 'vitest'

const FIXTURE_SERVER = resolve(
  process.cwd(),
  'scripts/fixtures/fixture-server.mjs',
)

const CSV_HEADER =
  'id,created_at,username,method,route,query,query_keys,status,duration_ms,response_bytes,source_ip,user_agent'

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

function fixtureFetch(port: number, path: string): Promise<FixtureResponse> {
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
          let body: unknown = null
          if (
            (response.headers['content-type'] ?? '').includes(
              'application/json',
            ) &&
            raw
          ) {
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
    request.end()
  })
}

async function waitForHealth(port: number): Promise<void> {
  let lastError: unknown = null
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fixtureFetch(port, '/health')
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

interface RequestLogPage {
  items: Array<{
    id: number
    created_at: string
    user_id: string | null
    username: string | null
    method: string
    route: string
    query: string | null
    query_keys: string[]
    status: number
    duration_ms: number
    response_bytes: number | null
    source_ip: string | null
    user_agent: string | null
  }>
  total: number
  limit: number
  offset: number
}

function header(
  response: FixtureResponse,
  name: string,
): string | undefined {
  const value = response.headers[name]
  return Array.isArray(value) ? value.join(', ') : value
}

describe('fixture server admin request log', () => {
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

  it('returns the newest-first request log page in the backend shape', async () => {
    const response = await fixtureFetch(port, '/api/v1/admin/request-log')
    expect(response.status).toBe(200)
    expect(header(response, 'cache-control')).toBe('no-store')
    const page = response.body as RequestLogPage
    expect(page.total).toBe(7)
    expect(page.limit).toBe(50)
    expect(page.offset).toBe(0)
    expect(page.items.map((item) => item.id)).toEqual([7, 6, 5, 4, 3, 2, 1])
    expect(Object.keys(page.items[0] ?? {}).sort()).toEqual([
      'created_at',
      'duration_ms',
      'id',
      'method',
      'query',
      'query_keys',
      'response_bytes',
      'route',
      'source_ip',
      'status',
      'user_agent',
      'user_id',
      'username',
    ])
    expect(page.items[0]).toMatchObject({
      username: 'anna',
      method: 'GET',
      route: '/api/v1/missing',
      status: 404,
      source_ip: '203.0.113.10',
    })
    expect(page.items[5]).toMatchObject({
      username: null,
      route: '/api/v1/auth/login',
      status: 401,
      source_ip: null,
      query_keys: [],
    })
    expect(page.items[6]?.source_ip).toBe('2001:db8::1')
  })

  it('filters by exact case-insensitive username, method, literal route substring, status and timestamps', async () => {
    const username = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?username=ANNA',
    )
    expect(username.status).toBe(200)
    expect((username.body as RequestLogPage).total).toBe(5)
    expect((username.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      7, 6, 5, 3, 1,
    ])

    const usernameSubstring = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?username=ann',
    )
    expect((usernameSubstring.body as RequestLogPage).total).toBe(0)

    const method = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?method=GET',
    )
    expect((method.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      7, 5, 3, 1,
    ])

    const route = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?route=SEARCH',
    )
    expect((route.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      3,
    ])

    const literalWildcard = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?route=%25',
    )
    expect((literalWildcard.body as RequestLogPage).total).toBe(0)

    const status = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?status=403',
    )
    expect((status.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      4,
    ])

    const range = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?from=2026-12-14T00%3A00%3A00Z&to=2026-12-14T23%3A59%3A59Z',
    )
    expect((range.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      7, 6, 5,
    ])

    const sameInstant = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?from=2026-12-14T11%3A45%3A00Z&to=2026-12-14T11%3A45%3A00Z',
    )
    expect(
      (sameInstant.body as RequestLogPage).items.map((item) => item.id),
    ).toEqual([6])

    const combined = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?username=anna&method=GET&status=200&route=me',
    )
    expect((combined.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      5,
    ])
  })

  it('paginates with backend limit/offset clamping', async () => {
    const response = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?limit=2&offset=2',
    )
    expect(response.status).toBe(200)
    const page = response.body as RequestLogPage
    expect(page.total).toBe(7)
    expect(page.limit).toBe(2)
    expect(page.offset).toBe(2)
    expect(page.items.map((item) => item.id)).toEqual([5, 4])

    const clamped = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?limit=999',
    )
    expect(clamped.status).toBe(200)
    expect((clamped.body as RequestLogPage).limit).toBe(200)
  })

  it('rejects invalid filters with the API error envelope', async () => {
    const tooLongUsername = 'a'.repeat(129)
    const tooLongRoute = 'r'.repeat(121)
    const invalidPaths = [
      '/api/v1/admin/request-log?method=get',
      '/api/v1/admin/request-log?method=TRACE',
      '/api/v1/admin/request-log?status=99',
      '/api/v1/admin/request-log?status=600',
      '/api/v1/admin/request-log?status=abc',
      '/api/v1/admin/request-log?from=2026-12-14',
      '/api/v1/admin/request-log?to=bad',
      '/api/v1/admin/request-log?from=2026-12-15T00%3A00%3A00Z&to=2026-12-14T00%3A00%3A00Z',
      `/api/v1/admin/request-log?username=${tooLongUsername}`,
      `/api/v1/admin/request-log?route=${tooLongRoute}`,
    ]

    for (const path of invalidPaths) {
      const response = await fixtureFetch(port, path)
      expect(response.status, path).toBe(400)
      expect(response.body, path).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    const invalid = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?method=TRACE',
    )
    expect(invalid.body).toMatchObject({
      error: {
        code: 'bad_request',
        message:
          'method must be one of GET, POST, PUT, PATCH, DELETE, HEAD, OPTIONS',
      },
    })
  })

  it('accepts lowercase RFC3339 separators and parses status like Rust i16', async () => {
    const mixed = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?from=2026-12-14t00%3A00%3A00z&to=2026-12-14%2023%3A59%3A59.999%2B00%3A00',
    )
    expect(mixed.status).toBe(200)
    expect((mixed.body as RequestLogPage).items.map((item) => item.id)).toEqual([
      7, 6, 5,
    ])

    const invalidCalendar = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?from=2026-02-30T00%3A00%3A00Z',
    )
    expect(invalidCalendar.status).toBe(400)

    const leadingZero = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?status=0403',
    )
    expect(leadingZero.status).toBe(200)
    expect(
      (leadingZero.body as RequestLogPage).items.map((item) => item.id),
    ).toEqual([4])

    const plusSign = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?status=%2B200',
    )
    expect(plusSign.status).toBe(200)
    expect(
      (plusSign.body as RequestLogPage).items.map((item) => item.id),
    ).toEqual([5])
  })

  it('rejects malformed or empty pagination like axum Query<u32>', async () => {
    const invalidPaths = [
      '/api/v1/admin/request-log?limit=',
      '/api/v1/admin/request-log?limit=abc',
      '/api/v1/admin/request-log?limit=-1',
      '/api/v1/admin/request-log?limit=1.5',
      '/api/v1/admin/request-log?limit=%205',
      '/api/v1/admin/request-log?limit=4294967296',
      '/api/v1/admin/request-log?offset=',
      '/api/v1/admin/request-log?offset=-1',
      '/api/v1/admin/request-log?offset=abc',
    ]
    for (const path of invalidPaths) {
      const response = await fixtureFetch(port, path)
      expect(response.status, path).toBe(400)
      expect(response.body, path).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    const plusLimit = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?limit=%2B2',
    )
    expect(plusLimit.status).toBe(200)
    expect((plusLimit.body as RequestLogPage).limit).toBe(2)

    const zeroLimit = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?limit=0',
    )
    expect(zeroLimit.status).toBe(200)
    expect((zeroLimit.body as RequestLogPage).limit).toBe(1)

    const leadingZeroLimit = await fixtureFetch(
      port,
      '/api/v1/admin/request-log?limit=02',
    )
    expect(leadingZeroLimit.status).toBe(200)
    expect((leadingZeroLimit.body as RequestLogPage).limit).toBe(2)
  })

  it('accepts signed leading-zero export limits and rejects malformed ones', async () => {
    const signed = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=json&limit=%2B2',
    )
    expect(signed.status).toBe(200)
    expect((signed.body as { limit: number }).limit).toBe(2)

    const leadingZero = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=json&limit=002',
    )
    expect(leadingZero.status).toBe(200)
    expect((leadingZero.body as { limit: number }).limit).toBe(2)

    const malformed = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=json&limit=%2B',
    )
    expect(malformed.status).toBe(400)
  })

  it('exports filtered JSON with headers, filters, truncation and row shape', async () => {
    const response = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=json&username=anna&method=GET&limit=2',
    )
    expect(response.status).toBe(200)
    expect(header(response, 'content-type')).toBe('application/json')
    expect(header(response, 'content-disposition')).toBe(
      'attachment; filename="rf-request-log-20261214.json"',
    )
    expect(header(response, 'cache-control')).toBe('no-store')
    expect(header(response, 'x-content-type-options')).toBe('nosniff')
    expect(header(response, 'x-export-truncated')).toBe('true')

    const body = response.body as {
      generated_at: string
      filters: Record<string, unknown>
      row_count: number
      limit: number
      truncated: boolean
      items: RequestLogPage['items']
    }
    expect(body.generated_at).toBe('2026-12-14T12:00:00Z')
    expect(body.filters).toEqual({
      username: 'anna',
      method: 'GET',
      route: null,
      status: null,
      from: null,
      to: null,
    })
    expect(body.row_count).toBe(2)
    expect(body.limit).toBe(2)
    expect(body.truncated).toBe(true)
    expect(body.items.map((item) => item.id)).toEqual([7, 5])
    expect(Object.keys(body.items[0] ?? {}).sort()).toEqual([
      'created_at',
      'duration_ms',
      'id',
      'method',
      'query',
      'query_keys',
      'response_bytes',
      'route',
      'source_ip',
      'status',
      'user_agent',
      'user_id',
      'username',
    ])

    const empty = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=json&username=nobody',
    )
    expect(empty.status).toBe(200)
    expect(header(empty, 'x-export-truncated')).toBe('false')
    expect(empty.body).toMatchObject({
      row_count: 0,
      limit: 10000,
      truncated: false,
      items: [],
      filters: {
        username: 'nobody',
        method: null,
        route: null,
        status: null,
        from: null,
        to: null,
      },
    })
  })

  it('exports CSV with exact header, RFC4180 escaping, query_keys and filter parity', async () => {
    const response = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=csv',
    )
    expect(response.status).toBe(200)
    expect(header(response, 'content-type')).toBe('text/csv; charset=utf-8')
    expect(header(response, 'content-disposition')).toBe(
      'attachment; filename="rf-request-log-20261214.csv"',
    )
    expect(header(response, 'cache-control')).toBe('no-store')
    expect(header(response, 'x-content-type-options')).toBe('nosniff')
    expect(header(response, 'x-export-truncated')).toBe('false')

    const lines = response.rawBody.trimEnd().split('\n')
    expect(lines).toHaveLength(8)
    expect(lines[0]).toBe(CSV_HEADER)
    expect(response.rawBody).toContain('q|token')
    expect(response.rawBody).toContain('"q=Warszawa, ""Centrum"""')
    expect(response.rawBody).toContain(
      '"agent/1.0 (comma, ""quote"")"',
    )
    expect(response.rawBody).toContain('2001:db8::1')
    expect(lines[6]).toContain('2,2026-12-12T14:20:00Z,,POST,/api/v1/auth/login')
    expect(lines[6]).toContain('401,4,61,,')

    const filtered = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=csv&method=GET&limit=1',
    )
    expect(filtered.status).toBe(200)
    expect(header(filtered, 'x-export-truncated')).toBe('true')
    const filteredLines = filtered.rawBody.trimEnd().split('\n')
    expect(filteredLines).toHaveLength(2)
    expect(filteredLines[0]).toBe(CSV_HEADER)
    expect(filteredLines[1]).toContain('7,2026-12-14T11:50:00Z,anna,GET,/api/v1/missing')

    const empty = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=csv&username=nobody',
    )
    expect(empty.status).toBe(200)
    expect(empty.rawBody).toBe(`${CSV_HEADER}\n`)
  })

  it('rejects missing/invalid export format, limit and filters', async () => {
    const tooLongUsername = 'a'.repeat(129)
    const tooLongRoute = 'r'.repeat(121)
    const invalidPaths = [
      '/api/v1/admin/request-log/export',
      '/api/v1/admin/request-log/export?format=xml',
      '/api/v1/admin/request-log/export?format=JSON',
      '/api/v1/admin/request-log/export?format=csv&limit=0',
      '/api/v1/admin/request-log/export?format=csv&limit=50001',
      '/api/v1/admin/request-log/export?format=csv&limit=abc',
      '/api/v1/admin/request-log/export?format=json&from=bad',
      '/api/v1/admin/request-log/export?format=json&method=get',
      '/api/v1/admin/request-log/export?format=json&status=99',
      `/api/v1/admin/request-log/export?format=csv&username=${tooLongUsername}`,
      `/api/v1/admin/request-log/export?format=csv&route=${tooLongRoute}`,
    ]

    for (const path of invalidPaths) {
      const response = await fixtureFetch(port, path)
      expect(response.status, path).toBe(400)
      expect(response.body, path).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    const invalidFormat = await fixtureFetch(
      port,
      '/api/v1/admin/request-log/export?format=xml',
    )
    expect(invalidFormat.body).toMatchObject({
      error: { code: 'bad_request', message: 'format must be csv or json' },
    })
  })
})
