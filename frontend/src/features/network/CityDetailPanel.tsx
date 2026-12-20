import { Link } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList, type MetricListItem } from '@/components/data/metric-list'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetFooter,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { FavoriteToggleButton } from '@/features/favorites/FavoriteToggleButton'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type {
  CityRouteConnection,
  NetworkCityBoundarySummary,
  NetworkFacilitySummary,
  NetworkIxpSummary,
  NetworkOperatorSummary,
} from '@/types/api'

import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  boundaryTypeLabel,
  cityMapHref,
  facilityStatusLabel,
  facilityTypeLabel,
  formatDeclaredGbps,
  networkLocationPrecisionLabel,
  networkScopeLabel,
  networkSourceKeyLabel,
  networkStatusTone,
  operatorTypeLabel,
  routeStatusLabel,
  routeTypeLabel,
  trafficClassLabel,
} from './network'
import { networkSearchCodec } from './networkSearch'
import { useCityConnectivity, useNetworkCity } from './useNetwork'

export interface CityDetailPanelProps {
  cityId?: number | null
  onClose?: () => void
  onAddCompare?: (cityId: number) => void
  compareDisabled?: boolean
  isCompared?: boolean
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-sm font-semibold tracking-tight text-foreground break-words">
      {children}
    </h3>
  )
}

function BoundaryList({ boundaries }: { boundaries: NetworkCityBoundarySummary[] }) {
  if (boundaries.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak granic w danych.
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {boundaries.map((boundary) => (
        <li
          key={boundary.id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <span className="font-medium break-words">{boundary.name}</span>
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <Badge variant="outline">
              {boundaryTypeLabel(boundary.boundary_type)}
            </Badge>
            <Badge variant="outline">{boundary.country_code}</Badge>
            {boundary.source_key ? (
              <Badge variant="outline">
                {networkSourceKeyLabel(boundary.source_key)}
              </Badge>
            ) : null}
          </div>
          {boundary.admin_code ||
          boundary.nuts_code ||
          boundary.teryt_code ? (
            <span className="text-xs break-words text-muted-foreground">
              {[
                boundary.admin_code ? `Kod: ${boundary.admin_code}` : null,
                boundary.nuts_code ? `NUTS: ${boundary.nuts_code}` : null,
                boundary.teryt_code ? `TERYT: ${boundary.teryt_code}` : null,
              ]
                .filter(Boolean)
                .join(' · ')}
            </span>
          ) : null}
        </li>
      ))}
    </ul>
  )
}

function FacilityListSection({ facilities }: { facilities: NetworkFacilitySummary[] }) {
  if (facilities.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak obiektów w danych.
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {facilities.map((facility) => (
        <li
          key={facility.id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <span className="font-medium break-words">{facility.name}</span>
            <StatusBadge tone={networkStatusTone(facility.status)}>
              {facilityStatusLabel(facility.status)}
            </StatusBadge>
          </div>
          <span className="text-xs break-words text-muted-foreground">
            {[
              facility.operator_name,
              facility.city_name,
              facility.country_code,
              facilityTypeLabel(facility.facility_type),
            ]
              .filter(Boolean)
              .join(' · ') || EMPTY_VALUE}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Sieci: ${formatCount(facility.net_count)} · IXP: ${formatCount(facility.ix_count)} · Carrierzy: ${formatCount(facility.carrier_count)}`}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Deklarowana pojemność IXP: ${formatDeclaredGbps(facility.declared_ixp_speed_mbps)} · porty: ${formatCount(facility.declared_ixp_port_count)}`}
          </span>
        </li>
      ))}
    </ul>
  )
}

function IxpListSection({ ixps }: { ixps: NetworkIxpSummary[] }) {
  if (ixps.length === 0) {
    return <p className="text-sm text-muted-foreground">Brak IXP w danych.</p>
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {ixps.map((ixp) => (
        <li
          key={ixp.id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <span className="font-medium break-words">{ixp.name}</span>
            <StatusBadge tone={networkStatusTone(ixp.status)}>
              {facilityStatusLabel(ixp.status)}
            </StatusBadge>
            <Badge variant="outline">
              {networkLocationPrecisionLabel(ixp.location_precision)}
            </Badge>
          </div>
          <span className="text-xs break-words text-muted-foreground">
            {[ixp.operator_name, ixp.city_name, ixp.country_code]
              .filter(Boolean)
              .join(' · ') || EMPTY_VALUE}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Deklarowana: ${formatDeclaredGbps(ixp.declared_speed_mbps)} · porty: ${formatCount(ixp.declared_port_count)} (operacyjne: ${formatCount(ixp.operational_port_count)}) · operacyjna: ${formatDeclaredGbps(ixp.operational_speed_mbps)}`}
          </span>
        </li>
      ))}
    </ul>
  )
}

function OperatorListSection({
  operators,
}: {
  operators: NetworkOperatorSummary[]
}) {
  if (operators.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak operatorów w danych.
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {operators.map((operator) => (
        <li
          key={operator.id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <span className="font-medium break-words">{operator.name}</span>
            {operator.asn !== null ? (
              <Badge variant="outline">{`AS${operator.asn}`}</Badge>
            ) : null}
            <Badge variant="outline">
              {operatorTypeLabel(operator.operator_type)}
            </Badge>
          </div>
          <span className="text-xs break-words text-muted-foreground">
            {[
              operator.country_code,
              `Klasa ruchu: ${trafficClassLabel(operator.info_traffic)}`,
              `Zasięg: ${networkScopeLabel(operator.info_scope)}`,
            ]
              .filter(Boolean)
              .join(' · ')}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Typy: ${operator.info_types.length > 0 ? operator.info_types.join(', ') : EMPTY_VALUE}`}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Prefiksy IPv4: ${operator.info_prefixes4 ?? EMPTY_VALUE} · Prefiksy IPv6: ${operator.info_prefixes6 ?? EMPTY_VALUE}`}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {`Obiekty: ${formatCount(operator.facility_count)} · IXP: ${formatCount(operator.ixp_count)}`}
          </span>
        </li>
      ))}
    </ul>
  )
}

function ConnectionListSection({
  connections,
  isPending,
  isError,
  retry,
}: {
  connections: CityRouteConnection[]
  isPending: boolean
  isError: boolean
  retry: () => Promise<unknown>
}) {
  if (isPending) {
    return <LoadingState variant="inline" />
  }

  if (isError) {
    return (
      <ErrorState
        message="Nie udało się pobrać połączeń miasta."
        onRetry={retry}
        className="gap-2 rounded-lg p-2 text-xs"
      />
    )
  }

  if (connections.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak bezpośrednich połączeń w wybranych źródłach
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {connections.map((connection) => (
        <li
          key={connection.segment_id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <Link
              to={`/network?tab=routes&route=${connection.route_id}`}
              className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words"
            >
              {connection.route_name}
            </Link>
            <Badge variant="outline">
              {routeTypeLabel(connection.route_type)}
            </Badge>
            <StatusBadge tone={networkStatusTone(connection.status)}>
              {routeStatusLabel(connection.status)}
            </StatusBadge>
            {connection.is_approximate ? (
              <StatusBadge tone="warning">Przybliżona</StatusBadge>
            ) : null}
          </div>
          <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
            {connection.other_city_name ? (
              <>
                <span>Miasto:</span>
                {connection.other_city_id !== null ? (
                  <Link
                    to={`/network?city=${connection.other_city_id}`}
                    className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
                  >
                    {connection.other_city_name}
                  </Link>
                ) : (
                  <span>{connection.other_city_name}</span>
                )}
                {connection.other_country_code ? (
                  <span>{`(${connection.other_country_code})`}</span>
                ) : null}
              </>
            ) : connection.other_landing_name ? (
              <>
                <span>Punkt lądowania:</span>
                <span>{connection.other_landing_name}</span>
                {connection.other_country_code ? (
                  <span>{`(${connection.other_country_code})`}</span>
                ) : null}
              </>
            ) : (
              <span>Brak danych</span>
            )}
          </span>
        </li>
      ))}
    </ul>
  )
}

/**
 * City detail sheet owned by the `/network?city=<id>` URL parameter. Closing
 * clears only `city`, leaving every other filter and the active tab intact.
 */
export function CityDetailPanel({
  cityId,
  onClose,
  onAddCompare,
  compareDisabled = false,
  isCompared = false,
}: CityDetailPanelProps) {
  const search = useSectionSearch(networkSearchCodec)
  const effectiveId = cityId !== undefined ? cityId : search.value.city
  const { data, isPending, isError, error, refetch } = useNetworkCity(effectiveId)
  const connectivity = useCityConnectivity(data?.city.id ?? null)

  if (effectiveId === null || effectiveId === undefined) {
    return null
  }

  function handleClose() {
    if (search.value.city !== null) {
      search.writeSearch({ ...search.value, city: null })
    }
    onClose?.()
  }

  const notFound = isError && error instanceof ApiError && error.status === 404
  const city = data?.city

  const summaryItems: MetricListItem[] = city
    ? [
        { label: 'Kraj', value: city.country_code },
        {
          label: 'Populacja',
          value: formatCount(city.population),
          hint:
            city.population_year !== null
              ? `Rok: ${city.population_year}`
              : undefined,
        },
        { label: 'Strefa czasowa', value: city.timezone ?? EMPTY_VALUE },
        { label: 'Obiekty', value: formatCount(city.facility_count) },
        { label: 'IXP', value: formatCount(city.ixp_count) },
        { label: 'Operatorzy', value: formatCount(city.operator_count) },
        { label: 'Granice', value: formatCount(city.boundary_count) },
        {
          label: 'Deklarowana pojemność portów IXP (PeeringDB)',
          value: formatDeclaredGbps(city.declared_ixp_speed_mbps),
          hint: `Porty: ${formatCount(city.declared_ixp_port_count)}`,
        },
      ]
    : []

  return (
    <Sheet
      open
      onOpenChange={(open) => {
        if (!open) {
          handleClose()
        }
      }}
    >
      <SheetContent
        side="right"
        size="lg"
        data-testid="city-detail-panel"
        className="w-full sm:max-w-lg"
      >
        <SheetHeader>
          <SheetTitle className="break-words">
            {city?.name ?? 'Szczegóły miasta'}
          </SheetTitle>
          <SheetDescription className="sr-only">
            Szczegóły miasta, granic, obiektów, IXP i operatorów.
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-w-0 flex-col gap-4 p-4">
          {isPending ? <LoadingState variant="detail" /> : null}

          {notFound ? (
            <EmptyState
              title="Nie znaleziono miasta."
              description="Miasto nie istnieje, jest nieaktywne lub jego źródło nie jest dostępne."
            />
          ) : null}

          {isError && !notFound ? (
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się pobrać danych miasta.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {city && data ? (
            <>
              <MetricList items={summaryItems} columns={2} />

              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <FavoriteToggleButton
                  entityType="NETWORK_CITY"
                  entityKey={String(city.id)}
                  label={city.name}
                />
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  disabled={compareDisabled || isCompared}
                  onClick={() => onAddCompare?.(city.id)}
                >
                  Dodaj do porównania
                </Button>
                {city.lat !== null && city.lon !== null ? (
                  <Button asChild variant="outline" size="sm">
                    <Link to={cityMapHref(city)}>Pokaż na mapie</Link>
                  </Button>
                ) : null}
              </div>

              <section
                aria-labelledby="city-detail-capacity-heading"
                className="flex min-w-0 flex-col gap-2"
              >
                <h3 id="city-detail-capacity-heading" className="sr-only">
                  Pojemność IXP
                </h3>
                <p className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words text-muted-foreground">
                  {DECLARED_IXP_CAPACITY_NOTE}
                </p>
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Granice</SectionHeading>
                <BoundaryList boundaries={data.boundaries} />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Obiekty</SectionHeading>
                <FacilityListSection facilities={data.facilities} />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>IXP</SectionHeading>
                <IxpListSection ixps={data.ixps} />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Połączenia</SectionHeading>
                <ConnectionListSection
                  connections={connectivity.data?.routes ?? []}
                  isPending={connectivity.isPending}
                  isError={connectivity.isError}
                  retry={() => connectivity.refetch({ throwOnError: true })}
                />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Operatorzy</SectionHeading>
                <OperatorListSection operators={data.operators} />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Źródła</SectionHeading>
                {data.sources.length > 0 ? (
                  <div className="flex min-w-0 flex-wrap gap-1">
                    {data.sources.map((source) => (
                      <Badge key={source} variant="outline" className="break-all">
                        {networkSourceKeyLabel(source)}
                      </Badge>
                    ))}
                  </div>
                ) : (
                  <p className="text-sm text-muted-foreground">
                    Brak źródeł w danych.
                  </p>
                )}
                <p className="text-xs break-words text-muted-foreground">
                  {NETWORK_ATTRIBUTION}
                </p>
              </section>
            </>
          ) : null}
        </div>

        <SheetFooter className="flex-row flex-wrap items-center justify-end gap-2">
          <Button type="button" variant="outline" size="sm" onClick={handleClose}>
            Zamknij panel
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  )
}
