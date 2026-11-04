import { X } from 'lucide-react'
import { useEffect, useLayoutEffect, useRef, type ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  EMPTY_VALUE,
  formatBearing,
  formatCount,
  formatDateTime,
  formatFrequencyHz,
  formatHz,
  formatMeters,
  formatSpeedMps,
  liveStatusLabel,
  safeExternalUrl,
} from '@/lib/format'
import type { LiveSelection } from '@/stores/ui'
import type {
  LiveRepeaterDetail,
  LiveSondeDetail,
  WebSdrSummary,
} from '@/types/api'

import {
  useLiveRepeaterDetail,
  useLiveWebSdrDetail,
  useSondeDetail,
} from './useLive'

export interface LiveDetailPopoverProps {
  selection: LiveSelection | null
  onClose: () => void
}

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="text-sm break-words">{children}</dd>
    </div>
  )
}

const REPEATER_ATTRIBUTIONS: Record<
  string,
  { label: string; href: string }
> = {
  BRANDMEISTER: {
    label: 'BrandMeister',
    href: 'https://brandmeister.network',
  },
  FM_POLAND: {
    label: 'FM Poland',
    href: 'https://fm-poland.pl',
  },
}

function repeaterAttribution(
  sourceType: string,
): { label: string; href: string } | null {
  return REPEATER_ATTRIBUTIONS[sourceType] ?? null
}

function sourceLabel(sourceType: string): string {
  return (
    repeaterAttribution(sourceType)?.label ??
    (sourceType || 'Nieznane źródło')
  )
}

function statusVariant(status: string): 'default' | 'secondary' | 'outline' {
  if (status === 'ONLINE' || status === 'ACTIVE') {
    return 'default'
  }

  return status === 'OFFLINE' || status === 'LANDED'
    ? 'secondary'
    : 'outline'
}

function AttributionLink({
  href,
  children,
}: {
  href: string
  children: ReactNode
}) {
  return (
    <a
      href={href}
      target="_blank"
      rel="noreferrer"
      className="underline underline-offset-4 hover:text-foreground"
    >
      {children}
    </a>
  )
}

function RepeaterAttribution({ sourceType }: { sourceType: string }) {
  const attribution = repeaterAttribution(sourceType)

  return (
    <p className="text-xs text-muted-foreground">
      Dane:{' '}
      {attribution ? (
        <AttributionLink href={attribution.href}>
          {attribution.label}
        </AttributionLink>
      ) : (
        <span>{sourceType || 'Nieznane źródło'} (brak linku)</span>
      )}
    </p>
  )
}

function RepeaterBody({ repeater }: { repeater: LiveRepeaterDetail }) {
  const website = safeExternalUrl(repeater.website)

  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge variant={statusVariant(repeater.status)}>
          {liveStatusLabel(repeater.status)}
        </Badge>
        <Badge variant="outline">{sourceLabel(repeater.source_type)}</Badge>
        <Badge variant="outline">{repeater.repeater_kind}</Badge>
      </div>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Częstotliwość TX">
          {formatFrequencyHz(repeater.freq_tx_hz)}
        </Fact>
        <Fact label="Częstotliwość RX">
          {formatFrequencyHz(repeater.freq_rx_hz)}
        </Fact>
        <Fact label="Tryb">{repeater.mode ?? EMPTY_VALUE}</Fact>
        <Fact label="Kod koloru">
          {repeater.color_code === null ? EMPTY_VALUE : repeater.color_code}
        </Fact>
        <Fact label="CTCSS">
          {formatHz(
            repeater.ctcss_tenths_hz === null
              ? null
              : repeater.ctcss_tenths_hz / 10,
          )}
        </Fact>
        <Fact label="Lokalizacja">
          {repeater.location_name ??
            repeater.name ??
            (repeater.location
              ? `${repeater.location.lat.toFixed(4)}, ${repeater.location.lon.toFixed(4)}`
              : EMPTY_VALUE)}
        </Fact>
        <Fact label="Ostatnio widziany">
          {formatDateTime(repeater.last_seen_at)}
        </Fact>
        <Fact label="Pierwsze wykrycie">
          {formatDateTime(repeater.first_seen_at)}
        </Fact>
        <Fact label="Ostatnia zmiana">
          {formatDateTime(repeater.last_changed_at)}
        </Fact>
      </dl>

      {repeater.description ? (
        <p className="text-sm text-muted-foreground">{repeater.description}</p>
      ) : null}

      {website ? (
        <a
          href={website}
          target="_blank"
          rel="noreferrer"
          className="text-xs break-all text-primary underline-offset-4 hover:underline"
        >
          {website}
        </a>
      ) : null}

      <RepeaterAttribution sourceType={repeater.source_type} />
    </>
  )
}

function SondeBody({ sonde }: { sonde: LiveSondeDetail }) {
  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge variant={statusVariant(sonde.status)}>
          {liveStatusLabel(sonde.status)}
        </Badge>
        {sonde.sonde_type ? (
          <Badge variant="outline">{sonde.sonde_type}</Badge>
        ) : null}
        {sonde.manufacturer ? (
          <Badge variant="outline">{sonde.manufacturer}</Badge>
        ) : null}
      </div>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Częstotliwość">
          {formatFrequencyHz(sonde.frequency_hz)}
        </Fact>
        <Fact label="Wysokość">{formatMeters(sonde.latest_alt_m)}</Fact>
        <Fact label="Prędkość pionowa">
          {formatSpeedMps(sonde.latest_vel_v_mps)}
        </Fact>
        <Fact label="Prędkość pozioma">
          {formatSpeedMps(sonde.latest_vel_h_mps)}
        </Fact>
        <Fact label="Kurs">{formatBearing(sonde.latest_heading_deg)}</Fact>
        <Fact label="Ostatnio widziana">
          {formatDateTime(sonde.last_seen_at)}
        </Fact>
      </dl>

      <p className="text-sm text-muted-foreground">
        Punkty trasy: {formatCount(sonde.positions.length)} (2 h)
      </p>

      <p className="text-xs text-muted-foreground">
        Dane:{' '}
        <AttributionLink href="https://sondehub.org">SondeHub</AttributionLink>{' '}
        (CC BY-SA 2.0)
      </p>
    </>
  )
}

function WebSdrBody({ receiver }: { receiver: WebSdrSummary }) {
  const url = safeExternalUrl(receiver.url)

  return (
    <>
      <Badge variant={statusVariant(receiver.status)}>
        {liveStatusLabel(receiver.status)}
      </Badge>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Lokalizacja">
          {receiver.location_name ?? EMPTY_VALUE}
        </Fact>
        <Fact label="Pasma">{receiver.bands ?? EMPTY_VALUE}</Fact>
        <Fact label="Użytkownicy">{formatCount(receiver.users)}</Fact>
        <Fact label="Ostatnie sprawdzenie">
          {formatDateTime(receiver.last_checked_at)}
        </Fact>
        <Fact label="Ostatnio online">
          {formatDateTime(receiver.last_online_at)}
        </Fact>
      </dl>

      {url ? (
        <a
          href={url}
          target="_blank"
          rel="noreferrer"
          className="text-sm text-primary underline-offset-4 hover:underline"
        >
          Otwórz odbiornik
        </a>
      ) : null}

      <p className="text-xs text-muted-foreground">
        Odbiornik: {receiver.name}
      </p>

      <p className="text-xs text-muted-foreground">
        Dane:{' '}
        {url ? (
          <AttributionLink href={url}>WebSDR</AttributionLink>
        ) : (
          <span>WebSDR (brak linku)</span>
        )}
      </p>
    </>
  )
}

/**
 * A map popover for the selected live feature. Repeaters and sondes fetch
 * their detail endpoint; the curated WebSDR list is small enough to fetch and
 * pick by id because it has no detail endpoint.
 */
export function LiveDetailPopover({
  selection,
  onClose,
}: LiveDetailPopoverProps) {
  const repeaterId = selection?.kind === 'repeater' ? selection.id : null
  const sondeSerial = selection?.kind === 'sonde' ? selection.serial : null
  const webSdrId = selection?.kind === 'websdr' ? selection.id : null

  const repeaterQuery = useLiveRepeaterDetail(repeaterId)
  const sondeQuery = useSondeDetail(sondeSerial)
  const webSdrQuery = useLiveWebSdrDetail(webSdrId)
  const closeButtonRef = useRef<HTMLButtonElement>(null)
  const popoverRef = useRef<HTMLDivElement>(null)
  const previousFocusRef = useRef<HTMLElement | null>(null)
  const onCloseRef = useRef(onClose)

  // Sync before paint so the document Escape listener (installed in a later
  // effect) always calls the callback from the most recent render.
  useLayoutEffect(() => {
    onCloseRef.current = onClose
  }, [onClose])

  const selectionKey =
    selection === null
      ? null
      : selection.kind === 'repeater'
        ? `repeater:${selection.id}`
        : selection.kind === 'sonde'
          ? `sonde:${selection.serial}`
          : `websdr:${selection.id}`

  // Restore focus only when the popover unmounts. The most recent selection
  // update refreshes the trigger ref below, so switching rows does not send
  // focus back to the first row that opened the popover.
  useEffect(() => {
    return () => {
      const previous = previousFocusRef.current
      if (previous?.isConnected) {
        previous.focus()
      }
    }
  }, [])

  useEffect(() => {
    if (!selectionKey) {
      return
    }

    const active = document.activeElement
    if (
      active instanceof HTMLElement &&
      !popoverRef.current?.contains(active)
    ) {
      previousFocusRef.current = active
    }

    // A mobile side Sheet is a modal dialog. Do not pull focus out of it while
    // it is still open; the list closes the Sheet when selecting an item.
    if (
      !document.querySelector(
        '[data-slot="sheet-content"][data-state="open"]',
      )
    ) {
      closeButtonRef.current?.focus()
    }
  }, [selectionKey])

  useEffect(() => {
    if (!selectionKey) {
      return
    }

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
  }, [selectionKey])

  if (!selection) {
    return null
  }

  let title: string
  let body: ReactNode

  if (selection.kind === 'repeater') {
    title =
      repeaterQuery.data?.callsign ??
      repeaterQuery.data?.name ??
      'Przemiennik'

    if (repeaterQuery.isPending) {
      body = (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie szczegółów…
        </p>
      )
    } else if (repeaterQuery.isError || !repeaterQuery.data) {
      body = (
        <p role="alert" className="text-sm text-destructive">
          Nie udało się pobrać szczegółów.
        </p>
      )
    } else {
      body = <RepeaterBody repeater={repeaterQuery.data} />
    }
  } else if (selection.kind === 'sonde') {
    title = selection.serial

    if (sondeQuery.isPending) {
      body = (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie szczegółów…
        </p>
      )
    } else if (sondeQuery.isError || !sondeQuery.data) {
      body = (
        <p role="alert" className="text-sm text-destructive">
          Nie udało się pobrać szczegółów.
        </p>
      )
    } else {
      body = <SondeBody sonde={sondeQuery.data} />
    }
  } else {
    const lookup = webSdrQuery.data
    const receiver = lookup?.receiver ?? null

    title = receiver?.name ?? 'WebSDR'

    if (webSdrQuery.isPending) {
      body = (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie szczegółów…
        </p>
      )
    } else if (webSdrQuery.isError) {
      body = (
        <p role="alert" className="text-sm text-destructive">
          Nie udało się pobrać szczegółów.
        </p>
      )
    } else if (!receiver) {
      body = (
        <p role="status" className="text-sm text-muted-foreground">
          {lookup?.complete === false
            ? 'Nie znaleziono odbiornika w bieżącej liście.'
            : 'Nie znaleziono odbiornika na liście.'}
        </p>
      )
    } else {
      body = <WebSdrBody receiver={receiver} />
    }
  }

  return (
    <div
      ref={popoverRef}
      role="dialog"
      aria-labelledby="live-detail-title"
      aria-describedby="live-detail-description"
      data-testid="live-detail-popover"
      className="absolute right-3 bottom-3 z-20 flex max-h-[calc(100%-1.5rem)] w-[22rem] max-w-[calc(100%-1.5rem)] flex-col gap-3 overflow-y-auto rounded-lg border border-border bg-card/95 p-3 shadow-lg"
    >
      <div className="flex items-start justify-between gap-2">
        <div>
          <h2 id="live-detail-title" className="text-sm font-semibold">
            {title}
          </h2>
          <p id="live-detail-description" className="sr-only">
            Szczegóły wybranego elementu live.
          </p>
        </div>
        <Button
          ref={closeButtonRef}
          type="button"
          variant="ghost"
          size="icon-sm"
          className="max-lg:min-h-11 max-lg:min-w-11"
          aria-label="Zamknij szczegóły"
          onClick={onClose}
        >
          <X aria-hidden="true" />
        </Button>
      </div>

      {body}
    </div>
  )
}
