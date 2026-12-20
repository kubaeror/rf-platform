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
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import {
  useDebouncedUrlField,
} from '@/lib/useDebouncedUrlField'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type { NetworkCitySummary } from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_FILTER_SCOPE_NOTE,
  cityMapHref,
  formatDeclaredGbps,
  networkSourceKeyLabel,
  trafficClassLabel,
} from './network'
import {
  NETWORK_TRAFFIC_CLASSES,
  networkSearchCodec,
} from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkCities } from './useNetwork'

const ALL_TRAFFIC = 'all'

function sourceBadges(sources: string[]) {
  if (sources.length === 0) {
    return EMPTY_VALUE
  }

  return (
    <div className="flex min-w-0 flex-wrap gap-1">
      {sources.map((source) => (
        <Badge key={source} variant="outline" className="break-all">
          {networkSourceKeyLabel(source)}
        </Badge>
      ))}
    </div>
  )
}

export function CityList() {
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
      operator: value.operator ?? undefined,
      traffic_class: value.traffic_class ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [value.country, value.page, value.operator, value.q, value.traffic_class],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useNetworkCities(params)

  const cities = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.country !== null ||
    value.operator !== null ||
    (value.traffic_class ?? null) !== null ||
    searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && cities.length === 0))
  const queryEmpty = !isError && !queryPending && cities.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch({
      ...value,
      country: null,
      q: null,
      operator: null,
      traffic_class: null,
      page: 1,
    })
  }

  const columns: DataTableColumn<NetworkCitySummary>[] = [
    {
      id: 'name',
      header: 'Miasto',
      mobile: 'title',
      cell: (city) => <span className="font-medium break-words">{city.name}</span>,
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: (city) => city.country_code,
    },
    {
      id: 'population',
      header: 'Populacja',
      mobile: 'meta',
      cell: (city) => (
        <span>
          {formatCount(city.population)}
          {city.population_year !== null
            ? ` (${city.population_year})`
            : ''}
        </span>
      ),
    },
    {
      id: 'facilities',
      header: 'Obiekty',
      mobile: 'meta',
      cell: (city) => formatCount(city.facility_count),
    },
    {
      id: 'ixps',
      header: 'IXP',
      mobile: 'meta',
      cell: (city) => formatCount(city.ixp_count),
    },
    {
      id: 'operators',
      header: 'Operatorzy',
      mobile: 'meta',
      cell: (city) => formatCount(city.operator_count),
    },
    {
      id: 'sources',
      header: 'Źródła',
      mobile: 'body',
      cell: (city) => sourceBadges(city.sources),
    },
    {
      id: 'declaredIxp',
      header: 'Deklarowana pojemność portów IXP (PeeringDB)',
      mobile: 'body',
      cell: (city) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium">
            {formatDeclaredGbps(city.declared_ixp_speed_mbps)}
          </span>
          <span className="text-xs text-muted-foreground">
            {`Porty: ${formatCount(city.declared_ixp_port_count)}`}
          </span>
        </div>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      align: 'right',
      cell: (city) => {
        const compared = value.compare.includes(city.id)
        const compareDisabled = compared || value.compare.length >= 3

        return (
          <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => writeSearch({ ...value, city: city.id })}
            >
              Szczegóły
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={compareDisabled}
              onClick={() => {
                if (compareDisabled) {
                  return
                }
                writeSearch({
                  ...value,
                  compare: [...value.compare, city.id],
                })
              }}
            >
              Porównaj
            </Button>
            {city.lat !== null && city.lon !== null ? (
              <Link
                to={cityMapHref(city)}
                className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
              >
                Pokaż na mapie
              </Link>
            ) : null}
          </div>
        )
      },
    },
  ]

  return (
    <div data-testid="network-cities" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Miasta</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote testId="network-attribution">{NETWORK_ATTRIBUTION}</NetworkNote>
        <NetworkNote testId="network-capacity-note">
          {DECLARED_IXP_CAPACITY_NOTE}
        </NetworkNote>
        <NetworkNote testId="network-filter-scope-note">
          {NETWORK_FILTER_SCOPE_NOTE}
        </NetworkNote>
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj miasta"
          placeholder="nazwa miasta"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <CountryFilterField
          value={value.country}
          onChange={(country) =>
            writeSearch({ ...value, country, page: 1 })
          }
        />
        <Field
          id="network-city-traffic-class"
          label="Klasa ruchu"
          className="min-w-0 flex-1 basis-full sm:basis-56"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.traffic_class ?? ALL_TRAFFIC}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  traffic_class: next === ALL_TRAFFIC ? null : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr klasy ruchu"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_TRAFFIC}>Wszystkie klasy ruchu</SelectItem>
                {NETWORK_TRAFFIC_CLASSES.map((trafficClass) => (
                  <SelectItem key={trafficClass} value={trafficClass}>
                    {trafficClassLabel(trafficClass)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && cities.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy miast."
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
          {isError && cities.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć listy miast. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {cities.length > 0 ? (
            <div data-testid="network-cities-table" className="min-w-0">
              <DataTable
                rows={cities}
                columns={columns}
                rowKey={(city) => city.id}
                rowTestId={() => 'network-city-row'}
                rowAttributes={(city) => ({ 'data-city-id': String(city.id) })}
                ariaLabel="Miasta sieciowe"
              />
            </div>
          ) : null}

          {data && total > 0 && cities.length > 0 ? (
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
