import { QueryClient } from '@tanstack/react-query'

import { ApiError } from './api'

function isAbortError(error: unknown): boolean {
  return (
    typeof error === 'object' &&
    error !== null &&
    'name' in error &&
    (error as { name?: unknown }).name === 'AbortError'
  )
}

function isNetworkFetchError(error: unknown): boolean {
  if (!(error instanceof TypeError)) {
    return false
  }

  const message = error.message.toLowerCase()
  return (
    message.includes('fetch') ||
    message.includes('network') ||
    message.includes('load failed')
  )
}

/**
 * Retry only known transient failures (network fetch errors and 5xx
 * responses), at most once. Client errors, rate limits, aborts, and arbitrary
 * programmer errors fail immediately so the UI can show the real problem
 * without waiting through retries.
 */
export function shouldRetryQuery(
  failureCount: number,
  error: unknown,
): boolean {
  if (failureCount >= 1) {
    return false
  }

  if (isAbortError(error)) {
    return false
  }

  if (error instanceof ApiError) {
    return error.status >= 500 && error.status <= 599
  }

  return isNetworkFetchError(error)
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
