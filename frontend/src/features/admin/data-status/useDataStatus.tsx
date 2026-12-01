import { useQuery } from '@tanstack/react-query'

import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE } from '@/lib/format'
import type { DataStatusResponse } from '@/types/api'

import { useIngestRuns } from '../useIngestRuns'

/** The full data-status snapshot is deliberately cheap to poll at this rate. */
export const DATA_STATUS_REFETCH_MS = 60_000

/** Shared key so worker mutations can invalidate the snapshot. */
export const DATA_STATUS_QUERY_KEY = ['data-status'] as const

/** Fetch the complete read-only data-status snapshot. */
export function useDataStatus() {
  return useQuery<DataStatusResponse>({
    queryKey: DATA_STATUS_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<DataStatusResponse>('/api/v1/admin/data-status', { signal }),
    refetchInterval: DATA_STATUS_REFETCH_MS,
    staleTime: 0,
  })
}

/**
 * The active-runs table uses the same endpoint and 5 s polling rule as the
 * ingest history. `data.active_runs` remains in the API for other clients but
 * is intentionally not the table source here.
 */
export function useActiveIngestRuns() {
  return useIngestRuns({ status: 'RUNNING', limit: 20, alwaysPoll: true })
}

/** Format an elapsed duration in seconds without a trailing "ago". */
export function formatElapsedSeconds(
  value: number | null | undefined,
): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return EMPTY_VALUE
  }

  const seconds = Math.max(0, Math.floor(value))

  if (seconds < 60) {
    return `${seconds} s`
  }

  const minutes = Math.floor(seconds / 60)
  if (minutes < 60) {
    return `${minutes} min`
  }

  const hours = Math.floor(minutes / 60)
  if (hours < 24) {
    return hours === 1 ? '1 godz.' : `${hours} godz.`
  }

  const days = Math.floor(hours / 24)

  return days === 1 ? '1 dzień' : `${days} dni`
}

const BYTE_UNITS = ['B', 'KB', 'MB', 'GB', 'TB'] as const

const BYTE_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 1,
})

/** Format a byte count with binary units, e.g. `1 GB`. */
export function formatByteSize(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value) || value < 0) {
    return EMPTY_VALUE
  }

  if (value === 0) {
    return '0 B'
  }

  const exponent = Math.min(
    Math.floor(Math.log(value) / Math.log(1024)),
    BYTE_UNITS.length - 1,
  )
  const amount = value / 1024 ** exponent

  return `${BYTE_FORMAT.format(amount)} ${BYTE_UNITS[exponent]}`
}

/** Seconds elapsed since an ISO timestamp, clamped at zero. */
export function elapsedSecondsSince(
  value: string,
  nowMs = Date.now(),
): number {
  const startedMs = Date.parse(value)

  return Number.isFinite(startedMs)
    ? Math.max(0, Math.floor((nowMs - startedMs) / 1000))
    : 0
}
