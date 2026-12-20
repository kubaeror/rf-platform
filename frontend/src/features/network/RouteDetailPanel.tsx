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
import { safeExternalUrl } from '@/lib/format'
import type {
  NetworkLandingPointSummary,
  NetworkRouteSegmentSummary,
} from '@/types/api'

import {
  APPROXIMATE_ROUTE_WARNING,
  LANDING_PRECISION_NOTE,
  ROUTE_CAPACITY_NOTE,
  formatCapacityGbps,
  formatKnownLengthKm,
  geometryKindLabel,
  landingPrecisionLabel,
  networkStatusTone,
  routeConfidenceLabel,
  routeStatusLabel,
  routeTypeLabel,
} from './network'
import { networkSearchCodec } from './networkSearch'
import { useNetworkRoute } from './useNetwork'

export interface RouteDetailPanelProps {
  routeId?: number | null
  onClose?: () => void
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-sm font-semibold tracking-tight text-foreground break-words">
      {children}
    </h3>
  )
}

function CityLink({ id, name }: { id: number | null; name: string | null }) {
  if (id === null) {
    return <span>{name ?? 'Brak danych'}</span>
  }
  return (
    <Link
      to={`/network?city=${id}`}
      className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
    >
      {name ?? `Miasto #${id}`}
    </Link>
  )
}

function EndpointLabel({
  cityId,
  cityName,
  landingName,
  countryCode,
}: {
  cityId: number | null
  cityName: string | null
  landingName: string | null
  countryCode: string | null
}) {
  if (cityId !== null || cityName !== null) {
    return (
      <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
        <CityLink id={cityId} name={cityName} />
        {countryCode ? (
          <span className="text-xs text-muted-foreground">{countryCode}</span>
        ) : null}
      </span>
    )
  }
  if (landingName !== null) {
    return (
      <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
        <span className="font-medium break-words">{landingName}</span>
        {countryCode ? (
          <span className="text-xs text-muted-foreground">{countryCode}</span>
        ) : null}
      </span>
    )
  }
  return (
    <span>
      {countryCode ?? 'Brak danych'}
    </span>
  )
}

function SegmentList({
  segments,
}: {
  segments: NetworkRouteSegmentSummary[]
}) {
  if (segments.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak segmentów w danych.
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {segments.map((segment) => (
        <li
          key={segment.id}
          className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
        >
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <EndpointLabel
              cityId={segment.from_city_id}
              cityName={segment.from_city_name}
              landingName={segment.from_landing_name}
              countryCode={segment.from_country_code}
            />
            <span aria-hidden="true" className="text-muted-foreground">
              →
            </span>
            <EndpointLabel
              cityId={segment.to_city_id}
              cityName={segment.to_city_name}
              landingName={segment.to_landing_name}
              countryCode={segment.to_country_code}
            />
            {segment.is_approximate ? (
              <StatusBadge tone="warning">Przybliżona</StatusBadge>
            ) : null}
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-1">
            <Badge variant="outline">
              {geometryKindLabel(segment.geometry_kind)}
            </Badge>
            <Badge variant="outline">
              <span>Dokładność:</span>{' '}
              <span>{routeConfidenceLabel(segment.confidence)}</span>
            </Badge>
            <Badge variant="outline">
              {`Kraje: ${segment.from_country_code ?? 'Brak danych'} – ${segment.to_country_code ?? 'Brak danych'}`}
            </Badge>
          </div>
        </li>
      ))}
    </ul>
  )
}

function LandingList({
  landings,
}: {
  landings: NetworkLandingPointSummary[]
}) {
  if (landings.length === 0) {
    return (
      <p className="text-sm text-muted-foreground">
        Brak punktów lądowania w danych.
      </p>
    )
  }

  return (
    <ul className="flex min-w-0 flex-col gap-2">
      {landings.map((landing) => {
        const isExternal = landing.scope === 'EXTERNAL'
        const countryName = isExternal
          ? (landing.external_country_name ??
            landing.external_country_code ??
            'Brak danych')
          : (landing.country_code ?? 'Brak danych')
        return (
          <li
            key={landing.id}
            className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
          >
            <div className="flex min-w-0 flex-wrap items-center gap-1">
              <span className="font-medium break-words">{landing.name}</span>
              <Badge variant="outline">
                {landingPrecisionLabel(landing.location_precision)}
              </Badge>
              {isExternal ? (
                <Badge variant="info">Punkt zewnętrzny — poza Europą</Badge>
              ) : null}
            </div>
            <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
              <CityLink id={landing.city_id} name={landing.city_name} />
              <span aria-hidden="true">·</span>
              <span>{countryName}</span>
            </span>
            <span className="text-xs break-words text-muted-foreground">
              {`Status: ${routeStatusLabel(landing.status)} · Źródło: ${landing.source_key}`}
            </span>
          </li>
        )
      })}
    </ul>
  )
}

/**
 * Route detail sheet owned by `/network?route=<id>`. Closing clears only
 * `route`, keeping the routes tab and all filters intact.
 */
export function RouteDetailPanel({
  routeId,
  onClose,
}: RouteDetailPanelProps) {
  const search = useSectionSearch(networkSearchCodec)
  const effectiveId = routeId !== undefined ? routeId : search.value.route
  const { data, isPending, isError, error, refetch } =
    useNetworkRoute(effectiveId)

  if (effectiveId === null || effectiveId === undefined) {
    return null
  }

  function handleClose() {
    if (search.value.route !== null) {
      search.writeSearch({ ...search.value, route: null })
    }
    onClose?.()
  }

  const notFound = isError && error instanceof ApiError && error.status === 404
  const detail = data
  const route = detail?.route
  const hasApproximateSegment = Boolean(
    route?.has_approximate_segments ||
      detail?.segments.some((segment) => segment.is_approximate),
  )
  const termsHref = safeExternalUrl(detail?.attribution.terms_url)

  const summaryItems: MetricListItem[] = route
    ? [
        { label: 'Typ', value: routeTypeLabel(route.route_type) },
        {
          label: 'Status',
          value: (
            <StatusBadge tone={networkStatusTone(route.status)}>
              {routeStatusLabel(route.status)}
            </StatusBadge>
          ),
        },
        {
          label: 'Długość (dane źródłowe)',
          value: formatKnownLengthKm(route.length_km),
        },
        {
          label: 'Deklarowana przepustowość (dane źródłowe)',
          value: formatCapacityGbps(route.capacity_gbps),
        },
        {
          label: 'Włókna',
          value: route.fiber_pairs === null ? 'Brak danych' : String(route.fiber_pairs),
        },
        {
          label: 'RFS',
          value: route.rfs_year === null ? 'Brak danych' : String(route.rfs_year),
        },
        {
          label: 'Transgraniczna',
          value: route.cross_border ? 'Tak' : 'Nie',
        },
        {
          label: 'Dokładność',
          value: routeConfidenceLabel(route.confidence),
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
        data-testid="route-detail-panel"
        className="w-full sm:max-w-lg"
      >
        <SheetHeader>
          <SheetTitle className="break-words">
            {route?.name ?? 'Szczegóły trasy'}
          </SheetTitle>
          <SheetDescription className="sr-only">
            Szczegóły trasy, segmentów, punktów lądowania i atrybucji źródła.
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-w-0 flex-col gap-4 p-4">
          {isPending ? <LoadingState variant="detail" /> : null}

          {notFound ? (
            <EmptyState
              title="Nie znaleziono trasy."
              description="Trasa nie istnieje, jest nieaktywna lub jej źródło nie jest dostępne."
            />
          ) : null}

          {isError && !notFound ? (
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się pobrać danych trasy.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {route && detail ? (
            <>
              <MetricList items={summaryItems} columns={2} />

              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <FavoriteToggleButton
                  entityType="NETWORK_ROUTE"
                  entityKey={String(route.id)}
                  label={route.name}
                />
              </div>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Właściciele</SectionHeading>
                {route.owners.length > 0 ? (
                  <ul className="flex min-w-0 list-disc flex-col gap-1 pl-5 text-sm">
                    {route.owners.map((owner, index) => (
                      <li
                        key={`${owner}-${index}`}
                        className="break-words [overflow-wrap:anywhere]"
                      >
                        {owner}
                      </li>
                    ))}
                  </ul>
                ) : (
                  <p className="text-sm text-muted-foreground">
                    Brak danych
                  </p>
                )}
              </section>

              <div className="flex min-w-0 flex-col gap-2">
                <p
                  role="note"
                  className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words text-muted-foreground"
                >
                  {ROUTE_CAPACITY_NOTE}
                </p>
                {hasApproximateSegment ? (
                  <div
                    role="note"
                    className="min-w-0 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
                  >
                    {APPROXIMATE_ROUTE_WARNING}
                  </div>
                ) : null}
              </div>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Segmenty</SectionHeading>
                <SegmentList segments={detail.segments} />
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Punkty lądowania</SectionHeading>
                <LandingList landings={detail.landings} />
                <p className="text-xs break-words text-muted-foreground">
                  {LANDING_PRECISION_NOTE}
                </p>
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Atrybucja źródła</SectionHeading>
                <div className="flex min-w-0 flex-wrap items-center gap-1">
                  <Badge variant="outline" className="break-all">
                    {detail.attribution.source_key}
                  </Badge>
                </div>
                <p className="text-xs break-words text-muted-foreground">
                  <span>Licencja: </span>
                  <span>{detail.attribution.license ?? 'Brak danych'}</span>
                </p>
                <p className="text-xs break-words text-muted-foreground">
                  <span>Atrybucja: </span>
                  <span>
                    {detail.attribution.attribution ?? 'Brak danych'}
                  </span>
                </p>
                {termsHref ? (
                  <a
                    href={termsHref}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
                  >
                    Warunki użycia źródła
                  </a>
                ) : null}
              </section>
            </>
          ) : null}
        </div>

        <SheetFooter className="flex-row flex-wrap items-center justify-end gap-2">
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={handleClose}
          >
            Zamknij panel
          </Button>
        </SheetFooter>
      </SheetContent>
    </Sheet>
  )
}
