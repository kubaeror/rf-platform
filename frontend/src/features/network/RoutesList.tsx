import { Link } from 'react-router-dom'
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
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type { NetworkRouteSummary } from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  formatKnownLengthKm,
  networkStatusTone,
  routeMapHref,
  routeStatusLabel,
  routeTypeLabel,
} from './network'
import {
  ROUTE_STATUSES,
  ROUTE_TYPES,
  networkSearchCodec,
} from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkRoutes } from './useNetwork'

const ALL = 'all'

function routeRfsLabel(value: number | null): string {
  return value === null ? 'Brak danych' : String(value)
}

export function RoutesList() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const searchField = useDebouncedUrlField({
    urlValue: value.q ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, q: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })
  const ownerField = useDebouncedUrlField({
    urlValue: value.owner ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, owner: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })
  const yearField = useDebouncedUrlField({
    urlValue: value.year !== null ? String(value.year) : '',
    onCommit: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        writeSearch({ ...value, year: null, page: 1 })
        return
      }
      const parsed = Number(trimmed)
      if (
        Number.isSafeInteger(parsed) &&
        parsed >= 1950 &&
        parsed <= 2100
      ) {
        writeSearch({ ...value, year: parsed, page: 1 })
      }
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      return /^\d{1,4}$/.test(trimmed) ? trimmed : null
    },
  })

  const params = useMemo(
    () => ({
      country: value.country ?? undefined,
      route_type: value.routeType ?? undefined,
      status: value.routeStatus ?? undefined,
      owner: value.owner ?? undefined,
      cross_border: value.crossBorder ?? undefined,
      year: value.year ?? undefined,
      q: value.q ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [
      value.country,
      value.crossBorder,
      value.owner,
      value.page,
      value.q,
      value.routeStatus,
      value.routeType,
      value.year,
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
  } = useNetworkRoutes(params)

  const routes = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.country !== null ||
    value.routeType !== null ||
    value.routeStatus !== null ||
    value.owner !== null ||
    value.year !== null ||
    value.crossBorder !== null ||
    searchField.value.trim() !== '' ||
    ownerField.value.trim() !== '' ||
    yearField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && routes.length === 0))
  const queryEmpty = !isError && !queryPending && routes.length === 0

  function clearFilters() {
    searchField.reset('')
    ownerField.reset('')
    yearField.reset('')
    writeSearch({
      ...value,
      country: null,
      q: null,
      routeType: null,
      routeStatus: null,
      owner: null,
      year: null,
      crossBorder: null,
      page: 1,
    })
  }

  const columns: DataTableColumn<NetworkRouteSummary>[] = [
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (route) => (
        <div className="flex min-w-0 flex-col items-start gap-1">
          <span className="font-medium break-words">{route.name}</span>
          {route.has_approximate_segments ? (
            <StatusBadge tone="warning">Przybliżona</StatusBadge>
          ) : null}
        </div>
      ),
    },
    {
      id: 'type',
      header: 'Typ',
      mobile: 'meta',
      cell: (route) => routeTypeLabel(route.route_type),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (route) => (
        <StatusBadge tone={networkStatusTone(route.status)}>
          {routeStatusLabel(route.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'owners',
      header: 'Właściciele',
      mobile: 'body',
      cell: (route) =>
        route.owners.length > 0 ? route.owners.join(', ') : 'Brak danych',
    },
    {
      id: 'length',
      header: 'Długość (dane źródłowe)',
      mobile: 'meta',
      cell: (route) => formatKnownLengthKm(route.length_km),
    },
    {
      id: 'rfs',
      header: 'RFS',
      mobile: 'meta',
      cell: (route) => routeRfsLabel(route.rfs_year),
    },
    {
      id: 'segments',
      header: 'Segmenty',
      mobile: 'meta',
      cell: (route) => formatCount(route.segment_count),
    },
    {
      id: 'landings',
      header: 'Landingi',
      mobile: 'meta',
      cell: (route) => formatCount(route.landing_count),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      align: 'right',
      cell: (route) => (
        <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
          <button
            type="button"
            onClick={() =>
              writeSearch({ ...value, tab: 'routes', route: route.id })
            }
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 items-center rounded-md border border-border bg-background px-3 text-xs font-medium text-foreground outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Szczegóły
          </button>
          <Link
            to={routeMapHref(route)}
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Pokaż na mapie
          </Link>
        </div>
      ),
    },
  ]

  return (
    <div data-testid="network-routes" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Trasy</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote>{NETWORK_ROUTING_NONCOMMERCIAL_NOTE}</NetworkNote>
        <NetworkNote>{NETWORK_ROUTES_ATTRIBUTION}</NetworkNote>
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj tras"
          placeholder="nazwa trasy"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-56"
        />
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-route-type"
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
          id="network-route-status"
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
        <Field
          id="network-route-cross-border"
          label="Transgraniczna"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.crossBorder ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  crossBorder:
                    next === ALL
                      ? null
                      : (next as typeof value.crossBorder),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr połączeń transgranicznych"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie</SelectItem>
                <SelectItem value="true">Tak</SelectItem>
                <SelectItem value="false">Nie</SelectItem>
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-route-owner"
          label="Właściciel"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={ownerField.value}
              placeholder="nazwa właściciela"
              autoComplete="off"
              onChange={(event) => ownerField.onChange(event.target.value)}
            />
          )}
        </Field>
        <Field
          id="network-route-year"
          label="Rok"
          className="min-w-0 flex-1 basis-full sm:basis-32"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={yearField.value}
              placeholder="np. 2024"
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => yearField.onChange(event.target.value)}
            />
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && routes.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy tras."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              hasActiveFilters
                ? 'Brak tras w wybranych filtrach'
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
          {isError && routes.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć listy tras. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {routes.length > 0 ? (
            <div data-testid="network-routes-table" className="min-w-0">
              <DataTable
                rows={routes}
                columns={columns}
                rowKey={(route) => route.id}
                rowTestId={() => 'network-route-row'}
                ariaLabel="Trasy światłowodowe i kable podmorskie"
              />
            </div>
          ) : null}

          {data && total > 0 && routes.length > 0 ? (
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
