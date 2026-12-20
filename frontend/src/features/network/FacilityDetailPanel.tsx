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
import { formatCount, safeExternalUrl } from '@/lib/format'
import type {
  NetworkFacilityContext,
  NetworkFacilityDetail,
  NetworkFacilityEnergy,
  RouteAttribution,
} from '@/types/api'

import {
  FACILITY_CONTEXT_EMPTY_NOTE,
  FACILITY_ENERGY_EMPTY_NOTE,
  FACILITY_NO_ENERGY_NOTICE,
  FACILITY_OSM_GRID_NOTICE,
  FACILITY_WRI_POWER_PLANT_NOTICE,
  facilityContextTypeLabel,
  facilityMetricLabel,
  facilitySourceLabel,
  facilityStatusLabel,
  facilityTypeLabel,
  facilityUnitLabel,
  formatFacilityValue,
  networkLocationPrecisionLabel,
  networkStatusTone,
  provenanceLabel,
} from './network'
import { networkSearchCodec } from './networkSearch'
import { useNetworkFacility } from './useNetwork'

export interface FacilityDetailPanelProps {
  facilityId?: number | null
  onClose?: () => void
}

function facilityNotices(detail: NetworkFacilityDetail): string[] {
  const notices = detail.notices
    .map((notice) => notice.trim())
    .filter((notice) => notice !== '')

  if (
    detail.energy.length === 0 &&
    !notices.includes(FACILITY_NO_ENERGY_NOTICE)
  ) {
    notices.unshift(FACILITY_NO_ENERGY_NOTICE)
  }
  if (
    detail.context.some((row) => row.context_type === 'GRID_PROXIMITY') &&
    !notices.includes(FACILITY_OSM_GRID_NOTICE)
  ) {
    notices.push(FACILITY_OSM_GRID_NOTICE)
  }
  if (
    detail.context.some(
      (row) => row.context_type === 'POWER_PLANT_PROXIMITY',
    ) &&
    !notices.includes(FACILITY_WRI_POWER_PLANT_NOTICE)
  ) {
    notices.push(FACILITY_WRI_POWER_PLANT_NOTICE)
  }
  return notices
}

function EnergyRow({ row }: { row: NetworkFacilityEnergy }) {
  const sourceHref = safeExternalUrl(row.source_url)
  return (
    <li
      data-testid="facility-energy-row"
      className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-1">
        <span className="font-medium break-words">
          {facilityMetricLabel(row.metric)}
        </span>
        <Badge variant="outline" className="break-words">
          {provenanceLabel(row.provenance)}
        </Badge>
      </div>
      <span className="text-base font-semibold break-words">
        {formatFacilityValue(row.value, row.unit)}
      </span>
      <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs break-words text-muted-foreground">
        <span>{`Jednostka: ${facilityUnitLabel(row.unit)}`}</span>
        <span aria-hidden="true">·</span>
        <span>{`Rok: ${row.period_year}`}</span>
      </span>
      <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
        <span>Źródło:</span>
        <span>{facilitySourceLabel(row.source_key)}</span>
        <code className="break-all">{row.source_key}</code>
      </span>
      {sourceHref ? (
        <a
          href={sourceHref}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`Zobacz źródło danych: ${facilityMetricLabel(row.metric)}`}
          className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex max-w-full items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
        >
          Zobacz źródło danych
        </a>
      ) : null}
    </li>
  )
}

function ContextRow({ row }: { row: NetworkFacilityContext }) {
  return (
    <li
      data-testid="facility-context-row"
      className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-1">
        <span className="font-medium break-words">
          {facilityContextTypeLabel(row.context_type)}
        </span>
        <Badge variant="outline" className="break-words">
          {provenanceLabel(row.provenance)}
        </Badge>
      </div>
      <span className="text-base font-semibold break-words">
        {formatFacilityValue(row.value, row.unit)}
      </span>
      <span className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs break-words text-muted-foreground">
        <span>{`Jednostka: ${facilityUnitLabel(row.unit)}`}</span>
        <span aria-hidden="true">·</span>
        <span>{`Rok: ${row.period_year ?? 'Brak danych'}`}</span>
      </span>
      <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
        <span>Źródło:</span>
        <span>{facilitySourceLabel(row.source_key)}</span>
        <code className="break-all">{row.source_key}</code>
      </span>
    </li>
  )
}

function AttributionRow({ attribution }: { attribution: RouteAttribution }) {
  const termsHref = safeExternalUrl(attribution.terms_url)
  const sourceName = facilitySourceLabel(attribution.source_key)
  const license = attribution.license?.trim() || 'Brak danych'
  const attributionText = attribution.attribution?.trim() || 'Brak danych'

  return (
    <li
      data-testid="facility-attribution-row"
      className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
    >
      <div className="flex min-w-0 flex-wrap items-center gap-1">
        <span className="font-medium break-words">{sourceName}</span>
        <code className="text-xs break-all text-muted-foreground">
          {attribution.source_key}
        </code>
      </div>
      <p className="min-w-0 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground">
        <span>Licencja: </span>
        <span>{license}</span>
      </p>
      <p className="min-w-0 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground">
        <span>Atrybucja: </span>
        <span>{attributionText}</span>
      </p>
      {termsHref ? (
        <a
          href={termsHref}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`Warunki użycia: ${sourceName}`}
          className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex max-w-full items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
        >
          Warunki użycia
        </a>
      ) : null}
    </li>
  )
}

/**
 * Facility detail sheet owned by `/network?tab=facilities&facility=<id>`.
 * Closing clears only `facility`, keeping the facilities tab and every filter
 * and pagination parameter intact.
 */
export function FacilityDetailPanel({
  facilityId,
  onClose,
}: FacilityDetailPanelProps) {
  const search = useSectionSearch(networkSearchCodec)
  const effectiveId = facilityId !== undefined ? facilityId : search.value.facility
  const { data, isPending, isError, error, refetch } =
    useNetworkFacility(effectiveId)

  if (effectiveId === null || effectiveId === undefined) {
    return null
  }

  function handleClose() {
    if (search.value.facility !== null) {
      search.writeSearch({ ...search.value, facility: null })
    }
    onClose?.()
  }

  const notFound = isError && error instanceof ApiError && error.status === 404
  const detail = data
  const facility = detail?.facility
  const notices = detail ? facilityNotices(detail) : []

  const summaryItems: MetricListItem[] = facility
    ? [
        {
          label: 'Typ',
          value: facilityTypeLabel(facility.facility_type),
        },
        {
          label: 'Status',
          value: (
            <StatusBadge tone={networkStatusTone(facility.status)}>
              {facilityStatusLabel(facility.status)}
            </StatusBadge>
          ),
        },
        {
          label: 'Operator',
          value: facility.operator_name ?? 'Brak danych',
        },
        {
          label: 'Miasto',
          value: facility.city_name ?? 'Brak danych',
        },
        {
          label: 'Kraj',
          value: facility.country_code ?? 'Brak danych',
        },
        {
          label: 'Dokładność lokalizacji',
          value: networkLocationPrecisionLabel(facility.location_precision),
        },
        {
          label: 'Sieci',
          value: formatCount(facility.net_count),
        },
        {
          label: 'IXP',
          value: formatCount(facility.ix_count),
        },
        {
          label: 'Carrierzy',
          value: formatCount(facility.carrier_count),
        },
        {
          label: 'Źródło',
          value: facilitySourceLabel(facility.source_key),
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
        data-testid="facility-detail-panel"
        className="w-full sm:max-w-lg"
      >
        <SheetHeader>
          <SheetTitle className="break-words">
            {facility?.name ?? 'Szczegóły obiektu'}
          </SheetTitle>
          <SheetDescription className="sr-only">
            Szczegóły obiektu, dane energii i wody, kontekst energetyczny i
            wodny oraz atrybucje źródeł.
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-w-0 flex-col gap-4 p-4">
          {isPending ? <LoadingState variant="detail" /> : null}

          {notFound ? (
            <EmptyState
              title="Nie znaleziono obiektu."
              description="Obiekt nie istnieje, jest nieaktywny lub jego źródło nie jest dostępne."
            />
          ) : null}

          {isError && !notFound ? (
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się pobrać danych obiektu.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {detail && facility ? (
            <>
              <MetricList items={summaryItems} columns={2} />

              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <FavoriteToggleButton
                  entityType="NETWORK_FACILITY"
                  entityKey={String(facility.id)}
                  label={facility.name}
                />
              </div>

              {notices.length > 0 ? (
                <div className="flex min-w-0 flex-col gap-2">
                  {notices.map((notice, index) => (
                    <p
                      key={`${index}-${notice}`}
                      role="note"
                      data-testid="facility-detail-notice"
                      className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground"
                    >
                      {notice}
                    </p>
                  ))}
                </div>
              ) : null}

              <section
                aria-labelledby="facility-energy-heading"
                className="flex min-w-0 flex-col gap-2"
              >
                <h3
                  id="facility-energy-heading"
                  className="text-sm font-semibold tracking-tight text-foreground break-words"
                >
                  Energia i woda
                </h3>
                {detail.energy.length === 0 ? (
                  <EmptyState
                    title={FACILITY_ENERGY_EMPTY_NOTE}
                    description="Brak zgłoszonych lub ujawnionych danych energii i wody dla tego obiektu."
                  />
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.energy.map((row, index) => (
                      <EnergyRow
                        key={`${row.metric}-${row.period_year}-${row.source_key}-${index}`}
                        row={row}
                      />
                    ))}
                  </ul>
                )}
              </section>

              <section
                aria-labelledby="facility-context-heading"
                className="flex min-w-0 flex-col gap-2"
              >
                <h3
                  id="facility-context-heading"
                  className="text-sm font-semibold tracking-tight text-foreground break-words"
                >
                  Kontekst energetyczny i wodny
                </h3>
                {detail.context.length === 0 ? (
                  <p className="text-sm break-words text-muted-foreground">
                    {FACILITY_CONTEXT_EMPTY_NOTE}
                  </p>
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.context.map((row, index) => (
                      <ContextRow
                        key={`${row.context_type}-${row.period_year ?? 'none'}-${row.source_key}-${index}`}
                        row={row}
                      />
                    ))}
                  </ul>
                )}
              </section>

              <section
                aria-labelledby="facility-attributions-heading"
                className="flex min-w-0 flex-col gap-2"
              >
                <h3
                  id="facility-attributions-heading"
                  className="text-sm font-semibold tracking-tight text-foreground break-words"
                >
                  Atrybucje
                </h3>
                {detail.attributions.length === 0 ? (
                  <p className="text-sm break-words text-muted-foreground">
                    Brak atrybucji źródeł.
                  </p>
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.attributions.map((attribution) => (
                      <AttributionRow
                        key={attribution.source_key}
                        attribution={attribution}
                      />
                    ))}
                  </ul>
                )}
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
