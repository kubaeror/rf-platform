import { X } from 'lucide-react'
import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { BtsSiteDetail } from '@/types/api'

import {
  BTS_ESTIMATED_NOTE,
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_LICENSE,
  btsLicenseFor,
  btsMatchLabel,
  btsMatchVariant,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusVariant,
  formatBtsConfidence,
} from './bts'
import { useBtsDetail } from './useBts'

export interface BtsMapPopoverProps {
  /** The raw canonical `site_key`; the popover fetches its current detail. */
  siteKey: string
  onClose: () => void
}

function Fact({ label, children }: { label: string; children: string }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="text-sm break-words">{children}</dd>
    </div>
  )
}

function SourceLicences({ detail }: { detail: BtsSiteDetail }) {
  const { site } = detail
  const uke = btsLicenseFor(site, 'UKE')
  const openCellId = btsLicenseFor(site, 'OPENCELLID')

  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap gap-1.5">
        {site.has_uke ? (
          <Badge variant="outline" data-testid="bts-map-uke-license">
            {`UKE: ${uke?.license ?? BTS_UKE_LICENSE}`}
          </Badge>
        ) : null}
        {site.has_opencellid ? (
          <Badge variant="outline" data-testid="bts-map-opencellid-license">
            {`OpenCelliD: ${openCellId?.license ?? BTS_OPENCELLID_LICENSE}`}
          </Badge>
        ) : null}
      </div>

      {site.has_opencellid ? (
        <>
          <p
            data-testid="bts-map-opencellid-attribution"
            className="text-xs text-muted-foreground"
          >
            {openCellId?.attribution ?? BTS_OPENCELLID_ATTRIBUTION}
          </p>
          <p
            data-testid="bts-map-estimated-note"
            className="rounded-md border border-amber-500/40 bg-amber-500/10 px-2 py-1 text-xs text-amber-200"
          >
            {BTS_ESTIMATED_NOTE}
          </p>
        </>
      ) : null}
    </div>
  )
}

/**
 * Current-only unified-BTS popover. It renders the canonical summary only —
 * never raw UKE permit or OpenCelliD cell rows — and links to the full BTS
 * detail page for the visible provenance tables.
 */
export function BtsMapPopover({ siteKey, onClose }: BtsMapPopoverProps) {
  const query = useBtsDetail(siteKey)
  // `keepPreviousData` can briefly hand over the previous site's detail.
  const detail =
    query.data?.site.site_key === siteKey ? query.data : undefined
  const site = detail?.site

  let body: ReactNode

  if (query.isPending || (query.isPlaceholderData && query.isFetching)) {
    body = (
      <p role="status" className="text-sm text-muted-foreground">
        Ładowanie szczegółów BTS…
      </p>
    )
  } else if (query.isError || !detail || !site) {
    body = (
      <p role="alert" className="text-sm text-destructive">
        Nie udało się pobrać szczegółów BTS.
      </p>
    )
  } else {
    const sourceBadges = btsSourceBadges(site)
    const noLocation = site.location === null

    body = (
      <>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge variant={btsMatchVariant(site.match_state)}>
            {btsMatchLabel(site.match_state)}
          </Badge>
          <Badge variant={btsStatusVariant(site.status)}>
            {btsStatusLabel(site.status)}
          </Badge>
          {sourceBadges.map((badge) => (
            <Badge key={badge} variant="secondary">
              {badge}
            </Badge>
          ))}
        </div>

        {noLocation ? (
          <p
            role="status"
            data-testid="bts-map-no-location"
            className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-sm text-amber-200"
          >
            Brak współrzędnych — BTS dostępny tylko w katalogu.
          </p>
        ) : (
          <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
            <Fact label="Pewność dopasowania">
              {formatBtsConfidence(site.confidence)}
            </Fact>
            <Fact label="Lokalizacja">
              {site.location_name ?? EMPTY_VALUE}
            </Fact>
            <Fact label="Ostatnio widziana">
              {formatDateTime(site.last_seen_at)}
            </Fact>
          </dl>
        )}

        <SourceLicences detail={detail} />

        <Link
          to={`/bts?site=${encodeURIComponent(site.site_key)}`}
          className="text-sm text-primary underline-offset-4 hover:underline"
        >
          Otwórz w BTS
        </Link>
      </>
    )
  }

  return (
    <div
      role="dialog"
      aria-labelledby="bts-map-title"
      data-testid="bts-map-popover"
      className="absolute right-3 bottom-3 z-20 flex max-h-[calc(100%-1.5rem)] w-[22rem] max-w-[calc(100%-1.5rem)] flex-col gap-3 overflow-y-auto rounded-lg border border-border bg-card/95 p-3 shadow-lg"
    >
      <div className="flex items-start justify-between gap-2">
        <div>
          <h2 id="bts-map-title" className="text-sm font-semibold">
            {site
              ? btsOperatorLabel(site.operator_key, site.operator_name)
              : 'BTS'}
          </h2>
          <p className="font-mono text-[0.7rem] break-all text-muted-foreground">
            {siteKey}
          </p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="max-lg:min-h-11 max-lg:min-w-11"
          aria-label="Zamknij szczegóły BTS"
          onClick={onClose}
        >
          <X aria-hidden="true" />
        </Button>
      </div>

      {body}
    </div>
  )
}
