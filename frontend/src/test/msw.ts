import { setupServer } from 'msw/node'

/**
 * Shared MSW server for component and hook tests.
 *
 * Feature tasks add handlers per test with `server.use(...)`; the default
 * server intentionally has no handlers so unexpected requests fail loudly.
 */
export const server = setupServer()
