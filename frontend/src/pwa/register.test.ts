import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { registerServiceWorker } from './register'

const originalServiceWorker = Object.getOwnPropertyDescriptor(
  navigator,
  'serviceWorker',
)

function installServiceWorker(
  register: (...args: unknown[]) => Promise<unknown>,
) {
  Object.defineProperty(navigator, 'serviceWorker', {
    configurable: true,
    writable: true,
    value: { register },
  })
}

function restoreServiceWorker() {
  if (originalServiceWorker) {
    Object.defineProperty(navigator, 'serviceWorker', originalServiceWorker)
  } else {
    Reflect.deleteProperty(navigator, 'serviceWorker')
  }
}

beforeEach(() => {
  vi.unstubAllEnvs()
  vi.spyOn(console, 'warn').mockImplementation(() => {})
})

afterEach(() => {
  restoreServiceWorker()
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
})

describe('registerServiceWorker', () => {
  it('registers /sw.js in production builds when the browser supports it', () => {
    const register = vi.fn(async () => ({}))
    installServiceWorker(register)
    vi.stubEnv('PROD', true)
    vi.stubEnv('VITE_FIXTURE_MODE', '')

    registerServiceWorker()

    expect(register).toHaveBeenCalledWith('/sw.js')
  })

  it('does not register in development or fixture builds', () => {
    const register = vi.fn(async () => ({}))
    installServiceWorker(register)

    vi.stubEnv('PROD', false)
    vi.stubEnv('VITE_FIXTURE_MODE', '')
    registerServiceWorker()
    expect(register).not.toHaveBeenCalled()

    vi.stubEnv('PROD', true)
    vi.stubEnv('VITE_FIXTURE_MODE', 'true')
    registerServiceWorker()
    expect(register).not.toHaveBeenCalled()
  })

  it('logs a failed registration without throwing', async () => {
    const failure = new Error('registration blocked')
    const register = vi.fn(async () => {
      throw failure
    })
    installServiceWorker(register)
    vi.stubEnv('PROD', true)
    vi.stubEnv('VITE_FIXTURE_MODE', '')

    expect(() => registerServiceWorker()).not.toThrow()
    await Promise.resolve()
    await Promise.resolve()

    expect(console.warn).toHaveBeenCalled()
  })

  it('does nothing when the browser has no service worker support', () => {
    Reflect.deleteProperty(navigator, 'serviceWorker')
    vi.stubEnv('PROD', true)
    vi.stubEnv('VITE_FIXTURE_MODE', '')

    expect(() => registerServiceWorker()).not.toThrow()
  })
})
