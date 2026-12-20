import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { apiFetch, type ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type {
  CreateSavedMapViewInput,
  SavedMapView,
  SavedMapViewsResponse,
  UpdateSavedMapViewInput,
} from '@/types/api'

export const SAVED_MAP_VIEWS_QUERY_KEY = ['me', 'map-views'] as const
export const SAVED_VIEW_NAME_MAX = 80

/** Saved map views owned by the current user, ordered by name. */
export function useSavedMapViews() {
  return useQuery<SavedMapViewsResponse>({
    queryKey: SAVED_MAP_VIEWS_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<SavedMapViewsResponse>('/api/v1/me/map-views', { signal }),
  })
}

function useInvalidateSavedViews() {
  const queryClient = useQueryClient()

  return () => queryClient.invalidateQueries({ queryKey: SAVED_MAP_VIEWS_QUERY_KEY })
}

export function useCreateMapView() {
  const invalidate = useInvalidateSavedViews()

  return useMutation<SavedMapView, ApiError, CreateSavedMapViewInput>({
    mutationFn: (input) =>
      apiFetch<SavedMapView>('/api/v1/me/map-views', {
        method: 'POST',
        body: input,
      }),
    onSuccess: async () => {
      toast.success('Zapisano widok.')
      await invalidate()
    },
    onError: (error) => {
      toast.error(apiErrorMessage(error, 'Nie udało się zapisać widoku.'))
    },
  })
}

export function useUpdateMapView() {
  const invalidate = useInvalidateSavedViews()

  return useMutation<
    SavedMapView,
    ApiError,
    { id: string; input: UpdateSavedMapViewInput }
  >({
    mutationFn: ({ id, input }) =>
      apiFetch<SavedMapView>(`/api/v1/me/map-views/${encodeURIComponent(id)}`, {
        method: 'PATCH',
        body: input,
      }),
    onSuccess: async () => {
      toast.success('Zmieniono nazwę widoku.')
      await invalidate()
    },
    onError: (error) => {
      toast.error(apiErrorMessage(error, 'Nie udało się zaktualizować widoku.'))
    },
  })
}

export function useDeleteMapView() {
  const invalidate = useInvalidateSavedViews()

  return useMutation<void, ApiError, string>({
    mutationFn: (id) =>
      apiFetch<void>(`/api/v1/me/map-views/${encodeURIComponent(id)}`, {
        method: 'DELETE',
      }),
    onSuccess: async () => {
      toast.success('Usunięto widok.')
      await invalidate()
    },
    onError: (error) => {
      toast.error(apiErrorMessage(error, 'Nie udało się usunąć widoku.'))
    },
  })
}
