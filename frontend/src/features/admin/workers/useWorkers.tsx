import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type { WorkersResponse } from '@/types/api'

/** The admin worker view always refreshes on this cadence. */
export const WORKERS_REFETCH_INTERVAL_MS = 15_000

const STATUS_LABELS: Record<string, string> = {
  RUNNING: 'W toku',
  OK: 'Działa',
  DEGRADED: 'Ograniczony',
  FAILED: 'Nieudany',
  UNKNOWN: 'Nieznany',
}

/** Map a `worker_heartbeats.status` value to its Polish label. */
export function workerStatusLabel(status: string): string {
  return STATUS_LABELS[status] ?? status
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

/** Fetch every worker heartbeat for the read-only admin table. */
export function useWorkers() {
  return useQuery<WorkersResponse>({
    queryKey: ['admin-workers'],
    queryFn: ({ signal }) =>
      apiFetch<WorkersResponse>('/api/v1/admin/workers', { signal }),
    refetchInterval: WORKERS_REFETCH_INTERVAL_MS,
  })
}
