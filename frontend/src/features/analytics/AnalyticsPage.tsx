import { useCallback, useEffect, useMemo, type ReactNode } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import {
  MetricList,
  type MetricListItem,
} from '@/components/data/metric-list'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { UNKNOWN_LABEL, labelOf } from '@/lib/labels'
import { cn } from '@/lib/utils'
import type {
  BandCoverage,
  CoverageResponse,
  OperatorCoverage,
  RegionCoverage,
  SourceFreshness,
} from '@/types/api'

import { coverageBarPercent, formatCoveragePercent } from './analytics'
import {
  buildCoverageSearch,
  coverageRegionLevel,
  emptyCoverageFilters,
  hasCoverageFilters,
  parseCoverageSearch,
  type CoverageFilters as CoverageFilterState,
} from './analyticsSearch'
import { BtsAnalyticsSection } from './BtsAnalyticsSection'
import { CoverageFilters } from './CoverageFilters'
import { CoverageTrendChart } from './CoverageTrendChart'
import { RegionChoropleth } from './RegionChoropleth'
import { useCoverage, useCoverageOptions } from './useAnalytics'

function freshnessSourceLabel(value: string): string {
  const direct = labelOf('freshnessSource', value)
  if (direct !== UNKNOWN_LABEL) {
    return direct
  }

  return labelOf('freshnessSource', value.trim().toUpperCase())
}

function freshnessLevelLabel(value: string): string {
  const direct = labelOf('dataFreshness', value)
  if (direct !== UNKNOWN_LABEL) {
    return direct
  }

  return labelOf('dataFreshness', value.trim().toUpperCase())
}

function SummaryCard({
  label,
  value,
  hint,
  testId,
  warn = false,
}: {
  label: string
  value: ReactNode
  hint?: string
  testId: string
  warn?: boolean
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-1 px-4">
        <p
          className={cn(
            'text-2xl font-semibold break-words tabular-nums',
            warn ? 'text-destructive' : '',
          )}
        >
          {value}
        </p>
        {hint ? (
          <p className="text-xs break-words text-muted-foreground">{hint}</p>
        ) : null}
      </CardContent>
    </Card>
  )
}

function Bar({ percent }: { percent: number }) {
  return (
    <span
      aria-hidden="true"
      className="block h-1.5 min-w-16 overflow-hidden rounded-full bg-muted"
    >
      <span
        className="block h-full rounded-full bg-primary"
        style={{ width: `${percent}%` }}
      />
    </span>
  )
}

function BandsTable({
  rows,
  totalChannels,
}: {
  rows: BandCoverage[]
  totalChannels: number
}) {
  const columns: DataTableColumn<BandCoverage>[] = [
    {
      id: 'band',
      header: 'Pasmo',
      mobile: 'title',
      cell: (row) => <span className="font-medium">{row.band}</span>,
    },
    {
      id: 'stations',
      header: 'Stacje',
      align: 'right',
      mobile: 'meta',
      cell: (row) => formatCount(row.stations),
    },
    {
      id: 'channels',
      header: 'Kanały',
      align: 'right',
      mobile: 'meta',
      cell: (row) => formatCount(row.channels),
    },
    {
      id: 'share',
      header: 'Udział kanałów',
      mobile: 'body',
      className: 'w-40',
      cell: (row) => (
        <div className="flex min-w-0 items-center gap-2">
          <Bar percent={coverageBarPercent(row.channels, totalChannels)} />
          <span className="w-12 shrink-0 text-right text-xs text-muted-foreground">
            {formatCoveragePercent(row.channels, totalChannels)}
          </span>
        </div>
      ),
    },
  ]

  return (
    <div data-testid="analytics-bands" className="min-w-0">
      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.band}
        rowTestId={() => 'analytics-band-row'}
        ariaLabel="Pokrycie pasm częstotliwości"
      />
    </div>
  )
}

const operatorColumns: DataTableColumn<OperatorCoverage>[] = [
  {
    id: 'operator',
    header: 'Operator',
    mobile: 'title',
    cell: (row) => <span className="font-medium break-words">{row.operator}</span>,
  },
  {
    id: 'stations',
    header: 'Stacje',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.stations),
  },
  {
    id: 'channels',
    header: 'Kanały',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.channels),
  },
]

function OperatorsTable({ rows }: { rows: OperatorCoverage[] }) {
  return (
    <div data-testid="analytics-operators" className="min-w-0">
      <DataTable
        rows={rows}
        columns={operatorColumns}
        rowKey={(row) => row.operator}
        ariaLabel="Pokrycie operatorów"
      />
    </div>
  )
}

const regionColumns: DataTableColumn<RegionCoverage>[] = [
  {
    id: 'teryt',
    header: 'TERYT',
    mobile: 'meta',
    cell: (row) => (
      <span className="font-mono text-xs">{row.teryt_code ?? EMPTY_VALUE}</span>
    ),
  },
  {
    id: 'name',
    header: 'Województwo',
    mobile: 'title',
    cell: (row) => <span className="font-medium break-words">{row.name}</span>,
  },
  {
    id: 'stations',
    header: 'Stacje',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.stations),
  },
  {
    id: 'geolocated',
    header: 'Geolokalizacja',
    align: 'right',
    mobile: 'body',
    cell: (row) => formatCoveragePercent(row.geolocated, row.stations),
  },
]

function RegionsTable({ rows }: { rows: RegionCoverage[] }) {
  return (
    <div data-testid="analytics-regions" className="min-w-0">
      <DataTable
        rows={rows}
        columns={regionColumns}
        rowKey={(row) => row.teryt_code ?? 'unassigned'}
        ariaLabel="Pokrycie regionów"
      />
    </div>
  )
}

const freshnessColumns: DataTableColumn<SourceFreshness>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">
        {freshnessSourceLabel(row.source)}
      </span>
    ),
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'meta',
    cell: (row) => freshnessLevelLabel(row.data_freshness),
  },
  {
    id: 'last-success',
    header: 'Ostatni sukces',
    mobile: 'body',
    cell: (row) => (
      <span className="text-muted-foreground">
        {formatDateTime(row.last_success_at)}
      </span>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'actions',
    cell: (row) => (
      <StatusBadge tone={row.stale ? 'danger' : 'success'}>
        {row.stale ? 'Nieaktualne' : 'Aktualne'}
      </StatusBadge>
    ),
  },
]

function FreshnessTable({ rows }: { rows: SourceFreshness[] }) {
  if (rows.length === 0) {
    return (
      <EmptyState title="Brak źródeł workerów z zapisanym przebiegiem." />
    )
  }

  return (
    <div data-testid="analytics-freshness" className="min-w-0">
      <DataTable
        rows={rows}
        columns={freshnessColumns}
        rowKey={(row) => row.source}
        ariaLabel="Świeżość źródeł workerów"
      />
    </div>
  )
}

function Section({
  title,
  description,
  children,
}: {
  title: string
  description?: string
  children: ReactNode
}) {
  return (
    <Card className="min-w-0 gap-3 py-4">
      <CardHeader className="gap-1 px-4">
        <CardTitle as="h2" className="text-sm font-semibold">
          {title}
        </CardTitle>
        {description ? (
          <p className="text-xs text-muted-foreground">{description}</p>
        ) : null}
      </CardHeader>
      <CardContent className="min-w-0 px-4">{children}</CardContent>
    </Card>
  )
}

function CoverageContent({
  coverage,
  filters,
  onSelectRegion,
  onRegionLevelChange,
}: {
  coverage: CoverageResponse
  filters: CoverageFilterState
  onSelectRegion: (code: string | undefined) => void
  onRegionLevelChange: (level: 1 | 2) => void
}) {
  const regionLevel = coverageRegionLevel(filters)
  const qualityItems: MetricListItem[] = [
    {
      label: 'Stacje bez lokalizacji',
      value: formatCount(coverage.quality.missing_location),
      hint: 'Aktywne stacje bez współrzędnych',
    },
    {
      label: 'Stacje bez operatora',
      value: formatCount(coverage.quality.missing_operator),
      hint: 'Aktywne stacje bez przypisanego operatora',
    },
    {
      label: 'Nieznana jakość danych',
      value: formatCount(coverage.quality.unknown_quality),
      hint: 'Aktywne stacje o nieznanej jakości',
    },
  ]

  return (
    <>
      <div className="grid min-w-0 grid-cols-2 gap-3 @2xl:grid-cols-3 @6xl:grid-cols-6">
        <SummaryCard
          testId="analytics-card-stations"
          label="Stacje"
          value={formatCount(coverage.totals.stations)}
          hint="Aktywne stacje UKE"
        />
        <SummaryCard
          testId="analytics-card-geolocated"
          label="Z geolokalizacją"
          value={formatCoveragePercent(
            coverage.totals.geolocated,
            coverage.totals.stations,
          )}
          hint={`${formatCount(coverage.totals.geolocated)} z ${formatCount(
            coverage.totals.stations,
          )}`}
        />
        <SummaryCard
          testId="analytics-card-channels"
          label="Kanały"
          value={formatCount(coverage.totals.channels)}
          hint="Aktywne kanały stacji"
        />
        <SummaryCard
          testId="analytics-card-operators"
          label="Operatorzy"
          value={formatCount(coverage.totals.operators)}
          hint="Unikalni operatorzy"
        />
        <SummaryCard
          testId="analytics-card-sources"
          label="Źródła UKE"
          value={formatCount(coverage.totals.sources)}
          hint="Typy źródeł stacji"
        />
        <SummaryCard
          testId="analytics-card-stale-sources"
          label="Nieaktualne źródła"
          value={formatCount(coverage.quality.stale_sources)}
          hint="Workery po progu świeżości"
          warn={coverage.quality.stale_sources > 0}
        />
      </div>

      <Section
        title={
          regionLevel === 2 ? 'Choroplet powiatów' : 'Choroplet województw'
        }
        description={
          regionLevel === 2
            ? 'Aktywne stacje lub kanały według powiatów (TERYT 4-cyfrowy, uproszczona geometria). Kliknięcie powiatu ustawia filtr regionu; lista obok jest dostępną alternatywą klawiaturową.'
            : 'Aktywne stacje lub kanały według województw. Kliknięcie regionu ustawia filtr regionu; lista obok jest dostępną alternatywą klawiaturową.'
        }
      >
        <RegionChoropleth
          filters={filters}
          selectedRegion={filters.region}
          onSelectRegion={onSelectRegion}
          level={regionLevel}
          onLevelChange={onRegionLevelChange}
        />
      </Section>

      <div className="grid min-w-0 gap-4 @5xl:grid-cols-2">
        <Section
          title="Pasma"
          description="Aktywne stacje i kanały według pasma częstotliwości."
        >
          <BandsTable
            rows={coverage.by_band}
            totalChannels={coverage.totals.channels}
          />
        </Section>

        <Section
          title="Top operatorzy"
          description="Maksymalnie 20 operatorów, sortowanych po liczbie stacji."
        >
          <OperatorsTable rows={coverage.by_operator} />
        </Section>

        <Section
          title="Regiony"
          description="Statyczne województwa TERYT; nieznany kod trafia do „Nieprzypisane”."
        >
          <RegionsTable rows={coverage.by_region} />
        </Section>

        <Section
          title="Świeżość źródeł"
          description="Tylko włączone i zatwierdzone źródła workerów z zapisanym przebiegiem."
        >
          <FreshnessTable rows={coverage.freshness} />
        </Section>
      </div>

      <Section
        title="Luki jakości danych"
        description="Braki w atrybutach aktywnych stacji UKE."
      >
        <MetricList items={qualityItems} columns={3} />
      </Section>

      <p className="text-xs text-muted-foreground">
        Wygenerowano: {formatDateTime(coverage.generated_at)}
      </p>
    </>
  )
}

/**
 * Current-state UKE coverage: aggregates only, no map and no historical
 * snapshot. The empty state follows `totals.stations`, not the fixed region
 * rows, so an empty catalog cannot hide behind sixteen zero rows.
 */
export function AnalyticsPage() {
  const location = useLocation()
  const navigate = useNavigate()
  const parsed = useMemo(
    () => parseCoverageSearch(location.search),
    [location.search],
  )
  const filters = parsed.value
  const hasActiveFilters = hasCoverageFilters(filters)

  const writeSearch = useCallback(
    (next: CoverageFilterState) => {
      const search = buildCoverageSearch(next).toString()
      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: true },
      )
    },
    [location.hash, location.pathname, navigate],
  )

  useEffect(() => {
    const canonical = buildCoverageSearch(filters).toString()
    const current = location.search.startsWith('?')
      ? location.search.slice(1)
      : location.search

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    filters,
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
  ])

  const selectRegion = useCallback(
    (code: string | undefined) => {
      const next: CoverageFilterState = { ...filters }
      if (code) {
        next.region = code
      } else {
        delete next.region
      }
      writeSearch(next)
    },
    [filters, writeSearch],
  )

  const changeRegionLevel = useCallback(
    (level: 1 | 2) => {
      const next: CoverageFilterState = { ...filters }
      if (level === 2) {
        next.regionLevel = '2'
      } else {
        delete next.regionLevel
      }
      writeSearch(next)
    },
    [filters, writeSearch],
  )

  const { data, isPending, isFetching, isError, error, refetch } =
    useCoverage(filters)
  const baseCoverage = useCoverageOptions()

  return (
    <section
      data-testid="analytics-page"
      aria-label="Pokrycie"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Pokrycie"
        description="Bieżące pokrycie stacji UKE: pasma, operatorzy, regiony i świeżość źródeł workerów. Dane tylko do odczytu, bez warstwy zewnętrznej."
      />

      <CoverageFilters
        filters={filters}
        baseCoverage={baseCoverage.data}
        onChange={writeSearch}
        onClear={() => writeSearch(emptyCoverageFilters())}
      />

      {hasActiveFilters ? (
        <div
          role="status"
          aria-live="polite"
          data-testid="analytics-filter-status"
          className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/40 px-3 py-2 text-sm"
        >
          <div className="min-w-0">
            <p className="font-medium">Pokazano dane dla wybranych filtrów</p>
            {data ? (
              <p
                data-testid="analytics-filter-count"
                className="text-xs text-muted-foreground"
              >
                Wyniki: {formatCount(data.totals.stations)} stacji,{' '}
                {formatCount(data.totals.channels)} kanałów
              </p>
            ) : null}
          </div>
        </div>
      ) : null}

      {isFetching && data ? (
        <p
          role="status"
          aria-live="polite"
          data-testid="analytics-updating"
          className="text-xs text-muted-foreground"
        >
          Aktualizowanie wyników…
        </p>
      ) : null}

      <QueryState
        isPending={isPending && !data}
        isError={isError && !data}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać analizy pokrycia."
        isEmpty={
          !isError &&
          data !== undefined &&
          data.totals.stations === 0 &&
          !hasActiveFilters
        }
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Brak danych do analizy"
            description="Brak aktywnych stacji UKE w bieżącym katalogu."
          />
        }
      >
        {data ? (
          <>
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć analizy pokrycia. Pokazuję ostatnie znane dane."
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}
            {data.totals.stations > 0 ? (
              <CoverageContent
                coverage={data}
                filters={filters}
                onSelectRegion={selectRegion}
                onRegionLevelChange={changeRegionLevel}
              />
            ) : hasActiveFilters ? (
              <EmptyState
                title="Brak danych dla wybranych filtrów"
                description="Żadna aktywna stacja UKE nie spełnia wybranych kryteriów."
              />
            ) : null}
          </>
        ) : null}
      </QueryState>

      <Section
        title="Trendy"
        description="Miesięczne liczniki aktywnych stacji i kanałów na najnowszych migawkach historii."
      >
        <CoverageTrendChart />
      </Section>

      <BtsAnalyticsSection />
    </section>
  )
}
