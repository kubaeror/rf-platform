import { QueryClient } from '@tanstack/react-query'

import { ApiError } from './api'

/**
 * Retry only transient failures (network errors and 5xx responses), at most
 * once. Client errors and rate limits fail immediately so the UI can show the
 * real problem without waiting through retries.
 */
export function shouldRetryQuery(
  failureCount: number,
  error: unknown,
): boolean {
  if (failureCount >= 1) {
    return false
  }

  if (error instanceof ApiError) {
    return error.status >= 500 && error.status <= 599
  }

  if (typeof DOMException !== 'undefined' && error instanceof DOMException) {
    return error.name !== 'AbortError'
  }

  return true
}

/**
 * Query defaults shared by the real app: one retry for transient failures and
 * no refetch on window focus.
 */
export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: shouldRetryQuery,
        refetchOnWindowFocus: false,
      },
      mutations: {
        retry: false,
      },
    },
  })
}

export const queryClient = createQueryClient()
