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

function fixtureRequest(
  port: number,
  method: string,
  path: string,
  body?: unknown,
): Promise<FixtureResponse> {
  return new Promise((resolveRequest, reject) => {
    const payload = body === undefined ? null : JSON.stringify(body)
    const request = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method,
        path,
        headers: {
          Accept: 'application/json',
          ...(payload === null
            ? {}
            : {
                'Content-Type': 'application/json',
                'Content-Length': Buffer.byteLength(payload),
              }),
        },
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
    if (payload !== null) {
      request.write(payload)
    }
    request.end()
  })
}

async function waitForHealth(port: number): Promise<void> {
  let lastError: unknown = null
  for (let attempt = 0; attempt < 100; attempt += 1) {
    try {
      const response = await fixtureRequest(port, 'GET', '/health')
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

interface FlagRow {
  key: string
  enabled: boolean
  description: string
  updated_by_username: string | null
  updated_at: string
}

interface PublicConfig {
  maintenance_mode: boolean
  read_only_mode: boolean
  features: { experimental_map_layers: boolean }
  version: string
}

describe('fixture server feature flags and public config', () => {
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

  it('serves public config and admin flags with default-off values', async () => {
    await fixtureRequest(port, 'POST', '/__fixtures/flags/reset')

    const config = await fixtureRequest(port, 'GET', '/api/v1/config')
    expect(config.status).toBe(200)
    expect(config.body).toEqual({
      maintenance_mode: false,
      read_only_mode: false,
      features: { experimental_map_layers: false },
      version: '0.1.0',
    })

    const list = await fixtureRequest(port, 'GET', '/api/v1/admin/flags')
    expect(list.status).toBe(200)
    const flags = (list.body as { flags: FlagRow[] }).flags
    expect(flags.map((flag) => flag.key)).toEqual([
      'experimental_map_layers',
      'maintenance_mode',
      'read_only_mode',
    ])
    for (const flag of flags) {
      expect(Object.keys(flag).sort()).toEqual([
        'description',
        'enabled',
        'key',
        'updated_at',
        'updated_by_username',
      ])
      expect(flag.enabled).toBe(false)
      expect(flag.updated_by_username).toBeNull()
      expect(flag.updated_at).toBe('2026-12-14T12:00:00Z')
    }
  })

  it('PATCH updates the in-memory flag, actor, timestamp, and public config, and reset restores defaults', async () => {
    await fixtureRequest(port, 'POST', '/__fixtures/flags/reset')

    const patch = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/admin/flags/maintenance_mode',
      { enabled: true },
    )
    expect(patch.status).toBe(200)
    expect(patch.body).toMatchObject({
      key: 'maintenance_mode',
      enabled: true,
      updated_by_username: 'anna',
      updated_at: '2026-12-14T12:30:00Z',
    })

    const config = await fixtureRequest(port, 'GET', '/api/v1/config')
    expect(config.status).toBe(200)
    expect(config.body as PublicConfig).toMatchObject({
      maintenance_mode: true,
      read_only_mode: false,
      features: { experimental_map_layers: false },
    })

    const list = await fixtureRequest(port, 'GET', '/api/v1/admin/flags')
    const maintenance = (list.body as { flags: FlagRow[] }).flags.find(
      (flag) => flag.key === 'maintenance_mode',
    )
    expect(maintenance).toMatchObject({
      enabled: true,
      updated_by_username: 'anna',
      updated_at: '2026-12-14T12:30:00Z',
    })

    await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/admin/flags/experimental_map_layers',
      { enabled: true },
    )
    const config2 = await fixtureRequest(port, 'GET', '/api/v1/config')
    expect(
      (config2.body as PublicConfig).features.experimental_map_layers,
    ).toBe(true)

    const reset = await fixtureRequest(port, 'POST', '/__fixtures/flags/reset')
    expect(reset.status).toBe(204)
    const afterReset = await fixtureRequest(port, 'GET', '/api/v1/config')
    expect(afterReset.body).toEqual({
      maintenance_mode: false,
      read_only_mode: false,
      features: { experimental_map_layers: false },
      version: '0.1.0',
    })
  })

  it('rejects unknown keys and invalid PATCH bodies without mutating flags', async () => {
    await fixtureRequest(port, 'POST', '/__fixtures/flags/reset')

    const unknown = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/admin/flags/not_a_flag',
      { enabled: true },
    )
    expect(unknown.status).toBe(404)
    expect((unknown.body as { error: { code: string } }).error.code).toBe(
      'feature_flag_not_found',
    )

    for (const body of [
      { enabled: 'true' },
      { enabled: true, extra: 1 },
      {},
    ]) {
      const invalid = await fixtureRequest(
        port,
        'PATCH',
        '/api/v1/admin/flags/read_only_mode',
        body,
      )
      expect(invalid.status).toBe(422)
    }

    const config = await fixtureRequest(port, 'GET', '/api/v1/config')
    expect((config.body as PublicConfig).read_only_mode).toBe(false)
  })
})
