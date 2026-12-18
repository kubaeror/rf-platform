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
  return new Promise((resolve, reject) => {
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
          resolve(port)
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
  return new Promise((resolve, reject) => {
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
          resolve({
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
    await new Promise((resolve) => setTimeout(resolve, 50))
  }
  throw new Error(`fixture server did not start: ${String(lastError)}`)
}

describe('fixture server favorites removal', () => {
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
    const exited = new Promise<void>((resolve) => {
      child?.once('exit', () => resolve())
    })
    child.kill('SIGTERM')
    await exited
  })

  it('deletes a seeded unavailable favorite by stored membership and keeps validation for other keys', async () => {
    const before = await fixtureFetch(port, 'GET', '/api/v1/me/favorites')
    const beforeItems = (before.body as {
      items: Array<{ entity_type: string; entity_key: string }>
    }).items
    expect(
      beforeItems.some(
        (item) =>
          item.entity_type === 'STATION' &&
          item.entity_key === 'station-stale',
      ),
    ).toBe(true)

    const removeStale = await fixtureFetch(
      port,
      'DELETE',
      '/api/v1/me/favorites/STATION/station-stale',
    )
    expect(removeStale.status).toBe(204)

    const after = await fixtureFetch(port, 'GET', '/api/v1/me/favorites')
    const afterItems = (after.body as {
      items: Array<{ entity_type: string; entity_key: string }>
    }).items
    expect(
      afterItems.some(
        (item) =>
          item.entity_type === 'STATION' &&
          item.entity_key === 'station-stale',
      ),
    ).toBe(false)

    // Deleting an absent valid key is idempotent, while malformed keys and
    // entity types still return the backend validation codes.
    expect(
      (
        await fixtureFetch(
          port,
          'DELETE',
          '/api/v1/me/favorites/STATION/station-2',
        )
      ).status,
    ).toBe(204)
    const malformed = await fixtureFetch(
      port,
      'DELETE',
      '/api/v1/me/favorites/STATION/not-a-valid-key',
    )
    expect(malformed.status).toBe(422)
    expect(malformed.body).toMatchObject({
      error: { code: 'invalid_favorite_entity_key' },
    })
    const badType = await fixtureFetch(
      port,
      'DELETE',
      '/api/v1/me/favorites/CHANNEL/station-1',
    )
    expect(badType.status).toBe(422)
    expect(badType.body).toMatchObject({
      error: { code: 'invalid_entity_type' },
    })
  })

  it('returns 204 for the SSE route so a stray EventSource stops reconnecting', async () => {
    const response = await fixtureFetch(port, 'GET', '/api/v1/events/stream')
    expect(response.status).toBe(204)
    expect(response.body).toBeNull()
  })
})
