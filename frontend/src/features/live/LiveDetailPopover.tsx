import { X } from 'lucide-react'
import { useEffect, useLayoutEffect, useRef, type ReactNode } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  MAP_POPOVER_BODY_CLASS,
  MAP_POPOVER_PANEL_CLASS,
  MAP_POPOVER_SAFE_AREA_CLASS,
} from '@/features/map/mapPopover'
import {
  EMPTY_VALUE,
  formatBearing,
  formatCount,
  formatDateTime,
  formatFrequencyHz,
  formatHz,
  formatMeters,
  formatSpeedMps,
  safeExternalUrl,
} from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import type { LiveSelection } from '@/features/map/mapUiState'
import type {
  LiveAprsDetail,
  LiveRepeaterDetail,
  LiveSondeDetail,
  WebSdrSummary,
} from '@/types/api'

import {
  useLiveAprsDetail,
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
    labelOf('liveSource', sourceType)
  )
}

function EnumText({
  group,
  value,
}: {
  group: Parameters<typeof labelOf>[0]
  value: string | null | undefined
}) {
  const raw = value?.trim() ?? ''

  return (
    <>
      {labelOf(group, raw)}
      {raw && !isKnownLabel(group, raw) ? (
        <code className="font-mono text-[10px] opacity-70">{raw}</code>
      ) : null}
    </>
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
        <span>
          {labelOf('liveSource', sourceType)}
          {sourceType && !isKnownLabel('liveSource', sourceType) ? (
            <code className="ml-1 font-mono text-[10px]">{sourceType}</code>
          ) : null}{' '}
          (brak linku)
        </span>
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
          <EnumText group="liveStatus" value={repeater.status} />
        </Badge>
        <Badge variant="outline">{sourceLabel(repeater.source_type)}</Badge>
        <Badge variant="outline">
          <EnumText group="repeaterKind" value={repeater.repeater_kind} />
        </Badge>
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
          <EnumText group="liveStatus" value={sonde.status} />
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

function aprsLicenseLabel(license: string): string {
  if (license === 'AMATEUR_RADIO_PUBLIC') {
    return 'Amateur radio public data / APRS-IS'
  }

  return license
}

function AprsBody({ station }: { station: LiveAprsDetail }) {
  const aprsFi = `https://aprs.fi/#!call=a%2F${encodeURIComponent(station.callsign)}`
  const weather = station.weather
  const telemetry = station.telemetry as
    | {
        format?: string
        sequence?: string
        analog?: number[]
        digital?: string | null
      }
    | null

  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge
          variant={
            station.packet_type === 'WEATHER'
              ? 'default'
              : station.packet_type === 'TELEMETRY'
                ? 'secondary'
                : 'outline'
          }
        >
          <EnumText group="aprsPacketType" value={station.packet_type} />
        </Badge>
        <Badge
          variant={
            station.confidence === 'LOW'
              ? 'outline'
              : station.confidence === 'MEDIUM'
                ? 'secondary'
                : 'default'
          }
        >
          <EnumText group="dataQuality" value={station.confidence} />
        </Badge>
        {station.symbol ? (
          <Badge variant="outline">
            {station.symbol.table}
            {station.symbol.code}
          </Badge>
        ) : null}
      </div>

      {station.comment ? (
        <p className="text-sm break-words text-muted-foreground">
          {station.comment}
        </p>
      ) : null}

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Pozycja">
          {station.position
            ? `${station.position.lat.toFixed(4)}, ${station.position.lon.toFixed(4)}`
            : EMPTY_VALUE}
        </Fact>
        <Fact label="Wysokość">{formatMeters(station.altitude_m)}</Fact>
        <Fact label="Prędkość">
          {station.speed_kmh === null
            ? EMPTY_VALUE
            : `${station.speed_kmh.toFixed(1)} km/h`}
        </Fact>
        <Fact label="Kurs">{formatBearing(station.course_deg)}</Fact>
        <Fact label="Ostatnio widziany">
          {formatDateTime(station.last_seen_at)}
        </Fact>
        <Fact label="Pierwsze wykrycie">
          {formatDateTime(station.first_seen_at)}
        </Fact>
        <Fact label="Pakietów">{formatCount(station.packet_count)}</Fact>
        <Fact label="Licencja">{aprsLicenseLabel(station.license)}</Fact>
      </dl>

      {weather ? (
        <div className="rounded-lg border border-border p-3">
          <h3 className="mb-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
            Pogoda
          </h3>
          <dl className="grid grid-cols-2 gap-x-3 gap-y-1 text-sm">
            {weather.temp_c !== undefined && weather.temp_c !== null ? (
              <Fact label="Temperatura">{weather.temp_c.toFixed(1)} °C</Fact>
            ) : null}
            {weather.wind_speed_kmh !== undefined &&
            weather.wind_speed_kmh !== null ? (
              <Fact label="Wiatr">
                {weather.wind_speed_kmh.toFixed(1)} km/h
                {weather.wind_dir_deg !== undefined &&
                weather.wind_dir_deg !== null
                  ? ` · ${formatBearing(weather.wind_dir_deg)}`
                  : ''}
              </Fact>
            ) : null}
            {weather.wind_gust_kmh !== undefined &&
            weather.wind_gust_kmh !== null ? (
              <Fact label="Porywy">
                {weather.wind_gust_kmh.toFixed(1)} km/h
              </Fact>
            ) : null}
            {weather.humidity_pct !== undefined &&
            weather.humidity_pct !== null ? (
              <Fact label="Wilgotność">
                {weather.humidity_pct.toFixed(0)}%
              </Fact>
            ) : null}
            {weather.pressure_hpa !== undefined &&
            weather.pressure_hpa !== null ? (
              <Fact label="Ciśnienie">
                {weather.pressure_hpa.toFixed(1)} hPa
              </Fact>
            ) : null}
            {weather.rain_1h_mm !== undefined &&
            weather.rain_1h_mm !== null ? (
              <Fact label="Deszcz 1 h">
                {weather.rain_1h_mm.toFixed(1)} mm
              </Fact>
            ) : null}
            {weather.rain_24h_mm !== undefined &&
            weather.rain_24h_mm !== null ? (
              <Fact label="Deszcz 24 h">
                {weather.rain_24h_mm.toFixed(1)} mm
              </Fact>
            ) : null}
          </dl>
        </div>
      ) : null}

      {telemetry ? (
        <div className="rounded-lg border border-border p-3">
          <h3 className="mb-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
            Telemetria
          </h3>
          <p className="text-sm">
            Kanały: {(telemetry.analog ?? []).join(' · ') || EMPTY_VALUE}
          </p>
          <p className="text-xs text-muted-foreground">
            Sekwencja: {telemetry.sequence ?? EMPTY_VALUE} · bity:{' '}
            {telemetry.digital ?? EMPTY_VALUE} · format:{' '}
            {telemetry.format ?? EMPTY_VALUE}
          </p>
        </div>
      ) : null}

      <p className="text-xs text-muted-foreground">
        Dane:{' '}
        <AttributionLink href="https://www.aprs-is.net/">
          {station.attribution || 'APRS-IS'}
        </AttributionLink>{' '}
        (amatorskie dane społecznościowe; stan bieżący 24 h)
      </p>

      <a
        href={aprsFi}
        target="_blank"
        rel="noreferrer noopener"
        className="text-xs text-primary underline-offset-4 hover:underline"
      >
        Zobacz w aprs.fi
      </a>
    </>
  )
}

function WebSdrBody({ receiver }: { receiver: WebSdrSummary }) {
  const url = safeExternalUrl(receiver.url)
  const apiLabel =
    receiver.ext_api === null
      ? null
      : receiver.ext_api > 0
        ? `API: ${receiver.ext_api}`
        : receiver.ext_api === 0
          ? 'Tylko web'
          : 'API: nieznane'

  return (
    <>
      <div className="flex flex-wrap items-center gap-1.5">
        <Badge variant={statusVariant(receiver.status)}>
          <EnumText group="liveStatus" value={receiver.status} />
        </Badge>
        <Badge variant="outline">
          <EnumText group="webSdrType" value={receiver.sdr_type} />
        </Badge>
        {apiLabel ? <Badge variant="secondary">{apiLabel}</Badge> : null}
        {receiver.stale ? <Badge variant="outline">Nieaktualne</Badge> : null}
      </div>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Lokalizacja">
          {receiver.location_name ?? EMPTY_VALUE}
        </Fact>
        <Fact label="Pasma">{receiver.bands ?? EMPTY_VALUE}</Fact>
        <Fact label="Użytkownicy">
          {receiver.users_max === null
            ? formatCount(receiver.users)
            : `${formatCount(receiver.users)} / ${formatCount(receiver.users_max)}`}
        </Fact>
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
          <AttributionLink href={url}>
            {receiver.attribution ??
              (receiver.sdr_type === 'KIWISDR'
                ? 'KiwiSDR / operator odbiornika'
                : 'WebSDR / operator odbiornika')}
          </AttributionLink>
        ) : (
          <span>
            {receiver.attribution ??
              (receiver.sdr_type === 'KIWISDR'
                ? 'KiwiSDR / operator odbiornika'
                : 'WebSDR / operator odbiornika')}
          </span>
        )}
      </p>

      {receiver.sdr_type === 'KIWISDR' ? (
        <p className="text-xs text-muted-foreground">
          Audio nie jest proxy'owane; link otwiera odbiornik operatora.
        </p>
      ) : null}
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
  const aprsCallsign = selection?.kind === 'aprs' ? selection.callsign : null

  const repeaterQuery = useLiveRepeaterDetail(repeaterId)
  const sondeQuery = useSondeDetail(sondeSerial)
  const webSdrQuery = useLiveWebSdrDetail(webSdrId)
  const aprsQuery = useLiveAprsDetail(aprsCallsign)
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
          : selection.kind === 'aprs'
            ? `aprs:${selection.callsign}`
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
      body = <LoadingState variant="inline" />
    } else if (repeaterQuery.isError || !repeaterQuery.data) {
      body = (
        <ErrorState
          message="Nie udało się pobrać szczegółów."
          onRetry={() => void repeaterQuery.refetch()}
        />
      )
    } else {
      body = <RepeaterBody repeater={repeaterQuery.data} />
    }
  } else if (selection.kind === 'sonde') {
    title = selection.serial

    if (sondeQuery.isPending) {
      body = <LoadingState variant="inline" />
    } else if (sondeQuery.isError || !sondeQuery.data) {
      body = (
        <ErrorState
          message="Nie udało się pobrać szczegółów."
          onRetry={() => void sondeQuery.refetch()}
        />
      )
    } else {
      body = <SondeBody sonde={sondeQuery.data} />
    }
  } else if (selection.kind === 'aprs') {
    title = selection.callsign

    if (aprsQuery.isPending) {
      body = <LoadingState variant="inline" />
    } else if (aprsQuery.isError || !aprsQuery.data) {
      body = (
        <ErrorState
          message="Nie udało się pobrać szczegółów stacji APRS."
          onRetry={() => void aprsQuery.refetch()}
        />
      )
    } else {
      body = <AprsBody station={aprsQuery.data} />
    }
  } else {
    const lookup = webSdrQuery.data
    const receiver = lookup?.receiver ?? null

    title = receiver?.name ?? 'WebSDR'

    if (webSdrQuery.isPending) {
      body = <LoadingState variant="inline" />
    } else if (webSdrQuery.isError) {
      body = (
        <ErrorState
          message="Nie udało się pobrać szczegółów."
          onRetry={() => void webSdrQuery.refetch()}
        />
      )
    } else if (!receiver) {
      body = (
        <EmptyState
          title={
            lookup?.complete === false
              ? 'Nie znaleziono odbiornika w bieżącej liście.'
              : 'Nie znaleziono odbiornika na liście.'
          }
        />
      )
    } else {
      body = <WebSdrBody receiver={receiver} />
    }
  }

  return (
    <div className={MAP_POPOVER_SAFE_AREA_CLASS}>
      <div
        ref={popoverRef}
        role="dialog"
        aria-labelledby="live-detail-title"
        aria-describedby="live-detail-description"
        data-testid="live-detail-popover"
        className={MAP_POPOVER_PANEL_CLASS}
      >
        <div className="flex shrink-0 items-start justify-between gap-2">
          <div className="min-w-0">
            <h2 id="live-detail-title" className="text-sm font-semibold break-words">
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
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            aria-label="Zamknij szczegóły"
            onClick={onClose}
          >
            <X aria-hidden="true" />
          </Button>
        </div>

        <div
          data-testid="live-detail-popover-body"
          className={MAP_POPOVER_BODY_CLASS}
        >
          {body}
        </div>
      </div>
    </div>
  )
}
