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
import { SegmentedControl } from '@/components/ui/segmented-control'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type {
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
} from '@/types/api'

import {
  OpenDataAttribution,
  OpenDataEmptyState,
  OpenDataNote,
} from '@/features/open-data/OpenDataParts'
import {
  buildMaritimeSearch,
  emptyMaritimeSearch,
  OPEN_DATA_ALL,
  parseMaritimeSearch,
  type MaritimeSearch,
} from '@/features/open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '@/features/open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
  type SectionSearchController,
} from '@/features/open-data/useOpenDataSearch'

import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_WARNING,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HABITATS_MODELLED,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITY_FILTERS,
  MARITIME_HUMAN_ACTIVITY_STATUSES,
  MARITIME_INFRASTRUCTURE_TYPES,
  MARITIME_PENDING_NOTE,
  MARITIME_SAFETY_TYPES,
  MARITIME_SECTIONS,
  MARITIME_SIPAM_ATTRIBUTION,
  formatMaritimeNumber,
  maritimeBiozoneLabel,
  maritimeConfidenceLabel,
  maritimeDimensionsSummary,
  maritimeEunisLevel2Label,
  maritimeFeatureTypeLabel,
  maritimeMsfdBbht,
  maritimeSourceLabel,
  maritimeStatusLabel,
  maritimeStatusTone,
  maritimeSubstrateLabel,
  maritimeSubstrateQuery,
  type MaritimeSection,
} from './maritime'
import {
  useMaritimeBathymetry,
  useMaritimeFeatureGroups,
  useMaritimeHabitats,
  useMaritimeHumanActivities,
  useMaritimePorts,
  useMaritimeZones,
  type MaritimeFeatureQueryType,
} from './useMaritime'

function metricCell(value: unknown, unit: string): string {
  const formatted = formatMaritimeNumber(value)

  return formatted === EMPTY_VALUE ? EMPTY_VALUE : `${formatted} ${unit}`
}

function normalizeSignedInteger(value: string): string | null {
  const trimmed = value.trim()
  if (!trimmed) {
    return ''
  }

  if (!/^-?\d+$/.test(trimmed)) {
    return null
  }

  const parsed = Number(trimmed)
  return Number.isSafeInteger(parsed) ? String(parsed) : null
}

function confidenceTone(value: string): 'success' | 'warning' | 'danger' | 'neutral' {
  switch (value.toUpperCase()) {
    case 'HIGH':
      return 'success'
    case 'MEDIUM':
      return 'warning'
    case 'LOW':
      return 'danger'
    default:
      return 'neutral'
  }
}

function SectionAttribution({ section }: { section: MaritimeSection }) {
  const lines =
    section === 'seabed'
      ? [MARITIME_BATHYMETRY_ATTRIBUTION, MARITIME_HABITATS_ATTRIBUTION]
      : section === 'human-activity'
        ? [MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION]
        : [MARITIME_SIPAM_ATTRIBUTION]

  return (
    <OpenDataAttribution testId="maritime-attribution">
      {lines.map((line) => (
        <p key={line} className="break-words [overflow-wrap:anywhere]">
          {line}
        </p>
      ))}
    </OpenDataAttribution>
  )
}

function FeatureName({
  name,
  nameShort,
  externalId,
}: {
  name: string | null
  nameShort: string | null
  externalId: string
}) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
      <span className="font-medium break-words">
        {name ?? nameShort ?? EMPTY_VALUE}
      </span>
      <span className="text-xs break-all text-muted-foreground">
        {externalId}
      </span>
    </div>
  )
}

function StatusCell({ status }: { status: string | null }) {
  if (!status) {
    return <>{EMPTY_VALUE}</>
  }

  return (
    <StatusBadge tone={maritimeStatusTone(status)}>
      {maritimeStatusLabel(status)}
    </StatusBadge>
  )
}

function MsfdBbhtCell({ value }: { value: unknown }) {
  const msfd = maritimeMsfdBbht(value)

  return (
    <span className="inline-flex min-w-0 flex-col gap-0.5 whitespace-normal">
      <span className="break-words">{msfd.label}</span>
      {msfd.raw ? (
        <code className="font-mono text-[10px] break-all text-muted-foreground select-all">
          {msfd.raw}
        </code>
      ) : null}
    </span>
  )
}

const zoneColumns: DataTableColumn<MaritimeFeature>[] = [
  {
    id: 'zone',
    header: 'Strefa',
    mobile: 'title',
    cell: (zone) => (
      <FeatureName
        name={zone.name}
        nameShort={zone.name_short}
        externalId={zone.external_id}
      />
    ),
  },
  {
    id: 'type',
    header: 'Typ',
    mobile: 'meta',
    cell: (zone) => maritimeFeatureTypeLabel(zone.feature_type),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (zone) => <StatusCell status={zone.status} />,
  },
  {
    id: 'area',
    header: 'Powierzchnia',
    align: 'right',
    mobile: 'body',
    cell: (zone) => metricCell(zone.properties.area_official, 'km²'),
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'body',
    cell: (zone) => maritimeSourceLabel(zone.source),
  },
]

const portColumns: DataTableColumn<MaritimeFeature>[] = [
  {
    id: 'port',
    header: 'Nazwa',
    mobile: 'title',
    cell: (port) => (
      <FeatureName
        name={port.name}
        nameShort={port.name_short}
        externalId={port.external_id}
      />
    ),
  },
  {
    id: 'type',
    header: 'Typ',
    mobile: 'meta',
    cell: (port) => maritimeFeatureTypeLabel(port.feature_type),
  },
  {
    id: 'code',
    header: 'Kod',
    mobile: 'meta',
    cell: (port) => String(port.properties.port_type_code ?? EMPTY_VALUE),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (port) => <StatusCell status={port.status} />,
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'body',
    cell: (port) => maritimeSourceLabel(port.source),
  },
]

const featureColumns: DataTableColumn<MaritimeFeature>[] = [
  {
    id: 'feature',
    header: 'Nazwa',
    mobile: 'title',
    cell: (feature) => (
      <FeatureName
        name={feature.name}
        nameShort={feature.name_short}
        externalId={feature.external_id}
      />
    ),
  },
  {
    id: 'type',
    header: 'Typ',
    mobile: 'meta',
    cell: (feature) => maritimeFeatureTypeLabel(feature.feature_type),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (feature) => <StatusCell status={feature.status} />,
  },
  {
    id: 'dimensions',
    header: 'Wymiary',
    mobile: 'body',
    cell: (feature) => (
      <span className="break-words">
        {maritimeDimensionsSummary(feature.properties)}
      </span>
    ),
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'body',
    cell: (feature) => maritimeSourceLabel(feature.source),
  },
]

const bathymetryColumns: DataTableColumn<MaritimeContour>[] = [
  {
    id: 'contour',
    header: 'Kontur',
    mobile: 'title',
    cell: (contour) => (
      <code className="font-mono text-sm break-all">
        {contour.external_id}
      </code>
    ),
  },
  {
    id: 'elevation',
    header: 'Wysokość',
    align: 'right',
    mobile: 'meta',
    cell: (contour) =>
      `${formatMaritimeNumber(contour.elevation_m, 0)} m`,
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'body',
    cell: (contour) => maritimeSourceLabel(contour.source),
  },
]

const habitatColumns: DataTableColumn<MaritimeHabitat>[] = [
  {
    id: 'eunis',
    header: 'Kod EUNIS',
    mobile: 'title',
    cell: (habitat) => (
      <Badge variant="outline" className="break-all">
        {habitat.eunis2019_code ?? EMPTY_VALUE}
      </Badge>
    ),
  },
  {
    id: 'level2',
    header: 'Poziom 2',
    mobile: 'body',
    cell: (habitat) => (
      <span className="break-words">
        {maritimeEunisLevel2Label(habitat.eunis_level2)}
      </span>
    ),
  },
  {
    id: 'substrate',
    header: 'Substrat',
    mobile: 'body',
    cell: (habitat) => maritimeSubstrateLabel(habitat.substrate),
  },
  {
    id: 'biozone',
    header: 'Biozona',
    mobile: 'body',
    cell: (habitat) => maritimeBiozoneLabel(habitat.biozone),
  },
  {
    id: 'msfd',
    header: 'MSFD BBHT',
    mobile: 'body',
    cell: (habitat) => <MsfdBbhtCell value={habitat.msfd_bbht} />,
  },
  {
    id: 'confidence',
    header: 'Pewność',
    mobile: 'meta',
    cell: (habitat) => (
      <StatusBadge tone={confidenceTone(habitat.confidence)}>
        {maritimeConfidenceLabel(habitat.confidence)}
      </StatusBadge>
    ),
  },
]

interface PanelProps {
  value: MaritimeSearch
  writeSearch: SectionSearchController<MaritimeSearch>['writeSearch']
}

function ZonesPortsPanel({ value, writeSearch }: PanelProps) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })

  const zonesQuery = useMaritimeZones({ limit: OPEN_DATA_PAGE_SIZE })
  const portsQuery = useMaritimePorts({
    q: value.q || undefined,
    limit: OPEN_DATA_PAGE_SIZE,
    offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
  })
  const zones = zonesQuery.data?.items ?? []
  const ports = portsQuery.data?.items ?? []
  const hasPortFilters = searchField.value.trim() !== ''
  const zonesPending =
    !zonesQuery.isError &&
    (zonesQuery.isPending ||
      (zonesQuery.isPlaceholderData && zones.length === 0))
  const zonesEmpty = !zonesQuery.isError && !zonesPending && zones.length === 0
  const portsPending =
    !portsQuery.isError &&
    (portsQuery.isPending ||
      (portsQuery.isPlaceholderData && ports.length === 0))
  const portsEmpty = !portsQuery.isError && !portsPending && ports.length === 0

  function clearPortFilters() {
    searchField.reset('')
    writeSearch({ ...emptyMaritimeSearch(), section: 'zones-ports' })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="maritime-zones-ports"
    >
      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Strefy morskie</h3>
        <QueryState
          isPending={zonesPending}
          isError={zonesQuery.isError && zones.length === 0}
          error={zonesQuery.error}
          onRetry={() => zonesQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać stref morskich."
          isEmpty={zonesEmpty}
          loading={<LoadingState variant="table" />}
          empty={<OpenDataEmptyState hasActiveFilters={false} />}
        >
          <div className="flex min-w-0 flex-col gap-3">
            {zonesQuery.isError && zones.length > 0 ? (
              <ErrorState
                message="Nie udało się odświeżyć stref morskich. Pokazuję ostatnie znane dane."
                onRetry={() => zonesQuery.refetch({ throwOnError: true })}
              />
            ) : null}
            {zones.length > 0 ? (
              <div data-testid="maritime-zones-table" className="min-w-0">
                <DataTable
                  rows={zones}
                  columns={zoneColumns}
                  rowKey={(zone) => zone.id}
                  rowTestId={() => 'maritime-zone-row'}
                  ariaLabel="Strefy morskie"
                />
              </div>
            ) : null}
          </div>
        </QueryState>
      </section>

      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Porty, redy i mariny</h3>
        <FilterBar
          onClear={clearPortFilters}
          hasActiveFilters={hasPortFilters}
        >
          <SearchField
            label="Szukaj"
            ariaLabel="Szukaj portu"
            placeholder="nazwa portu"
            value={searchField.value}
            onChange={searchField.onChange}
            className="min-w-0 flex-1 basis-full sm:basis-64"
          />
        </FilterBar>
        <QueryState
          isPending={portsPending}
          isError={portsQuery.isError && ports.length === 0}
          error={portsQuery.error}
          onRetry={() => portsQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać portów."
          isEmpty={portsEmpty}
          loading={<LoadingState variant="table" />}
          empty={
            <OpenDataEmptyState hasActiveFilters={hasPortFilters} />
          }
        >
          <div className="flex min-w-0 flex-col gap-3">
            {portsQuery.isError && ports.length > 0 ? (
              <ErrorState
                message="Nie udało się odświeżyć portów. Pokazuję ostatnie znane dane."
                onRetry={() => portsQuery.refetch({ throwOnError: true })}
              />
            ) : null}
            {ports.length > 0 ? (
              <div data-testid="maritime-ports-table" className="min-w-0">
                <DataTable
                  rows={ports}
                  columns={portColumns}
                  rowKey={(port) => port.id}
                  rowTestId={() => 'maritime-port-row'}
                  ariaLabel="Porty, redy i mariny"
                />
              </div>
            ) : null}
            {!portsQuery.isError &&
            portsQuery.data &&
            portsQuery.data.total > 0 &&
            ports.length > 0 ? (
              <Pagination
                page={value.page}
                pageCount={Math.max(
                  1,
                  Math.ceil(portsQuery.data.total / OPEN_DATA_PAGE_SIZE),
                )}
                total={portsQuery.data.total}
                onPageChange={(page) => writeSearch({ ...value, page })}
                disabled={portsQuery.isFetching}
              />
            ) : null}
          </div>
        </QueryState>
      </section>
    </div>
  )
}

const FEATURE_QUERY_VALUES: Record<string, string> = {
  WRECK: 'wreck',
  RESTRICTED_ZONE: 'restricted_zone',
  TRAFFIC_ROUTE: 'traffic_route',
  SAFETY_ZONE: 'safety_zone',
  CABLE_PIPELINE: 'cable_pipeline',
  WIND_FARM: 'wind_farm',
}

const FEATURE_QUERY_TYPES: MaritimeFeatureQueryType[] = Object.entries(
  FEATURE_QUERY_VALUES,
).map(([stored, query]) => ({ stored, query }))

function featureQueryTypes(
  allowedTypes: readonly string[],
): MaritimeFeatureQueryType[] {
  return FEATURE_QUERY_TYPES.filter((type) =>
    allowedTypes.includes(type.stored),
  )
}

function FeaturePanel({
  allowedTypes,
  typeAriaLabel,
  label,
  testId,
  value,
  writeSearch,
}: PanelProps & {
  allowedTypes: readonly string[]
  typeAriaLabel: string
  label: string
  testId: string
}) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const groups = useMaritimeFeatureGroups(featureQueryTypes(allowedTypes), {
    selectedType: value.type === OPEN_DATA_ALL ? undefined : value.type,
    q: value.q || undefined,
    page: value.page - 1,
  })

  // Deduplicate by id in case a page boundary overlaps while offset paging is
  // running; the server total is taken only from each type's first page.
  const items = Array.from(
    new Map(
      groups
        .flatMap((group) =>
          group.pages.flatMap((result) => result.data?.items ?? []),
        )
        .map((item) => [item.id, item]),
    ).values(),
  )
  const total = groups.reduce(
    (sum, group) => sum + (group.pages[0]?.data?.total ?? 0),
    0,
  )
  const isPending =
    groups.length > 0 &&
    groups.every((group) =>
      group.pages.every((result) => result.isPending),
    )
  const firstError = groups
    .flatMap((group) => group.pages)
    .find((result) => result.isError)?.error
  const isError = groups.some((group) =>
    group.pages.some((result) => result.isError),
  )
  const isFetching = groups.some((group) =>
    group.pages.some((result) => result.isFetching),
  )
  const hasActiveFilters =
    value.type !== OPEN_DATA_ALL || searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isFetching && items.length === 0))
  const queryEmpty = !isError && !queryPending && items.length === 0
  const hasMore = items.length < total

  function clearFilters() {
    searchField.reset('')
    writeSearch({ ...emptyMaritimeSearch(), section: value.section })
  }

  function refetch() {
    return Promise.all(
      groups.flatMap((group) =>
        group.pages.map((result) =>
          result.refetch({ throwOnError: true }),
        ),
      ),
    )
  }

  return (
    <div className="flex min-w-0 flex-col gap-4" data-testid={testId}>
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel={`Szukaj: ${label}`}
          placeholder="nazwa obiektu"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id={`open-data-${testId}-type`}
          label="Typ"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.type}
              onValueChange={(next) =>
                writeSearch({ ...value, type: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label={typeAriaLabel}
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie typy
                </SelectItem>
                {allowedTypes.map((featureType) => (
                  <SelectItem key={featureType} value={featureType}>
                    {maritimeFeatureTypeLabel(featureType)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && items.length === 0}
        error={firstError}
        onRetry={refetch}
        errorFallback={`Nie udało się pobrać ${label}.`}
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && items.length > 0 ? (
            <ErrorState
              message={`Nie udało się odświeżyć ${label}. Pokazuję ostatnie znane dane.`}
              onRetry={refetch}
            />
          ) : null}

          {items.length > 0 ? (
            <div data-testid="maritime-features-table" className="min-w-0">
              <DataTable
                rows={items}
                columns={featureColumns}
                rowKey={(feature) => feature.id}
                rowTestId={() => 'maritime-feature-row'}
                ariaLabel={`Obiekty: ${label}`}
              />
            </div>
          ) : null}

          {items.length > 0 ? (
            <div className="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
              <span>{`Wyświetlono ${formatCount(items.length)} z ${formatCount(total)}`}</span>
              {hasMore ? (
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={isFetching}
                  onClick={() =>
                    writeSearch({ ...value, page: value.page + 1 })
                  }
                >
                  {isFetching ? 'Ładowanie…' : 'Pokaż więcej'}
                </Button>
              ) : null}
            </div>
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}

function SeabedPanel({ value, writeSearch }: PanelProps) {
  const minField = useDebouncedUrlField({
    urlValue: value.minElevation === null ? '' : String(value.minElevation),
    normalize: normalizeSignedInteger,
    onCommit: (next) =>
      writeSearch({
        ...value,
        minElevation: next === '' ? null : Number(next),
        bathymetryPage: 1,
      }),
  })
  const maxField = useDebouncedUrlField({
    urlValue: value.maxElevation === null ? '' : String(value.maxElevation),
    normalize: normalizeSignedInteger,
    onCommit: (next) =>
      writeSearch({
        ...value,
        maxElevation: next === '' ? null : Number(next),
        bathymetryPage: 1,
      }),
  })
  const eunisField = useDebouncedUrlField({
    urlValue: value.eunis,
    onCommit: (next) =>
      writeSearch({ ...value, eunis: next, habitatPage: 1 }),
  })
  const substrateField = useDebouncedUrlField({
    urlValue: value.substrate,
    onCommit: (next) =>
      writeSearch({ ...value, substrate: next, habitatPage: 1 }),
  })

  const bathymetryParams = useMemo(
    () => ({
      min_elevation_m: value.minElevation ?? undefined,
      max_elevation_m: value.maxElevation ?? undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.bathymetryPage - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.bathymetryPage, value.maxElevation, value.minElevation],
  )
  const habitatParams = useMemo(
    () => ({
      eunis2019: value.eunis || undefined,
      substrate: maritimeSubstrateQuery(value.substrate),
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.habitatPage - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.eunis, value.habitatPage, value.substrate],
  )

  const bathymetryQuery = useMaritimeBathymetry(bathymetryParams)
  const habitatsQuery = useMaritimeHabitats(habitatParams)
  const contours = bathymetryQuery.data?.items ?? []
  const habitats = habitatsQuery.data?.items ?? []
  const hasBathymetryFilters = minField.value.trim() !== '' || maxField.value.trim() !== ''
  const hasHabitatFilters =
    eunisField.value.trim() !== '' || substrateField.value.trim() !== ''
  const bathymetryPending =
    !bathymetryQuery.isError &&
    (bathymetryQuery.isPending ||
      (bathymetryQuery.isPlaceholderData && contours.length === 0))
  const bathymetryEmpty =
    !bathymetryQuery.isError &&
    !bathymetryPending &&
    contours.length === 0
  const habitatsPending =
    !habitatsQuery.isError &&
    (habitatsQuery.isPending ||
      (habitatsQuery.isPlaceholderData && habitats.length === 0))
  const habitatsEmpty =
    !habitatsQuery.isError && !habitatsPending && habitats.length === 0

  function clearBathymetryFilters() {
    minField.reset('')
    maxField.reset('')
    writeSearch({
      ...value,
      minElevation: null,
      maxElevation: null,
      bathymetryPage: 1,
    })
  }

  function clearHabitatFilters() {
    eunisField.reset('')
    substrateField.reset('')
    writeSearch({
      ...value,
      eunis: '',
      substrate: '',
      habitatPage: 1,
    })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="maritime-seabed"
    >
      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Batymetria</h3>
        <OpenDataNote tone="warning" testId="maritime-bathymetry-warning">
          {`${MARITIME_BATHYMETRY_WARNING} ${
            bathymetryQuery.data?.notice ??
            'Dane EMODnet DTM 2024 nie są przeznaczone do nawigacji.'
          }`}
        </OpenDataNote>
        <FilterBar
          onClear={clearBathymetryFilters}
          hasActiveFilters={hasBathymetryFilters}
        >
          <Field
            id="open-data-maritime-bathymetry-min"
            label="Minimalna wysokość"
            className="min-w-0 flex-1 basis-full sm:basis-48"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                step={1}
                aria-label="Minimalna wysokość konturu"
                placeholder="np. -100"
                value={minField.value}
                onChange={(event) => minField.onChange(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>
          <Field
            id="open-data-maritime-bathymetry-max"
            label="Maksymalna wysokość"
            className="min-w-0 flex-1 basis-full sm:basis-48"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                step={1}
                aria-label="Maksymalna wysokość konturu"
                placeholder="np. 0"
                value={maxField.value}
                onChange={(event) => maxField.onChange(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>
        </FilterBar>

        <QueryState
          isPending={bathymetryPending}
          isError={bathymetryQuery.isError && contours.length === 0}
          error={bathymetryQuery.error}
          onRetry={() => bathymetryQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać konturów batymetrycznych."
          isEmpty={bathymetryEmpty}
          loading={<LoadingState variant="table" />}
          empty={
            <OpenDataEmptyState hasActiveFilters={hasBathymetryFilters} />
          }
        >
          <div className="flex min-w-0 flex-col gap-3">
            {bathymetryQuery.isError && contours.length > 0 ? (
              <ErrorState
                message="Nie udało się odświeżyć konturów batymetrycznych. Pokazuję ostatnie znane dane."
                onRetry={() =>
                  bathymetryQuery.refetch({ throwOnError: true })
                }
              />
            ) : null}
            {contours.length > 0 ? (
              <div
                data-testid="maritime-bathymetry-table"
                className="min-w-0"
              >
                <DataTable
                  rows={contours}
                  columns={bathymetryColumns}
                  rowKey={(contour) => contour.id}
                  rowTestId={() => 'maritime-bathymetry-row'}
                  ariaLabel="Kontury batymetryczne"
                />
              </div>
            ) : null}
            {!bathymetryQuery.isError &&
            bathymetryQuery.data &&
            bathymetryQuery.data.total > 0 &&
            contours.length > 0 ? (
              <Pagination
                page={value.bathymetryPage}
                pageCount={Math.max(
                  1,
                  Math.ceil(
                    bathymetryQuery.data.total / OPEN_DATA_PAGE_SIZE,
                  ),
                )}
                total={bathymetryQuery.data.total}
                onPageChange={(bathymetryPage) =>
                  writeSearch({ ...value, bathymetryPage })
                }
                disabled={bathymetryQuery.isFetching}
              />
            ) : null}
          </div>
        </QueryState>
        <OpenDataAttribution testId="maritime-bathymetry-attribution">
          <p className="break-words [overflow-wrap:anywhere]">
            {MARITIME_BATHYMETRY_ATTRIBUTION}
          </p>
        </OpenDataAttribution>
      </section>

      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Siedliska denne</h3>
        <OpenDataNote testId="maritime-habitats-modelled">
          {MARITIME_HABITATS_MODELLED}
        </OpenDataNote>
        <FilterBar
          onClear={clearHabitatFilters}
          hasActiveFilters={hasHabitatFilters}
        >
          <SearchField
            label="Kod EUNIS"
            ariaLabel="Filtr kodu EUNIS"
            placeholder="np. MB33"
            value={eunisField.value}
            onChange={eunisField.onChange}
            className="min-w-0 flex-1 basis-full sm:basis-56"
          />
          <SearchField
            label="Substrat"
            ariaLabel="Filtr substratu"
            placeholder="np. grube osady"
            value={substrateField.value}
            onChange={substrateField.onChange}
            className="min-w-0 flex-1 basis-full sm:basis-56"
          />
        </FilterBar>

        <QueryState
          isPending={habitatsPending}
          isError={habitatsQuery.isError && habitats.length === 0}
          error={habitatsQuery.error}
          onRetry={() => habitatsQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać siedlisk dennych."
          isEmpty={habitatsEmpty}
          loading={<LoadingState variant="table" />}
          empty={<OpenDataEmptyState hasActiveFilters={hasHabitatFilters} />}
        >
          <div className="flex min-w-0 flex-col gap-3">
            {habitatsQuery.isError && habitats.length > 0 ? (
              <ErrorState
                message="Nie udało się odświeżyć siedlisk dennych. Pokazuję ostatnie znane dane."
                onRetry={() => habitatsQuery.refetch({ throwOnError: true })}
              />
            ) : null}
            {habitats.length > 0 ? (
              <div data-testid="maritime-habitats-table" className="min-w-0">
                <DataTable
                  rows={habitats}
                  columns={habitatColumns}
                  rowKey={(habitat) => habitat.id}
                  rowTestId={() => 'maritime-habitat-row'}
                  ariaLabel="Siedliska denne"
                />
              </div>
            ) : null}
            {!habitatsQuery.isError &&
            habitatsQuery.data &&
            habitatsQuery.data.total > 0 &&
            habitats.length > 0 ? (
              <Pagination
                page={value.habitatPage}
                pageCount={Math.max(
                  1,
                  Math.ceil(habitatsQuery.data.total / OPEN_DATA_PAGE_SIZE),
                )}
                total={habitatsQuery.data.total}
                onPageChange={(habitatPage) =>
                  writeSearch({ ...value, habitatPage })
                }
                disabled={habitatsQuery.isFetching}
              />
            ) : null}
          </div>
        </QueryState>
        <OpenDataAttribution testId="maritime-habitats-attribution">
          <p className="break-words [overflow-wrap:anywhere]">
            {MARITIME_HABITATS_ATTRIBUTION}
          </p>
        </OpenDataAttribution>
      </section>
    </div>
  )
}

function HumanActivityPanel({ value, writeSearch }: PanelProps) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const params = useMemo(
    () => ({
      type: value.type === OPEN_DATA_ALL ? undefined : value.type,
      status: value.status === OPEN_DATA_ALL ? undefined : value.status,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.page, value.q, value.status, value.type],
  )
  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useMaritimeHumanActivities(params)
  const activities = data?.items ?? []
  const hasActiveFilters =
    value.type !== OPEN_DATA_ALL ||
    value.status !== OPEN_DATA_ALL ||
    searchField.value.trim() !== ''
  const queryPending =
    !isError &&
    (isPending || (isPlaceholderData && activities.length === 0))
  const queryEmpty =
    !isError && !queryPending && activities.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch({ ...emptyMaritimeSearch(), section: 'human-activity' })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="maritime-human-activity"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj aktywności człowieka"
          placeholder="nazwa farmy, rurociągu lub portu"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id="open-data-maritime-human-type"
          label="Typ"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.type}
              onValueChange={(next) =>
                writeSearch({ ...value, type: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr typu aktywności człowieka"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie typy
                </SelectItem>
                {MARITIME_HUMAN_ACTIVITY_FILTERS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="open-data-maritime-human-status"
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
                aria-label="Filtr statusu aktywności człowieka"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie statusy
                </SelectItem>
                {MARITIME_HUMAN_ACTIVITY_STATUSES.map((status) => (
                  <SelectItem key={status} value={status}>
                    {maritimeStatusLabel(status)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && activities.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać aktywności człowieka."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && activities.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć aktywności człowieka. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}
          {activities.length > 0 ? (
            <div
              data-testid="maritime-human-activities-table"
              className="min-w-0"
            >
              <DataTable
                rows={activities}
                columns={featureColumns}
                rowKey={(activity) => activity.id}
                rowTestId={() => 'maritime-activity-row'}
                ariaLabel="Aktywność człowieka na morzu"
              />
            </div>
          ) : null}
          {!isError && data && data.total > 0 && activities.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / OPEN_DATA_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}

/**
 * Phase C12a “Morze” tab. Every section is current-only and read-only. SIPAM,
 * EMODnet Bathymetry, Seabed Habitats and Human Activities keep separate
 * tables and provenance strings; EFIS and GFW appear only as pending notes.
 */
export function MaritimePage() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseMaritimeSearch,
    build: buildMaritimeSearch,
  })

  function changeSection(next: MaritimeSection) {
    if (next === value.section) {
      return
    }

    writeSearch({ ...emptyMaritimeSearch(), section: next })
  }

  return (
    <div
      data-testid="open-data-maritime"
      className="flex min-w-0 flex-col gap-4"
    >
      <SegmentedControl
        value={value.section}
        onValueChange={changeSection}
        options={MARITIME_SECTIONS.map(({ key, label }) => ({
          value: key,
          label,
        }))}
        ariaLabel="Rodzaj danych morskich"
        className="w-fit max-w-full"
      />
      <SectionAttribution section={value.section} />

      <OpenDataNote testId="maritime-pending-sources">
        {MARITIME_PENDING_NOTE}
      </OpenDataNote>

      {value.section === 'zones-ports' ? (
        <ZonesPortsPanel value={value} writeSearch={writeSearch} />
      ) : value.section === 'safety' ? (
        <FeaturePanel
          value={value}
          writeSearch={writeSearch}
          allowedTypes={MARITIME_SAFETY_TYPES}
          typeAriaLabel="Filtr typu danych morskich"
          label="obiektów bezpieczeństwa"
          testId="maritime-safety"
        />
      ) : value.section === 'infrastructure' ? (
        <FeaturePanel
          value={value}
          writeSearch={writeSearch}
          allowedTypes={MARITIME_INFRASTRUCTURE_TYPES}
          typeAriaLabel="Filtr typu danych morskich"
          label="obiektów infrastruktury"
          testId="maritime-infrastructure"
        />
      ) : value.section === 'seabed' ? (
        <SeabedPanel value={value} writeSearch={writeSearch} />
      ) : (
        <HumanActivityPanel value={value} writeSearch={writeSearch} />
      )}
    </div>
  )
}
