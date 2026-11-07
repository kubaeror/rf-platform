import { afterAll, afterEach, beforeAll } from 'vitest'

import '@testing-library/jest-dom/vitest'

import { cleanup, configure } from '@testing-library/react'

import { server } from './msw'

// The global ceiling is a safety net. Genuine cold-transform cases carry an
// explicit per-test override instead of widening this for every lazy route.
// Any remaining global accommodation is recorded as an accepted risk in
// docs/superpowers/plans/2026-11-03-deferred-register.md.
configure({ asyncUtilTimeout: 5000 })

beforeAll(() => {
  // jsdom has no canvas implementation; stub it so components that probe a
  // 2D context do not print "Not implemented" noise during the suite.
  Object.defineProperty(HTMLCanvasElement.prototype, 'getContext', {
    configurable: true,
    value: () => null,
  })
})

beforeAll(() => {
  server.listen({ onUnhandledFrame: 'error' })
})

afterEach(() => {
  cleanup()
  server.resetHandlers()
})

afterAll(() => {
  server.close()
})
