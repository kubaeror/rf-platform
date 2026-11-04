import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type { IngestRunSummary, Page } from '@/types/api'

export interface IngestRunsParams {
  status?: string
  source_type?: string
  limit?: number
  offset?: number
}

/** How often a list containing a `RUNNING` run is refreshed. */
export const INGEST_RUNS_REFETCH_INTERVAL_MS = 15_000

export const INGEST_STATUSES = [
  { value: 'RUNNING', label: 'W toku' },
  { value: 'SUCCEEDED', label: 'Zakończony' },
  { value: 'FAILED', label: 'Nieudany' },
] as const

const STATUS_LABELS: Record<string, string> = Object.fromEntries(
  INGEST_STATUSES.map((status) => [status.value, status.label]),
)

/** Map an `ingest_runs.status` value to its Polish label. */
export function ingestStatusLabel(status: string): string {
  return STATUS_LABELS[status] ?? status
}

/**
 * List ingest runs for the admin history table.
 *
 * The query key includes every parameter. While any returned run is still
 * `RUNNING` the list polls every 15 seconds; finished lists do not poll.
 */
export function useIngestRuns(params: IngestRunsParams) {
  return useQuery<Page<IngestRunSummary>>({
    queryKey: ['ingest-runs', params],
    queryFn: ({ signal }) =>
      apiFetch<Page<IngestRunSummary>>('/api/v1/admin/ingest-runs', {
        query: params,
        signal,
      }),
    refetchInterval: (query) =>
      query.state.data?.items.some((run) => run.status === 'RUNNING')
        ? INGEST_RUNS_REFETCH_INTERVAL_MS
        : false,
  })
}
