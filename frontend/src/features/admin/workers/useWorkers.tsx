import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { apiFetch, type ApiError } from '@/lib/api'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type {
  SortDirection,
  WorkerDetailResponse,
  WorkerSort,
  WorkerStatus,
  WorkersResponse,
} from '@/types/api'

import { DATA_STATUS_QUERY_KEY } from '../data-status/useDataStatus'

/** The admin worker view always refreshes on this cadence. */
export const WORKERS_REFETCH_INTERVAL_MS = 15_000

/** Search input changes are only sent to the API after this pause. */
export const WORKERS_SEARCH_DEBOUNCE_MS = 250

/**
 * The analyst-facing category order. Unknown categories are displayed last.
 * Keep this in sync with `WORKER_CATEGORIES` in the API.
 */
export const WORKER_CATEGORY_ORDER = [
  'UKE_PL',
  'UKE_OPEN_DATA',
  'EXTERNAL_STATIC',
  'LIVE_RF',
  'MESH_LORA',
  'DMR_NETWORKS',
  'ENVIRONMENT',
  'GEOSPATIAL',
  'DERIVED',
  'BROADCAST',
  'AMATEUR',
  'MARITIME',
  'SPECTRUM',
  'CELLULAR',
] as const

/** Every category value accepted by `GET /api/v1/admin/workers?category=`. */
export const WORKER_CATEGORIES = [
  ...WORKER_CATEGORY_ORDER,
  'UNCATEGORIZED',
] as const

/** Every data-category value accepted by the admin worker list. */
export const WORKER_DATA_CATEGORIES = [
  'STATIONS',
  'NETWORK_SITES',
  'REGISTRY',
  'EXTERNAL_SITES',
  'CALLSIGNS',
  'LIVE_NODES',
  'LIVE_AIRCRAFT',
  'LIVE_VESSELS',
  'HF_SPOTS',
  'WEATHER',
  'GEOSPATIAL',
  'BROADCAST',
  'SATELLITES',
  'ANALYTICS',
  'OPERATORS',
  'EQUIPMENT',
  'BROADBAND',
  'NUMBERING',
  'AMATEUR',
  'MARITIME',
  'SPECTRUM',
  'CELL_SITES',
  'UNCATEGORIZED',
] as const

/** Every worker kind accepted by the admin worker list. */
export const WORKER_KINDS = [
  'BATCH_INGEST',
  'FETCH_SYNC',
  'LIVE_STREAM',
  'LIVE_POLL',
  'DERIVED',
  'EXPORT',
] as const

/** Every heartbeat status accepted by the admin worker list. */
export const WORKER_STATUSES = [
  'RUNNING',
  'OK',
  'SKIPPED',
  'DEGRADED',
  'FAILED',
  'UNKNOWN',
] as const

const CANONICAL_CATEGORIES = new Set<string>(WORKER_CATEGORY_ORDER)

export interface WorkerCategoryGroup {
  category: string
  workers: WorkerStatus[]
}

/**
 * Group workers by category.
 *
 * Canonical categories are ordered as `WORKER_CATEGORY_ORDER`; `desc` reverses
 * only that canonical sequence. Unknown categories (including
 * `UNCATEGORIZED`) always stay last, in first-appearance order. Rows inside
 * each group keep the API's current sort/order.
 */
export function groupWorkersByCategory(
  workers: WorkerStatus[],
  direction: SortDirection = 'asc',
): WorkerCategoryGroup[] {
  const byCategory = new Map<string, WorkerStatus[]>()

  for (const worker of workers) {
    const group = byCategory.get(worker.category)
    if (group) {
      group.push(worker)
    } else {
      byCategory.set(worker.category, [worker])
    }
  }

  const groups: WorkerCategoryGroup[] = []
  const canonical =
    direction === 'desc'
      ? [...WORKER_CATEGORY_ORDER].reverse()
      : WORKER_CATEGORY_ORDER

  for (const category of canonical) {
    const group = byCategory.get(category)
    if (group) {
      groups.push({ category, workers: group })
    }
  }

  for (const [category, group] of byCategory) {
    if (!CANONICAL_CATEGORIES.has(category)) {
      groups.push({ category, workers: group })
    }
  }

  return groups
}

/** Map a `worker_heartbeats.status` value to its Polish label. */
export function workerStatusLabel(status: string): string {
  return labelOf('workerStatus', status)
}

/** Semantic tone for a worker heartbeat status. */
export function workerStatusTone(status: string): StatusTone {
  if (status === 'FAILED') {
    return 'danger'
  }

  if (status === 'OK') {
    return 'success'
  }

  if (status === 'RUNNING') {
    return 'info'
  }

  return 'neutral'
}

/** Badge variant for a worker heartbeat status. */
export function workerStatusVariant(status: string) {
  if (status === 'FAILED') {
    return 'destructive' as const
  }

  if (status === 'RUNNING') {
    return 'default' as const
  }

  return status === 'OK' ? ('success' as const) : ('outline' as const)
}

/** The derived health flag as a Polish label. */
export function workerHealthLabel(healthy: boolean | null): string {
  if (healthy === null) {
    return 'Nieznany'
  }

  return healthy ? 'Zdrowy' : 'Niesprawny'
}

/** Semantic tone for a worker's derived health flag. */
export function workerHealthTone(healthy: boolean | null): StatusTone {
  if (healthy === null) {
    return 'neutral'
  }

  return healthy ? 'success' : 'danger'
}

/** Badge variant for a worker's derived health flag. */
export function workerHealthVariant(healthy: boolean | null) {
  if (healthy === null) {
    return 'outline' as const
  }

  return healthy ? ('success' as const) : ('destructive' as const)
}

/** Polish label for a worker kind; unknown codes fall back to a Polish notice. */
export function workerKindBadgeLabel(workerKind: string): string {
  return labelOf('workerKind', workerKind)
}

/** Polish label for a worker fetch mode. */
export function workerFetchModeLabel(fetchMode: string): string {
  return labelOf('workerFetchMode', fetchMode)
}

/** Polish label for a catalog worker's enabled flag. */
export function workerEnabledLabel(enabled: boolean): string {
  return enabled ? 'Włączony' : 'Wyłączony'
}

/** Category badge shared by the Workers page and the data-status table. */
export function WorkerCategoryBadge({ category }: { category: string }) {
  const known = isKnownLabel('workerCategory', category)

  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <StatusBadge tone="neutral">
        {labelOf('workerCategory', category)}
      </StatusBadge>
      {!known ? (
        <code className="font-mono text-xs break-all text-muted-foreground">
          {category}
        </code>
      ) : null}
    </span>
  )
}

/** Polish worker-kind badge derived from `worker_kind`. */
export function WorkerKindBadge({ workerKind }: { workerKind: string }) {
  const known = isKnownLabel('workerKind', workerKind)

  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <StatusBadge tone="neutral">
        {workerKindBadgeLabel(workerKind)}
      </StatusBadge>
      {!known ? (
        <code className="font-mono text-xs break-all text-muted-foreground">
          {workerKind}
        </code>
      ) : null}
    </span>
  )
}

/** Polish fetch-mode badge. */
export function WorkerFetchModeBadge({ fetchMode }: { fetchMode: string }) {
  const known = isKnownLabel('workerFetchMode', fetchMode)

  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <StatusBadge tone="neutral">
        {workerFetchModeLabel(fetchMode)}
      </StatusBadge>
      {!known ? (
        <code className="font-mono text-xs break-all text-muted-foreground">
          {fetchMode}
        </code>
      ) : null}
    </span>
  )
}

/** The catalog enabled flag as a visible badge. */
export function WorkerEnabledBadge({
  enabled,
  hasCatalog,
}: {
  enabled: boolean
  hasCatalog: boolean
}) {
  if (!hasCatalog) {
    return (
      <StatusBadge tone="neutral" data-catalog-entry="missing">
        Brak wpisu w katalogu
      </StatusBadge>
    )
  }

  return (
    <StatusBadge tone={enabled ? 'success' : 'neutral'}>
      {workerEnabledLabel(enabled)}
    </StatusBadge>
  )
}

/** Catalogue rows that have never written a heartbeat stay visible. */
export function WorkerNotRunBadge() {
  return <StatusBadge tone="warning">Jeszcze nie uruchomiono</StatusBadge>
}

/**
 * Format the expected heartbeat interval. Zero means the worker has not
 * declared a cadence, so it has no meaningful interval to show.
 */
export function formatWorkerInterval(
  seconds: number | null | undefined,
): string {
  if (
    seconds === null ||
    seconds === undefined ||
    !Number.isFinite(seconds) ||
    seconds <= 0
  ) {
    return EMPTY_VALUE
  }

  return `${formatCount(seconds)} s`
}

/**
 * Format a heartbeat age in Polish. The backend derives `age_seconds` from
 * `last_success_at`; a missing success timestamp has no age.
 */
export function formatWorkerAge(
  ageSeconds: number | null | undefined,
): string {
  if (
    ageSeconds === null ||
    ageSeconds === undefined ||
    !Number.isFinite(ageSeconds)
  ) {
    return EMPTY_VALUE
  }

  const seconds = Math.max(0, Math.floor(ageSeconds))

  if (seconds < 60) {
    return `${seconds} s temu`
  }

  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) {
    return `${minutes} min temu`
  }

  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return hours === 1 ? '1 godz. temu' : `${hours} godz. temu`
  }

  const days = Math.floor(hours / 24)

  return days === 1 ? '1 dzień temu' : `${days} dni temu`
}

/** Format a catalog retention window in days. */
export function formatWorkerRetention(
  days: number | null | undefined,
): string {
  if (
    days === null ||
    days === undefined ||
    !Number.isFinite(days) ||
    days <= 0
  ) {
    return EMPTY_VALUE
  }

  return days === 1 ? '1 dzień' : `${formatCount(days)} dni`
}

export interface WorkersParams {
  category?: string
  data_category?: string
  kind?: string
  status?: string
  enabled?: boolean
  q?: string
  sort?: WorkerSort
  order?: SortDirection
}

/** Fetch the catalog plus every worker heartbeat for the admin table. */
export function useWorkers(params: WorkersParams = {}) {
  return useQuery<WorkersResponse>({
    queryKey: ['admin-workers', params],
    queryFn: ({ signal }) =>
      apiFetch<WorkersResponse>('/api/v1/admin/workers', {
        query: params,
        signal,
      }),
    refetchInterval: WORKERS_REFETCH_INTERVAL_MS,
  })
}

/** One catalog worker plus its newest recorded runs; disabled for no selection. */
export function useWorkerDetail(worker: string | null) {
  return useQuery<WorkerDetailResponse>({
    queryKey: ['admin-worker', worker],
    queryFn: ({ signal }) =>
      apiFetch<WorkerDetailResponse>(
        `/api/v1/admin/workers/${encodeURIComponent(worker ?? '')}`,
        { signal },
      ),
    enabled: worker !== null,
    refetchInterval: WORKERS_REFETCH_INTERVAL_MS,
  })
}

/**
 * Toggle the catalog-only enabled flag. Runtime enforcement arrives with the
 * worker runtime, so the UI labels this explicitly as a catalog flag.
 */
export function useUpdateWorkerEnabled() {
  const queryClient = useQueryClient()

  return useMutation<
    WorkerStatus,
    ApiError,
    { worker: string; enabled: boolean }
  >({
    mutationFn: ({ worker, enabled }) =>
      apiFetch<WorkerStatus>(
        `/api/v1/admin/workers/${encodeURIComponent(worker)}`,
        {
          method: 'PATCH',
          body: { enabled },
        },
      ),
    onSuccess: (_updated, { worker }) => {
      void queryClient.invalidateQueries({ queryKey: ['admin-workers'] })
      void queryClient.invalidateQueries({ queryKey: ['admin-worker', worker] })
      void queryClient.invalidateQueries({ queryKey: DATA_STATUS_QUERY_KEY })
    },
  })
}
