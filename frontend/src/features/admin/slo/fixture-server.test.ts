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

interface SloFixture {
  generated_at: string
  sources: {
    total: number
    fresh: number
    stale: number
    untried: number
    fresh_percent: number | null
    rows: Array<Record<string, unknown>>
  }
  workers: {
    total: number
    healthy: number
    unhealthy: number
    unknown: number
    healthy_percent: number | null
    rows: Array<Record<string, unknown>>
  }
  ingest: {
    window_hours: number
    total_runs: number
    succeeded: number
    failed: number
    running: number
    success_percent: number | null
    recent_failures: Array<Record<string, unknown>>
  }
  backups: {
    rpo_hours: number
    stale_after_secs: number
    postgis: Record<string, unknown> | null
    seaweedfs: Record<string, unknown> | null
    recent_runs: Array<Record<string, unknown>>
  }
}

describe('fixture server admin SLO endpoint', () => {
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

  it('returns the exact backend SLO response shape and consistent counts', async () => {
    const response = await fixtureFetch(port, '/api/v1/admin/slo')
    expect(response.status).toBe(200)
    const payload = response.body as SloFixture

    expect(Object.keys(payload).sort()).toEqual([
      'backups',
      'generated_at',
      'ingest',
      'sources',
      'workers',
    ])
    expect(payload.generated_at).toBe('2026-12-14T12:00:00Z')

    expect(Object.keys(payload.sources).sort()).toEqual([
      'fresh',
      'fresh_percent',
      'rows',
      'stale',
      'total',
      'untried',
    ])
    expect(payload.sources.total).toBe(4)
    expect(payload.sources.fresh).toBe(2)
    expect(payload.sources.stale).toBe(1)
    expect(payload.sources.untried).toBe(1)
    expect(payload.sources.fresh_percent).toBe(50)
    expect(payload.sources.rows).toHaveLength(4)
    expect(
      payload.sources.fresh +
        payload.sources.stale +
        payload.sources.untried,
    ).toBe(payload.sources.total)
    expect(payload.sources.rows.map((row) => row.state)).toEqual([
      'FRESH',
      'FRESH',
      'STALE',
      'UNTRIED',
    ])
    expect(Object.keys(payload.sources.rows[0]).sort()).toEqual([
      'age_seconds',
      'last_success_at',
      'name',
      'source_key',
      'stale_after_secs',
      'state',
    ])

    expect(Object.keys(payload.workers).sort()).toEqual([
      'healthy',
      'healthy_percent',
      'rows',
      'total',
      'unhealthy',
      'unknown',
    ])
    expect(payload.workers.total).toBe(5)
    expect(payload.workers.healthy).toBe(2)
    expect(payload.workers.unhealthy).toBe(1)
    expect(payload.workers.unknown).toBe(2)
    expect(payload.workers.healthy_percent).toBe(40)
    expect(
      payload.workers.healthy +
        payload.workers.unhealthy +
        payload.workers.unknown,
    ).toBe(payload.workers.total)
    expect(payload.workers.rows).toHaveLength(5)
    expect(payload.workers.rows.map((row) => row.state)).toEqual([
      'HEALTHY',
      'HEALTHY',
      'UNHEALTHY',
      'NEVER_RUN',
      'UNKNOWN',
    ])
    expect(Object.keys(payload.workers.rows[0]).sort()).toEqual([
      'age_seconds',
      'expected_interval_secs',
      'healthy',
      'last_success_at',
      'state',
      'worker',
    ])

    expect(Object.keys(payload.ingest).sort()).toEqual([
      'failed',
      'recent_failures',
      'running',
      'succeeded',
      'success_percent',
      'total_runs',
      'window_hours',
    ])
    expect(payload.ingest).toMatchObject({
      window_hours: 24,
      total_runs: 5,
      succeeded: 3,
      failed: 1,
      running: 1,
      success_percent: 75,
    })
    expect(payload.ingest.total_runs).toBe(
      payload.ingest.succeeded +
        payload.ingest.failed +
        payload.ingest.running,
    )
    expect(payload.ingest.recent_failures).toHaveLength(1)
    expect(Object.keys(payload.ingest.recent_failures[0]).sort()).toEqual([
      'error',
      'finished_at',
      'id',
      'snapshot_date',
      'source_type',
    ])

    expect(Object.keys(payload.backups).sort()).toEqual([
      'postgis',
      'recent_runs',
      'rpo_hours',
      'seaweedfs',
      'stale_after_secs',
    ])
    expect(payload.backups.rpo_hours).toBe(24)
    expect(payload.backups.stale_after_secs).toBe(93_600)
    expect(payload.backups.postgis).toMatchObject({
      kind: 'POSTGIS',
      status: 'SUCCESS',
      stale: false,
    })
    expect(payload.backups.seaweedfs).toMatchObject({
      kind: 'SEAWEEDFS',
      status: 'SUCCESS',
      stale: true,
    })
    expect(Object.keys(payload.backups.postgis ?? {}).sort()).toEqual([
      'age_seconds',
      'error',
      'finished_at',
      'kind',
      'size_bytes',
      'stale',
      'started_at',
      'status',
    ])
    expect(payload.backups.recent_runs).toHaveLength(3)
    expect(Object.keys(payload.backups.recent_runs[0]).sort()).toEqual([
      'error',
      'finished_at',
      'id',
      'kind',
      'size_bytes',
      'started_at',
      'status',
    ])

    const serialized = JSON.stringify(payload)
    expect(serialized).not.toContain('resource_url')
    expect(serialized).not.toContain('file_sha256')
  })
})
