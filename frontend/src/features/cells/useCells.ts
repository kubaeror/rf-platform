import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useCallback, useState } from 'react'

import { apiFetch } from '@/lib/api'
import type { CellSitesParams, CellSitesResponse } from '@/types/api'

/** Paginated active OpenCelliD cells inside the required bbox. */
export function useCellSites(
  params: CellSitesParams,
  options: { enabled?: boolean } = {},
) {
  return useQuery<CellSitesResponse>({
    queryKey: ['cell-sites', params],
    queryFn: ({ signal }) =>
      apiFetch<CellSitesResponse>('/api/v1/cell-sites', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
    enabled: options.enabled ?? true,
  })
}

/**
 * Offset scoped to the active radio/MNC/bbox key. A filter or map-view change
 * reads as page zero before the next query runs, so an old page cannot issue a
 * wasted request or show an empty page from the previous area.
 */
export function useCellsOffset(filterKey: string) {
  const [state, setState] = useState({ key: filterKey, offset: 0 })

  if (state.key !== filterKey) {
    setState({ key: filterKey, offset: 0 })
  }

  const offset = state.key === filterKey ? state.offset : 0

  const setOffset = useCallback(
    (nextOffset: number) => {
      setState((previous) =>
        previous.key === filterKey && previous.offset === nextOffset
          ? previous
          : { key: filterKey, offset: nextOffset },
      )
    },
    [filterKey],
  )

  return [offset, setOffset] as const
}
