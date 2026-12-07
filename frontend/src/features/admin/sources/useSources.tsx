import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { Badge } from '@/components/ui/badge'
import { apiFetch, type ApiError } from '@/lib/api'
import { formatCount } from '@/lib/format'
import type { SortDirection, SourceSort, SourceStatus, SourcesResponse } from '@/types/api'

/** The admin source view always refreshes on this cadence. */
export const SOURCES_REFETCH_INTERVAL_MS = 30_000

/** Search input changes are only sent to the API after this pause. */
export const SOURCES_SEARCH_DEBOUNCE_MS = 250

/**
 * Canonical source-category order. This is deliberately separate from the
 * worker category order: `BROADCAST` is a worker-only category and must never
 * be sent as a source filter.
 */
export const SOURCE_CATEGORIES = [
  'UKE_PL',
  'UKE_OPEN_DATA',
  'EXTERNAL_STATIC',
  'LIVE_RF',
  'MESH_LORA',
  'DMR_NETWORKS',
  'ENVIRONMENT',
  'GEOSPATIAL',
  'DERIVED',
  'AMATEUR',
  'MARITIME',
  'SPECTRUM',
  'CELLULAR',
] as const

/** Every auth mode accepted by the source catalog. */
export const SOURCE_AUTH_MODES = [
  'FREE_NO_KEY',
  'FREE_KEY',
  'FREE_ACCOUNT',
  'FREE_APPROVAL',
  'RECIPROCITY',
  'RESTRICTED',
  'NO_API',
  'PAID',
] as const

/** Every license status accepted by the source catalog. */
export const SOURCE_LICENSE_STATUSES = ['pending', 'approved', 'rejected'] as const

/** Acquisition modes shown on the source catalog. */
export const SOURCE_ACQUISITION_MODES = [
  'AUTO_BULK',
  'AUTO_KEY',
  'SEMI_MANUAL',
  'MANUAL_ONLY',
  'DROP',
] as const

/** Freshness tiers rendered by the source catalog. */
export const SOURCE_FRESHNESS = [
  'LIVE',
  'HOURLY',
  'DAILY',
  'WEEKLY',
  'MONTHLY',
  'QUARTERLY',
  'YEARLY',
  'ARCHIVAL',
  'MANUAL',
  'UNKNOWN',
] as const

const CANONICAL_CATEGORIES = new Set<string>(SOURCE_CATEGORIES)

export interface SourceCategoryGroup {
  category: string
  sources: SourceStatus[]
}

/**
 * Group sources by category.
 *
 * Canonical categories are ordered as `SOURCE_CATEGORIES`; `desc` reverses
 * only that canonical sequence. Unknown categories always stay last.
 */
export function groupSourcesByCategory(
  sources: SourceStatus[],
  direction: SortDirection = 'asc',
): SourceCategoryGroup[] {
  const byCategory = new Map<string, SourceStatus[]>()

  for (const source of sources) {
    const group = byCategory.get(source.category)
    if (group) {
      group.push(source)
    } else {
      byCategory.set(source.category, [source])
    }
  }

  const groups: SourceCategoryGroup[] = []
  const canonical =
    direction === 'desc'
      ? [...SOURCE_CATEGORIES].reverse()
      : SOURCE_CATEGORIES

  for (const category of canonical) {
    const group = byCategory.get(category)
    if (group) {
      groups.push({ category, sources: group })
    }
  }

  for (const [category, group] of byCategory) {
    if (!CANONICAL_CATEGORIES.has(category)) {
      groups.push({ category, sources: group })
    }
  }

  return groups
}

const AUTH_MODE_LABELS: Record<string, string> = {
  FREE_NO_KEY: 'Bez klucza',
  FREE_KEY: 'Darmowy klucz',
  FREE_ACCOUNT: 'Darmowe konto',
  FREE_APPROVAL: 'Wymaga zgody',
  RECIPROCITY: 'Wzajemność',
  RESTRICTED: 'Ograniczone',
  NO_API: 'Brak API',
  PAID: 'Płatne',
}

const LICENSE_LABELS: Record<string, string> = {
  pending: 'oczekuje',
  approved: 'zatwierdzona',
  rejected: 'odrzucona',
}

const ACQUISITION_LABELS: Record<string, string> = {
  AUTO_BULK: 'Automatyczny bulk',
  AUTO_KEY: 'Automatyczny klucz',
  SEMI_MANUAL: 'Półręczny',
  MANUAL_ONLY: 'Tylko ręczny',
  DROP: 'Wyłączony',
}

const FRESHNESS_LABELS: Record<string, string> = {
  LIVE: 'Na żywo',
  HOURLY: 'Godzinowa',
  DAILY: 'Dzienna',
  WEEKLY: 'Tygodniowa',
  MONTHLY: 'Miesięczna',
  QUARTERLY: 'Kwartalna',
  YEARLY: 'Roczna',
  ARCHIVAL: 'Archiwalna',
  MANUAL: 'Ręczna',
  UNKNOWN: 'Nieznana',
}

/** Polish label for a source auth mode. */
export function sourceAuthModeLabel(authMode: string): string {
  return AUTH_MODE_LABELS[authMode] ?? authMode
}

/** Polish label for a license status. */
export function sourceLicenseLabel(status: string): string {
  return LICENSE_LABELS[status] ?? status
}

/** Polish label for a freshness tier. */
export function sourceFreshnessLabel(freshness: string): string {
  return FRESHNESS_LABELS[freshness] ?? freshness
}

/** Polish label for an acquisition mode. */
export function sourceAcquisitionModeLabel(acquisitionMode: string): string {
  return ACQUISITION_LABELS[acquisitionMode] ?? acquisitionMode
}

/** Acquisition badge; the raw mode stays visible for API/log matching. */
export function SourceAcquisitionBadge({
  acquisitionMode,
}: {
  acquisitionMode: string
}) {
  return (
    <Badge
      variant="outline"
      title={sourceAcquisitionModeLabel(acquisitionMode)}
    >
      {acquisitionMode}
    </Badge>
  )
}

/** Badge variant for a license status. */
export function sourceLicenseVariant(status: string) {
  if (status === 'approved') {
    return 'success' as const
  }

  if (status === 'rejected') {
    return 'destructive' as const
  }

  return 'secondary' as const
}

/** Badge variant for a freshness tier. */
export function sourceFreshnessVariant(freshness: string) {
  if (freshness === 'LIVE' || freshness === 'HOURLY') {
    return 'default' as const
  }

  if (freshness === 'ARCHIVAL' || freshness === 'MANUAL') {
    return 'outline' as const
  }

  return 'secondary' as const
}

/** Format the runtime budget as `used / limit` or `used / ∞`. */
export function formatSourceBudget(
  used: number | null | undefined,
  limit: number | null | undefined,
): string {
  const safeUsed = formatCount(used ?? 0)

  if (limit === null || limit === undefined) {
    return `${safeUsed} / ∞`
  }

  return `${safeUsed} / ${formatCount(limit)}`
}

/** Category badge shared by filters, groups, and the detail drawer. */
export function SourceCategoryBadge({ category }: { category: string }) {
  return (
    <Badge variant="outline" data-category={category}>
      {category}
    </Badge>
  )
}

/** The catalog enabled flag as a visible badge. */
export function SourceEnabledBadge({ enabled }: { enabled: boolean }) {
  return (
    <Badge variant={enabled ? 'success' : 'secondary'}>
      {enabled ? 'Włączone' : 'Wyłączone'}
    </Badge>
  )
}

/** License status badge. */
export function SourceLicenseBadge({ status }: { status: string }) {
  return (
    <Badge variant={sourceLicenseVariant(status)}>
      Licencja: {status}
    </Badge>
  )
}

/** A visible stale marker. */
export function SourceStaleBadge() {
  return <Badge variant="destructive">Nieświeże</Badge>
}

/** Whether a source needs a paid key. */
export function SourceKeyBadge({ keyFree }: { keyFree: boolean }) {
  return (
    <Badge variant={keyFree ? 'outline' : 'destructive'}>
      {keyFree ? 'Klucz: darmowy' : 'Klucz: płatny'}
    </Badge>
  )
}

export interface SourcesParams {
  category?: string
  auth_mode?: string
  acquisition_mode?: string
  key_free?: boolean
  license_status?: string
  enabled?: boolean
  stale?: boolean
  q?: string
  sort?: SourceSort
  order?: SortDirection
}

/** Fetch the catalog plus runtime freshness and budget state. */
export function useSources(params: SourcesParams = {}) {
  return useQuery<SourcesResponse>({
    queryKey: ['admin-sources', params],
    queryFn: ({ signal }) =>
      apiFetch<SourcesResponse>('/api/v1/admin/sources', {
        query: params,
        signal,
      }),
    refetchInterval: SOURCES_REFETCH_INTERVAL_MS,
  })
}

/** One source, used when a fresh detail read is desired. */
export function useSourceDetail(key: string | null) {
  return useQuery<SourceStatus>({
    queryKey: ['admin-source', key],
    queryFn: ({ signal }) =>
      apiFetch<SourceStatus>(
        `/api/v1/admin/sources/${encodeURIComponent(key ?? '')}`,
        { signal },
      ),
    enabled: key !== null,
    refetchInterval: SOURCES_REFETCH_INTERVAL_MS,
  })
}

/** Toggle the catalog enabled flag; the API enforces the license/key gate. */
export function useUpdateSourceEnabled() {
  const queryClient = useQueryClient()

  return useMutation<
    SourceStatus,
    ApiError,
    { key: string; enabled: boolean }
  >({
    mutationFn: ({ key, enabled }) =>
      apiFetch<SourceStatus>(
        `/api/v1/admin/sources/${encodeURIComponent(key)}`,
        {
          method: 'PATCH',
          body: { enabled },
        },
      ),
    onSuccess: (_updated, { key }) => {
      void queryClient.invalidateQueries({ queryKey: ['admin-sources'] })
      void queryClient.invalidateQueries({ queryKey: ['admin-source', key] })
    },
  })
}
