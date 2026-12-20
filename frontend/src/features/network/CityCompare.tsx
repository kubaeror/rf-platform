import { Link } from 'react-router-dom'
import type { ReactNode } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { useMediaQuery } from '@/components/data/data-table'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type { NetworkCityDetail } from '@/types/api'

import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  boundaryTypeLabel,
  formatDeclaredGbps,
} from './network'
import {
  buildNetworkSearch,
  networkSearchCodec,
} from './networkSearch'
import { useCityConnectivity, useNetworkCity } from './useNetwork'

export interface CityCompareProps {
  ids?: number[]
  compare?: number[]
  onClear?: () => void
}

interface CompareRow {
  id: string
  label: string
  render: (detail: NetworkCityDetail) => ReactNode
}

const COMPARE_ROWS: readonly CompareRow[] = [
  {
    id: 'country',
    label: 'Kraj',
    render: (detail) => detail.city.country_code,
  },
  {
    id: 'population',
    label: 'Populacja',
    render: (detail) => (
      <>
        {formatCount(detail.city.population)}
        {detail.city.population_year !== null
          ? ` (${detail.city.population_year})`
          : ''}
      </>
    ),
  },
  {
    id: 'facilities',
    label: 'Obiekty',
    render: (detail) => formatCount(detail.city.facility_count),
  },
  {
    id: 'ixps',
    label: 'IXP',
    render: (detail) => formatCount(detail.city.ixp_count),
  },
  {
    id: 'operators',
    label: 'Operatorzy',
    render: (detail) => formatCount(detail.city.operator_count),
  },
  {
    id: 'boundaries',
    label: 'Granice',
    render: (detail) => {
      const types = [
        ...new Set(detail.boundaries.map((boundary) => boundaryTypeLabel(boundary.boundary_type))),
      ]
      const summary = `Liczba: ${formatCount(detail.city.boundary_count)}`
      return (
        <>
          <span className="block">{summary}</span>
          {types.length > 0 ? (
            <span className="block text-xs text-muted-foreground">
              {types.join(', ')}
            </span>
          ) : null}
        </>
      )
    },
  },
  {
    id: 'connections',
    label: 'Połączenia',
    render: () => null,
  },
  {
    id: 'sources',
    label: 'Źródła',
    render: (detail) =>
      detail.sources.length > 0
        ? detail.sources.join(', ')
        : detail.city.sources.length > 0
          ? detail.city.sources.join(', ')
          : 'Brak źródeł',
  },
  {
    id: 'declaredIxp',
    label: 'Deklarowana pojemność portów IXP (PeeringDB)',
    render: (detail) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">
          {formatDeclaredGbps(detail.city.declared_ixp_speed_mbps)}
        </span>
        <span className="text-xs text-muted-foreground">
          {`Porty: ${formatCount(detail.city.declared_ixp_port_count)}`}
        </span>
      </div>
    ),
  },
]

interface CompareConnectivity {
  isPending: boolean
  isError: boolean
  count: number
  retry: () => Promise<unknown>
}

function ConnectivityCell({
  cityId,
  connectivity,
}: {
  cityId: number
  connectivity: CompareConnectivity
}) {
  return (
    <div
      data-testid={`city-compare-connections-${cityId}`}
      className="min-w-0"
    >
      {connectivity.isPending ? (
        <LoadingState variant="inline" />
      ) : connectivity.isError ? (
        <ErrorState
          message="Nie udało się pobrać połączeń miasta."
          onRetry={connectivity.retry}
          className="gap-2 rounded-lg p-2 text-xs"
        />
      ) : (
        formatCount(connectivity.count)
      )}
    </div>
  )
}

function CompareCell({
  cityId,
  connectivity,
  detail,
  isPending,
  isError,
  retry,
  row,
}: {
  cityId: number
  connectivity: CompareConnectivity
  detail: NetworkCityDetail | undefined
  isPending: boolean
  isError: boolean
  retry: () => Promise<unknown>
  row: CompareRow
}) {
  if (row.id === 'connections') {
    return <ConnectivityCell cityId={cityId} connectivity={connectivity} />
  }

  if (!isPending && !isError && !detail) {
    return <span>Brak danych miasta.</span>
  }

  if (isPending) {
    return row.id === 'country' ? (
      <LoadingState variant="inline" />
    ) : (
      <span>{EMPTY_VALUE}</span>
    )
  }

  if (isError) {
    return row.id === 'country' ? (
      <ErrorState
        message="Nie udało się pobrać danych miasta."
        onRetry={retry}
        className="gap-2 rounded-lg p-2 text-xs"
      />
    ) : (
      <span>{EMPTY_VALUE}</span>
    )
  }

  if (!detail) {
    return <span>Brak danych miasta.</span>
  }

  return <>{row.render(detail)}</>
}

/**
 * City comparison for two or three `?compare=` ids. Each city is fetched
 * independently so a failure in one column never hides the others; mobile
 * stacks the columns as cards instead of forcing horizontal scrolling.
 */
export function CityCompare({
  ids,
  compare,
  onClear,
}: CityCompareProps) {
  const search = useSectionSearch(networkSearchCodec)
  const isMobile = useMediaQuery('(max-width: 767px)')
  const sourceIds = (ids ?? compare ?? search.value.compare).slice(0, 3)

  const query0 = useNetworkCity(sourceIds[0] ?? null)
  const query1 = useNetworkCity(sourceIds[1] ?? null)
  const query2 = useNetworkCity(sourceIds[2] ?? null)
  const queries = [query0, query1, query2]
  const connectivityEnabled = sourceIds.length >= 2
  const connectivity0 = useCityConnectivity(
    connectivityEnabled ? (sourceIds[0] ?? null) : null,
  )
  const connectivity1 = useCityConnectivity(
    connectivityEnabled ? (sourceIds[1] ?? null) : null,
  )
  const connectivity2 = useCityConnectivity(
    connectivityEnabled ? (sourceIds[2] ?? null) : null,
  )
  const connectivityQueries = [connectivity0, connectivity1, connectivity2]

  if (sourceIds.length < 2) {
    return null
  }

  const clearedSearch = buildNetworkSearch({
    ...search.value,
    compare: [],
  })
  const clearedHref = clearedSearch ? `/network?${clearedSearch}` : '/network'

  function handleClear() {
    if (onClear) {
      onClear()
      return
    }
    search.writeSearch({ ...search.value, compare: [] })
  }

  const columns = sourceIds.map((id, index) => {
    const query = queries[index]!
    const connectivity = connectivityQueries[index]!
    const uniqueRoutes = new Set(
      (connectivity.data?.routes ?? []).map((route) => route.route_id),
    ).size
    return {
      id,
      label: query.data?.city.name ?? `Miasto #${id}`,
      detail: query.data,
      isPending: query.isPending,
      isError: query.isError,
      retry: () => query.refetch({ throwOnError: true }),
      connectivity: {
        isPending: connectivity.isPending,
        isError: connectivity.isError,
        count: uniqueRoutes,
        retry: () => connectivity.refetch({ throwOnError: true }),
      },
    }
  })

  return (
    <section
      data-testid="city-compare"
      aria-labelledby="city-compare-heading"
      className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <h2
          id="city-compare-heading"
          className="text-lg font-semibold tracking-tight text-foreground break-words"
        >
          Porównanie miast
        </h2>
        <Link
          to={clearedHref}
          replace
          onClick={(event) => {
            event.preventDefault()
            handleClear()
          }}
          className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
        >
          Wyczyść porównanie
        </Link>
      </div>

      {columns.every(
        (column) => !column.isPending && !column.isError && !column.detail,
      ) ? (
        <EmptyState title="Brak danych do porównania." />
      ) : isMobile ? (
        <div
          data-testid="city-compare-cards"
          className="flex min-w-0 flex-col gap-3"
        >
          {columns.map((column) => (
            <article
              key={column.id}
              className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-3 text-sm"
            >
              <h3 className="font-medium break-words">{column.label}</h3>
              {column.isPending ? (
                <LoadingState variant="detail" />
              ) : column.isError ? (
                <ErrorState
                  message="Nie udało się pobrać danych miasta."
                  onRetry={column.retry}
                  className="gap-2 rounded-lg p-2 text-xs"
                />
              ) : !column.detail ? (
                <p className="text-sm text-muted-foreground">
                  Brak danych miasta.
                </p>
              ) : (
                <dl className="flex min-w-0 flex-col gap-2">
                  {COMPARE_ROWS.map((row) => (
                    <div key={row.id} className="min-w-0">
                      <dt className="text-xs text-muted-foreground">
                        {row.label}
                      </dt>
                      <dd className="min-w-0 break-words">
                        {row.id === 'connections' ? (
                          <ConnectivityCell
                            cityId={column.id}
                            connectivity={column.connectivity}
                          />
                        ) : (
                          row.render(column.detail as NetworkCityDetail)
                        )}
                      </dd>
                    </div>
                  ))}
                </dl>
              )}
            </article>
          ))}
        </div>
      ) : (
        <div className="min-w-0 max-w-full overflow-x-auto rounded-lg border border-border">
          <table
            aria-label="Porównanie miast"
            className="w-full min-w-[34rem] border-collapse text-sm"
          >
            <caption className="sr-only">Porównanie miast</caption>
            <thead>
              <tr className="bg-muted/40">
                <th
                  scope="col"
                  className="w-28 min-w-24 border-b border-border p-3 text-left align-bottom text-xs font-medium text-muted-foreground"
                >
                  Atrybut
                </th>
                {columns.map((column) => (
                  <th
                    key={column.id}
                    scope="col"
                    className="min-w-36 border-b border-l border-border p-3 text-left align-bottom font-medium break-words"
                  >
                    {column.label}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {COMPARE_ROWS.map((row) => (
                <tr
                  key={row.id}
                  className="border-t border-border align-top first:border-t-0"
                >
                  <th
                    scope="row"
                    className="p-3 text-left text-xs font-medium text-muted-foreground"
                  >
                    {row.label}
                  </th>
                  {columns.map((column) => (
                    <td
                      key={column.id}
                      className="min-w-36 border-l border-border p-3 break-words"
                    >
                      <CompareCell
                        cityId={column.id}
                        connectivity={column.connectivity}
                        detail={column.detail}
                        isPending={column.isPending}
                        isError={column.isError}
                        retry={column.retry}
                        row={row}
                      />
                    </td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-xs break-words text-muted-foreground">
          {DECLARED_IXP_CAPACITY_NOTE}
        </p>
        <p className="text-xs break-words text-muted-foreground">
          {NETWORK_ATTRIBUTION}
        </p>
      </div>
    </section>
  )
}
