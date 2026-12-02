import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { Badge } from '@/components/ui/badge'
import { apiDownload, apiFetch, apiUpload, type ApiError } from '@/lib/api'
import { formatCount } from '@/lib/format'
import type {
  ManualImportStatus,
  ManualImportSummary,
  ManualImportsResponse,
} from '@/types/api'

export const MANUAL_IMPORTS_REFETCH_INTERVAL_MS = 15_000
export const MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS = 250

export const MANUAL_IMPORT_STATUSES: ManualImportStatus[] = [
  'UPLOADED',
  'PARSING',
  'SUCCEEDED',
  'FAILED',
]

const STATUS_LABELS: Record<string, string> = {
  UPLOADED: 'W kolejce',
  PARSING: 'Przetwarzanie',
  SUCCEEDED: 'Sukces',
  FAILED: 'Nieudany',
}

export function manualImportStatusLabel(status: string): string {
  return STATUS_LABELS[status] ?? status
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
  return (
    <Badge variant={manualImportStatusVariant(status)} title={manualImportStatusLabel(status)}>
      {status}
    </Badge>
  )
}

export function formatImportBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) {
    return '—'
  }
  if (bytes < 1024) {
    return `${bytes} B`
  }
  if (bytes < 1024 * 1024) {
    return `${(bytes / 1024).toFixed(1)} KiB`
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MiB`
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
