import { ArrowLeft, Download, MapPin } from 'lucide-react'
import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { exportChirp } from '@/features/chirp/exportChirp'
import { ApiError } from '@/lib/api'
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatDateTime,
  formatDbm,
  formatFrequencyHz,
  formatKm,
  kindLabel,
  safeExternalUrl,
  statusLabel,
} from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type {
  ChannelSummary,
  GeoPoint,
  NearbyGroup,
  StationDetail,
} from '@/types/api'

import { StationHistory } from './StationHistory'
import {
  formatNearbyDistance,
  formatNearbyRadius,
  nearbyKindLabel,
} from './nearby'
import { useNearby, useStationDetail } from './useStations'

const LOCATION_PRECISION_LABELS: Record<string, string> = {
  EXACT: 'Dokładna',
  PACKED_DMS: 'DMS',
  CITY: 'Centroid miejscowości',
  UNKNOWN: 'Nieznana',
}

function locationPrecisionLabel(precision: string): string {
  return LOCATION_PRECISION_LABELS[precision] ?? precision
}

export interface StationDetailPanelProps {
  stationId: string
  asOf: string | null
  onFlyTo: (point: GeoPoint) => void
}

function stationName(station: StationDetail): string {
  return station.station_name ?? station.callsign ?? station.id
}

function Fact({
  label,
  children,
}: {
  label: string
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-[0.7rem] tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="text-sm break-words">{children}</dd>
    </div>
  )
}

function channelFrequency(channel: ChannelSummary): string {
  const tx = formatFrequencyHz(channel.freq_tx_hz)

  if (
    channel.freq_rx_hz !== null &&
    channel.freq_rx_hz !== channel.freq_tx_hz
  ) {
    return `${tx} / RX ${formatFrequencyHz(channel.freq_rx_hz)}`
  }

  return tx
}

function NearbyGroupList({ group }: { group: NearbyGroup }) {
  return (
    <div
      data-testid={`nearby-group-${group.source}`}
      className="flex flex-col gap-2 rounded-lg border border-border p-2"
    >
      <div className="flex flex-col gap-0.5">
        <div className="flex flex-wrap items-baseline gap-2">
          <h4 className="text-sm font-semibold">{nearbyKindLabel(group.kind)}</h4>
          <span className="text-xs text-muted-foreground">{group.source}</span>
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
        <p className="text-xs text-muted-foreground">
          {group.license} · {group.attribution}
        </p>
      </div>

      <ul className="flex flex-col gap-2">
        {group.items.map((item) => {
          const sourceUrl = safeExternalUrl(item.source_url)
          const license = item.license ?? group.license
          const attribution = item.attribution ?? group.attribution

          return (
            <li
              key={item.id}
              data-testid="nearby-item"
              className="flex flex-col gap-0.5 border-t border-border pt-2 text-sm first:border-t-0 first:pt-0"
            >
              <p className="font-medium break-words">{item.name ?? item.id}</p>
              <p className="text-xs text-muted-foreground">
                {formatNearbyDistance(item.distance_m)}
              </p>
              <p className="text-xs text-muted-foreground">
                Licencja: {license} · {attribution}
              </p>
              {item.precision === 'estimated' ? (
                <p className="text-xs text-muted-foreground">
                  Pozycja szacowana (OpenCelliD)
                </p>
              ) : null}
              {item.range_m !== null ? (
                <p className="text-xs text-muted-foreground">
                  Zasięg: {formatNearbyDistance(item.range_m)}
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
                  className="text-xs text-primary underline-offset-4 hover:underline"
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
  const { data, isPending, isError, refetch } = useNearby(
    stationId,
    asOf === null,
  )

  return (
    <section className="flex flex-col gap-2">
      <h3 className="text-sm font-semibold">W pobliżu</h3>

      {asOf ? (
        <p className="text-sm text-muted-foreground">
          Dane bieżące niedostępne dla snapshotu
        </p>
      ) : null}

      {!asOf && isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie danych w pobliżu…
        </p>
      ) : null}

      {!asOf && isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać danych w pobliżu.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {!asOf && data && data.station_location === null ? (
        <p className="text-sm text-muted-foreground">
          Stacja nie ma współrzędnych
        </p>
      ) : null}

      {!asOf &&
      data &&
      data.station_location !== null &&
      data.groups.length === 0 ? (
        <p className="text-sm text-muted-foreground">
          Brak danych w promieniu {formatNearbyRadius(data.radius_m)}
        </p>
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
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setPanel = useUiStore((state) => state.setPanel)
  const setLosStationId = useUiStore((state) => state.setLosStationId)
  const setLosChannelKey = useUiStore((state) => state.setLosChannelKey)

  const { data: station, isPending, isError, error } = useStationDetail(
    stationId,
    asOf,
  )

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

  if (isPending) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        Ładowanie stacji…
      </p>
    )
  }

  if (isError || !station) {
    const notFound = error instanceof ApiError && error.status === 404

    return (
      <div className="flex flex-col gap-3">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="w-fit max-lg:min-h-11"
          onClick={() => setSelectedStationId(null)}
        >
          <ArrowLeft aria-hidden="true" />
          Wróć do listy
        </Button>

        {notFound ? (
          <div role="alert" className="rounded-lg border border-border p-3">
            <h2 className="text-sm font-semibold">Stacja nie znaleziona</h2>
            {asOf ? (
              <p className="mt-1 text-sm text-muted-foreground">
                Stacja nieobecna w dacie {formatDate(asOf)}.
              </p>
            ) : null}
          </div>
        ) : (
          <p role="alert" className="text-sm text-destructive">
            Nie udało się pobrać stacji.
          </p>
        )}
      </div>
    )
  }

  return (
    <div className="flex flex-col gap-4">
      <Button
        type="button"
        variant="ghost"
        size="sm"
        className="w-fit max-lg:min-h-11"
        onClick={() => setSelectedStationId(null)}
      >
        <ArrowLeft aria-hidden="true" />
        Wróć do listy
      </Button>

      <header className="flex flex-col gap-2">
        <h2 className="text-base font-semibold">{stationName(station)}</h2>
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge variant={station.status === 'ACTIVE' ? 'default' : 'secondary'}>
            {statusLabel(station.status)}
          </Badge>
          <Badge variant="outline">{kindLabel(station.station_kind)}</Badge>
          <Badge variant="outline">{station.source_type}</Badge>
          <Badge variant="outline">{station.data_quality}</Badge>
        </div>
        {station.callsign ? (
          <p className="font-mono text-xs text-muted-foreground">
            {station.callsign}
          </p>
        ) : null}
      </header>

      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="max-lg:min-h-11"
          disabled={!station.location}
          onClick={() => {
            if (station.location) {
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
          className="max-lg:min-h-11"
          onClick={handleExport}
        >
          <Download aria-hidden="true" />
          Eksport CHIRP
        </Button>
      </div>

      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 rounded-lg border border-border p-3">
        <Fact label="Operator">{station.operator_name ?? EMPTY_VALUE}</Fact>
        <Fact label="Pozwolenie">
          {station.permit_number ?? EMPTY_VALUE}
          {station.permit_status ? ` (${station.permit_status})` : ''}
        </Fact>
        <Fact label="Sieć">{station.network_type ?? EMPTY_VALUE}</Fact>
        <Fact label="Precyzja lokalizacji">
          {locationPrecisionLabel(station.location_precision)}
          {station.location_precision === 'CITY' ? (
            <span className="block text-xs text-muted-foreground">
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
        <Fact label="Pierwszy snapshot">
          {formatDate(station.first_seen_snapshot)}
        </Fact>
        <Fact label="Ostatni snapshot">
          {formatDate(station.last_seen_snapshot)}
        </Fact>
      </dl>

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Kanały</h3>
        {station.channels.length === 0 ? (
          <p className="text-sm text-muted-foreground">Brak kanałów.</p>
        ) : (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Kanał</TableHead>
                <TableHead>Częstotliwość</TableHead>
                <TableHead>Modulacja</TableHead>
                <TableHead>Rola</TableHead>
                <TableHead>EIRP</TableHead>
                <TableHead>Status</TableHead>
                <TableHead>Akcje</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {station.channels.map((channel) => (
                <TableRow key={channel.channel_key}>
                  <TableCell className="font-mono text-xs">
                    {channel.channel_key}
                  </TableCell>
                  <TableCell>
                    <span className="block">
                      {channelFrequency(channel)}
                    </span>
                    {channel.emission_code ? (
                      <span className="block text-xs text-muted-foreground">
                        {channel.emission_code}
                      </span>
                    ) : null}
                  </TableCell>
                  <TableCell>{channel.modulation}</TableCell>
                  <TableCell>{channel.channel_role}</TableCell>
                  <TableCell>{formatDbm(channel.eirp_dbm)}</TableCell>
                  <TableCell>{statusLabel(channel.status)}</TableCell>
                  <TableCell>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      aria-label={`LOS dla ${channel.channel_key}`}
                      className="max-lg:min-h-11"
                      onClick={() => handleLos(channel.channel_key)}
                    >
                      LOS
                    </Button>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Źródła danych</h3>
        {station.sources.length === 0 ? (
          <p className="text-sm text-muted-foreground">Brak źródeł.</p>
        ) : (
          <ul className="flex flex-col gap-2">
            {station.sources.map((source, index) => {
              const rawSourceUrl = source.source_url?.trim()
              const sourceUrl = safeExternalUrl(source.source_url)

              return (
                <li
                  key={`${source.source_type}-${source.source_record_id ?? index}`}
                  className="rounded-lg border border-border p-2 text-sm"
                >
                  <p className="font-medium">{source.source_type}</p>
                  <p className="text-xs text-muted-foreground">
                    {[source.source_dataset, source.source_file]
                      .filter(Boolean)
                      .join(' · ') || EMPTY_VALUE}
                  </p>
                  {source.source_record_id ? (
                    <p className="text-xs text-muted-foreground">
                      Rekord: {source.source_record_id}
                    </p>
                  ) : null}
                  <p className="text-xs text-muted-foreground">
                    Licencja: {source.source_license ?? EMPTY_VALUE} · Pobrano:{' '}
                    {formatDateTime(source.retrieved_at)}
                  </p>
                  {sourceUrl ? (
                    <a
                      href={sourceUrl}
                      target="_blank"
                      rel="noreferrer"
                      className="text-xs text-primary underline-offset-4 hover:underline"
                    >
                      {source.source_url}
                    </a>
                  ) : rawSourceUrl ? (
                    <span className="text-xs text-muted-foreground">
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
    </div>
  )
}
