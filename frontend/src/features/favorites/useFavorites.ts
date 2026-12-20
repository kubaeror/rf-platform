import {
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'
import { toast } from 'sonner'

import { mapHref } from '@/features/map/mapLinks'
import { routeTypeLabel } from '@/features/network/network'
import { apiFetch, type ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type {
  FavoriteEntityType,
  FavoriteItem,
  FavoritesResponse,
} from '@/types/api'

export const FAVORITES_QUERY_KEY = ['me', 'favorites'] as const

export function favoritesQueryKey(entityType?: FavoriteEntityType) {
  return [...FAVORITES_QUERY_KEY, entityType ?? 'all'] as const
}

/** Current user's favorites, optionally filtered to one entity type. */
export function useFavorites(entityType?: FavoriteEntityType) {
  return useQuery<FavoritesResponse>({
    queryKey: favoritesQueryKey(entityType),
    queryFn: ({ signal }) =>
      apiFetch<FavoritesResponse>('/api/v1/me/favorites', {
        query: entityType ? { entity_type: entityType } : undefined,
        signal,
      }),
  })
}

export interface AddFavoriteInput {
  entityType: FavoriteEntityType
  entityKey: string
  label?: string
}

export interface RemoveFavoriteInput {
  entityType: FavoriteEntityType
  entityKey: string
}

function sameFavorite(
  item: Pick<FavoriteItem, 'entity_type' | 'entity_key'>,
  entityType: FavoriteEntityType,
  entityKey: string,
) {
  return item.entity_type === entityType && item.entity_key === entityKey
}

type FavoritesSnapshot = Array<
  [ReturnType<typeof favoritesQueryKey>, FavoritesResponse | undefined]
>

function snapshotFavorites(
  queryClient: ReturnType<typeof useQueryClient>,
): FavoritesSnapshot {
  return queryClient
    .getQueriesData<FavoritesResponse>({ queryKey: FAVORITES_QUERY_KEY })
    .map(([key, data]) => [
      key as ReturnType<typeof favoritesQueryKey>,
      data,
    ])
}

export function useAddFavorite() {
  const queryClient = useQueryClient()

  return useMutation<FavoriteItem, ApiError, AddFavoriteInput, { previous: FavoritesSnapshot }>({
    mutationFn: ({ entityType, entityKey }) =>
      apiFetch<FavoriteItem>(
        `/api/v1/me/favorites/${entityType}/${encodeURIComponent(entityKey)}`,
        { method: 'PUT' },
      ),
    onMutate: async ({ entityType, entityKey, label }) => {
      await queryClient.cancelQueries({ queryKey: FAVORITES_QUERY_KEY })
      const previous = snapshotFavorites(queryClient)
      const optimistic: FavoriteItem = {
        entity_type: entityType,
        entity_key: entityKey,
        label: label ?? null,
        subtitle: null,
        available: true,
        created_at: new Date().toISOString(),
      }

      for (const [key, data] of previous) {
        if (!data) continue
        const filter = key[2]
        if (filter !== 'all' && filter !== entityType) continue
        if (data.items.some((item) => sameFavorite(item, entityType, entityKey))) {
          continue
        }
        queryClient.setQueryData<FavoritesResponse>(key, {
          ...data,
          items: [optimistic, ...data.items],
        })
      }

      return { previous }
    },
    onSuccess: () => {
      toast.success('Dodano do ulubionych.')
    },
    onError: (error, _variables, context) => {
      if (context?.previous) {
        for (const [key, data] of context.previous) {
          queryClient.setQueryData(key, data)
        }
      }
      toast.error(apiErrorMessage(error, 'Nie udało się dodać do ulubionych.'))
    },
    onSettled: async () => {
      await queryClient.invalidateQueries({ queryKey: FAVORITES_QUERY_KEY })
    },
  })
}

export function useRemoveFavorite() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, RemoveFavoriteInput, { previous: FavoritesSnapshot }>({
    mutationFn: ({ entityType, entityKey }) =>
      apiFetch<void>(
        `/api/v1/me/favorites/${entityType}/${encodeURIComponent(entityKey)}`,
        { method: 'DELETE' },
      ),
    onMutate: async ({ entityType, entityKey }) => {
      await queryClient.cancelQueries({ queryKey: FAVORITES_QUERY_KEY })
      const previous = snapshotFavorites(queryClient)

      for (const [key, data] of previous) {
        if (!data) continue
        if (!data.items.some((item) => sameFavorite(item, entityType, entityKey))) {
          continue
        }
        queryClient.setQueryData<FavoritesResponse>(key, {
          ...data,
          items: data.items.filter(
            (item) => !sameFavorite(item, entityType, entityKey),
          ),
        })
      }

      return { previous }
    },
    onSuccess: () => {
      toast.success('Usunięto z ulubionych.')
    },
    onError: (error, _variables, context) => {
      if (context?.previous) {
        for (const [key, data] of context.previous) {
          queryClient.setQueryData(key, data)
        }
      }
      toast.error(apiErrorMessage(error, 'Nie udało się usunąć z ulubionych.'))
    },
    onSettled: async () => {
      await queryClient.invalidateQueries({ queryKey: FAVORITES_QUERY_KEY })
    },
  })
}

/**
 * The backend stores network ASN favorites by `network_asns.id`, while the
 * routing URL `asn` parameter expects the ASN number. The favorite projection
 * exposes the number as `subtitle: "AS<number>"`; fall back to the routing tab
 * when it is absent so we never open a wrong/404 ASN.
 */
function networkAsnNumberFromSubtitle(
  subtitle: string | null | undefined,
): string | null {
  const match = /^AS(\d{1,10})$/i.exec(subtitle?.trim() ?? '')
  if (!match) {
    return null
  }
  const numeric = Number(match[1])
  if (
    !Number.isSafeInteger(numeric) ||
    numeric < 1 ||
    numeric > 4_294_967_295
  ) {
    return null
  }
  return String(numeric)
}

/** Link target for an available favorite; `null` when it cannot be opened. */
export function favoriteHref(item: FavoriteItem): string | null {
  if (!item.available) {
    return null
  }

  switch (item.entity_type) {
    case 'STATION':
      return mapHref({ station: item.entity_key, layers: ['stations'] })
    case 'BTS_SITE':
      return `/bts?site=${encodeURIComponent(item.entity_key)}`
    case 'REPEATER':
      return mapHref({ live: { kind: 'repeater', id: item.entity_key } })
    case 'NETWORK_CITY':
      return `/network?tab=cities&city=${encodeURIComponent(item.entity_key)}`
    case 'NETWORK_ROUTE':
      return `/network?tab=routes&route=${encodeURIComponent(item.entity_key)}`
    case 'NETWORK_IXP':
      return '/network?tab=ixps'
    case 'NETWORK_ASN': {
      const asnNumber = networkAsnNumberFromSubtitle(item.subtitle)
      return asnNumber
        ? `/network?tab=routing&asn=${encodeURIComponent(asnNumber)}`
        : '/network?tab=routing'
    }
    case 'NETWORK_LANDING':
      return '/network?tab=landings'
    case 'NETWORK_FACILITY':
      return `/network?tab=facilities&facility=${encodeURIComponent(item.entity_key)}`
  }
}

export function favoriteDisplayLabel(item: FavoriteItem): string {
  return item.label?.trim() || item.entity_key
}

/**
 * User-facing favorite subtitle. Network route favorites expose the raw
 * `route_type` enum as `subtitle`, so localize it instead of leaking the enum;
 * unknown values fall back to a safe label.
 */
export function favoriteSubtitle(item: FavoriteItem): string | null {
  if (item.entity_type === 'NETWORK_ROUTE') {
    const subtitle = item.subtitle?.trim()
    return subtitle ? routeTypeLabel(subtitle) : null
  }
  return item.subtitle
}

export const FAVORITE_GROUP_ORDER: readonly FavoriteEntityType[] = [
  'STATION',
  'BTS_SITE',
  'REPEATER',
  'NETWORK_CITY',
  'NETWORK_ROUTE',
  'NETWORK_IXP',
  'NETWORK_ASN',
  'NETWORK_LANDING',
  'NETWORK_FACILITY',
]

export const FAVORITE_GROUP_LABELS: Record<FavoriteEntityType, string> = {
  STATION: 'Stacje',
  BTS_SITE: 'BTS',
  REPEATER: 'Przemienniki',
  NETWORK_CITY: 'Miasta',
  NETWORK_ROUTE: 'Trasy',
  NETWORK_IXP: 'IXP',
  NETWORK_ASN: 'ASN',
  NETWORK_LANDING: 'Punkty lądowania',
  NETWORK_FACILITY: 'Obiekty sieci',
}
