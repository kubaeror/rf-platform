import { QueryClient } from '@tanstack/react-query'

import { ApiError } from './api'

/**
 * Query defaults shared by the real app: one retry for transient failures,
 * never for an expired session, and no refetch on window focus.
 */
export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      queries: {
        retry: (failureCount, error) => {
          if (error instanceof ApiError && error.status === 401) {
            return false
          }

          return failureCount < 1
        },
        refetchOnWindowFocus: false,
      },
      mutations: {
        retry: false,
      },
    },
  })
}

export const queryClient = createQueryClient()
