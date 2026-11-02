import { afterAll, afterEach, beforeAll } from 'vitest'

import '@testing-library/jest-dom/vitest'

import { cleanup, configure } from '@testing-library/react'

import { server } from './msw'

// Route components are lazy-loaded, so the first render of a route waits for a
// dynamic import. Cold transforms under parallel workers can exceed the 1s
// Testing Library default.
configure({ asyncUtilTimeout: 10000 })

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
