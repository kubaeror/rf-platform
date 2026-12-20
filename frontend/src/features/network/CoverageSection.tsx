import { useMemo, type ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount, safeExternalUrl } from '@/lib/format'
import type {
  NetworkCoverageCountryStats,
  NetworkCoveragePackSummary,
  NetworkCoverageSourceStats,
  NetworkCoverageTechStats,
  NetworkCoverageUnitSummary,
} from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  COVERAGE_GATED_NOTE,
  COVERAGE_PENDING_NOTE,
  coverageGeographyLabel,
  coverageLevelLabel,
  coverageMetricLabel,
  coverageSourceLabel,
  coverageTechLabel,
  coverageUnitLabel,
  formatCoverageDate,
  formatCoverageValue,
} from './network'
import {
  COVERAGE_LEVELS,
  COVERAGE_METRICS,
  COVERAGE_TECHS,
  isValidIsoDate,
  networkSearchCodec,
} from './networkSearch'
import {
  NETWORK_PAGE_SIZE,
  useNetworkCoverage,
  useNetworkCoverageAnalytics,
  useNetworkCoveragePacks,
} from './useNetwork'

const ALL = 'all'

function KpiCard({
  label,
  value,
  testId,
}: {
  label: string
  value: ReactNode
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {value}
        </p>
      </CardContent>
    </Card>
  )
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-base font-semibold tracking-tight break-words">
      {children}
    </h3>
  )
}

const coverageUnitColumns: DataTableColumn<NetworkCoverageUnitSummary>[] = [
  {
    id: 'unit',
    header: 'Jednostka',
    mobile: 'title',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{row.unit_name}</span>
        <code className="text-xs break-all text-muted-foreground">
          {row.unit_code}
        </code>
      </div>
    ),
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (row) => row.country_code,
  },
  {
    id: 'level',
    header: 'Poziom',
    mobile: 'meta',
    cell: (row) => coverageLevelLabel(row.level),
  },
  {
    id: 'technology',
    header: 'Technologia',
    mobile: 'body',
    cell: (row) => coverageTechLabel(row.technology),
  },
  {
    id: 'metric',
    header: 'Metryka',
    mobile: 'body',
    cell: (row) => coverageMetricLabel(row.metric),
  },
  {
    id: 'value',
    header: 'Wartość',
    mobile: 'body',
    cell: (row) => (
      <span className="font-medium whitespace-nowrap tabular-nums">
        {formatCoverageValue(row.value, row.unit)}
      </span>
    ),
  },
  {
    id: 'unitLabel',
    header: 'Jednostka miary',
    mobile: 'meta',
    cell: (row) => coverageUnitLabel(row.unit),
  },
  {
    id: 'period',
    header: 'Okres',
    mobile: 'meta',
    cell: (row) => formatCoverageDate(row.period_date),
  },
  {
    id: 'geography',
    header: 'Zasięg',
    mobile: 'meta',
    cell: (row) => coverageGeographyLabel(row.geography_type),
  },
  {
    id: 'geometry',
    header: 'Geometria',
    mobile: 'body',
    cell: (row) => (
      <StatusBadge tone={row.has_geometry ? 'success' : 'warning'}>
        {row.has_geometry ? 'Geometria dostępna' : 'Brak geometrii'}
      </StatusBadge>
    ),
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'meta',
    cell: (row) => coverageSourceLabel(row.source_key),
  },
]

const coverageCountryColumns: DataTableColumn<NetworkCoverageCountryStats>[] =
  [
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">
            {row.country_name_pl}
          </span>
          <span className="text-xs text-muted-foreground">
            {row.country_code}
          </span>
        </div>
      ),
    },
    {
      id: 'units',
      header: 'Jednostki',
      mobile: 'meta',
      cell: (row) => formatCount(row.units),
    },
    {
      id: 'latest',
      header: 'Najnowszy okres',
      mobile: 'meta',
      cell: (row) => formatCoverageDate(row.latest_period),
    },
    {
      id: 'breakdown',
      header: 'Rozbicie technologii',
      mobile: 'body',
      cell: (row) =>
        row.technology_breakdown.length > 0 ? (
          <ul className="flex min-w-0 flex-col gap-0.5 text-xs">
            {row.technology_breakdown.map((item) => (
              <li
                key={`${item.technology}-${item.metric}-${item.unit}-${item.source_key}`}
                className="break-words"
              >
                {`${coverageTechLabel(item.technology)} · ${coverageMetricLabel(item.metric)}: ${formatCount(item.units)} jedn., mediana ${formatCoverageValue(item.median_value, item.unit)}`}
              </li>
            ))}
          </ul>
        ) : (
          'Brak danych'
        ),
    },
  ]

const coverageTechColumns: DataTableColumn<NetworkCoverageTechStats>[] = [
  {
    id: 'technology',
    header: 'Technologia',
    mobile: 'title',
    cell: (row) => coverageTechLabel(row.technology),
  },
  {
    id: 'metric',
    header: 'Metryka',
    mobile: 'body',
    cell: (row) => coverageMetricLabel(row.metric),
  },
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'meta',
    cell: (row) => coverageSourceLabel(row.source_key),
  },
  {
    id: 'units',
    header: 'Jednostki',
    mobile: 'meta',
    cell: (row) => formatCount(row.units),
  },
  {
    id: 'min',
    header: 'Minimum',
    mobile: 'body',
    cell: (row) => (
      <span className="whitespace-nowrap tabular-nums">
        {formatCoverageValue(row.min_value, row.unit)}
      </span>
    ),
  },
  {
    id: 'median',
    header: 'Mediana',
    mobile: 'body',
    cell: (row) => (
      <span className="font-medium whitespace-nowrap tabular-nums">
        {formatCoverageValue(row.median_value, row.unit)}
      </span>
    ),
  },
  {
    id: 'max',
    header: 'Maksimum',
    mobile: 'body',
    cell: (row) => (
      <span className="whitespace-nowrap tabular-nums">
        {formatCoverageValue(row.max_value, row.unit)}
      </span>
    ),
  },
  {
    id: 'period',
    header: 'Okres maks.',
    mobile: 'meta',
    cell: (row) => formatCoverageDate(row.period_max),
  },
]

const coverageSourceColumns: DataTableColumn<NetworkCoverageSourceStats>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">
          {coverageSourceLabel(row.source_key)}
        </span>
        <code className="text-xs break-all text-muted-foreground">
          {row.source_key}
        </code>
      </div>
    ),
  },
  {
    id: 'units',
    header: 'Jednostki',
    mobile: 'meta',
    cell: (row) => formatCount(row.units),
  },
  {
    id: 'stats',
    header: 'Statystyki',
    mobile: 'meta',
    cell: (row) => formatCount(row.stats),
  },
  {
    id: 'latest',
    header: 'Najnowszy okres',
    mobile: 'body',
    cell: (row) => formatCoverageDate(row.latest_period),
  },
  {
    id: 'availability',
    header: 'Dane',
    mobile: 'meta',
    cell: (row) =>
      row.data_available ? (
        <StatusBadge tone="success">Dane dostępne</StatusBadge>
      ) : (
        <StatusBadge tone="warning">Brak danych</StatusBadge>
      ),
  },
]

function CoveragePackCard({ pack }: { pack: NetworkCoveragePackSummary }) {
  const termsHref = safeExternalUrl(pack.terms_url)
  const sourceName = coverageSourceLabel(pack.source_key)
  const license = pack.license?.trim() || 'Brak danych'
  const attribution = pack.attribution?.trim() || 'Brak danych'
  const datasetVersion = pack.dataset_version?.trim() || 'Brak danych'

  return (
    <Card
      data-testid="network-coverage-pack-card"
      data-source-key={pack.source_key}
      data-country-code={pack.country_code}
      className="min-w-0 gap-3 py-4"
    >
      <CardHeader className="min-w-0 px-4">
        <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
          <div className="flex min-w-0 flex-col gap-0.5">
            <p className="text-sm font-semibold break-words">{sourceName}</p>
            <code className="text-xs break-all text-muted-foreground">
              {pack.source_key}
            </code>
          </div>
          <StatusBadge tone={pack.data_available ? 'success' : 'warning'}>
            {pack.data_available ? 'Dane dostępne' : 'Brak danych'}
          </StatusBadge>
        </div>
      </CardHeader>
      <CardContent className="min-w-0 px-4">
        <dl className="grid min-w-0 gap-2 text-xs sm:grid-cols-2">
          <div className="min-w-0">
            <dt className="text-muted-foreground">Kraj</dt>
            <dd className="break-words font-medium">{pack.country_code}</dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-foreground">Jednostki</dt>
            <dd className="break-words font-medium tabular-nums">
              {formatCount(pack.unit_count)}
            </dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-foreground">Licencja</dt>
            <dd className="break-words [overflow-wrap:anywhere]">{license}</dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-foreground">Wersja zbioru</dt>
            <dd className="break-words [overflow-wrap:anywhere]">
              {datasetVersion}
            </dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-foreground">Najnowszy okres</dt>
            <dd className="break-words">{formatCoverageDate(pack.latest_period)}</dd>
          </div>
          <div className="min-w-0">
            <dt className="text-muted-foreground">Regulamin</dt>
            <dd className="break-words [overflow-wrap:anywhere]">
              {termsHref ? (
                <a
                  href={termsHref}
                  target="_blank"
                  rel="noopener noreferrer"
                  aria-label={`Regulamin pakietu: ${pack.source_key}`}
                  className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-8 items-center rounded-sm text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
                >
                  Regulamin
                </a>
              ) : (
                'Brak danych'
              )}
            </dd>
          </div>
          <div className="min-w-0 sm:col-span-2">
            <dt className="text-muted-foreground">Atrybucja</dt>
            <dd className="break-words [overflow-wrap:anywhere]">
              {attribution}
            </dd>
          </div>
        </dl>
      </CardContent>
    </Card>
  )
}

export function CoverageSection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)

  const coverageParams = useMemo(
    () => ({
      country: value.country ?? undefined,
      technology: value.coverageTech ?? undefined,
      metric: value.coverageMetric ?? undefined,
      level: value.coverageLevel ?? undefined,
      period_date: value.coveragePeriod ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [
      value.country,
      value.coverageLevel,
      value.coverageMetric,
      value.coveragePeriod,
      value.coverageTech,
      value.page,
    ],
  )
  const analyticsParams = useMemo(
    () => ({
      country: value.country ?? undefined,
      technology: value.coverageTech ?? undefined,
    }),
    [value.country, value.coverageTech],
  )

  const packsQuery = useNetworkCoveragePacks()
  const coverageQuery = useNetworkCoverage(coverageParams)
  const analyticsQuery = useNetworkCoverageAnalytics(analyticsParams)

  const packs = packsQuery.data ?? analyticsQuery.data?.packs ?? []
  const units = coverageQuery.data?.items ?? []
  const unitsTotal = coverageQuery.data?.total ?? 0
  const analytics = analyticsQuery.data

  const queries = [packsQuery, coverageQuery, analyticsQuery]
  const firstError = queries.find((query) => query.isError)?.error
  const isPending =
    packsQuery.isPending || analyticsQuery.isPending || coverageQuery.isPending

  const attributionLinks = packs
    .map((pack) => ({
      key: pack.source_key,
      name: coverageSourceLabel(pack.source_key),
      href: safeExternalUrl(pack.terms_url),
    }))
    .filter(
      (item): item is { key: string; name: string; href: string } =>
        item.href !== null,
    )

  const hasActiveFilters =
    value.country !== null ||
    value.coverageTech !== null ||
    value.coverageMetric !== null ||
    value.coverageLevel !== null ||
    value.coveragePeriod !== null

  function clearFilters() {
    writeSearch({
      ...value,
      country: null,
      coverageTech: null,
      coverageMetric: null,
      coverageLevel: null,
      coveragePeriod: null,
      page: 1,
    })
  }

  function retryAll() {
    return Promise.all(
      queries.map((query) => query.refetch({ throwOnError: true })),
    )
  }

  const totalUnits = analytics
    ? analytics.by_country.reduce((sum, row) => sum + row.units, 0)
    : 0
  const sourcesWithData = analytics
    ? analytics.by_source.filter((row) => row.data_available).length
    : 0
  const isEmpty =
    !isPending &&
    !queries.some((query) => query.isError) &&
    (packs.length === 0 ||
      analytics?.gated === true ||
      analytics?.available === false)

  return (
    <div data-testid="network-coverage" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Pokrycie</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <div
          role="note"
          data-testid="network-coverage-aggregate-note"
          className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground"
        >
          {COVERAGE_AGGREGATE_NOTE}
        </div>
        <NetworkNote
          tone="warning"
          testId="network-coverage-pending-note"
        >
          {COVERAGE_PENDING_NOTE}
        </NetworkNote>
        <NetworkNote testId="network-coverage-attribution">
          {COVERAGE_ATTRIBUTION}
        </NetworkNote>
        {attributionLinks.length > 0 ? (
          <div className="flex min-w-0 flex-wrap gap-x-4 gap-y-1">
            {attributionLinks.map((link) => (
              <a
                key={link.key}
                href={link.href}
                target="_blank"
                rel="noopener noreferrer"
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
              >
                {`Warunki użycia: ${link.name}`}
              </a>
            ))}
          </div>
        ) : null}
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <CountryFilterField
          id="network-coverage-country"
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-coverage-technology"
          label="Technologia"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.coverageTech ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  coverageTech:
                    next === ALL
                      ? null
                      : (next as typeof value.coverageTech),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr technologii pokrycia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie technologie</SelectItem>
                {COVERAGE_TECHS.map((technology) => (
                  <SelectItem key={technology} value={technology}>
                    {coverageTechLabel(technology)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-coverage-metric"
          label="Metryka"
          className="min-w-0 flex-1 basis-full sm:basis-52"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.coverageMetric ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  coverageMetric:
                    next === ALL
                      ? null
                      : (next as typeof value.coverageMetric),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr metryki pokrycia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie metryki</SelectItem>
                {COVERAGE_METRICS.map((metric) => (
                  <SelectItem key={metric} value={metric}>
                    {coverageMetricLabel(metric)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-coverage-level"
          label="Poziom"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.coverageLevel ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  coverageLevel:
                    next === ALL
                      ? null
                      : (next as typeof value.coverageLevel),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr poziomu pokrycia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie poziomy</SelectItem>
                {COVERAGE_LEVELS.map((level) => (
                  <SelectItem key={level} value={level}>
                    {coverageLevelLabel(level)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-coverage-period"
          label="Okres (data)"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="date"
              value={value.coveragePeriod ?? ''}
              autoComplete="off"
              onChange={(event) => {
                const next = event.target.value.trim()
                if (next === '') {
                  writeSearch({
                    ...value,
                    coveragePeriod: null,
                    page: 1,
                  })
                  return
                }
                if (isValidIsoDate(next)) {
                  writeSearch({
                    ...value,
                    coveragePeriod: next,
                    page: 1,
                  })
                }
              }}
            />
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={isPending}
        isError={queries.some((query) => query.isError)}
        error={firstError}
        onRetry={retryAll}
        errorFallback="Nie udało się pobrać danych pokrycia."
        isEmpty={isEmpty}
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Brak dostępnych pakietów pokrycia"
            description={COVERAGE_GATED_NOTE}
          />
        }
      >
        {analytics ? (
          <div className="flex min-w-0 flex-col gap-5">
            <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-4">
              <KpiCard
                label="Pakiety źródłowe"
                value={formatCount(packs.length)}
                testId="network-coverage-kpi-packs"
              />
              <KpiCard
                label="Kraje"
                value={formatCount(analytics.by_country.length)}
                testId="network-coverage-kpi-countries"
              />
              <KpiCard
                label="Jednostki"
                value={formatCount(totalUnits)}
                testId="network-coverage-kpi-units"
              />
              <KpiCard
                label="Źródła z danymi"
                value={formatCount(sourcesWithData)}
                testId="network-coverage-kpi-sources"
              />
            </div>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Pakiety źródeł</SectionHeading>
              <div
                data-testid="network-coverage-packs"
                className="grid min-w-0 gap-3 md:grid-cols-2"
              >
                {packs.map((pack) => (
                  <CoveragePackCard key={pack.source_key} pack={pack} />
                ))}
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Kraje</SectionHeading>
              <div
                data-testid="network-coverage-country-table"
                className="min-w-0"
              >
                <DataTable
                  rows={analytics.by_country}
                  columns={coverageCountryColumns}
                  rowKey={(row) => row.country_code}
                  rowTestId={() => 'network-coverage-country-row'}
                  rowAttributes={(row) => ({
                    'data-country-code': row.country_code,
                  })}
                  ariaLabel="Kraje — pokrycie sieci"
                  empty={
                    <EmptyState title="Brak krajów w wybranych filtrach." />
                  }
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Technologie</SectionHeading>
              <div
                data-testid="network-coverage-technology-table"
                className="min-w-0"
              >
                <DataTable
                  rows={analytics.by_technology}
                  columns={coverageTechColumns}
                  rowKey={(row) =>
                    `${row.technology}-${row.metric}-${row.unit}-${row.source_key}`
                  }
                  rowTestId={() => 'network-coverage-technology-row'}
                  ariaLabel="Technologie — pokrycie min/mediana/maks"
                  empty={
                    <EmptyState title="Brak technologii w wybranych filtrach." />
                  }
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Jednostki</SectionHeading>
              <QueryState
                isPending={coverageQuery.isPending}
                isError={false}
                error={null}
                isEmpty={!coverageQuery.isPending && units.length === 0}
                loading={<LoadingState variant="table" />}
                empty={
                  <EmptyState title="Brak danych pokrycia dla wybranych filtrów." />
                }
              >
                <div
                  data-testid="network-coverage-unit-table"
                  className="flex min-w-0 flex-col gap-3"
                >
                  <DataTable
                    rows={units}
                    columns={coverageUnitColumns}
                    rowKey={(row) =>
                      `${row.source_key}-${row.unit_id}-${row.technology}-${row.metric}-${row.geography_type}-${row.period_date}`
                    }
                    rowTestId={() => 'network-coverage-unit-row'}
                    rowAttributes={(row) => ({
                      'data-unit-code': row.unit_code,
                      'data-source-key': row.source_key,
                    })}
                    ariaLabel="Jednostki pokrycia — statystyki"
                    empty={
                      <EmptyState title="Brak danych pokrycia dla wybranych filtrów." />
                    }
                  />
                  {unitsTotal > 0 && units.length > 0 ? (
                    <Pagination
                      page={value.page}
                      pageCount={Math.max(
                        1,
                        Math.ceil(unitsTotal / NETWORK_PAGE_SIZE),
                      )}
                      total={unitsTotal}
                      onPageChange={(page) =>
                        writeSearch({ ...value, page })
                      }
                      disabled={coverageQuery.isFetching}
                    />
                  ) : null}
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Źródła</SectionHeading>
              <div
                data-testid="network-coverage-source-table"
                className="min-w-0"
              >
                <DataTable
                  rows={analytics.by_source}
                  columns={coverageSourceColumns}
                  rowKey={(row) => row.source_key}
                  rowTestId={() => 'network-coverage-source-row'}
                  rowAttributes={(row) => ({
                    'data-source-key': row.source_key,
                  })}
                  ariaLabel="Źródła — dostępność pakietów pokrycia"
                  empty={
                    <EmptyState title="Brak danych o źródłach pokrycia." />
                  }
                />
              </div>
            </section>
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
