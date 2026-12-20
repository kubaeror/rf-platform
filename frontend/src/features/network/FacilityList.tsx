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
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type { NetworkFacilitySummary } from '@/types/api'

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
  facilityTypeLabel,
  formatDeclaredGbps,
  networkStatusTone,
} from './network'
import {
  NETWORK_STATUSES,
  NETWORK_TYPES,
  networkSearchCodec,
} from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkFacilities } from './useNetwork'

const ALL = 'all'

const facilityColumns: DataTableColumn<NetworkFacilitySummary>[] = [
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'title',
    cell: (facility) => (
      <span className="font-medium break-words">{facility.name}</span>
    ),
  },
  {
    id: 'operator',
    header: 'Operator',
    mobile: 'meta',
    cell: (facility) => facility.operator_name ?? EMPTY_VALUE,
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (facility) => facility.city_name ?? EMPTY_VALUE,
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (facility) => facility.country_code ?? EMPTY_VALUE,
  },
  {
    id: 'type',
    header: 'Typ',
    mobile: 'meta',
    cell: (facility) => facilityTypeLabel(facility.facility_type),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (facility) => (
      <StatusBadge tone={networkStatusTone(facility.status)}>
        {facilityStatusLabel(facility.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'netCount',
    header: 'Sieci',
    mobile: 'meta',
    cell: (facility) => formatCount(facility.net_count),
  },
  {
    id: 'ixCount',
    header: 'IXP',
    mobile: 'meta',
    cell: (facility) => formatCount(facility.ix_count),
  },
  {
    id: 'carrierCount',
    header: 'Carrierzy',
    mobile: 'meta',
    cell: (facility) => formatCount(facility.carrier_count),
  },
  {
    id: 'declaredIxp',
    header: 'Deklarowana pojemność portów IXP (PeeringDB)',
    mobile: 'body',
    cell: (facility) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">
          {formatDeclaredGbps(facility.declared_ixp_speed_mbps)}
        </span>
        <span className="text-xs text-muted-foreground">
          {`Operacyjna: ${formatDeclaredGbps(facility.operational_ixp_speed_mbps)}`}
        </span>
        <span className="text-xs text-muted-foreground">
          {`Porty: ${formatCount(facility.declared_ixp_port_count)}`}
        </span>
      </div>
    ),
  },
]

export function FacilityList() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const searchField = useDebouncedUrlField({
    urlValue: value.q ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, q: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })
  const operatorField = useDebouncedUrlField({
    urlValue: value.operator ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, operator: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })

  const params = useMemo(
    () => ({
      country: value.country ?? undefined,
      q: value.q ?? undefined,
      operator: value.operator ?? undefined,
      type: value.type ?? undefined,
      status: value.status ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [
      value.country,
      value.operator,
      value.page,
      value.q,
      value.status,
      value.type,
    ],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useNetworkFacilities(params)

  const facilities = data?.items ?? []
  const total = data?.total ?? 0
  const columns: DataTableColumn<NetworkFacilitySummary>[] = [
    ...facilityColumns,
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      align: 'right',
      cell: (facility) => (
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => writeSearch({ ...value, facility: facility.id })}
          >
            Szczegóły
          </Button>
        </div>
      ),
    },
  ]
  const hasActiveFilters =
    value.country !== null ||
    value.type !== null ||
    value.status !== null ||
    value.operator !== null ||
    searchField.value.trim() !== '' ||
    operatorField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && facilities.length === 0))
  const queryEmpty = !isError && !queryPending && facilities.length === 0

  function clearFilters() {
    searchField.reset('')
    operatorField.reset('')
    writeSearch({
      ...value,
      country: null,
      q: null,
      operator: null,
      type: null,
      status: null,
      page: 1,
    })
  }

  return (
    <div data-testid="network-facilities" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Obiekty</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote>{NETWORK_ATTRIBUTION}</NetworkNote>
        <NetworkNote>{DECLARED_IXP_CAPACITY_NOTE}</NetworkNote>
        <NetworkNote>{NETWORK_FILTER_SCOPE_NOTE}</NetworkNote>
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj obiektu"
          placeholder="nazwa lub miasto"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-56"
        />
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-facility-type"
          label="Typ"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.type ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  type: next === ALL ? null : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr typu obiektu"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie typy</SelectItem>
                {NETWORK_TYPES.map((type) => (
                  <SelectItem key={type} value={type}>
                    {facilityTypeLabel(type)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-facility-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-44"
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
                aria-label="Filtr statusu obiektu"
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
        <Field
          id="network-facility-operator"
          label="Operator"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={operatorField.value}
              placeholder="nazwa operatora"
              autoComplete="off"
              onChange={(event) => operatorField.onChange(event.target.value)}
            />
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && facilities.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy obiektów."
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
          {isError && facilities.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć listy obiektów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {facilities.length > 0 ? (
            <div data-testid="network-facilities-table" className="min-w-0">
              <DataTable
                rows={facilities}
                columns={columns}
                rowKey={(facility) => facility.id}
                rowTestId={() => 'network-facility-row'}
                ariaLabel="Obiekty infrastruktury sieciowej"
              />
            </div>
          ) : null}

          {data && total > 0 && facilities.length > 0 ? (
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
