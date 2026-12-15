import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { apiDownload, apiFetch, apiUpload, type ApiError } from '@/lib/api'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type {
  ManualImportStatus,
  ManualImportSummary,
  ManualImportsResponse,
} from '@/types/api'

import { RawCode } from '../adminLabels'
import { formatByteSize } from '../data-status/useDataStatus'

export const MANUAL_IMPORTS_REFETCH_INTERVAL_MS = 15_000
export const MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS = 250
export const MANUAL_IMPORTS_PAGE_SIZE = 20

export const MANUAL_IMPORT_STATUSES: ManualImportStatus[] = [
  'UPLOADED',
  'PARSING',
  'SUCCEEDED',
  'FAILED',
]

export function manualImportStatusLabel(status: string): string {
  return labelOf('manualImportStatus', status)
}

export function manualImportStatusTone(status: string): StatusTone {
  if (status === 'FAILED') {
    return 'danger'
  }
  if (status === 'SUCCEEDED') {
    return 'success'
  }
  if (status === 'PARSING') {
    return 'info'
  }
  return 'warning'
}

export function manualImportStatusVariant(status: string) {
  if (status === 'FAILED') {
    return 'destructive' as const
  }
  if (status === 'SUCCEEDED') {
    return 'success' as const
  }
  if (status === 'PARSING') {
    return 'default' as const
  }
  return 'secondary' as const
}

export function ManualImportStatusBadge({ status }: { status: string }) {
  const known = isKnownLabel('manualImportStatus', status)

  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <StatusBadge tone={manualImportStatusTone(status)}>
        {manualImportStatusLabel(status)}
      </StatusBadge>
      {!known ? <RawCode>{status}</RawCode> : null}
    </span>
  )
}

export function formatImportBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return EMPTY_VALUE
  }

  return formatByteSize(bytes)
}

export function shortSha(sha: string): string {
  return sha.slice(0, 12)
}

export interface ManualImportsParams {
  source?: string
  status?: string
  q?: string
  limit?: number
  offset?: number
}

export function useManualImports(params: ManualImportsParams = {}) {
  return useQuery<ManualImportsResponse>({
    queryKey: ['manual-imports', params],
    queryFn: ({ signal }) =>
      apiFetch<ManualImportsResponse>('/api/v1/admin/manual-imports', {
        query: params,
        signal,
      }),
    refetchInterval: MANUAL_IMPORTS_REFETCH_INTERVAL_MS,
  })
}

export function useUploadManualImport() {
  const queryClient = useQueryClient()

  return useMutation<
    ManualImportSummary,
    ApiError,
    { source: string; form: FormData }
  >({
    mutationFn: ({ source, form }) =>
      apiUpload<ManualImportSummary>(
        `/api/v1/admin/manual-imports/${encodeURIComponent(source)}/upload`,
        form,
      ),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['manual-imports'] })
    },
  })
}

export function useRetryManualImport() {
  const queryClient = useQueryClient()

  return useMutation<ManualImportSummary, ApiError, number>({
    mutationFn: (id) =>
      apiFetch<ManualImportSummary>(
        `/api/v1/admin/manual-imports/${id}/retry`,
        { method: 'POST' },
      ),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['manual-imports'] })
    },
  })
}

export function useDeleteManualImport() {
  const queryClient = useQueryClient()

  return useMutation<void, ApiError, number>({
    mutationFn: (id) =>
      apiFetch<void>(`/api/v1/admin/manual-imports/${id}`, {
        method: 'DELETE',
      }),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: ['manual-imports'] })
    },
  })
}

/** Download one archived import and return its blob and filename. */
export function downloadManualImport(id: number) {
  return apiDownload(`/api/v1/admin/manual-imports/${id}/download`)
}

/** Human-readable file count used by the page summary. */
export function importCountLabel(total: number): string {
  return `${formatCount(total)} plików`
}
