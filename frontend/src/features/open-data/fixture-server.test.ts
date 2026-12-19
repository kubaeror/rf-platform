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

describe('fixture server satellite passes ICS and watchdogs', () => {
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

  it('exports a valid CRLF calendar with the expected filename and headers', async () => {
    const response = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&limit=1',
    )
    expect(response.status).toBe(200)
    expect(response.headers['content-type']).toBe(
      'text/calendar; charset=utf-8',
    )
    expect(response.headers['content-disposition']).toBe(
      'attachment; filename="rf-passes-25544-20261214.ics"',
    )
    expect(response.headers['cache-control']).toBe('no-store')
    expect(response.raw.startsWith('BEGIN:VCALENDAR\r\n')).toBe(true)
    expect(response.raw.endsWith('END:VCALENDAR\r\n')).toBe(true)
    expect(response.raw).toContain('X-WR-CALNAME:Rf Platform — przeloty ISS\r\n')
    expect(response.raw).toContain('UID:rf-pass-25544-')
    expect(response.raw).toContain('SUMMARY:Przelot ISS\r\n')
    expect(response.raw).toContain('CATEGORIES:SATELLITE\r\n')
    expect(response.raw.match(/BEGIN:VEVENT/g)).toHaveLength(1)
    expect(response.raw.replaceAll('\r\n', '').includes('\n')).toBe(false)
  })

  it('validates ICS query parameters and satellite state', async () => {
    const missing = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/25544/passes.ics?lat=52.2297',
    )
    expect(missing.status).toBe(400)

    const bad = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/25544/passes.ics?lat=91&lon=21.0122',
    )
    expect(bad.status).toBe(400)

    const asOf = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/25544/passes.ics?lat=52.2297&lon=21.0122&as_of=2026-01-01',
    )
    expect(asOf.status).toBe(400)

    const unknown = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/99999/passes.ics?lat=52.2297&lon=21.0122',
    )
    expect(unknown.status).toBe(404)

    const noTle = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/7530/passes.ics?lat=52.2297&lon=21.0122',
    )
    expect(noTle.status).toBe(422)
    expect(noTle.json).toMatchObject({
      error: { code: 'satellite_has_no_tle' },
    })
  })

  it('returns 422 satellite_has_no_tle for JSON passes when the satellite has no TLE', async () => {
    const response = await fixtureRequest(
      port,
      'GET',
      '/api/v1/satellites/7530/passes?lat=52.2297&lon=21.0122',
    )
    expect(response.status).toBe(422)
    expect(response.json).toMatchObject({
      error: { code: 'satellite_has_no_tle' },
    })
  })

  it('creates satellite watchdogs and rejects missing satellites or mixed targets', async () => {
    const created = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'Przeloty ISS',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      center: { lat: 52.2297, lon: 21.0122 },
      radius_meters: null,
      teryt_code: null,
      station_id: null,
      bts_site_key: null,
      satellite_norad_id: 25544,
      satellite_min_elevation_deg: 20,
      satellite_notify_before_min: 30,
      freq_min_hz: null,
      freq_max_hz: null,
      event_types: ['SATELLITE_PASS'],
      is_active: true,
      quiet_hours_start_min: null,
      quiet_hours_end_min: null,
      quiet_hours_timezone: 'Europe/Warsaw',
      digest_enabled: false,
      digest_hour: 8,
    })
    expect(created.status).toBe(201)
    expect(created.json).toMatchObject({
      satellite_norad_id: 25544,
      satellite_name: 'ISS',
      satellite_min_elevation_deg: 20,
      satellite_notify_before_min: 30,
    })

    const missing = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'Brak satelity',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      center: { lat: 52.2297, lon: 21.0122 },
      satellite_norad_id: 99999,
      event_types: ['SATELLITE_PASS'],
    })
    expect(missing.status).toBe(400)
    expect(missing.json).toMatchObject({
      error: { code: 'satellite_not_found' },
    })

    const conflict = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'Mieszanie',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      center: { lat: 52.2297, lon: 21.0122 },
      teryt_code: '1465',
      satellite_norad_id: 25544,
      event_types: ['SATELLITE_PASS'],
    })
    expect(conflict.status).toBe(422)
    expect(conflict.json).toMatchObject({
      error: { code: 'satellite_target_conflict' },
    })
  })

  it('auto-adds SATELLITE_PASS for satellite watchdogs and rejects other event types', async () => {
    await fixtureRequest(port, 'POST', '/__fixtures/watchdogs/reset')

    const autoAdded = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'ISS automatyczny',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      center: { lat: 52.2297, lon: 21.0122 },
      satellite_norad_id: 25544,
      event_types: [],
    })
    expect(autoAdded.status).toBe(201)
    expect(autoAdded.json).toMatchObject({
      satellite_norad_id: 25544,
      event_types: ['SATELLITE_PASS'],
    })

    const normalized = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'ISS małe litery',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      center: { lat: 52.2297, lon: 21.0122 },
      satellite_norad_id: 25544,
      event_types: [' satellite_pass '],
    })
    expect(normalized.status).toBe(201)
    expect(normalized.json).toMatchObject({
      event_types: ['SATELLITE_PASS'],
    })

    for (const eventTypes of [
      ['STATION_NEW'],
      ['SATELLITE_PASS', 'BTS_NEW'],
    ]) {
      const mixed = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
        name: 'ISS mieszane typy',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint:
          'https://discord.com/api/webhooks/123456789012345678/token',
        center: { lat: 52.2297, lon: 21.0122 },
        satellite_norad_id: 25544,
        event_types: eventTypes,
      })
      expect(mixed.status, JSON.stringify(eventTypes)).toBe(422)
      expect(mixed.json).toMatchObject({
        error: { code: 'satellite_target_conflict' },
      })
    }

    const id = (autoAdded.json as { id: string }).id
    const mixedPatch = await fixtureRequest(
      port,
      'PATCH',
      `/api/v1/watchdogs/${id}`,
      { event_types: ['STATION_NEW', 'SATELLITE_PASS'] },
    )
    expect(mixedPatch.status).toBe(422)
    expect(mixedPatch.json).toMatchObject({
      error: { code: 'satellite_target_conflict' },
    })

    const emptyTarget = await fixtureRequest(port, 'POST', '/api/v1/watchdogs', {
      name: 'Brak celu',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      event_types: ['STATION_NEW'],
    })
    expect(emptyTarget.status).toBe(400)
    expect(emptyTarget.json).toMatchObject({
      error: { code: 'validation_error' },
    })
    expect(
      (emptyTarget.json as { error: { message: string } }).error.message,
    ).toContain('satellite_norad_id')
  })

  it('does not revalidate an unchanged missing satellite target on an unrelated PATCH', async () => {
    const stale = {
      id: 'watchdog-stale-sat',
      name: 'Stary satelita',
      channel_type: 'DISCORD_WEBHOOK',
      target_endpoint:
        'https://discord.com/api/webhooks/123456789012345678/token',
      target_masked: false,
      center: { lat: 52.2297, lon: 21.0122 },
      radius_meters: null,
      teryt_code: null,
      station_id: null,
      station_name: null,
      bts_site_key: null,
      bts_operator_key: null,
      satellite_norad_id: 99999,
      satellite_name: null,
      satellite_min_elevation_deg: 10,
      satellite_notify_before_min: 15,
      freq_min_hz: null,
      freq_max_hz: null,
      event_types: ['SATELLITE_PASS'],
      is_active: true,
      quiet_hours_start_min: null,
      quiet_hours_end_min: null,
      quiet_hours_timezone: 'Europe/Warsaw',
      digest_enabled: false,
      digest_hour: 8,
      last_digest_at: null,
      last_fired_at: null,
      created_at: '2026-12-14T12:00:00Z',
      updated_at: '2026-12-14T12:00:00Z',
    }
    const seeded = await fixtureRequest(
      port,
      'POST',
      '/__fixtures/watchdogs/seed',
      { items: [stale] },
    )
    expect(seeded.status).toBe(204)

    const renamed = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/watchdogs/watchdog-stale-sat',
      { name: 'Zmieniona nazwa' },
    )
    expect(renamed.status).toBe(200)
    expect(renamed.json).toMatchObject({
      name: 'Zmieniona nazwa',
      satellite_norad_id: 99999,
    })

    const replaced = await fixtureRequest(
      port,
      'PATCH',
      '/api/v1/watchdogs/watchdog-stale-sat',
      { satellite_norad_id: 99999 },
    )
    expect(replaced.status).toBe(400)
    expect(replaced.json).toMatchObject({
      error: { code: 'satellite_not_found' },
    })

    const reset = await fixtureRequest(
      port,
      'POST',
      '/__fixtures/watchdogs/reset',
    )
    expect(reset.status).toBe(204)
    const listed = await fixtureRequest(port, 'GET', '/api/v1/watchdogs')
    expect(listed.json).toMatchObject({ total: 2 })
  })

  it('validates APRS export since as an integer hour window 1..48', async () => {
    for (const since of ['0', '49', '-1', '1.5', 'abc', '999999999999999999999']) {
      const response = await fixtureRequest(
        port,
        'GET',
        `/api/v1/export/dataset?resource=live-aprs&format=json&since=${encodeURIComponent(since)}`,
      )
      expect(response.status, since).toBe(400)
      expect(response.json, since).toMatchObject({
        error: { code: 'bad_request' },
      })
    }

    for (const since of ['', '  ', '1', '24', '48', '+2']) {
      const response = await fixtureRequest(
        port,
        'GET',
        `/api/v1/export/dataset?resource=live-aprs&format=json&since=${encodeURIComponent(since)}`,
      )
      expect(response.status, since).toBe(200)
      expect(response.json, since).toMatchObject({
        resource: 'live-aprs',
      })
    }
  })
})
