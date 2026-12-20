import { http, HttpResponse } from 'msw'
import { setupServer } from 'msw/node'

/**
 * Default handlers for the shared MSW server.
 *
 * Tests that exercise login, session expiry, roles, or station data override
 * these with `server.use(...)`; the defaults keep unrelated feature tests
 * authenticated as an admin without repeating the same handlers.
 */
export const authHandlers = [
  http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'test-user', username: 'tester', role: 'admin' },
    }),
  ),
  http.post('/api/v1/auth/login', () =>
    HttpResponse.json({ user: { username: 'tester', role: 'admin' } }),
  ),
  http.post(
    '/api/v1/auth/logout',
    () => new HttpResponse(null, { status: 204 }),
  ),
  http.get('/api/v1/config', () =>
    HttpResponse.json({
      maintenance_mode: false,
      read_only_mode: false,
      features: { experimental_map_layers: false },
      version: null,
    }),
  ),
  http.post(
    '/api/v1/auth/change-password',
    () => new HttpResponse(null, { status: 204 }),
  ),
]

/** An empty station list for tests that only render the shell or the map. */
export const stationHandlers = [
  http.get('/api/v1/stations', () =>
    HttpResponse.json({ items: [], total: 0, limit: 100, offset: 0 }),
  ),
  /**
   * Every current station detail now loads its “W pobliżu” panel. A default
   * empty response keeps unrelated station-detail tests from hitting an
   * unhandled route; nearby-specific tests override it.
   */
  http.get('/api/v1/stations/:id/nearby', ({ params }) =>
    HttpResponse.json({
      station_id: params.id,
      radius_m: 5000,
      station_location: { lat: 52.2297, lon: 21.0122 },
      groups: [],
    }),
  ),
]

/** Default personal data handlers for unrelated map/shell tests. */
export const personalHandlers = [
  http.get('/api/v1/notifications/unread-count', () =>
    HttpResponse.json({ unread: 0 }),
  ),
  http.get('/api/v1/me/preferences', () =>
    HttpResponse.json({
      toast_enabled: true,
      sound_enabled: false,
      default_map_query: null,
      frequency_unit: 'auto',
      distance_unit: 'km',
      updated_at: '2026-12-14T12:00:00Z',
    }),
  ),
  http.get('/api/v1/me/map-views', () =>
    HttpResponse.json({ items: [] }),
  ),
  http.get('/api/v1/me/favorites', () =>
    HttpResponse.json({ items: [] }),
  ),
  http.get('/api/v1/watchdogs/feed-token', () =>
    HttpResponse.json({ enabled: false, created_at: null, last_used_at: null }),
  ),
  http.get('/api/v1/push/config', () =>
    HttpResponse.json({ enabled: false, vapid_public_key: null }),
  ),
  http.get('/api/v1/push/subscriptions', () =>
    HttpResponse.json({ items: [] }),
  ),
]

/**
 * Shared MSW server for component and hook tests.
 *
 * Feature tasks add handlers per test with `server.use(...)`; unexpected
 * requests fail loudly.
 */
export const server = setupServer(
  ...authHandlers,
  ...stationHandlers,
  ...personalHandlers,
)
