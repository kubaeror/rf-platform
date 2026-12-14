import { afterAll, afterEach, beforeAll } from 'vitest'

import '@testing-library/jest-dom/vitest'

import { cleanup, configure } from '@testing-library/react'

import { server } from './msw'

// Route components are lazy-loaded, so the first render of a route waits for a
// dynamic import. Cold transforms under parallel workers can exceed the 1s
// Testing Library default. This stays global because nearly every feature test
// renders a lazy route through <App/>; individual find-by timeouts would be
// easy to miss and would not change the behavioral assertions. The trade-off is
// recorded as an accepted risk in
// docs/superpowers/plans/2026-11-03-deferred-register.md.
configure({ asyncUtilTimeout: 20000 })

beforeAll(() => {
  // jsdom has no canvas implementation; stub it so components that probe a
  // 2D context do not print "Not implemented" noise during the suite.
  Object.defineProperty(HTMLCanvasElement.prototype, 'getContext', {
    configurable: true,
    value: () => null,
  })
})

beforeAll(() => {
  // Radix Popper (Tooltip, Popover) observes trigger sizes in a layout effect.
  if (typeof globalThis.ResizeObserver === 'undefined') {
    class ResizeObserverStub {
      observe() {}
      unobserve() {}
      disconnect() {}
    }

    globalThis.ResizeObserver =
      ResizeObserverStub as unknown as typeof ResizeObserver
  }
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
