import { useMemo } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { FavoriteToggleButton } from '@/features/favorites/FavoriteToggleButton'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type { NetworkIxpSummary } from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_FILTER_SCOPE_NOTE,
  facilityStatusLabel,
  formatDeclaredGbps,
  networkLocationPrecisionLabel,
  networkStatusTone,
} from './network'
import { NETWORK_STATUSES, networkSearchCodec } from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkIxps } from './useNetwork'

const ALL = 'all'

const ixpColumns: DataTableColumn<NetworkIxpSummary>[] = [
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'title',
    cell: (ixp) => <span className="font-medium break-words">{ixp.name}</span>,
  },
  {
    id: 'operator',
    header: 'Operator',
    mobile: 'meta',
    cell: (ixp) => ixp.operator_name ?? EMPTY_VALUE,
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (ixp) => ixp.city_name ?? EMPTY_VALUE,
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (ixp) => ixp.country_code ?? EMPTY_VALUE,
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (ixp) => (
      <StatusBadge tone={networkStatusTone(ixp.status)}>
        {facilityStatusLabel(ixp.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'precision',
    header: 'Lokalizacja',
    mobile: 'meta',
    cell: (ixp) => networkLocationPrecisionLabel(ixp.location_precision),
  },
  {
    id: 'netCount',
    header: 'Sieci',
    mobile: 'meta',
    cell: (ixp) => formatCount(ixp.net_count),
  },
  {
    id: 'facCount',
    header: 'Obiekty',
    mobile: 'meta',
    cell: (ixp) => formatCount(ixp.fac_count),
  },
  {
    id: 'declaredIxp',
    header: 'Deklarowana pojemność portów IXP (PeeringDB)',
    mobile: 'body',
    cell: (ixp) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="text-xs text-muted-foreground">Deklarowana</span>
        <span className="font-medium">
          {formatDeclaredGbps(ixp.declared_speed_mbps)}
        </span>
        <span className="text-xs text-muted-foreground">
          {`Porty: ${formatCount(ixp.declared_port_count)} (operacyjne: ${formatCount(ixp.operational_port_count)})`}
        </span>
        <span className="text-xs text-muted-foreground">
          Operacyjna:{' '}
          <span>{formatDeclaredGbps(ixp.operational_speed_mbps)}</span>
        </span>
        <span className="text-xs text-muted-foreground">
          {`Peery RS: ${formatCount(ixp.rs_peer_port_count)}`}
        </span>
      </div>
    ),
  },
  {
    id: 'actions',
    header: 'Akcje',
    mobile: 'actions',
    cell: (ixp) => (
      <FavoriteToggleButton
        entityType="NETWORK_IXP"
        entityKey={String(ixp.id)}
        label={ixp.name}
        ariaLabelSuffix={ixp.name}
      />
    ),
  },
]

export function IxpsList() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const searchField = useDebouncedUrlField({
    urlValue: value.q ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, q: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })

  const params = useMemo(
    () => ({
      country: value.country ?? undefined,
      q: value.q ?? undefined,
      status: value.status ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [value.country, value.page, value.q, value.status],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useNetworkIxps(params)

  const ixps = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.country !== null ||
    value.status !== null ||
    searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && ixps.length === 0))
  const queryEmpty = !isError && !queryPending && ixps.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch({
      ...value,
      country: null,
      q: null,
      status: null,
      page: 1,
    })
  }

  return (
    <div data-testid="network-ixps" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>IXP</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote>{NETWORK_ATTRIBUTION}</NetworkNote>
        <NetworkNote>{DECLARED_IXP_CAPACITY_NOTE}</NetworkNote>
        <NetworkNote>{NETWORK_FILTER_SCOPE_NOTE}</NetworkNote>
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj IXP"
          placeholder="nazwa lub miasto"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-ixp-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  status: next === ALL ? null : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu IXP"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
                {NETWORK_STATUSES.map((status) => (
                  <SelectItem key={status} value={status}>
                    {facilityStatusLabel(status)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && ixps.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy IXP."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              hasActiveFilters
                ? 'Brak wyników spełniających wybrane filtry.'
                : 'Brak danych'
            }
            description={
              hasActiveFilters
                ? 'Zmień lub wyczyść filtry, aby zobaczyć więcej wyników.'
                : 'Dane pojawią się po pierwszym udanym imporcie źródła.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && ixps.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć listy IXP. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {ixps.length > 0 ? (
            <div data-testid="network-ixps-table" className="min-w-0">
              <DataTable
                rows={ixps}
                columns={ixpColumns}
                rowKey={(ixp) => ixp.id}
                rowTestId={() => 'network-ixp-row'}
                ariaLabel="Punkty wymiany ruchu (IXP)"
              />
            </div>
          ) : null}

          {data && total > 0 && ixps.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(1, Math.ceil(total / NETWORK_PAGE_SIZE))}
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
