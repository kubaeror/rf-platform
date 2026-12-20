import { useMemo, type ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  NetworkCitySummary,
  NetworkCountryStats,
  NetworkSource,
  NetworkSourceStats,
  NetworkTrafficClassStats,
} from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ANALYTICS_PORT_COUNT_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_GATED_NOTE,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
  formatDeclaredGbps,
  isNetworkSourcePending,
  networkSourceStatusLabel,
  networkSourceStatusTone,
  trafficClassLabel,
} from './network'
import { networkSearchCodec } from './networkSearch'
import { useNetworkAnalytics } from './useNetwork'

function KpiCard({
  label,
  value,
  hint,
  testId,
}: {
  label: string
  value: ReactNode
  hint?: string
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-1 px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {value}
        </p>
        {hint ? (
          <p className="text-xs break-words text-muted-foreground">{hint}</p>
        ) : null}
      </CardContent>
    </Card>
  )
}

const countryColumns: DataTableColumn<NetworkCountryStats>[] = [
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'title',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{row.country_name_pl}</span>
        <span className="text-xs text-muted-foreground">{row.country_code}</span>
      </div>
    ),
  },
  {
    id: 'cities',
    header: 'Miasta',
    mobile: 'meta',
    cell: (row) => formatCount(row.cities),
  },
  {
    id: 'boundaries',
    header: 'Granice',
    mobile: 'meta',
    cell: (row) => formatCount(row.boundaries),
  },
  {
    id: 'facilities',
    header: 'Obiekty',
    mobile: 'meta',
    cell: (row) => formatCount(row.facilities),
  },
  {
    id: 'ixps',
    header: 'IXP',
    mobile: 'meta',
    cell: (row) => formatCount(row.ixps),
  },
  {
    id: 'operators',
    header: 'Operatorzy',
    mobile: 'meta',
    cell: (row) => formatCount(row.operators),
  },
  {
    id: 'declaredIxp',
    header: 'Deklarowana pojemność portów IXP',
    mobile: 'body',
    cell: (row) => `Deklarowana: ${formatDeclaredGbps(row.declared_ixp_speed_mbps)}`,
  },
]

const cityColumns: DataTableColumn<NetworkCitySummary>[] = [
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'title',
    cell: (row) => <span className="font-medium break-words">{row.name}</span>,
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (row) => row.country_code,
  },
  {
    id: 'facilities',
    header: 'Obiekty',
    mobile: 'meta',
    cell: (row) => formatCount(row.facility_count),
  },
  {
    id: 'ixps',
    header: 'IXP',
    mobile: 'meta',
    cell: (row) => formatCount(row.ixp_count),
  },
  {
    id: 'operators',
    header: 'Operatorzy',
    mobile: 'meta',
    cell: (row) => formatCount(row.operator_count),
  },
  {
    id: 'declaredIxp',
    header: 'Deklarowana pojemność portów IXP',
    mobile: 'body',
    cell: (row) =>
      `${formatDeclaredGbps(row.declared_ixp_speed_mbps)} · porty: ${formatCount(row.declared_ixp_port_count)}`,
  },
]

const trafficColumns: DataTableColumn<NetworkTrafficClassStats>[] = [
  {
    id: 'class',
    header: 'Klasa ruchu',
    mobile: 'title',
    cell: (row) => trafficClassLabel(row.info_traffic),
  },
  {
    id: 'networks',
    header: 'Sieci',
    mobile: 'meta',
    cell: (row) => formatCount(row.networks),
  },
]

interface SourceRow {
  source_key: string
  source?: NetworkSource
  stats?: NetworkSourceStats
  name: string
}

const sourceColumns: DataTableColumn<SourceRow>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => <span className="font-medium break-words">{row.name}</span>,
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (row) =>
      row.source ? (
        <StatusBadge tone={networkSourceStatusTone(row.source)}>
          {networkSourceStatusLabel(row.source)}
        </StatusBadge>
      ) : (
        EMPTY_VALUE
      ),
  },
  {
    id: 'records',
    header: 'Rekordy',
    mobile: 'meta',
    cell: (row) =>
      formatCount(row.stats?.record_count ?? row.source?.record_count),
  },
  {
    id: 'availability',
    header: 'Dane',
    mobile: 'meta',
    cell: (row) => {
      const available = row.stats?.data_available ?? row.source?.data_available
      return available ? (
        <StatusBadge tone="success">Dane dostępne</StatusBadge>
      ) : (
        <StatusBadge tone="warning">Brak danych</StatusBadge>
      )
    },
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'body',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5 text-xs">
        <span className="break-words">
          {row.source
            ? labelOf('dataFreshness', row.source.data_freshness)
            : EMPTY_VALUE}
        </span>
        <span className="break-words text-muted-foreground">
          {`Ostatnia synchronizacja: ${formatDateTime(
            row.source?.last_success_at ?? null,
          )}`}
        </span>
        {(row.stats?.stale ?? row.source?.stale) ? (
          <span className="break-words text-muted-foreground">
            Dane nieaktualne
          </span>
        ) : null}
      </div>
    ),
  },
]

export function NetworkAnalyticsSection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const params = useMemo(
    () => ({ country: value.country ?? undefined }),
    [value.country],
  )
  const { data, isPending, isError, error, refetch } = useNetworkAnalytics(params)
  const hasActiveFilters = value.country !== null
  const gated = data?.gated === true

  const sourceRows: SourceRow[] = useMemo(() => {
    if (!data) {
      return []
    }
    const freshness = new Map(data.freshness.map((source) => [source.key, source]))
    const stats = new Map(
      data.by_source.map((source) => [source.source_key, source]),
    )
    const keys = [
      ...new Set([...data.freshness.map((source) => source.key), ...data.by_source.map((source) => source.source_key)]),
    ]
    return keys.map((key) => {
      const source = freshness.get(key)
      const stat = stats.get(key)
      return {
        source_key: key,
        source,
        stats: stat,
        name: source?.name ?? key,
      }
    })
  }, [data])

  const totals = data?.totals
  const hasPendingSource = Boolean(
    data?.freshness.some((source) => isNetworkSourcePending(source)),
  )

  return (
    <div
      data-testid="network-analytics"
      className="flex min-w-0 flex-col gap-4"
    >
      <NetworkSectionHeading>Analityka sieci</NetworkSectionHeading>

      <FilterBar
        onClear={() =>
          writeSearch({ ...value, country: null, page: 1 })
        }
        hasActiveFilters={hasActiveFilters}
      >
        <CountryFilterField
          value={value.country}
          onChange={(country) =>
            writeSearch({ ...value, country, page: 1 })
          }
        />
      </FilterBar>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać analityki sieciowej."
        isEmpty={!isPending && !isError && gated}
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Dane sieciowe są niedostępne"
            description={NETWORK_GATED_NOTE}
          />
        }
      >
        {data && totals ? (
          <div className="flex min-w-0 flex-col gap-4">
            <div className="flex min-w-0 flex-col gap-2">
              <NetworkNote>{NETWORK_NONCOMMERCIAL_NOTE}</NetworkNote>
              <NetworkNote>{DECLARED_IXP_CAPACITY_NOTE}</NetworkNote>
              <NetworkNote testId="network-analytics-port-count-note">
                {NETWORK_ANALYTICS_PORT_COUNT_NOTE}
              </NetworkNote>
              {hasPendingSource ? (
                <NetworkNote tone="warning">
                  {NETWORK_PENDING_NOTE}
                </NetworkNote>
              ) : null}
              <NetworkNote>{NETWORK_ATTRIBUTION}</NetworkNote>
            </div>

            <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-4">
              <KpiCard
                label="Miasta"
                value={formatCount(totals.cities)}
                testId="network-kpi-cities"
              />
              <KpiCard
                label="Granice"
                value={formatCount(totals.boundaries)}
                testId="network-kpi-boundaries"
              />
              <KpiCard
                label="Obiekty"
                value={formatCount(totals.facilities)}
                testId="network-kpi-facilities"
              />
              <KpiCard
                label="IXP"
                value={formatCount(totals.ixps)}
                testId="network-kpi-ixps"
              />
              <KpiCard
                label="Operatorzy"
                value={formatCount(totals.operators)}
                testId="network-kpi-operators"
              />
              <KpiCard
                label="Deklarowana pojemność portów IXP"
                value={formatDeclaredGbps(totals.declared_ixp_speed_mbps)}
                testId="network-kpi-declared-ixp"
              />
              <KpiCard
                label="Operacyjna pojemność portów IXP"
                value={formatDeclaredGbps(totals.operational_ixp_speed_mbps)}
                testId="network-kpi-operational-ixp"
              />
              <KpiCard
                label="Deklarowane porty IXP"
                value={formatCount(totals.declared_ixp_port_count)}
                hint="Liczba portów zadeklarowana przez operatorów IXP"
                testId="network-kpi-declared-ports"
              />
            </div>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Klasy ruchu
              </h3>
              <div data-testid="network-traffic-classes" className="min-w-0">
                <DataTable
                  rows={data.traffic_classes}
                  columns={trafficColumns}
                  rowKey={(row) => row.info_traffic}
                  rowTestId={() => 'network-traffic-class-row'}
                  ariaLabel="Klasy ruchu sieciowego"
                  empty={
                    <EmptyState title="Brak danych o klasach ruchu." />
                  }
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Top kraje
              </h3>
              <div data-testid="network-top-countries" className="min-w-0">
                <DataTable
                  rows={data.by_country}
                  columns={countryColumns}
                  rowKey={(row) => row.country_code}
                  rowTestId={() => 'network-country-row'}
                  ariaLabel="Top kraje sieciowe"
                  empty={<EmptyState title="Brak danych krajowych." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Top miasta
              </h3>
              <div data-testid="network-top-cities" className="min-w-0">
                <DataTable
                  rows={data.top_cities}
                  columns={cityColumns}
                  rowKey={(row) => row.id}
                  rowTestId={() => 'network-top-city-row'}
                  ariaLabel="Top miasta sieciowe"
                  empty={<EmptyState title="Brak danych miejskich." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Źródła i świeżość
              </h3>
              <div data-testid="network-source-freshness" className="min-w-0">
                <DataTable
                  rows={sourceRows}
                  columns={sourceColumns}
                  rowKey={(row) => row.source_key}
                  rowTestId={() => 'network-analytics-source-row'}
                  ariaLabel="Źródła i świeżość danych sieciowych"
                  empty={<EmptyState title="Brak danych o źródłach." />}
                />
              </div>
            </section>
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
