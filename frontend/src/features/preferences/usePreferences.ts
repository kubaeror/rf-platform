import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch, type ApiError } from '@/lib/api'
import type {
  UpdateUserPreferencesInput,
  UserPreferences,
} from '@/types/api'

export const PREFERENCES_QUERY_KEY = ['me', 'preferences'] as const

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

  return useMutation<UserPreferences, ApiError, UpdateUserPreferencesInput>({
    mutationFn: (input) =>
      apiFetch<UserPreferences>('/api/v1/me/preferences', {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: (updated) => {
      const current = queryClient.getQueryData<UserPreferences>(
        PREFERENCES_QUERY_KEY,
      )
      if (current) {
        const currentTime = Date.parse(current.updated_at)
        const updatedTime = Date.parse(updated.updated_at)
        // Responses from overlapping PATCHes can arrive out of order; never
        // let an older server snapshot overwrite a newer cached one.
        if (
          Number.isFinite(currentTime) &&
          Number.isFinite(updatedTime) &&
          updatedTime < currentTime
        ) {
          return
        }
      }
      queryClient.setQueryData(PREFERENCES_QUERY_KEY, updated)
    },
  })
}
