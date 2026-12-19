import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  FeatureFlagRow,
  FeatureFlagsResponse,
  UpdateFeatureFlagInput,
} from '@/types/api'

export const FLAGS_QUERY_KEY = ['admin', 'flags'] as const

/** Fetch the admin allowlisted operational flags. */
export function useFlags() {
  return useQuery<FeatureFlagsResponse>({
    queryKey: FLAGS_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<FeatureFlagsResponse>('/api/v1/admin/flags', { signal }),
    staleTime: 0,
  })
}

export interface UpdateFeatureFlagVariables extends UpdateFeatureFlagInput {
  key: string
}

/**
 * Toggle one flag through PATCH. The returned row replaces the cached row
 * immediately, then both the admin flags list and public `['config']` query
 * are invalidated so banners/maintenance state refresh without a reload.
 */
export function useUpdateFlag() {
  const queryClient = useQueryClient()

  return useMutation<FeatureFlagRow, Error, UpdateFeatureFlagVariables>({
    mutationFn: ({ key, enabled }) =>
      apiFetch<FeatureFlagRow>(
        `/api/v1/admin/flags/${encodeURIComponent(key)}`,
        { method: 'PATCH', body: { enabled } },
      ),
    onSuccess: (updated) => {
      queryClient.setQueryData<FeatureFlagsResponse>(
        FLAGS_QUERY_KEY,
        (current) =>
          current
            ? {
                flags: current.flags.map((flag) =>
                  flag.key === updated.key ? updated : flag,
                ),
              }
            : { flags: [updated] },
      )
      void queryClient.invalidateQueries({ queryKey: FLAGS_QUERY_KEY })
      void queryClient.invalidateQueries({ queryKey: ['config'] })
    },
  })
}
