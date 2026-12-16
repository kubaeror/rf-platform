import { describe, expect, it } from 'vitest'

import { ApiError } from './api'
import { createQueryClient, shouldRetryQuery } from './queryClient'

describe('query client retry policy', () => {
  it('retries transient server and network failures once', () => {
    expect(shouldRetryQuery(0, new ApiError(500, 'internal_error'))).toBe(true)
    expect(shouldRetryQuery(0, new ApiError(503, 'unavailable'))).toBe(true)
    expect(shouldRetryQuery(0, new TypeError('Failed to fetch'))).toBe(true)

    expect(shouldRetryQuery(1, new ApiError(500, 'internal_error'))).toBe(false)
    expect(shouldRetryQuery(1, new TypeError('Failed to fetch'))).toBe(false)
  })

  it.each([400, 401, 403, 404, 409, 422, 429])(
    'never retries non-transient HTTP %i',
    (status) => {
      expect(shouldRetryQuery(0, new ApiError(status, 'client_error'))).toBe(
        false,
      )
    },
  )

  it('never retries aborts, including plain Error objects named AbortError', () => {
    const plainAbort = new Error('request aborted')
    plainAbort.name = 'AbortError'

    expect(shouldRetryQuery(0, plainAbort)).toBe(false)
    expect(
      shouldRetryQuery(0, new DOMException('aborted', 'AbortError')),
    ).toBe(false)
    expect(
      shouldRetryQuery(0, new DOMException('timed out', 'TimeoutError')),
    ).toBe(false)
  })

  it('does not retry arbitrary programmer errors or non-network TypeErrors', () => {
    expect(shouldRetryQuery(0, new Error('unexpected null'))).toBe(false)
    expect(
      shouldRetryQuery(0, new TypeError('cannot read properties of undefined')),
    ).toBe(false)
    expect(shouldRetryQuery(0, 'raw failure')).toBe(false)
    expect(shouldRetryQuery(0, { status: 500 })).toBe(false)
  })

  it('retries network fetch TypeErrors once', () => {
    expect(shouldRetryQuery(0, new TypeError('Failed to fetch'))).toBe(true)
    expect(shouldRetryQuery(0, new TypeError('fetch failed'))).toBe(true)
    expect(shouldRetryQuery(1, new TypeError('Failed to fetch'))).toBe(false)
  })

  it('configures query defaults with the transient retry policy', () => {
    const client = createQueryClient()
    const defaults = client.getDefaultOptions()

    expect(defaults.queries?.retry).toBe(shouldRetryQuery)
    expect(defaults.queries?.refetchOnWindowFocus).toBe(false)
    expect(defaults.mutations?.retry).toBe(false)
  })
})
