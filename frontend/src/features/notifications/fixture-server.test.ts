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
  body?: unknown,
): Promise<FixtureResponse> {
  return new Promise((resolveRequest, reject) => {
    const rawBody = body === undefined ? undefined : JSON.stringify(body)
    const request = httpRequest(
      {
        host: '127.0.0.1',
        port,
        method,
        path,
        headers: {
          Accept: 'application/json',
          ...(rawBody === undefined
            ? {}
            : {
                'Content-Type': 'application/json',
                'Content-Length': Buffer.byteLength(rawBody),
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
          let parsed: unknown = null
          if (raw) {
            try {
              parsed = JSON.parse(raw)
            } catch {
              parsed = raw
            }
          }
          resolveRequest({ status: response.statusCode ?? 0, body: parsed })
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

describe('fixture server notifications and preferences', () => {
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

  it('filters notifications, mutates read/dismiss state and exposes unread counts', async () => {
    const unread = await fixtureFetch(port, 'GET', '/api/v1/notifications')
    expect(unread.status).toBe(200)
    expect(unread.body).toMatchObject({ total: 3, limit: 50, offset: 0 })
    const unreadIds = (
      unread.body as { items: Array<{ id: string }> }
    ).items.map((item) => item.id)
    expect(unreadIds).toEqual([
      'notification-station-new',
      'notification-bts-new',
      'notification-station-changed',
    ])

    const all = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications?status=all',
    )
    expect(all.body).toMatchObject({ total: 4 })
    const dismissed = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications?status=dismissed',
    )
    expect(dismissed.body).toMatchObject({
      total: 1,
      items: [expect.objectContaining({ id: 'notification-satellite-pass' })],
    })
    const bad = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications?status=bad',
    )
    expect(bad.status).toBe(400)
    expect(bad.body).toMatchObject({
      error: { code: 'invalid_notification_status' },
    })

    const count = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications/unread-count',
    )
    expect(count.body).toEqual({ unread: 3 })

    const read = await fixtureFetch(
      port,
      'POST',
      '/api/v1/notifications/notification-station-new/read',
    )
    expect(read.status).toBe(200)
    expect(read.body).toMatchObject({
      id: 'notification-station-new',
      status: 'READ',
    })
    expect(
      (read.body as { read_at: string | null }).read_at,
    ).not.toBeNull()

    const dismiss = await fixtureFetch(
      port,
      'POST',
      '/api/v1/notifications/notification-station-new/dismiss',
    )
    expect(dismiss.status).toBe(200)
    expect(dismiss.body).toMatchObject({
      id: 'notification-station-new',
      status: 'DISMISSED',
    })
    expect(
      (dismiss.body as { dismissed_at: string | null }).dismissed_at,
    ).not.toBeNull()

    const missing = await fixtureFetch(
      port,
      'POST',
      '/api/v1/notifications/missing/read',
    )
    expect(missing.status).toBe(404)
    expect(missing.body).toMatchObject({
      error: { code: 'notification_not_found' },
    })

    const readAll = await fixtureFetch(
      port,
      'POST',
      '/api/v1/notifications/read-all',
    )
    expect(readAll.body).toEqual({ updated: 2 })
    const afterCount = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications/unread-count',
    )
    expect(afterCount.body).toEqual({ unread: 0 })
  })

  it('updates preferences in memory, validates PATCH, and resets notification fixtures', async () => {
    const defaults = await fixtureFetch(port, 'GET', '/api/v1/me/preferences')
    expect(defaults.body).toMatchObject({
      toast_enabled: true,
      sound_enabled: false,
      default_map_query: null,
      frequency_unit: 'auto',
      distance_unit: 'km',
    })

    const updated = await fixtureFetch(port, 'PATCH', '/api/v1/me/preferences', {
      sound_enabled: true,
      default_map_query: 'lat=52.2&layers=stations',
      frequency_unit: 'ghz',
      distance_unit: 'mi',
    })
    expect(updated.status).toBe(200)
    expect(updated.body).toMatchObject({
      toast_enabled: true,
      sound_enabled: true,
      default_map_query: 'lat=52.2&layers=stations',
      frequency_unit: 'ghz',
      distance_unit: 'mi',
    })
    const persisted = await fixtureFetch(
      port,
      'GET',
      '/api/v1/me/preferences',
    )
    expect(persisted.body).toEqual(updated.body)

    const unknown = await fixtureFetch(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { theme: 'dark' },
    )
    expect(unknown.status).toBe(422)
    const badQuery = await fixtureFetch(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { default_map_query: '?lat=1' },
    )
    expect(badQuery.status).toBe(422)
    expect(badQuery.body).toMatchObject({
      error: { code: 'invalid_default_map_query' },
    })
    const badUnit = await fixtureFetch(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { frequency_unit: 'hz' },
    )
    expect(badUnit.status).toBe(422)
    expect(badUnit.body).toMatchObject({
      error: { code: 'invalid_frequency_unit' },
    })
    for (const body of [
      { default_map_query: '' },
      { default_map_query: '   ' },
      { default_map_query: 'lat=1&lat=2' },
      { default_map_query: 'unknown=1' },
      { default_map_query: 42 },
      { distance_unit: 'm' },
      { toast_enabled: 'yes' },
      { sound_enabled: 1 },
    ]) {
      const invalid = await fixtureFetch(
        port,
        'PATCH',
        '/api/v1/me/preferences',
        body,
      )
      expect(invalid.status, JSON.stringify(body)).toBe(422)
    }
    const unchanged = await fixtureFetch(
      port,
      'GET',
      '/api/v1/me/preferences',
    )
    expect(unchanged.body).toEqual(updated.body)

    for (const [field, code, message] of [
      ['toast_enabled', 'invalid_toast_enabled', 'toast_enabled must be a boolean'],
      ['sound_enabled', 'invalid_sound_enabled', 'sound_enabled must be a boolean'],
      [
        'frequency_unit',
        'invalid_frequency_unit',
        'frequency_unit must be one of auto, mhz, ghz',
      ],
      ['distance_unit', 'invalid_distance_unit', 'distance_unit must be one of km, mi'],
    ] as const) {
      const invalidNull = await fixtureFetch(
        port,
        'PATCH',
        '/api/v1/me/preferences',
        { [field]: null },
      )
      expect(invalidNull.status, field).toBe(422)
      expect(invalidNull.body, field).toMatchObject({
        error: { code, message },
      })
    }

    const noop = await fixtureFetch(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      {},
    )
    expect(noop.status).toBe(200)
    expect(noop.body).toEqual(updated.body)

    const cleared = await fixtureFetch(
      port,
      'PATCH',
      '/api/v1/me/preferences',
      { default_map_query: null },
    )
    expect(cleared.status).toBe(200)
    expect((cleared.body as { default_map_query: unknown }).default_map_query).toBeNull()

    const reset = await fixtureFetch(
      port,
      'POST',
      '/__fixtures/notifications/reset',
    )
    expect(reset.status).toBe(204)
    const count = await fixtureFetch(
      port,
      'GET',
      '/api/v1/notifications/unread-count',
    )
    expect(count.body).toEqual({ unread: 3 })
    const defaultsAfterReset = await fixtureFetch(
      port,
      'GET',
      '/api/v1/me/preferences',
    )
    expect(defaultsAfterReset.body).toMatchObject({
      toast_enabled: true,
      sound_enabled: false,
      default_map_query: null,
    })
  })
})
