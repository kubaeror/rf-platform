import { Link } from 'react-router-dom'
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
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  BackboneCountryStats,
  BackboneOwnerStats,
  BackboneSourceStats,
  BackboneStatusStats,
  BackboneTypeStats,
  NetworkSource,
} from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  NETWORK_GATED_NOTE,
  NETWORK_PENDING_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  formatKnownLengthKm,
  isNetworkSourcePending,
  networkSourceKeyLabel,
  networkSourceStatusLabel,
  networkSourceStatusTone,
  routeStatusLabel,
  routeTypeLabel,
} from './network'
import {
  ROUTE_STATUSES,
  ROUTE_TYPES,
  networkSearchCodec,
} from './networkSearch'
import { useNetworkBackboneAnalytics } from './useNetwork'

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

const countryColumns: DataTableColumn<BackboneCountryStats>[] = [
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
    id: 'routes',
    header: 'Trasy',
    mobile: 'meta',
    cell: (row) => formatCount(row.routes),
  },
  {
    id: 'submarine',
    header: 'Kable podmorskie',
    mobile: 'meta',
    cell: (row) => formatCount(row.submarine_cables),
  },
  {
    id: 'crossBorder',
    header: 'Transgraniczne',
    mobile: 'meta',
    cell: (row) => formatCount(row.cross_border_routes),
  },
  {
    id: 'landings',
    header: 'Punkty lądowania',
    mobile: 'meta',
    cell: (row) => formatCount(row.landings),
  },
]

const statusColumns: DataTableColumn<BackboneStatusStats>[] = [
  {
    id: 'status',
    header: 'Status',
    mobile: 'title',
    cell: (row) => routeStatusLabel(row.status),
  },
  {
    id: 'routes',
    header: 'Trasy',
    mobile: 'meta',
    cell: (row) => formatCount(row.routes),
  },
]

const typeColumns: DataTableColumn<BackboneTypeStats>[] = [
  {
    id: 'type',
    header: 'Typ',
    mobile: 'title',
    cell: (row) => routeTypeLabel(row.route_type),
  },
  {
    id: 'routes',
    header: 'Trasy',
    mobile: 'meta',
    cell: (row) => formatCount(row.routes),
  },
  {
    id: 'length',
    header: 'Znana długość',
    mobile: 'meta',
    cell: (row) => formatKnownLengthKm(row.known_length_km),
  },
]

const ownerColumns: DataTableColumn<BackboneOwnerStats>[] = [
  {
    id: 'owner',
    header: 'Właściciel',
    mobile: 'title',
    cell: (row) => <span className="break-words">{row.owner}</span>,
  },
  {
    id: 'routes',
    header: 'Trasy',
    mobile: 'meta',
    cell: (row) => formatCount(row.routes),
  },
]

interface SourceRow {
  source_key: string
  source?: NetworkSource
  stats?: BackboneSourceStats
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
        'Brak danych'
      ),
  },
  {
    id: 'routes',
    header: 'Trasy',
    mobile: 'meta',
    cell: (row) => formatCount(row.stats?.routes),
  },
  {
    id: 'landings',
    header: 'Punkty lądowania',
    mobile: 'meta',
    cell: (row) => formatCount(row.stats?.landings),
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
            : 'Brak danych'}
        </span>
        <span className="break-words text-muted-foreground">
          {`Ostatnia synchronizacja: ${formatDateTime(
            row.source?.last_success_at ?? null,
          )}`}
        </span>
      </div>
    ),
  },
]

export function ConnectivitySection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const params = useMemo(
    () => ({
      country: value.country ?? undefined,
      route_type: value.routeType ?? undefined,
      status: value.routeStatus ?? undefined,
    }),
    [value.country, value.routeStatus, value.routeType],
  )
  const { data, isPending, isError, error, refetch } =
    useNetworkBackboneAnalytics(params)
  const hasActiveFilters =
    value.country !== null ||
    value.routeType !== null ||
    value.routeStatus !== null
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
      ...new Set([
        ...data.freshness.map((source) => source.key),
        ...data.by_source.map((source) => source.source_key),
      ]),
    ]
    return keys.map((key) => {
      const source = freshness.get(key)
      const stat = stats.get(key)
      return {
        source_key: key,
        source,
        stats: stat,
        name: source?.name?.trim() || networkSourceKeyLabel(key),
      }
    })
  }, [data])

  const hasPendingSource = Boolean(
    data?.freshness.some((source) => isNetworkSourcePending(source)),
  )

  const totals = data?.totals

  return (
    <div
      data-testid="network-connectivity"
      className="flex min-w-0 flex-col gap-4"
    >
      <NetworkSectionHeading>Łączność</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote>{NETWORK_ROUTING_NONCOMMERCIAL_NOTE}</NetworkNote>
        <NetworkNote>{NETWORK_ROUTES_ATTRIBUTION}</NetworkNote>
        {hasPendingSource ? (
          <NetworkNote tone="warning">{NETWORK_PENDING_NOTE}</NetworkNote>
        ) : null}
      </div>

      <FilterBar
        onClear={() =>
          writeSearch({
            ...value,
            country: null,
            routeType: null,
            routeStatus: null,
            page: 1,
          })
        }
        hasActiveFilters={hasActiveFilters}
      >
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-backbone-type"
          label="Typ"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.routeType ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  routeType:
                    next === ALL ? null : (next as typeof value.routeType),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr typu trasy"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie typy</SelectItem>
                {ROUTE_TYPES.map((type) => (
                  <SelectItem key={type} value={type}>
                    {routeTypeLabel(type)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-backbone-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.routeStatus ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  routeStatus:
                    next === ALL
                      ? null
                      : (next as typeof value.routeStatus),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu trasy"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
                {ROUTE_STATUSES.map((status) => (
                  <SelectItem key={status} value={status}>
                    {routeStatusLabel(status)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać analityki łączności."
        isEmpty={!isPending && !isError && gated}
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Dane tras i punktów lądowania są niedostępne"
            description={NETWORK_GATED_NOTE}
          />
        }
      >
        {data && totals ? (
          <div className="flex min-w-0 flex-col gap-4">
            <div className="flex min-w-0 flex-wrap items-center gap-2">
              <Link
                to="/network?tab=routes"
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
              >
                Zobacz listę tras
              </Link>
              <Link
                to="/map?layers=fiber-routes,submarine-cables,submarine-landings"
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
              >
                Pokaż na mapie
              </Link>
            </div>

            <p
              data-testid="network-backbone-known-length"
              className="min-w-0 text-sm font-medium break-words"
            >
              {`Znana długość: ${formatKnownLengthKm(data.known_length_km)}`}
            </p>

            <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-4">
              <KpiCard
                label="Trasy"
                value={formatCount(totals.routes)}
                testId="network-backbone-kpi-routes"
              />
              <KpiCard
                label="Trasy aktywne"
                value={formatCount(totals.active_routes)}
                testId="network-backbone-kpi-active-routes"
              />
              <KpiCard
                label="Trasy transgraniczne"
                value={formatCount(totals.cross_border_routes)}
                testId="network-backbone-kpi-cross-border"
              />
              <KpiCard
                label="Kable podmorskie"
                value={formatCount(totals.submarine_cables)}
                testId="network-backbone-kpi-submarine"
              />
              <KpiCard
                label="Światłowody"
                value={formatCount(totals.terrestrial_fiber)}
                testId="network-backbone-kpi-terrestrial"
              />
              <KpiCard
                label="Punkty lądowania"
                value={formatCount(totals.landing_points)}
                testId="network-backbone-kpi-landings"
              />
              <KpiCard
                label="Segmenty"
                value={formatCount(totals.segments)}
                testId="network-backbone-kpi-segments"
              />
              <KpiCard
                label="Segmenty przybliżone"
                value={formatCount(totals.approximate_segments)}
                testId="network-backbone-kpi-approximate"
              />
            </div>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">Kraje</h3>
              <div data-testid="network-backbone-countries" className="min-w-0">
                <DataTable
                  rows={data.by_country}
                  columns={countryColumns}
                  rowKey={(row) => row.country_code}
                  rowTestId={() => 'network-backbone-country-row'}
                  ariaLabel="Kraje — trasy i punkty lądowania"
                  empty={<EmptyState title="Brak danych krajowych." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">Statusy</h3>
              <div data-testid="network-backbone-statuses" className="min-w-0">
                <DataTable
                  rows={data.by_status}
                  columns={statusColumns}
                  rowKey={(row) => row.status}
                  rowTestId={() => 'network-backbone-status-row'}
                  ariaLabel="Statusy tras"
                  empty={<EmptyState title="Brak danych o statusach." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">Typy tras</h3>
              <div data-testid="network-backbone-types" className="min-w-0">
                <DataTable
                  rows={data.by_type}
                  columns={typeColumns}
                  rowKey={(row) => row.route_type}
                  rowTestId={() => 'network-backbone-type-row'}
                  ariaLabel="Typy tras"
                  empty={<EmptyState title="Brak danych o typach tras." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Top właściciele
              </h3>
              <div data-testid="network-backbone-owners" className="min-w-0">
                <DataTable
                  rows={data.top_owners}
                  columns={ownerColumns}
                  rowKey={(row) => row.owner}
                  rowTestId={() => 'network-backbone-owner-row'}
                  ariaLabel="Top właściciele tras"
                  empty={<EmptyState title="Brak danych o właścicielach." />}
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <h3 className="text-base font-semibold break-words">
                Źródła i świeżość
              </h3>
              <div
                data-testid="network-backbone-sources"
                className="min-w-0"
              >
                <DataTable
                  rows={sourceRows}
                  columns={sourceColumns}
                  rowKey={(row) => row.source_key}
                  rowTestId={() => 'network-backbone-source-row'}
                  ariaLabel="Źródła i świeżość danych tras"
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
