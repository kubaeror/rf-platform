import { useMemo } from 'react'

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
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type {
  AirQualityStation,
  AirQualityStationsParams,
} from '@/types/api'

import {
  OpenDataAttribution,
  OpenDataEmptyState,
  OpenDataNote,
  OpenDataSummary,
} from '../open-data/OpenDataParts'
import {
  buildAirQualitySearch,
  emptyAirQualitySearch,
  OPEN_DATA_ALL,
  parseAirQualitySearch,
} from '../open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '../open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../open-data/useOpenDataSearch'
import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_BADGE_TEXT_COLOR,
  AIR_QUALITY_CATEGORIES,
  AIR_QUALITY_LICENSE,
  AIR_QUALITY_MISSING_COLOR,
  AIR_QUALITY_PROCESSED_NOTE,
  AIR_QUALITY_SOURCE_LINK_LABEL,
  AIR_QUALITY_SOURCE_URL,
  airQualityCategoryLabel,
  airQualityColor,
  formatAirQualityObservedAt,
} from './airQuality'
import {
  useAirQualityStations,
  useAirQualitySummary,
} from './useAirQuality'

const AQI_FILTER_OPTIONS = AIR_QUALITY_CATEGORIES.map((label, value) => ({
  value: String(value),
  label: `${value} — ${label}`,
}))

function AqiBadge({ station }: { station: AirQualityStation }) {
  if (station.aqi === null) {
    return (
      <Badge
        data-testid="aqi-missing"
        variant="outline"
        style={{
          backgroundColor: `${AIR_QUALITY_MISSING_COLOR}33`,
          color: AIR_QUALITY_MISSING_COLOR,
        }}
      >
        Brak danych
      </Badge>
    )
  }

  const color = airQualityColor(station.aqi)

  return (
    <Badge
      data-testid="aqi-badge"
      data-aqi={station.aqi}
      variant="outline"
      style={{ backgroundColor: color, color: AIR_QUALITY_BADGE_TEXT_COLOR }}
    >
      {airQualityCategoryLabel(station.category, station.aqi)} ·{' '}
      {station.aqi}
    </Badge>
  )
}

const columns: DataTableColumn<AirQualityStation>[] = [
  {
    id: 'station',
    header: 'Stacja',
    mobile: 'title',
    cell: (station) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">{station.name}</span>
        <span className="text-xs break-all text-muted-foreground">
          {station.external_id}
        </span>
      </div>
    ),
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (station) => station.city ?? EMPTY_VALUE,
  },
  {
    id: 'aqi',
    header: 'Indeks AQI',
    mobile: 'body',
    cell: (station) => <AqiBadge station={station} />,
  },
  {
    id: 'observed',
    header: 'Obserwacja źródła',
    mobile: 'body',
    cell: (station) => (
      <span className="text-muted-foreground">
        {formatAirQualityObservedAt(station.observed_at)}
      </span>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (station) =>
      station.stale ? (
        <StatusBadge tone="danger">Nieaktualne</StatusBadge>
      ) : (
        <StatusBadge tone="success">Aktualne</StatusBadge>
      ),
  },
]

function Summary({
  query,
}: {
  query: ReturnType<typeof useAirQualitySummary>
}) {
  if (query.isPending) {
    return (
      <div data-testid="air-quality-summary-loading">
        <LoadingState variant="inline" />
      </div>
    )
  }

  if (query.isError) {
    return (
      <ErrorState
        message="Nie udało się pobrać podsumowania jakości powietrza."
        onRetry={() => query.refetch({ throwOnError: true })}
      />
    )
  }

  const summary = query.data
  if (!summary) {
    return null
  }

  const worstCategory = airQualityCategoryLabel(
    summary.worst_category,
    summary.worst_aqi,
  )

  return (
    <OpenDataSummary testId="air-quality-summary">
      <span>{`Stacje: ${formatCount(summary.station_count)}`}</span>
      <span>{`Z indeksem AQI: ${formatCount(summary.station_with_aqi_count)}`}</span>
      {summary.worst_category !== null ? (
        <span>
          {`Najgorszy: ${worstCategory} (${summary.worst_aqi ?? EMPTY_VALUE})`}
        </span>
      ) : null}
      <span className="text-muted-foreground">
        {`Stan danych: ${formatAirQualityObservedAt(summary.as_of)}`}
      </span>
      {summary.stale ? (
        <StatusBadge tone="danger">Dane nieaktualne</StatusBadge>
      ) : (
        <StatusBadge tone="success">Dane aktualne</StatusBadge>
      )}
    </OpenDataSummary>
  )
}

/**
 * Current GIOŚ air-quality stations. The list is separate from the UKE
 * registers and never mixes station rows: it carries the exact EKOINFONET
 * attribution, the CC BY 4.0 licence and a processed/aggregated data note.
 */
export function AirQualityList() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseAirQualitySearch,
    build: buildAirQualitySearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })

  const params = useMemo<AirQualityStationsParams>(
    () => ({
      q: value.q || undefined,
      aqi: value.aqi === OPEN_DATA_ALL ? undefined : Number(value.aqi),
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.aqi, value.page, value.q],
  )

  const summaryQuery = useAirQualitySummary()
  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useAirQualityStations(params)
  const stations = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.aqi !== OPEN_DATA_ALL || searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && stations.length === 0))
  const queryEmpty = !isError && !queryPending && stations.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyAirQualitySearch())
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-air-quality"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj stacji jakości powietrza"
          placeholder="nazwa, miasto lub województwo"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-air-quality-aqi"
          label="Indeks AQI"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.aqi}
              onValueChange={(next) =>
                writeSearch({ ...value, aqi: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr indeksu jakości powietrza"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie indeksy
                </SelectItem>
                {AQI_FILTER_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataAttribution testId="air-quality-provenance">
        <p>
          {`${AIR_QUALITY_ATTRIBUTION} · Licencja: ${AIR_QUALITY_LICENSE} · `}
          <a
            href={AIR_QUALITY_SOURCE_URL}
            target="_blank"
            rel="noreferrer"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full break-words [overflow-wrap:anywhere] underline underline-offset-2 hover:text-foreground"
          >
            {AIR_QUALITY_SOURCE_LINK_LABEL}
          </a>
        </p>
      </OpenDataAttribution>
      <OpenDataNote testId="air-quality-processed-note">
        {AIR_QUALITY_PROCESSED_NOTE}
      </OpenDataNote>

      <Summary query={summaryQuery} />

      <QueryState
        isPending={queryPending}
        isError={isError && stations.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać stacji jakości powietrza."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && stations.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć stacji jakości powietrza. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {stations.length > 0 ? (
            <div data-testid="air-quality-table" className="min-w-0">
              <DataTable
                rows={stations}
                columns={columns}
                rowKey={(station) => station.id}
                rowTestId={() => 'air-quality-row'}
                ariaLabel="Stacje jakości powietrza"
              />
            </div>
          ) : null}

          {!isError && data && total > 0 && stations.length > 0 ? (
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
