import { Check, Copy } from 'lucide-react'
import { useEffect, useId, useRef, useState } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { cn } from '@/lib/utils'
import type { BtsSiteSummary } from '@/types/api'

import {
  btsLocationPrecisionLabel,
  btsMatchLabel,
  btsMatchTone,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusTone,
  formatBtsConfidence,
} from './bts'

type CopyState = 'idle' | 'copied' | 'error'

/**
 * Secondary, copyable raw site identifier. The operator name and status stay
 * primary; the canonical key is kept available for support/deep links.
 */
export function BtsSiteKey({
  siteKey,
  className,
}: {
  siteKey: string
  className?: string
}) {
  const [copyState, setCopyState] = useState<CopyState>('idle')
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current)
      }
    }
  }, [])

  async function copySiteKey() {
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('clipboard unavailable')
      }
      await navigator.clipboard.writeText(siteKey)
      setCopyState('copied')
    } catch {
      setCopyState('error')
    }

    if (timerRef.current !== null) {
      clearTimeout(timerRef.current)
    }
    timerRef.current = setTimeout(() => setCopyState('idle'), 2000)
  }

  const feedback =
    copyState === 'copied'
      ? 'Skopiowano identyfikator stacji'
      : copyState === 'error'
        ? 'Nie udało się skopiować identyfikatora stacji'
        : ''

  return (
    <span
      className={cn(
        'inline-flex min-w-0 max-w-full items-center gap-1',
        className,
      )}
    >
      <code className="min-w-0 font-mono text-xs break-all text-muted-foreground">
        {siteKey}
      </code>
      <Button
        type="button"
        variant="ghost"
        size="icon-xs"
        className="shrink-0"
        aria-label={`Kopiuj identyfikator stacji ${siteKey}`}
        title="Kopiuj identyfikator"
        onClick={() => void copySiteKey()}
      >
        {copyState === 'copied' ? (
          <Check aria-hidden="true" />
        ) : (
          <Copy aria-hidden="true" />
        )}
      </Button>
      <span role="status" aria-live="polite" className="sr-only">
        {feedback}
      </span>
    </span>
  )
}

function BtsRowActions({
  site,
  onOpenDetails,
  onShowOnMap,
}: {
  site: BtsSiteSummary
  onOpenDetails: (siteKey: string) => void
  onShowOnMap: (site: BtsSiteSummary) => void
}) {
  const reasonId = useId()
  const canShowOnMap = site.location !== null

  return (
    <div className="flex min-w-0 flex-col items-start gap-1">
      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => onOpenDetails(site.site_key)}
        >
          Szczegóły
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          disabled={!canShowOnMap}
          aria-describedby={canShowOnMap ? undefined : reasonId}
          onClick={() => onShowOnMap(site)}
        >
          Pokaż na mapie
        </Button>
      </div>
      {!canShowOnMap ? (
        <p
          id={reasonId}
          className="max-w-56 text-xs leading-snug whitespace-normal text-muted-foreground"
        >
          Brak współrzędnych — stacja dostępna tylko w szczegółach.
        </p>
      ) : null}
    </div>
  )
}

/**
 * The canonical BTS list. Every row is one derived site: grouped UKE permits
 * and optional OpenCelliD observations share a single `site_key`, so the
 * source badges describe provenance rather than separate catalog entries.
 */
export function BtsTable({
  sites,
  onOpenDetails,
  onShowOnMap,
}: {
  sites: BtsSiteSummary[]
  onOpenDetails: (siteKey: string) => void
  onShowOnMap: (site: BtsSiteSummary) => void
}) {
  const columns: DataTableColumn<BtsSiteSummary>[] = [
    {
      id: 'operator',
      header: 'Operator',
      mobile: 'title',
      cell: (site) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span className="font-medium">
            {btsOperatorLabel(site.operator_key, site.operator_name)}
          </span>
          <BtsSiteKey siteKey={site.site_key} />
          <span className="text-xs text-muted-foreground">
            {`Pozwolenia: ${formatCount(site.permit_count)} · Komórki: ${formatCount(site.cell_count)}`}
          </span>
        </div>
      ),
    },
    {
      id: 'networks',
      header: 'Technologie',
      mobile: 'meta',
      cell: (site) => (
        <div className="flex min-w-0 flex-wrap gap-1">
          {site.network_types.length > 0
            ? site.network_types.map((networkType) => (
                <Badge key={networkType} variant="outline">
                  {btsNetworkTypeLabel(networkType)}
                </Badge>
              ))
            : EMPTY_VALUE}
        </div>
      ),
    },
    {
      id: 'sources',
      header: 'Źródła',
      mobile: 'meta',
      cell: (site) => {
        const sourceBadges = btsSourceBadges(site)
        return (
          <div className="flex min-w-0 flex-wrap items-start gap-1">
            {sourceBadges.length > 0
              ? sourceBadges.map((badge) => (
                  <Badge key={badge} variant="secondary">
                    {badge}
                  </Badge>
                ))
              : EMPTY_VALUE}
          </div>
        )
      },
    },
    {
      id: 'match',
      header: 'Dopasowanie',
      mobile: 'meta',
      cell: (site) => (
        <StatusBadge tone={btsMatchTone(site.match_state)}>
          {btsMatchLabel(site.match_state)}
        </StatusBadge>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (site) => (
        <StatusBadge tone={btsStatusTone(site.status)}>
          {btsStatusLabel(site.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'location',
      header: 'Lokalizacja',
      mobile: 'body',
      cell: (site) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span>{site.location_name ?? EMPTY_VALUE}</span>
          <span className="text-xs text-muted-foreground">
            {btsLocationPrecisionLabel(site.location_precision)}
          </span>
        </div>
      ),
    },
    {
      id: 'lastSeen',
      header: 'Ostatnio widziana',
      mobile: 'body',
      cell: (site) => formatDateTime(site.last_seen_at),
    },
    {
      id: 'confidence',
      header: 'Pewność',
      align: 'right',
      mobile: 'body',
      cell: (site) => formatBtsConfidence(site.confidence),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      cell: (site) => (
        <BtsRowActions
          site={site}
          onOpenDetails={onOpenDetails}
          onShowOnMap={onShowOnMap}
        />
      ),
    },
  ]

  return (
    <div data-testid="bts-table" className="min-w-0">
      <DataTable
        rows={sites}
        columns={columns}
        rowKey={(site) => site.site_key}
        ariaLabel="Stacje bazowe BTS"
      />
    </div>
  )
}
