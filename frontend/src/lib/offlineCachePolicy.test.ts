import { describe, expect, it } from 'vitest'

import { cachePolicyForApiPath } from './offlineCachePolicy'

const HOUR = 60 * 60 * 1000
const DAY = 24 * HOUR
const WEEK = 7 * DAY

function expectPolicy(path: string, maxAgeMs: number) {
  expect(cachePolicyForApiPath(path), path).toEqual({ maxAgeMs })
}

function expectDenied(path: string) {
  expect(cachePolicyForApiPath(path), path).toBeNull()
}

describe('cachePolicyForApiPath', () => {
  it('allows station list, detail, history, nearby, and diff with their TTLs', () => {
    const id = '11111111-1111-4111-8111-111111111111'

    expectPolicy('/api/v1/stations', WEEK)
    expectPolicy('/api/v1/stations/', WEEK)
    expectPolicy(`/api/v1/stations/${id}`, WEEK)
    expectPolicy(`/api/v1/stations/${id}/history`, WEEK)
    expectPolicy(`/api/v1/stations/${id}/nearby`, DAY)
    expectPolicy('/api/v1/stations/diff', DAY)
    expectPolicy('/api/v1/stations/station-1', WEEK)
  })

  it('allows BTS list, detail, and events', () => {
    expectPolicy('/api/v1/bts', WEEK)
    expectPolicy('/api/v1/bts/', WEEK)
    expectPolicy('/api/v1/bts/uke%3A1111111111111111', WEEK)
    expectPolicy('/api/v1/bts/events', DAY)
  })

  it('allows live endpoints for 24 hours', () => {
    for (const path of [
      '/api/v1/live/repeaters',
      '/api/v1/live/repeaters/repeater-1',
      '/api/v1/live/sondes',
      '/api/v1/live/sondes/S1234567',
      '/api/v1/live/aprs',
      '/api/v1/live/aprs/SP5ABC',
      '/api/v1/live/mesh-nodes',
      '/api/v1/live/mesh-nodes/node-1',
      '/api/v1/live/web-sdrs',
      '/api/v1/live/summary',
    ]) {
      expectPolicy(path, DAY)
    }
  })

  it('allows propagation endpoints for 6 hours', () => {
    expectPolicy('/api/v1/propagation/summary', 6 * HOUR)
    expectPolicy('/api/v1/propagation/drap/grid', 6 * HOUR)
    expectPolicy('/api/v1/propagation/observations', 6 * HOUR)
  })

  it('allows analytics coverage and derived BTS endpoints for 24 hours', () => {
    expectPolicy('/api/v1/analytics/coverage', DAY)
    expectPolicy('/api/v1/analytics/coverage/trends', DAY)
    expectPolicy('/api/v1/analytics/coverage/regions', DAY)
    expectPolicy('/api/v1/analytics/bts', DAY)
  })

  it('allows open data endpoints for 7 days', () => {
    for (const path of [
      '/api/v1/external-operators',
      '/api/v1/external-links',
      '/api/v1/equipment',
      '/api/v1/equipment/equip-1',
      '/api/v1/numbering-plans',
      '/api/v1/satellites',
      '/api/v1/satellites/25544',
      '/api/v1/satellites/25544/passes',
      '/api/v1/lorawan/gateways',
      '/api/v1/environment/air-quality/stations',
      '/api/v1/environment/air-quality/summary',
      '/api/v1/broadcast/dab/sites',
      '/api/v1/broadcast/dvb/networks',
      '/api/v1/amateur/nodes',
      '/api/v1/maritime/zones',
      '/api/infra/v1/probes',
      '/api/infra/v1/sources',
      '/api/v1/data-sources',
    ]) {
      expectPolicy(path, WEEK)
    }
  })

  it('denies every excluded personal, administrative, or binary category', () => {
    for (const path of [
      '/api/v1/auth/me',
      '/api/v1/auth/login',
      '/api/v1/auth/logout',
      '/api/v1/me/favorites',
      '/api/v1/me/map-views',
      '/api/v1/me/map-views/view-1',
      '/api/v1/watchdogs',
      '/api/v1/watchdogs/watchdog-1',
      '/api/v1/watchdogs/watchdog-1/events',
      '/api/v1/watchdogs/feed-token',
      '/api/v1/push/config',
      '/api/v1/push/subscriptions',
      '/api/v1/admin/users',
      '/api/v1/admin/data-status',
      '/api/v1/events/stream',
      '/api/v1/events',
      '/api/v1/feeds/watchdogs/token.atom',
      '/api/v1/search',
      '/api/v1/export/stations',
      '/api/v1/export/manifest',
      '/api/v1/map/tiles/stations/1/2/3.mvt',
    ]) {
      expectDenied(path)
    }
  })

  it('denies paths outside /api/, unknown endpoints, and imprecise prefixes', () => {
    for (const path of [
      '',
      '/health',
      '/ready',
      '/api',
      '/api/v2/stations',
      '/static/api/v1/stations',
      '/api/v1/scan',
      '/api/v1/los',
      '/api/v1/analytics/other',
      '/api/v1/stations-other',
      '/api/v1/stations/abc/unknown',
      '/api/v1/stations/diff/history',
      '/api/v1/bts/site/extra',
      '/api/v1/live/unknown',
      '/api/v1/propagation',
      '/api/v1/propagation/',
      '/api/v1/external-',
    ]) {
      expectDenied(path)
    }
  })

  it('strips a query string before matching but keeps the same allowlist decision', () => {
    expectPolicy('/api/v1/stations?q=alpha', WEEK)
    expectPolicy('/api/v1/stations/station-1?as_of=2026-09-30', WEEK)
    expectDenied('/api/v1/auth/me?x=1')
  })
})
