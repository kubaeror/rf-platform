import { useMemo } from 'react'
import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
  safeExternalUrl,
} from '@/lib/format'
import type { AtlasProbe } from '@/types/api'

import {
  OpenDataAttribution,
  OpenDataEmptyState,
  OpenDataNote,
  OpenDataSummary,
} from '@/features/open-data/OpenDataParts'
import {
  buildAtlasSearch,
  emptyAtlasSearch,
  parseAtlasSearch,
} from '@/features/open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '@/features/open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '@/features/open-data/useOpenDataSearch'

import {
  ATLAS_ANCHOR_LABEL,
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_NON_COMMERCIAL_NOTE,
  ATLAS_PEERINGDB_SECTION_NOTE,
  ATLAS_TERMS_URL,
  atlasStatusLabel,
  atlasStatusTone,
  atlasTagLabel,
  formatAtlasLocation,
} from './atlas'
import {
  ATLAS_COUNTRY_DEFAULT,
  useAtlasProbes,
  useAtlasSources,
  type AtlasProbeStatus,
} from './useAtlas'

const STATUS_OPTIONS: readonly {
  value: AtlasProbeStatus
  label: string
}[] = [
  { value: 'connected', label: 'Połączone' },
  { value: 'disconnected', label: 'Rozłączone' },
  { value: 'abandoned', label: 'Porzucone' },
  { value: 'never_connected', label: 'Nigdy niepołączone' },
  { value: 'written_off', label: 'Wycofane' },
  { value: 'all', label: 'Wszystkie statusy' },
]

const probeColumns: DataTableColumn<AtlasProbe>[] = [
  {
    id: 'id',
    header: 'ID',
    mobile: 'title',
    cell: (probe) => (
      <code className="font-mono text-sm break-all">{probe.id}</code>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (probe) => (
      <StatusBadge tone={atlasStatusTone(probe.status)}>
        {atlasStatusLabel(probe.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'asn',
    header: 'ASN',
    mobile: 'meta',
    cell: (probe) =>
      probe.asn !== null ? String(probe.asn) : EMPTY_VALUE,
  },
  {
    id: 'anchor',
    header: ATLAS_ANCHOR_LABEL,
    mobile: 'meta',
    cell: (probe) =>
      probe.is_anchor === null ? EMPTY_VALUE : probe.is_anchor ? 'Tak' : 'Nie',
  },
  {
    id: 'public',
    header: 'Publiczny',
    mobile: 'meta',
    cell: (probe) =>
      probe.is_public === null ? EMPTY_VALUE : probe.is_public ? 'Tak' : 'Nie',
  },
  {
    id: 'tags',
    header: 'Tagi',
    mobile: 'body',
    cell: (probe) => (
      <div className="flex min-w-0 flex-wrap gap-1">
        {probe.tags.length > 0
          ? probe.tags.map((tag) => (
              <Badge key={tag} variant="outline" className="break-all">
                {atlasTagLabel(tag)}
              </Badge>
            ))
          : EMPTY_VALUE}
      </div>
    ),
  },
  {
    id: 'firstConnected',
    header: 'Pierwsze połączenie',
    mobile: 'body',
    cell: (probe) => (
      <span className="text-muted-foreground">
        {formatDateTime(probe.first_connected)}
      </span>
    ),
  },
  {
    id: 'lastConnected',
    header: 'Ostatnie połączenie',
    mobile: 'body',
    cell: (probe) => (
      <span className="text-muted-foreground">
        {formatDateTime(probe.last_connected)}
      </span>
    ),
  },
  {
    id: 'location',
    header: 'Lokalizacja (przybliżona)',
    mobile: 'body',
    cell: (probe) => (
      <span className="break-words">
        {formatAtlasLocation(probe.lat, probe.lon, probe.country_code)}
      </span>
    ),
  },
]

function AtlasSourceSummary() {
  const { data, isPending, isError, refetch } = useAtlasSources()
  const sources = data?.sources ?? []
  const atlas = sources.find((source) => source.key === 'RIPE_ATLAS')
  const termsUrl = safeExternalUrl(atlas?.terms_url) ?? ATLAS_TERMS_URL
  const hasSuccessfulSync = atlas?.last_success_at != null
  const current =
    atlas?.data_available === true &&
    hasSuccessfulSync &&
    atlas?.stale !== true

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <OpenDataAttribution testId="atlas-attribution">
        <p className="break-words">
          {atlas?.attribution ?? ATLAS_ATTRIBUTION}
        </p>
        <p className="break-words">
          {`Licencja: ${atlas?.license ?? 'RIPE Atlas Service Terms v3.5'}`}
        </p>
        <p>
          <a
            href={termsUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full break-words [overflow-wrap:anywhere] underline underline-offset-4"
          >
            Regulamin RIPE Atlas
          </a>
        </p>
      </OpenDataAttribution>

      <OpenDataNote testId="atlas-approximate-note">
        {ATLAS_APPROXIMATE_NOTE}
      </OpenDataNote>

      <OpenDataNote tone="warning" testId="atlas-terms-note">
        {ATLAS_NON_COMMERCIAL_NOTE}
      </OpenDataNote>

      {isPending ? (
        <div data-testid="atlas-sources-loading">
          <LoadingState variant="inline" />
        </div>
      ) : null}

      {isError ? (
        <ErrorState
          message="Nie udało się pobrać katalogu źródeł infrastruktury. Statystyki źródła mogą być niepełne."
          onRetry={() => refetch({ throwOnError: true })}
        />
      ) : null}

      {atlas ? (
        <OpenDataSummary testId="atlas-sources-summary">
          <span>{`RIPE Atlas: ${formatCount(atlas.record_count)} rekordów`}</span>
          <span className="text-muted-foreground">
            {`Ostatnia synchronizacja: ${formatDateTime(
              atlas.last_success_at,
            )}`}
          </span>
          {!hasSuccessfulSync ? (
            <StatusBadge tone="neutral">Brak synchronizacji</StatusBadge>
          ) : current ? (
            <StatusBadge tone="success">Dane aktualne</StatusBadge>
          ) : (
            <StatusBadge tone="danger">Dane nieaktualne</StatusBadge>
          )}
        </OpenDataSummary>
      ) : null}

      <OpenDataNote testId="atlas-pending-sources">
        <p>{ATLAS_PEERINGDB_SECTION_NOTE}</p>
        <p>
          <Link
            to="/network"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Sieć i miasta
          </Link>
        </p>
      </OpenDataNote>
    </div>
  )
}

/**
 * Phase C13a “Infrastruktura sieci” tab. RIPE Atlas probes are current-only,
 * read-only and Poland-scoped; a probe without geometry stays in the list but
 * is never given a fabricated location. PeeringDB data lives in the dedicated
 * Sieć i miasta section under its AUP terms.
 */
export function AtlasPage() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseAtlasSearch,
    build: buildAtlasSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })

  const params = useMemo(
    () => ({
      status: value.status,
      country: ATLAS_COUNTRY_DEFAULT,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.page, value.q, value.status],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useAtlasProbes(params)
  const probes = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.status !== 'connected' || searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && probes.length === 0))
  const queryEmpty = !isError && !queryPending && probes.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyAtlasSearch())
  }

  return (
    <div
      data-testid="open-data-atlas"
      className="flex min-w-0 flex-col gap-4"
    >
      <AtlasSourceSummary />

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj próbnika RIPE Atlas"
          placeholder="ID, ASN, prefiks lub tag"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id="open-data-atlas-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  status: next as AtlasProbeStatus,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu próbnika RIPE Atlas"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {STATUS_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && probes.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać próbników RIPE Atlas."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && probes.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć próbników RIPE Atlas. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {probes.length > 0 ? (
            <div data-testid="atlas-probes-table" className="min-w-0">
              <DataTable
                rows={probes}
                columns={probeColumns}
                rowKey={(probe) => probe.id}
                rowTestId={() => 'atlas-probe-row'}
                ariaLabel="Próbniki RIPE Atlas"
              />
            </div>
          ) : null}

          {!isError && data && total > 0 && probes.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(total / OPEN_DATA_PAGE_SIZE),
              )}
              total={total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
