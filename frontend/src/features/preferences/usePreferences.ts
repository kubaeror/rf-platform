import {
  useMutation,
  useQuery,
  useQueryClient,
  type QueryClient,
} from '@tanstack/react-query'

import { apiFetch, type ApiError } from '@/lib/api'
import type {
  UpdateUserPreferencesInput,
  UserPreferences,
} from '@/types/api'

export const PREFERENCES_QUERY_KEY = ['me', 'preferences'] as const

/**
 * Client-side mutation sequence per query client. Server `updated_at` values
 * can collide within a millisecond (or be synthetic/invalid), so ordering is
 * tracked by the order PATCH requests were issued instead.
 */
const requestSequenceByClient = new WeakMap<QueryClient, number>()
const appliedRequestSequenceByClient = new WeakMap<QueryClient, number>()

function nextRequestSequence(queryClient: QueryClient): number {
  const next = (requestSequenceByClient.get(queryClient) ?? 0) + 1
  requestSequenceByClient.set(queryClient, next)
  return next
}

function appliedRequestSequence(queryClient: QueryClient): number {
  return appliedRequestSequenceByClient.get(queryClient) ?? 0
}

/**
 * Current user's preferences. `enabled = false` keeps the query idle (used by
 * the global alert stream before authentication resolves).
 */
export function usePreferences(enabled = true) {
  return useQuery<UserPreferences>({
    queryKey: PREFERENCES_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<UserPreferences>('/api/v1/me/preferences', { signal }),
    enabled,
  })
}

/**
 * PATCH a subset of preferences and write the returned full object into the
 * cache so every consumer sees the saved values immediately.
 */
export function useUpdatePreferences() {
  const queryClient = useQueryClient()

  return useMutation<
    UserPreferences,
    ApiError,
    UpdateUserPreferencesInput,
    { requestSeq: number }
  >({
    mutationFn: (input) =>
      apiFetch<UserPreferences>('/api/v1/me/preferences', {
        method: 'PATCH',
        body: input,
      }),
    onMutate: () => ({
      requestSeq: nextRequestSequence(queryClient),
    }),
    onSuccess: (updated, _variables, onMutateResult) => {
      // Overlapping PATCHes can resolve out of order; only a response issued
      // after the last successfully applied request may update the cache, even
      // when timestamps are equal or non-monotonic. A failed newer request
      // does not advance the applied sequence, so an earlier successful
      // response can still fill the cache.
      if (
        !onMutateResult ||
        onMutateResult.requestSeq <= appliedRequestSequence(queryClient)
      ) {
        return
      }
      appliedRequestSequenceByClient.set(
        queryClient,
        onMutateResult.requestSeq,
      )
      queryClient.setQueryData(PREFERENCES_QUERY_KEY, updated)
    },
  })
}
