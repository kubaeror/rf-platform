import {
  keepPreviousData,
  useMutation,
  useQuery,
  useQueryClient,
} from '@tanstack/react-query'

import { saveBlob } from '@/features/export/download'
import { apiDownload, apiFetch, type ApiError } from '@/lib/api'
import type {
  NetworkAdminOverview,
  NetworkConflictCandidate,
  NetworkCurationCreateRequest,
  NetworkCurationRule,
  NetworkExportDataset,
  NetworkExportFormat,
  NetworkExportInput,
  NetworkImportRunSummary,
  Page,
} from '@/types/api'

export const NETWORK_ADMIN_QUERY_KEY = ['admin', 'network'] as const

export const CURATION_ACTION_LABELS: Record<string, string> = {
  SUPPRESS: 'Ukryj',
  MERGE: 'Scal',
  APPROXIMATE: 'Przybliż',
  DISMISS_CONFLICT: 'Odrzuć konflikt',
}

export function curationActionLabel(action: string): string {
  return CURATION_ACTION_LABELS[action] ?? 'Nieznana akcja'
}

export function useNetworkAdminOverview() {
  return useQuery<NetworkAdminOverview>({
    queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'overview'],
    queryFn: ({ signal }) =>
      apiFetch<NetworkAdminOverview>('/api/admin/network/overview', {
        signal,
      }),
  })
}

export interface NetworkAdminImportRunsParams {
  source?: string
  status?: string
  limit?: number
  offset?: number
}

export function useNetworkAdminImportRuns(
  params: NetworkAdminImportRunsParams = {},
) {
  return useQuery<Page<NetworkImportRunSummary>>({
    queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'import-runs', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<NetworkImportRunSummary>>(
        '/api/admin/network/import-runs',
        { query: params, signal },
      ),
    placeholderData: keepPreviousData,
  })
}

export function useNetworkAdminConflicts() {
  return useQuery<NetworkConflictCandidate[]>({
    queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'conflicts'],
    queryFn: ({ signal }) =>
      apiFetch<NetworkConflictCandidate[]>(
        '/api/admin/network/conflicts',
        { signal },
      ),
  })
}

export function useNetworkAdminRules() {
  return useQuery<NetworkCurationRule[]>({
    queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'rules'],
    queryFn: ({ signal }) =>
      apiFetch<NetworkCurationRule[]>('/api/admin/network/rules', { signal }),
  })
}

function useInvalidateNetworkAdminCuration() {
  const queryClient = useQueryClient()
  return () => {
    void queryClient.invalidateQueries({
      queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'overview'],
    })
    void queryClient.invalidateQueries({
      queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'conflicts'],
    })
    void queryClient.invalidateQueries({
      queryKey: [...NETWORK_ADMIN_QUERY_KEY, 'rules'],
    })
  }
}

export function useCreateNetworkCuration() {
  const invalidate = useInvalidateNetworkAdminCuration()
  return useMutation<
    NetworkCurationRule,
    ApiError,
    NetworkCurationCreateRequest
  >({
    mutationFn: (input) =>
      apiFetch<NetworkCurationRule>('/api/admin/network/curation', {
        method: 'POST',
        body: input,
      }),
    onSuccess: invalidate,
  })
}

export function useDeleteNetworkCuration() {
  const invalidate = useInvalidateNetworkAdminCuration()
  return useMutation<NetworkCurationRule, ApiError, number>({
    mutationFn: (id) =>
      apiFetch<NetworkCurationRule>(`/api/admin/network/curation/${id}`, {
        method: 'DELETE',
      }),
    onSuccess: invalidate,
  })
}

export function defaultNetworkExportFilename(
  dataset: NetworkExportDataset,
  format: NetworkExportFormat,
  now: Date = new Date(),
): string {
  const date = now.toISOString().slice(0, 10).replaceAll('-', '')
  const extension = format === 'csv' ? 'csv' : 'geojson'
  return `rf-network-${dataset}-${date}.${extension}`
}

/**
 * Download an admin network export through the authenticated download helper.
 * Uses the API `Content-Disposition` filename and falls back to the documented
 * `rf-network-<dataset>-<YYYYMMDD>.<ext>` pattern when the header is absent.
 */
export async function downloadNetworkExport(
  input: NetworkExportInput,
): Promise<{ blob: Blob; filename: string }> {
  const query: Record<string, string> = {
    dataset: input.dataset,
    format: input.format,
  }
  const source = input.source?.trim()
  const country = input.country?.trim()
  if (source) {
    query.source = source
  }
  if (country) {
    query.country = country
  }
  const { blob, filename } = await apiDownload(
    '/api/admin/network/export',
    query,
    { accept: input.format === 'csv' ? 'text/csv' : 'application/geo+json' },
  )
  const resolvedFilename =
    filename && filename !== 'download'
      ? filename
      : defaultNetworkExportFilename(input.dataset, input.format)
  saveBlob(blob, resolvedFilename)
  return { blob, filename: resolvedFilename }
}
