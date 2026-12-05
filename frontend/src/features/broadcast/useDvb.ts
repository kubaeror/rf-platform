import { keepPreviousData, useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  BroadcastNetworksParams,
  BroadcastNetworksResponse,
  BroadcastSitesParams,
  BroadcastSitesResponse,
  BroadcastSummary,
} from '@/types/api'

/** The API clamps a site page to 200 rows. */
export const DVB_SCOPE_PAGE_SIZE = 200

/**
 * Safety cap for the client-side scope filter. The current full DVB set is
 * ~629 sites; a larger set is not silently truncated, the list shows an
 * explicit warning instead.
 */
export const DVB_SCOPE_SITE_CAP = 1000

/**
 * A scope query can be incomplete when a later page returns fewer rows than
 * the first page promised. The list must not report a partial set as complete.
 */
export interface DvbScopeSitesResponse extends BroadcastSitesResponse {
  partial: boolean
}

/** DVB-T/T2 summary counts and source freshness. */
export function useDvbSummary() {
  return useQuery<BroadcastSummary>({
    queryKey: ['open-data-dvb-summary'],
    queryFn: ({ signal }) =>
      apiFetch<BroadcastSummary>('/api/v1/broadcast/dvb/summary', {
        signal,
      }),
  })
}

/** Visible DVB-T/T2 networks for the network filter. */
export function useDvbNetworks(params: BroadcastNetworksParams = {}) {
  return useQuery<BroadcastNetworksResponse>({
    queryKey: ['open-data-dvb-networks', params],
    queryFn: ({ signal }) =>
      apiFetch<BroadcastNetworksResponse>('/api/v1/broadcast/dvb/networks', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated current DVB-T/T2 sites with search, voivodeship and network filters. */
export function useDvbSites(
  params: BroadcastSitesParams,
  enabled = true,
) {
  return useQuery<BroadcastSitesResponse>({
    queryKey: ['open-data-dvb-sites', params, enabled],
    enabled,
    queryFn: ({ signal }) =>
      apiFetch<BroadcastSitesResponse>('/api/v1/broadcast/dvb/sites', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/**
 * Fetch the complete current DVB site set for the client-side scope filter.
 *
 * Scope is not a server-side site filter (a site can carry several network
 * labels), and the API caps a page at 200 rows while the DVB set is ~629.
 * Loop over the remaining offsets, but stop before fetching when the first
 * response reports more rows than the safety cap.
 */
export function useDvbScopeSites(
  params: BroadcastSitesParams,
  enabled = true,
) {
  return useQuery<DvbScopeSitesResponse>({
    queryKey: ['open-data-dvb-scope-sites', params, enabled],
    enabled,
    queryFn: async ({ signal }) => {
      const fetchPage = (offset: number) =>
        apiFetch<BroadcastSitesResponse>('/api/v1/broadcast/dvb/sites', {
          query: {
            ...params,
            limit: DVB_SCOPE_PAGE_SIZE,
            offset,
          },
          signal,
        })

      const first = await fetchPage(0)

      if (first.total > DVB_SCOPE_SITE_CAP) {
        return { ...first, partial: first.items.length !== first.total }
      }

      const items = [...first.items]

      for (
        let offset = DVB_SCOPE_PAGE_SIZE;
        offset < first.total;
        offset += DVB_SCOPE_PAGE_SIZE
      ) {
        const page = await fetchPage(offset)
        items.push(...page.items)

        if (page.items.length === 0) {
          break
        }
      }

      return {
        ...first,
        items,
        limit: items.length,
        offset: 0,
        partial: items.length !== first.total,
      }
    },
    placeholderData: keepPreviousData,
  })
}
