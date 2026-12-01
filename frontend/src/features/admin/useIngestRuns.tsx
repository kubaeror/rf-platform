import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import type {
  IngestPhase,
  IngestRunSort,
  IngestRunSummary,
  Page,
  SortDirection,
} from '@/types/api'

export interface IngestRunsParams {
  status?: string
  source_type?: string
  sort?: IngestRunSort
  order?: SortDirection
  limit?: number
  offset?: number
  /** Poll even when the current page has no `RUNNING` run. */
  alwaysPoll?: boolean
}

/** How often a list containing a `RUNNING` run is refreshed. */
export const INGEST_RUNS_REFETCH_INTERVAL_MS = 5_000

/** A write phase with no progress for this long is considered stalled. */
export const INGEST_RUN_STALL_MS = 120_000

export const INGEST_STATUSES = [
  { value: 'RUNNING', label: 'W toku' },
  { value: 'SUCCEEDED', label: 'Zakończony' },
  { value: 'FAILED', label: 'Nieudany' },
] as const

const STATUS_LABELS: Record<string, string> = Object.fromEntries(
  INGEST_STATUSES.map((status) => [status.value, status.label]),
)

const PHASE_LABELS: Record<string, string> = {
  DOWNLOAD: 'Pobieranie',
  PARSE: 'Parsowanie',
  WRITE: 'Zapis',
  DONE: 'Zakończono',
}

/** Map an `ingest_runs.status` value to its Polish label. */
export function ingestStatusLabel(status: string): string {
  return STATUS_LABELS[status] ?? status
}

/** Map an `ingest_runs.phase` value to its Polish label. */
export function ingestPhaseLabel(phase: IngestPhase): string {
  return PHASE_LABELS[phase] ?? phase
}

type IngestProgressRun = Pick<
  IngestRunSummary,
  'rows_total' | 'rows_processed'
>

/** Completed percentage, or null while the total row count is unknown. */
export function ingestProgressPct(run: IngestProgressRun): number | null {
  if (
    run.rows_total === null ||
    !Number.isFinite(run.rows_total) ||
    run.rows_total <= 0
  ) {
    return null
  }

  return Math.min(100, (run.rows_processed / run.rows_total) * 100)
}

/**
 * A run is stalled only while it is still writing. Downloading and parsing can
 * legitimately take longer than the progress timeout without being stuck.
 */
export function isIngestRunStalled(
  run: Pick<IngestRunSummary, 'status' | 'phase' | 'last_progress_at'>,
  nowMs = Date.now(),
): boolean {
  if (run.status !== 'RUNNING' || run.phase !== 'WRITE') {
    return false
  }

  const lastProgressMs = Date.parse(run.last_progress_at)

  return Number.isFinite(lastProgressMs)
    ? nowMs - lastProgressMs > INGEST_RUN_STALL_MS
    : false
}

/** The list polls only while at least one returned run is still running. */
export function hasRunningIngestRun(
  runs: IngestRunSummary[] | undefined,
): boolean {
  return runs?.some((run) => run.status === 'RUNNING') ?? false
}

/**
 * List ingest runs for the admin history table.
 *
 * The query key includes every API parameter. While any returned run is still
 * `RUNNING` the list polls every 5 seconds; finished lists do not poll. The
 * data-status dashboard sets `alwaysPoll` so it can discover a run that starts
 * after the page is already open.
 */
export function useIngestRuns(params: IngestRunsParams) {
  const { alwaysPoll = false, ...queryParams } = params

  return useQuery<Page<IngestRunSummary>>({
    queryKey: ['ingest-runs', queryParams],
    queryFn: ({ signal }) =>
      apiFetch<Page<IngestRunSummary>>('/api/v1/admin/ingest-runs', {
        query: queryParams,
        signal,
      }),
    refetchInterval: (query) =>
      alwaysPoll || hasRunningIngestRun(query.state.data?.items)
        ? INGEST_RUNS_REFETCH_INTERVAL_MS
        : false,
  })
}
