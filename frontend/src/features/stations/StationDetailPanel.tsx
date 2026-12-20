import { ArrowLeft, BellPlus, Copy, Download, GitCompare, Link2, MapPin, Printer } from 'lucide-react'
import { useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { toast } from 'sonner'

import { DataTable, type DataTableColumn } from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { exportChirp } from '@/features/chirp/exportChirp'
import { ExportMenu } from '@/features/export/ExportMenu'
import { FavoriteToggleButton } from '@/features/favorites/FavoriteToggleButton'
import { ContextLinks } from '@/features/linkouts/ContextLinks'
import { WatchdogDialog } from '@/features/watchdogs/WatchdogDialog'
import {
  useAnalysisPanelClose,
  useMobileSheet,
} from '@/features/map/analysisPanelContext'
import { ApiError } from '@/lib/api'
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatDateTime,
  formatDbm,
  safeExternalUrl,
} from '@/lib/format'
import { useFormat } from '@/lib/useFormat'
import {
  isKnownLabel,
  labelOf,
  type LabelGroup,
} from '@/lib/labels'
import {
  MAX_COMPARE_STATIONS,
  useMapUiActions,
  useMapUiCompare,
} from '@/features/map/MapUiProvider'
import type {
  ChannelSummary,
  GeoPoint,
  NearbyGroup,
  StationDetail,
} from '@/types/api'

import { ChannelSpectrum } from './ChannelSpectrum'
import { StationHistory } from './StationHistory'
import {
  formatNearbyDistance,
  formatNearbyRadius,
  nearbyKindLabel,
} from './nearby'
import {
  formatStationCoordinates,
  stationPermalink,
} from './stationLinks'
import { useNearby, useStationDetail } from './useStations'

export interface StationDetailPanelProps {
  stationId: string
  asOf: string | null
  onFlyTo: (point: GeoPoint) => void
}

function stationName(station: StationDetail): string {
  return station.station_name ?? station.callsign ?? station.id
}

function stationStatusTone(status: string): StatusTone {
  if (status === 'ACTIVE') {
    return 'success'
  }

  if (status === 'EXPIRED') {
    return 'warning'
  }

  if (status === 'CONFIRMED_DEAD') {
    return 'danger'
  }

  return 'neutral'
}

function channelStatusTone(status: string): StatusTone {
  if (status === 'ACTIVE') {
    return 'success'
  }

  if (status === 'EXPIRED') {
    return 'warning'
  }

  if (status === 'CONFIRMED_DEAD') {
    return 'danger'
  }

  return 'neutral'
}

function EnumValue({
  group,
  value,
}: {
  group: LabelGroup
  value: string | null | undefined
}) {
  const label = labelOf(group, value)
  const raw = value?.trim() ?? ''

  return (
    <span className="inline-flex min-w-0 flex-wrap items-baseline gap-1">
      <span>{label}</span>
      {raw && !isKnownLabel(group, raw) ? (
        <code className="font-mono text-[10px] text-muted-foreground">
          {raw}
        </code>
      ) : null}
    </span>
  )
}

function Fact({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

function channelFrequency(
  channel: ChannelSummary,
  formatHz: (hz: number | null | undefined) => string,
): string {
  const tx = formatHz(channel.freq_tx_hz)

  if (
    channel.freq_rx_hz !== null &&
    channel.freq_rx_hz !== channel.freq_tx_hz
  ) {
    return `${tx} / RX ${formatHz(channel.freq_rx_hz)}`
  }

  return tx
}

function NearbyGroupList({ group }: { group: NearbyGroup }) {
  const { distanceUnit } = useFormat()

  return (
    <div
      data-testid={`nearby-group-${group.source}`}
      className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-2"
    >
      <div className="flex min-w-0 flex-col gap-0.5">
        <div className="flex flex-wrap items-baseline gap-2">
          <h4 className="text-sm font-semibold">{nearbyKindLabel(group.kind)}</h4>
          <span className="text-xs break-all text-muted-foreground">
            {group.source}
          </span>
        </div>
        <p className="text-xs text-muted-foreground">
          Liczba: {formatCount(group.count)}
        </p>
        {group.truncated ? (
          <p className="text-xs text-muted-foreground">
            Pokazano {formatCount(group.items.length)} z{' '}
            {formatCount(group.count)}
          </p>
        ) : null}
        <p className="text-xs break-words text-muted-foreground">
          {group.license} · {group.attribution}
        </p>
      </div>

      <ul className="flex min-w-0 flex-col gap-2">
        {group.items.map((item) => {
          const sourceUrl = safeExternalUrl(item.source_url)
          const license = item.license ?? group.license
          const attribution = item.attribution ?? group.attribution

          return (
            <li
              key={item.id}
              data-testid="nearby-item"
              className="flex min-w-0 flex-col gap-0.5 border-t border-border pt-2 text-sm first:border-t-0 first:pt-0"
            >
              <p className="font-medium break-words">{item.name ?? item.id}</p>
              <p className="text-xs text-muted-foreground">
                {formatNearbyDistance(item.distance_m, distanceUnit)}
              </p>
              <p className="text-xs break-words text-muted-foreground">
                Licencja: {license} · {attribution}
              </p>
              {item.precision === 'estimated' ? (
                <p className="text-xs text-muted-foreground">
                  Pozycja szacowana (OpenCelliD)
                </p>
              ) : null}
              {item.range_m !== null ? (
                <p className="text-xs text-muted-foreground">
                  Zasięg: {formatNearbyDistance(item.range_m, distanceUnit)}
                </p>
              ) : null}
              {item.samples !== null ? (
                <p className="text-xs text-muted-foreground">
                  Próbki: {formatCount(item.samples)}
                </p>
              ) : null}
              {sourceUrl ? (
                <a
                  href={sourceUrl}
                  target="_blank"
                  rel="noreferrer"
                  className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full text-xs break-all text-primary underline-offset-4 hover:underline"
                >
                  {item.source_url}
                </a>
              ) : null}
            </li>
          )
        })}
      </ul>
    </div>
  )
}

function NearbySection({
  stationId,
  asOf,
}: {
  stationId: string
  asOf: string | null
}) {
  const { distanceUnit } = useFormat()
  const { data, isPending, isError, refetch } = useNearby(
    stationId,
    asOf === null,
  )

  return (
    <section className="flex min-w-0 flex-col gap-2">
      <h3 className="text-sm font-semibold">W pobliżu</h3>

      {asOf ? (
        <EmptyState title="Dane bieżące niedostępne dla migawki" />
      ) : null}

      {!asOf && isPending ? <LoadingState variant="default" /> : null}

      {!asOf && isError ? (
        <ErrorState
          message="Nie udało się pobrać danych w pobliżu."
          onRetry={() => refetch({ throwOnError: true })}
        />
      ) : null}

      {!asOf && data && data.station_location === null ? (
        <EmptyState title="Stacja nie ma współrzędnych" />
      ) : null}

      {!asOf &&
      data &&
      data.station_location !== null &&
      data.groups.length === 0 ? (
        <EmptyState
          title={`Brak danych w promieniu ${formatNearbyRadius(
            data.radius_m,
            distanceUnit,
          )}`}
        />
      ) : null}

      {!asOf && data
        ? data.groups.map((group) => (
            <NearbyGroupList key={group.source} group={group} />
          ))
        : null}
    </section>
  )
}

export function StationDetailPanel({
  stationId,
  asOf,
  onFlyTo,
}: StationDetailPanelProps) {
  const { formatFrequencyHz, formatKm } = useFormat()
  const {
    setSelectedStationId,
    setPanel,
    setLosStationId,
    setLosChannelKey,
    setPanelOpen,
    toggleCompareStation,
  } = useMapUiActions()
  const compare = useMapUiCompare()
  const mobileSheet = useMobileSheet()
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))
  const [copyFeedback, setCopyFeedback] = useState('')
  const [watchdogOpen, setWatchdogOpen] = useState(false)

  const {
    data: station,
    isPending,
    isError,
    error,
    refetch,
  } = useStationDetail(stationId, asOf)

  const inCompare = compare.ids.includes(stationId)

  function handleLos(channelKey: string) {
    setLosStationId(stationId)
    setLosChannelKey(channelKey)
    setPanel('los')
  }

  function handleExport() {
    void exportChirp({
      station_ids: stationId,
      as_of: asOf ?? undefined,
    })
  }

  async function copyText(
    text: string,
    successMessage: string,
    errorMessage: string,
  ) {
    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('clipboard unavailable')
      }
      await navigator.clipboard.writeText(text)
      setCopyFeedback(successMessage)
      toast.success(successMessage)
    } catch {
      setCopyFeedback(errorMessage)
      toast.error(errorMessage)
    }
  }

  const backButton = (
    <Button
      type="button"
      variant="ghost"
      size="sm"
      className="w-fit"
      onClick={() => setSelectedStationId(null)}
    >
      <ArrowLeft aria-hidden="true" />
      Wróć do listy
    </Button>
  )

  if (isPending) {
    return (
      <div className="flex min-w-0 flex-col gap-4">
        {backButton}
        <LoadingState variant="detail" />
      </div>
    )
  }

  if (isError || !station) {
    const notFound = error instanceof ApiError && error.status === 404

    return (
      <div className="flex min-w-0 flex-col gap-3">
        {backButton}

        {notFound ? (
          <EmptyState
            title={
              <span
                role="heading"
                aria-level={2}
                className="text-sm font-semibold"
              >
                Stacja nie znaleziona
              </span>
            }
            description={
              asOf
                ? `Stacja nieobecna w dacie ${formatDate(asOf)}.`
                : undefined
            }
          />
        ) : (
          <ErrorState
            message="Nie udało się pobrać stacji."
            onRetry={() => refetch({ throwOnError: true })}
          />
        )}
      </div>
    )
  }

  const channelColumns: DataTableColumn<ChannelSummary>[] = [
    {
      id: 'channel',
      header: 'Kanał',
      mobile: 'title',
      cell: (channel) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-mono text-xs break-all">
            {channel.channel_key}
          </span>
          <span className="text-sm break-words">
            {channelFrequency(channel, formatFrequencyHz)}
          </span>
          {channel.emission_code ? (
            <span className="text-xs break-words text-muted-foreground">
              {channel.emission_code}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: 'parameters',
      header: 'Parametry',
      mobile: 'body',
      cell: (channel) => (
        <dl className="grid min-w-0 grid-cols-1 gap-1 text-xs">
          <div className="flex min-w-0 flex-wrap items-baseline gap-1">
            <dt className="text-muted-foreground">Modulacja:</dt>
            <dd className="min-w-0 break-words">
              <EnumValue group="modulation" value={channel.modulation} />
            </dd>
          </div>
          <div className="flex min-w-0 flex-wrap items-baseline gap-1">
            <dt className="text-muted-foreground">Rola:</dt>
            <dd className="min-w-0 break-words">
              <EnumValue group="channelRole" value={channel.channel_role} />
            </dd>
          </div>
          <div className="flex min-w-0 flex-wrap items-baseline gap-1">
            <dt className="text-muted-foreground">EIRP:</dt>
            <dd className="min-w-0 break-words">
              {formatDbm(channel.eirp_dbm)}
            </dd>
          </div>
        </dl>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (channel) => (
        <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
          <StatusBadge tone={channelStatusTone(channel.status)}>
            {labelOf('channelStatus', channel.status)}
          </StatusBadge>
          {channel.status && !isKnownLabel('channelStatus', channel.status) ? (
            <code className="font-mono text-[10px] text-muted-foreground">
              {channel.status}
            </code>
          ) : null}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      cell: (channel) => (
        <Button
          type="button"
          size="sm"
          variant="outline"
          aria-label={`LOS dla ${channel.channel_key}`}
          onClick={() => handleLos(channel.channel_key)}
        >
          LOS
        </Button>
      ),
    },
  ]

  const singleStationQuery =
    station.station_name?.trim() || station.callsign?.trim() || ''
  const singleStationExportParams = {
    q: singleStationQuery || undefined,
    as_of: asOf ?? undefined,
  }
  const reportHref = `/stations/${encodeURIComponent(stationId)}/print${
    asOf ? `?as_of=${encodeURIComponent(asOf)}` : ''
  }`

  return (
    <div className="flex min-w-0 flex-col gap-4">
      {backButton}

      <header className="flex min-w-0 flex-col gap-2">
        <h2 className="text-base font-semibold break-words">
          {stationName(station)}
        </h2>
        <div className="flex flex-wrap items-center gap-1.5">
          <StatusBadge tone={stationStatusTone(station.status)}>
            {labelOf('stationStatus', station.status)}
          </StatusBadge>
          <Badge variant="outline">
            {labelOf('stationKind', station.station_kind)}
          </Badge>
          <Badge variant="outline">
            {labelOf('sourceType', station.source_type)}
          </Badge>
          <Badge variant="outline">
            {labelOf('dataQuality', station.data_quality)}
          </Badge>
        </div>
        <p className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 font-mono text-xs text-muted-foreground">
          {station.callsign ? (
            <span className="break-all">{station.callsign}</span>
          ) : null}
          <span className="break-all" title="Kod źródła danych">
            {station.source_type}
          </span>
          {station.data_quality &&
          !isKnownLabel('dataQuality', station.data_quality) ? (
            <span className="break-all">{station.data_quality}</span>
          ) : null}
        </p>
      </header>

      <div className="flex flex-wrap gap-2">
        <FavoriteToggleButton
          entityType="STATION"
          entityKey={stationId}
          label={stationName(station)}
        />
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => setWatchdogOpen(true)}
        >
          <BellPlus aria-hidden="true" />
          Obserwuj stację
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={!station.location}
          onClick={() => {
            if (station.location) {
              if (mobileSheet) {
                closePanel()
              }
              onFlyTo(station.location)
            }
          }}
        >
          <MapPin aria-hidden="true" />
          Pokaż na mapie
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={handleExport}
        >
          <Download aria-hidden="true" />
          Eksport CHIRP
        </Button>
        <ExportMenu
          resource="stations"
          params={singleStationExportParams}
          disabled={!singleStationQuery}
        />
        <Button asChild size="sm" variant="outline">
          <Link to={reportHref}>
            <Printer aria-hidden="true" />
            Raport do druku
          </Link>
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          disabled={!station.location}
          onClick={() => {
            if (station.location) {
              void copyText(
                formatStationCoordinates(station.location),
                'Skopiowano współrzędne.',
                'Nie udało się skopiować współrzędnych.',
              )
            }
          }}
        >
          <Copy aria-hidden="true" />
          Kopiuj współrzędne
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() => {
            void copyText(
              stationPermalink(stationId, asOf),
              'Skopiowano link.',
              'Nie udało się skopiować linku.',
            )
          }}
        >
          <Link2 aria-hidden="true" />
          Kopiuj link
        </Button>
        <Button
          type="button"
          size="sm"
          variant={inCompare ? 'default' : 'outline'}
          aria-pressed={inCompare}
          onClick={() => toggleCompareStation(stationId, stationName(station))}
        >
          <GitCompare aria-hidden="true" />
          {inCompare ? 'Usuń z porównania' : 'Dodaj do porównania'}
        </Button>
        <span
          data-testid="compare-count"
          className="pointer-coarse:min-h-11 inline-flex items-center text-xs text-muted-foreground"
        >
          W porównaniu: {compare.ids.length}/{MAX_COMPARE_STATIONS}
        </span>
        <span role="status" aria-live="polite" className="sr-only">
          {copyFeedback}
        </span>
      </div>

      <dl className="grid min-w-0 grid-cols-1 gap-x-3 gap-y-2 rounded-lg border border-border p-3 sm:grid-cols-2">
        <Fact label="Operator">{station.operator_name ?? EMPTY_VALUE}</Fact>
        <Fact label="Pozwolenie">
          {station.permit_number ?? EMPTY_VALUE}
          {station.permit_status ? ` (${station.permit_status})` : ''}
        </Fact>
        <Fact label="Sieć">{station.network_type ?? EMPTY_VALUE}</Fact>
        <Fact label="Precyzja lokalizacji">
          <EnumValue
            group="locationPrecision"
            value={station.location_precision}
          />
          {station.location_precision === 'CITY' ? (
            <span className="mt-0.5 block text-xs text-muted-foreground">
              Lokalizacja przybliżona — centroid miejscowości.
            </span>
          ) : null}
        </Fact>
        <Fact label="Lokalizacja">
          {station.location ? (
            <>
              {station.location_name ?? EMPTY_VALUE}
              <span className="block font-mono text-xs text-muted-foreground">
                {station.location.lat.toFixed(4)},{' '}
                {station.location.lon.toFixed(4)}
              </span>
            </>
          ) : (
            'Brak lokalizacji'
          )}
        </Fact>
        <Fact label="Zasięg">
          {station.coverage_radius_km === null
            ? EMPTY_VALUE
            : formatKm(station.coverage_radius_km)}
        </Fact>
        <Fact label="Ważne do">{formatDate(station.valid_to)}</Fact>
        <Fact label="TERYT">{station.teryt_code ?? EMPTY_VALUE}</Fact>
        <Fact label="Pierwsza migawka">
          {formatDate(station.first_seen_snapshot)}
        </Fact>
        <Fact label="Ostatnia migawka">
          {formatDate(station.last_seen_snapshot)}
        </Fact>
      </dl>

      <ContextLinks
        lat={station.location?.lat}
        lon={station.location?.lon}
        zoom={10}
        heading="Linki zewnętrzne"
        headingLevel={3}
      />

      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Kanały</h3>
        <DataTable
          rows={station.channels}
          columns={channelColumns}
          rowKey={(channel) => channel.channel_key}
          ariaLabel="Kanały stacji"
          empty={<EmptyState title="Brak kanałów." />}
        />
      </section>

      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Widmo kanałów</h3>
        <ChannelSpectrum channels={station.channels} />
      </section>

      <section className="flex min-w-0 flex-col gap-2">
        <h3 className="text-sm font-semibold">Źródła danych</h3>
        {station.sources.length === 0 ? (
          <EmptyState title="Brak źródeł." />
        ) : (
          <ul className="flex min-w-0 flex-col gap-2">
            {station.sources.map((source, index) => {
              const rawSourceUrl = source.source_url?.trim()
              const sourceUrl = safeExternalUrl(source.source_url)

              return (
                <li
                  key={`${source.source_type}-${source.source_record_id ?? index}`}
                  className="min-w-0 rounded-lg border border-border p-2 text-sm"
                >
                  <p className="flex min-w-0 flex-wrap items-baseline gap-1 font-medium">
                    <span>{labelOf('sourceType', source.source_type)}</span>
                    <code className="font-mono text-[10px] text-muted-foreground">
                      {source.source_type}
                    </code>
                  </p>
                  <p className="text-xs break-words text-muted-foreground">
                    {[source.source_dataset, source.source_file]
                      .filter(Boolean)
                      .join(' · ') || EMPTY_VALUE}
                  </p>
                  {source.source_record_id ? (
                    <p className="text-xs break-all text-muted-foreground">
                      Rekord: {source.source_record_id}
                    </p>
                  ) : null}
                  <p className="text-xs break-words text-muted-foreground">
                    Licencja: {source.source_license ?? EMPTY_VALUE} · Pobrano:{' '}
                    {formatDateTime(source.retrieved_at)}
                  </p>
                  {sourceUrl ? (
                    <a
                      href={sourceUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full text-xs break-all text-primary underline-offset-4 hover:underline"
                    >
                      {source.source_url}
                    </a>
                  ) : rawSourceUrl ? (
                    <span className="text-xs break-all text-muted-foreground">
                      {rawSourceUrl}
                    </span>
                  ) : null}
                </li>
              )
            })}
          </ul>
        )}
      </section>

      <NearbySection stationId={stationId} asOf={asOf} />

      <StationHistory key={stationId} stationId={stationId} />

      <WatchdogDialog
        open={watchdogOpen}
        onOpenChange={setWatchdogOpen}
        onCreated={() => closePanel()}
        initialStation={{ id: stationId, label: stationName(station) }}
      />
    </div>
  )
}
