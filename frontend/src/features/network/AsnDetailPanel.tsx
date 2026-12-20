import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList, type MetricListItem } from '@/components/data/metric-list'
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
import { formatCount } from '@/lib/format'
import type { NetworkAsnIxpPresence } from '@/types/api'

import {
  ROUTING_ATTRIBUTION,
  ROUTING_LOGICAL_NOTICE,
  RPKI_STATUS_NOTE,
  formatAsn,
  formatObservedDate,
  networkLocationPrecisionLabel,
  prefixFamilyLabel,
  relationshipLabel,
  routingSourceLabel,
  rpkiStatusLabel,
} from './network'
import { networkSearchCodec } from './networkSearch'
import { useNetworkAsn } from './useNetwork'

export interface AsnDetailPanelProps {
  asn?: number | null
  onClose?: () => void
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-sm font-semibold tracking-tight text-foreground break-words">
      {children}
    </h3>
  )
}

function IxpPresenceItem({ item }: { item: NetworkAsnIxpPresence }) {
  return (
    <li className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm">
      <span className="font-medium break-words">{item.ix_name}</span>
      <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
        <span>{item.city_name ?? 'Brak danych'}</span>
        <span aria-hidden="true">·</span>
        <span>{item.country_code ?? 'Brak danych'}</span>
        <Badge variant="outline">
          {networkLocationPrecisionLabel(item.location_precision)}
        </Badge>
      </span>
    </li>
  )
}

/**
 * ASN detail sheet owned by `/network?tab=routing&asn=<n>`. The shared
 * `routingAsn` search field doubles as ASN filter and sheet selector; closing
 * clears only `asn`, keeping the routing tab and every filter intact.
 */
export function AsnDetailPanel({ asn, onClose }: AsnDetailPanelProps) {
  const search = useSectionSearch(networkSearchCodec)
  const effectiveAsn = asn !== undefined ? asn : search.value.routingAsn
  const { data, isPending, isError, error, refetch } =
    useNetworkAsn(effectiveAsn)

  if (effectiveAsn === null || effectiveAsn === undefined) {
    return null
  }

  function handleClose() {
    if (search.value.routingAsn !== null) {
      search.writeSearch({ ...search.value, routingAsn: null })
    }
    onClose?.()
  }

  const notFound = isError && error instanceof ApiError && error.status === 404
  const detail = data
  const summary = detail?.asn
  const title = summary
    ? `${formatAsn(summary.asn)} — ${summary.name}`
    : formatAsn(effectiveAsn)

  const summaryItems: MetricListItem[] = summary
    ? [
        { label: 'ASN', value: formatAsn(summary.asn) },
        { label: 'Nazwa', value: summary.name },
        { label: 'Kraj', value: summary.country_code ?? 'Brak danych' },
        { label: 'Operator', value: summary.operator_name ?? 'Brak danych' },
        {
          label: 'Prefiksy IPv4',
          value: formatCount(summary.prefix_count_v4),
        },
        {
          label: 'Prefiksy IPv6',
          value: formatCount(summary.prefix_count_v6),
        },
        {
          label: 'Nieprawidłowe RPKI',
          value: formatCount(summary.prefix_count_invalid_rpki),
        },
        { label: 'IXP', value: formatCount(summary.ixp_count) },
        { label: 'Miasta', value: formatCount(summary.city_count) },
        {
          label: 'Źródła',
          value:
            summary.sources.length > 0
              ? summary.sources
                  .map((source) => routingSourceLabel(source))
                  .join(', ')
              : 'Brak danych',
        },
        {
          label: 'Obserwowano',
          value: formatObservedDate(summary.observed_at),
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
        data-testid="asn-detail-panel"
        className="w-full sm:max-w-lg"
      >
        <SheetHeader>
          <SheetTitle className="break-words">{title}</SheetTitle>
          <SheetDescription className="sr-only">
            Szczegóły ASN, prefiksów, połączeń peeringowych, obecności IXP i
            atrybucji źródła.
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-w-0 flex-col gap-4 p-4">
          {isPending ? <LoadingState variant="detail" /> : null}

          {notFound ? (
            <EmptyState
              title="Nie znaleziono ASN."
              description="ASN nie istnieje, jest nieaktywny lub jego źródło nie jest dostępne."
            />
          ) : null}

          {isError && !notFound ? (
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się pobrać danych ASN.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {detail && summary ? (
            <>
              <div
                role="note"
                data-testid="asn-detail-logical-notice"
                className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground"
              >
                {detail.logical_notice || ROUTING_LOGICAL_NOTICE}
              </div>

              <MetricList items={summaryItems} columns={2} />

              <div className="flex min-w-0 flex-wrap items-center gap-2">
                <FavoriteToggleButton
                  entityType="NETWORK_ASN"
                  entityKey={String(summary.id)}
                  label={summary.name}
                />
              </div>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Prefiksy</SectionHeading>
                {detail.prefixes.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    Brak prefiksów w wybranych źródłach.
                  </p>
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.prefixes.map((prefix) => (
                      <li
                        key={`${prefix.prefix}-${prefix.origin_asn ?? 'none'}-${prefix.source_key}-${prefix.observed_at}`}
                        className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
                      >
                        <div className="flex min-w-0 flex-wrap items-center gap-1">
                          <code className="text-xs font-medium break-all">
                            {prefix.prefix}
                          </code>
                          <Badge variant="outline">
                            {prefixFamilyLabel(prefix.af)}
                          </Badge>
                          <Badge variant="outline">
                            {rpkiStatusLabel(prefix.rpki_status)}
                          </Badge>
                        </div>
                        <span className="flex min-w-0 flex-wrap items-center gap-1 text-xs break-words text-muted-foreground">
                          <span>
                            {prefix.origin_asn !== null
                              ? formatAsn(prefix.origin_asn)
                              : 'Brak danych'}
                          </span>
                          <span className="break-words">
                            {prefix.origin_name ?? 'Brak danych'}
                          </span>
                          <span aria-hidden="true">·</span>
                          <span>{prefix.country_code ?? 'Brak danych'}</span>
                        </span>
                        <span className="text-xs break-words text-muted-foreground">
                          {`Obserwowano: ${formatObservedDate(prefix.observed_at)} · Źródło: ${routingSourceLabel(prefix.source_key)}`}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
                <p className="min-w-0 text-xs break-words text-muted-foreground">
                  {RPKI_STATUS_NOTE}
                </p>
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Połączenia peeringowe</SectionHeading>
                {detail.edges.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    Brak krawędzi peeringowych w wybranych źródłach.
                  </p>
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.edges.map((edge) => (
                      <li
                        key={`${edge.source_key}-${edge.from_asn}-${edge.to_asn}-${edge.relationship}-${edge.observed_at}`}
                        className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-card p-3 text-sm"
                      >
                        <div className="flex min-w-0 flex-wrap items-center gap-1">
                          <span className="font-medium whitespace-nowrap">
                            {formatAsn(edge.from_asn)}
                          </span>
                          <span className="min-w-0 break-words text-xs text-muted-foreground">
                            {edge.from_name}
                          </span>
                          <span aria-hidden="true" className="text-muted-foreground">
                            →
                          </span>
                          <span className="font-medium whitespace-nowrap">
                            {formatAsn(edge.to_asn)}
                          </span>
                          <span className="min-w-0 break-words text-xs text-muted-foreground">
                            {edge.to_name}
                          </span>
                        </div>
                        <div className="flex min-w-0 flex-wrap items-center gap-1">
                          <Badge variant="outline">
                            {relationshipLabel(edge.relationship)}
                          </Badge>
                          <Badge variant="outline">
                            {`Kolektory: ${formatCount(edge.collectors_count)}`}
                          </Badge>
                        </div>
                        <span className="text-xs break-words text-muted-foreground">
                          {`Obserwowano: ${formatObservedDate(edge.observed_at)} · Źródło: ${routingSourceLabel(edge.source_key)}`}
                        </span>
                      </li>
                    ))}
                  </ul>
                )}
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Obecność IXP</SectionHeading>
                {detail.ixps.length === 0 ? (
                  <p className="text-sm text-muted-foreground">
                    Brak obecności IXP w wybranych źródłach.
                  </p>
                ) : (
                  <ul className="flex min-w-0 flex-col gap-2">
                    {detail.ixps.map((item, index) => (
                      <IxpPresenceItem
                        key={`${item.ix_name}-${item.city_name ?? 'none'}-${item.country_code ?? 'none'}-${index}`}
                        item={item}
                      />
                    ))}
                  </ul>
                )}
              </section>

              <section className="flex min-w-0 flex-col gap-2">
                <SectionHeading>Atrybucja</SectionHeading>
                <p className="min-w-0 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground">
                  {ROUTING_ATTRIBUTION}
                </p>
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
