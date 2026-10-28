import { http, HttpResponse } from 'msw'
import { setupServer } from 'msw/node'

/**
 * Default auth handlers for the shared MSW server.
 *
 * Tests that exercise login, session expiry, or roles override these with
 * `server.use(...)`; the defaults keep unrelated feature tests authenticated
 * as an admin without repeating the same handlers.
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
  http.post(
    '/api/v1/auth/change-password',
    () => new HttpResponse(null, { status: 204 }),
  ),
]

/**
 * Shared MSW server for component and hook tests.
 *
 * Feature tasks add handlers per test with `server.use(...)`; unexpected
 * requests fail loudly.
 */
export const server = setupServer(...authHandlers)
