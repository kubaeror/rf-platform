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
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE, formatCount, formatDate } from '@/lib/format'
import type { SatelliteSummary } from '@/types/api'

import {
  OpenDataEmptyState,
  OpenDataProvenance,
  OpenDataSectionHeading,
} from '../OpenDataParts'
import {
  buildSatellitesSearch,
  emptySatellitesSearch,
  OPEN_DATA_ALL,
  parseSatellitesSearch,
} from '../openDataSearch'
import {
  OPEN_DATA_PAGE_SIZE,
  SATELLITE_ATTRIBUTION,
  SATELLITE_CATEGORIES,
  SATELLITE_LICENSE,
  SATELLITE_SOURCE_LABEL,
  SATELLITE_STATUSES,
  satelliteCategoryLabel,
  satelliteStatusLabel,
  satelliteStatusTone,
  useSatellites,
  type SatellitesParams,
} from '../useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../useOpenDataSearch'
import { SatelliteDetailDrawer } from './SatelliteDetailDrawer'

function satelliteColumns(
  onOpenDetails: (noradId: number) => void,
): DataTableColumn<SatelliteSummary>[] {
  return [
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (satellite) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span className="font-medium break-words">{satellite.name}</span>
          {satellite.alt_names ? (
            <span className="text-xs break-words text-muted-foreground">
              {satellite.alt_names}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: 'norad',
      header: 'NORAD',
      mobile: 'meta',
      cell: (satellite) => (
        <code className="font-mono text-sm">{satellite.norad_cat_id}</code>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (satellite) => (
        <StatusBadge tone={satelliteStatusTone(satellite.status)}>
          {satelliteStatusLabel(satellite.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'categories',
      header: 'Kategorie',
      mobile: 'body',
      cell: (satellite) => (
        <div className="flex min-w-0 flex-wrap gap-1">
          {satellite.categories.length > 0
            ? satellite.categories.map((category) => (
                <Badge key={category} variant="outline">
                  {satelliteCategoryLabel(category)}
                </Badge>
              ))
            : EMPTY_VALUE}
        </div>
      ),
    },
    {
      id: 'transponders',
      header: 'Transpondery',
      align: 'right',
      mobile: 'meta',
      cell: (satellite) => formatCount(satellite.active_transponder_count),
    },
    {
      id: 'tleEpoch',
      header: 'Epoka TLE',
      mobile: 'body',
      cell: (satellite) => (
        <span className="text-muted-foreground">
          {formatDate(satellite.tle_epoch)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (satellite) => (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => onOpenDetails(satellite.norad_cat_id)}
        >
          Szczegóły
        </Button>
      ),
    },
  ]
}

function normalizeFrequency(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) {
    return ''
  }

  if (!/^\d+$/.test(trimmed)) {
    return null
  }

  const parsed = Number(trimmed)
  return Number.isSafeInteger(parsed) && parsed > 0 ? String(parsed) : null
}

export function SatellitesTab() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseSatellitesSearch,
    build: buildSatellitesSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const frequencyField = useDebouncedUrlField({
    urlValue: value.freqHz === null ? '' : String(value.freqHz),
    normalize: normalizeFrequency,
    onCommit: (next) =>
      writeSearch({
        ...value,
        freqHz: next ? Number(next) : null,
        page: 1,
      }),
  })

  const params = useMemo<SatellitesParams>(
    () => ({
      q: value.q || undefined,
      category:
        value.category === OPEN_DATA_ALL ? undefined : value.category,
      status: value.status === OPEN_DATA_ALL ? undefined : value.status,
      freq_hz: value.freqHz ?? undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.category, value.freqHz, value.page, value.q, value.status],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useSatellites(params)
  const satellites = data?.items ?? []
  const columns = satelliteColumns(openDetails)
  const hasActiveFilters =
    value.category !== OPEN_DATA_ALL ||
    value.status !== OPEN_DATA_ALL ||
    searchField.value.trim() !== '' ||
    frequencyField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && satellites.length === 0))
  const queryEmpty = !isError && !queryPending && satellites.length === 0

  function clearFilters() {
    searchField.reset('')
    frequencyField.reset('')
    writeSearch({ ...emptySatellitesSearch(), sat: value.sat })
  }

  function openDetails(noradId: number) {
    writeSearch({ ...value, sat: noradId }, { replace: true })
  }

  function closeDetails() {
    writeSearch({ ...value, sat: null }, { replace: true })
  }

  return (
    <div
      data-testid="open-data-satellites"
      className="flex min-w-0 flex-col gap-4"
    >
      <OpenDataSectionHeading>Satelity</OpenDataSectionHeading>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj satelity"
          placeholder="nazwa lub NORAD"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-satellite-category"
          label="Kategoria"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.category}
              onValueChange={(next) =>
                writeSearch({ ...value, category: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr kategorii satelitów"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie kategorie
                </SelectItem>
                {SATELLITE_CATEGORIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {satelliteCategoryLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-satellite-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) =>
                writeSearch({ ...value, status: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu satelitów"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie statusy
                </SelectItem>
                {SATELLITE_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {satelliteStatusLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-satellite-frequency"
          label="Częstotliwość (Hz)"
          className="min-w-0 flex-1 basis-full sm:basis-52"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="number"
              min={1}
              step={1}
              inputMode="numeric"
              aria-label="Filtr częstotliwości satelitów"
              placeholder="Hz, np. 145825000"
              value={frequencyField.value}
              onChange={(event) => frequencyField.onChange(event.target.value)}
              className="w-full min-w-0"
            />
          )}
        </Field>
      </FilterBar>

      <OpenDataProvenance
        source={SATELLITE_SOURCE_LABEL}
        license={SATELLITE_LICENSE}
        attribution={SATELLITE_ATTRIBUTION}
      />

      <QueryState
        isPending={queryPending}
        isError={isError && satellites.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać katalogu satelitów."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && satellites.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć katalogu satelitów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {satellites.length > 0 ? (
            <div data-testid="satellites-table" className="min-w-0">
              <DataTable
                rows={satellites}
                columns={columns}
                rowKey={(satellite) => satellite.id}
                ariaLabel="Katalog satelitów"
                onRowClick={(satellite) => openDetails(satellite.norad_cat_id)}
              />
            </div>
          ) : null}

          {data && data.total > 0 && satellites.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(1, Math.ceil(data.total / OPEN_DATA_PAGE_SIZE))}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>

      <SatelliteDetailDrawer noradId={value.sat} onClose={closeDetails} />
    </div>
  )
}
