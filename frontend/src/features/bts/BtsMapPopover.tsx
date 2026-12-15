import { X } from 'lucide-react'
import {
  useEffect,
  useLayoutEffect,
  useRef,
  type ReactNode,
} from 'react'
import { Link } from 'react-router-dom'

import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  MAP_POPOVER_BODY_CLASS,
  MAP_POPOVER_PANEL_CLASS,
  MAP_POPOVER_SAFE_AREA_CLASS,
} from '@/features/map/mapPopover'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { BtsSiteDetail } from '@/types/api'

import {
  BTS_ESTIMATED_NOTE,
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_LICENSE,
  btsLicenseFor,
  btsMatchLabel,
  btsMatchTone,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusTone,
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
    <div className="flex min-w-0 flex-col gap-0.5">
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
    <div className="flex min-w-0 flex-col gap-2">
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
            className="text-xs break-words text-muted-foreground"
          >
            {openCellId?.attribution ?? BTS_OPENCELLID_ATTRIBUTION}
          </p>
          <p
            data-testid="bts-map-estimated-note"
            className="rounded-md border border-warning/40 bg-warning/10 px-2 py-1 text-xs break-words text-warning"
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
  const closeButtonRef = useRef<HTMLButtonElement>(null)
  const popoverRef = useRef<HTMLDivElement>(null)
  const previousFocusRef = useRef<HTMLElement | null>(null)
  const onCloseRef = useRef(onClose)

  useLayoutEffect(() => {
    onCloseRef.current = onClose
  }, [onClose])

  // Restore focus only when the popover unmounts. Switching the selected site
  // updates the trigger ref below, so it does not send focus back to the
  // first site that opened the popover.
  useEffect(() => {
    return () => {
      const previous = previousFocusRef.current
      if (previous?.isConnected) {
        previous.focus()
      }
    }
  }, [])

  useEffect(() => {
    const active = document.activeElement
    if (
      active instanceof HTMLElement &&
      !popoverRef.current?.contains(active)
    ) {
      previousFocusRef.current = active
    }

    // Do not pull focus out of a modal Sheet while it is still open.
    if (
      !document.querySelector(
        '[data-slot="sheet-content"][data-state="open"]',
      )
    ) {
      closeButtonRef.current?.focus()
    }
  }, [siteKey])

  useEffect(() => {
    const handleKeyDown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented) {
        return
      }

      // Let an open modal Sheet consume its own Escape first.
      if (
        document.querySelector(
          '[data-slot="sheet-content"][data-state="open"]',
        )
      ) {
        return
      }

      event.preventDefault()
      onCloseRef.current()
    }

    document.addEventListener('keydown', handleKeyDown)
    return () => document.removeEventListener('keydown', handleKeyDown)
  }, [])

  // `keepPreviousData` can briefly hand over the previous site's detail.
  const detail =
    query.data?.site.site_key === siteKey ? query.data : undefined
  const site = detail?.site

  let body: ReactNode

  if (query.isPending || (query.isPlaceholderData && query.isFetching)) {
    body = <LoadingState variant="inline" />
  } else if (query.isError || !detail || !site) {
    body = (
      <ErrorState
        message={apiErrorMessage(
          query.error,
          'Nie udało się pobrać szczegółów BTS.',
        )}
        onRetry={
          query.isError ? () => void query.refetch() : undefined
        }
      />
    )
  } else {
    const sourceBadges = btsSourceBadges(site)
    const noLocation = site.location === null

    body = (
      <>
        <div className="flex flex-wrap items-center gap-1.5">
          <StatusBadge tone={btsMatchTone(site.match_state)}>
            {btsMatchLabel(site.match_state)}
          </StatusBadge>
          <StatusBadge tone={btsStatusTone(site.status)}>
            {btsStatusLabel(site.status)}
          </StatusBadge>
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
            className="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-sm break-words text-warning"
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
    <div className={MAP_POPOVER_SAFE_AREA_CLASS}>
      <div
        ref={popoverRef}
        role="dialog"
        aria-labelledby="bts-map-title"
        aria-describedby="bts-map-description"
        data-testid="bts-map-popover"
        className={MAP_POPOVER_PANEL_CLASS}
      >
        <div className="flex shrink-0 items-start justify-between gap-2">
          <div className="min-w-0">
            <h2 id="bts-map-title" className="text-sm font-semibold break-words">
              {site
                ? btsOperatorLabel(site.operator_key, site.operator_name)
                : 'BTS'}
            </h2>
            <p className="font-mono text-[0.7rem] break-all text-muted-foreground">
              {siteKey}
            </p>
            <p id="bts-map-description" className="sr-only">
              Szczegóły wybranej stacji bazowej BTS.
            </p>
          </div>
          <Button
            ref={closeButtonRef}
            type="button"
            variant="ghost"
            size="icon-sm"
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            aria-label="Zamknij szczegóły BTS"
            onClick={onClose}
          >
            <X aria-hidden="true" />
          </Button>
        </div>

        <div
          data-testid="bts-map-popover-body"
          className={MAP_POPOVER_BODY_CLASS}
        >
          {body}
        </div>
      </div>
    </div>
  )
}
