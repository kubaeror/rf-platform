import { useState, type ReactNode } from 'react'
import { useParams, useSearchParams } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { mapHref } from '@/features/map/mapLinks'
import {
  formatNearbyDistance,
  formatNearbyRadius,
  nearbyKindLabel,
} from '@/features/stations/nearby'
import { formatStationCoordinates } from '@/features/stations/stationLinks'
import { useNearby, useStationDetail } from '@/features/stations/useStations'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatDateTime,
  formatDbm,
  formatFrequencyHz,
  formatKm,
  safeExternalUrl,
} from '@/lib/format'
import {
  UNKNOWN_LABEL,
  isKnownLabel,
  labelOf,
  type LabelGroup,
} from '@/lib/labels'
import type {
  ChannelSummary,
  NearbyGroup,
  NearbyResponse,
  SourceSummary,
  StationDetail,
} from '@/types/api'

import { PrintControls } from './PrintControls'

function stationName(station: StationDetail): string {
  return station.station_name ?? station.callsign ?? station.id
}

/**
 * Resolve a source identifier (`source_type` from `sourceType`, nearby group
 * source keys from `freshnessSource`) through the shared Polish label maps,
 * case-insensitively for lowercase keys.
 */
function sourceLabel(
  value: string,
  groups: readonly LabelGroup[] = ['sourceType', 'freshnessSource'],
): string {
  const trimmed = value.trim()
  const upper = trimmed.toUpperCase()

  for (const group of groups) {
    if (isKnownLabel(group, trimmed)) {
      return labelOf(group, trimmed)
    }
    if (isKnownLabel(group, upper)) {
      return labelOf(group, upper)
    }
  }

  return UNKNOWN_LABEL
}

/**
 * Primary Polish label for a source identifier; only an unknown code keeps the
 * raw identifier as muted secondary text.
 */
function SourceLabel({
  value,
  groups,
}: {
  value: string
  groups?: readonly LabelGroup[]
}) {
  const raw = value.trim()
  if (!raw) {
    return <>{EMPTY_VALUE}</>
  }

  const label = sourceLabel(raw, groups)
  return (
    <span className="inline-flex min-w-0 flex-wrap items-baseline gap-1">
      <span>{label}</span>
      {label === UNKNOWN_LABEL ? (
        <code className="min-w-0 font-mono text-[10px] break-all text-muted-foreground">
          {raw}
        </code>
      ) : null}
    </span>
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

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

function StationsTableSection({ channels }: { channels: ChannelSummary[] }) {
  return (
    <section aria-labelledby="station-report-channels">
      <h3
        id="station-report-channels"
        className="text-base font-semibold break-words"
      >
        Kanały
      </h3>
      {channels.length === 0 ? (
        <p className="text-sm text-muted-foreground">Brak kanałów.</p>
      ) : (
        <div
          role="region"
          aria-label="Kanały stacji — obszar przewijania tabeli"
          tabIndex={0}
          className="rf-report-table-wrapper mt-2 min-w-0 max-w-full overflow-x-auto rounded-lg border border-border"
        >
          <table className="rf-report-table w-full min-w-[40rem] border-collapse text-left text-sm">
            <caption className="sr-only">Kanały stacji</caption>
            <thead>
              <tr className="border-b border-border bg-muted/40">
                <th scope="col" className="px-2 py-1.5 font-medium">
                  Kanał
                </th>
                <th scope="col" className="px-2 py-1.5 font-medium">
                  Częstotliwość
                </th>
                <th scope="col" className="px-2 py-1.5 font-medium">
                  Rola
                </th>
                <th scope="col" className="px-2 py-1.5 font-medium">
                  Modulacja
                </th>
                <th
                  scope="col"
                  className="px-2 py-1.5 text-right font-medium"
                >
                  EIRP
                </th>
                <th scope="col" className="px-2 py-1.5 font-medium">
                  Status
                </th>
              </tr>
            </thead>
            <tbody>
              {channels.map((channel) => (
                <tr
                  key={channel.channel_key}
                  className="border-b border-border/60 align-top last:border-b-0"
                >
                  <td className="px-2 py-1.5">
                    <span className="font-mono text-xs break-all">
                      {channel.channel_key}
                    </span>
                    {channel.emission_code ? (
                      <span className="block text-xs break-words text-muted-foreground">
                        {channel.emission_code}
                      </span>
                    ) : null}
                  </td>
                  <td className="px-2 py-1.5 break-words">
                    {channelFrequency(channel)}
                  </td>
                  <td className="px-2 py-1.5 break-words">
                    {labelOf('channelRole', channel.channel_role)}
                  </td>
                  <td className="px-2 py-1.5 break-words">
                    {labelOf('modulation', channel.modulation)}
                  </td>
                  <td className="px-2 py-1.5 text-right">
                    {formatDbm(channel.eirp_dbm)}
                  </td>
                  <td className="px-2 py-1.5 break-words">
                    {labelOf('channelStatus', channel.status)}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}
    </section>
  )
}

function NearbyReportGroup({ group }: { group: NearbyGroup }) {
  return (
    <div
      data-testid={`nearby-group-${group.source}`}
      className="rf-print-break-avoid flex min-w-0 flex-col gap-1 rounded-lg border border-border p-2"
    >
      <h4 className="text-sm font-semibold break-words">
        {nearbyKindLabel(group.kind)}
      </h4>
      <p className="text-xs break-words text-muted-foreground">
        <SourceLabel
          value={group.source}
          groups={['freshnessSource', 'sourceType']}
        />
      </p>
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
                {formatNearbyDistance(item.distance_m)}
              </p>
              <p className="text-xs break-words text-muted-foreground">
                Licencja: {license} · {attribution}
              </p>
              {item.precision === 'estimated' ? (
                <p className="text-xs text-muted-foreground">
                  Pozycja szacowana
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
                  className="max-w-full text-xs break-all text-primary underline-offset-4 hover:underline"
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

function NearbyReportSection({
  asOf,
  data,
  isPending,
  isError,
  onRetry,
}: {
  asOf: string | null
  data: NearbyResponse | undefined
  isPending: boolean
  isError: boolean
  onRetry: () => void | Promise<unknown>
}) {
  return (
    <section aria-labelledby="station-report-nearby">
      <h3
        id="station-report-nearby"
        className="text-base font-semibold break-words"
      >
        W pobliżu
      </h3>
      {asOf ? (
        <p className="mt-1 text-sm break-words text-muted-foreground">
          Dane „W pobliżu” są dostępne tylko dla danych bieżących — w migawce
          historycznej nie są wyświetlane.
        </p>
      ) : isPending ? (
        <div className="mt-2">
          <LoadingState variant="default" />
        </div>
      ) : isError ? (
        <div className="mt-2">
          <ErrorState
            message="Nie udało się pobrać danych w pobliżu."
            onRetry={onRetry}
          />
        </div>
      ) : data && data.station_location === null ? (
        <div className="mt-2">
          <EmptyState title="Stacja nie ma współrzędnych" />
        </div>
      ) : data && data.groups.length === 0 ? (
        <div className="mt-2">
          <EmptyState
            title={`Brak danych w promieniu ${formatNearbyRadius(data.radius_m)}`}
          />
        </div>
      ) : data ? (
        <div className="mt-2 flex min-w-0 flex-col gap-2">
          {data.groups.map((group) => (
            <NearbyReportGroup key={group.source} group={group} />
          ))}
        </div>
      ) : null}
    </section>
  )
}

function SourcesSection({ sources }: { sources: SourceSummary[] }) {
  return (
    <section aria-labelledby="station-report-sources">
      <h3
        id="station-report-sources"
        className="text-base font-semibold break-words"
      >
        Źródła danych
      </h3>
      {sources.length === 0 ? (
        <p className="mt-1 text-sm text-muted-foreground">Brak źródeł.</p>
      ) : (
        <ul className="mt-2 flex min-w-0 flex-col gap-2">
          {sources.map((source, index) => {
            const rawSourceUrl = source.source_url?.trim()
            const sourceUrl = safeExternalUrl(source.source_url)

            return (
              <li
                key={`${source.source_type}-${source.source_record_id ?? index}`}
                className="rf-print-break-avoid min-w-0 rounded-lg border border-border p-2 text-sm"
              >
                <p className="flex min-w-0 flex-wrap items-baseline gap-1 font-medium">
                  <SourceLabel value={source.source_type} />
                </p>
                {source.source_dataset || source.source_file ? (
                  <p className="text-xs break-words text-muted-foreground">
                    {source.source_dataset ? (
                      <span>{source.source_dataset}</span>
                    ) : null}
                    {source.source_dataset && source.source_file ? ' · ' : null}
                    {source.source_file ? (
                      <span>{source.source_file}</span>
                    ) : null}
                  </p>
                ) : (
                  <p className="text-xs text-muted-foreground">{EMPTY_VALUE}</p>
                )}
                {source.source_record_id ? (
                  <p className="text-xs break-all text-muted-foreground">
                    Rekord: {source.source_record_id}
                  </p>
                ) : null}
                <p className="text-xs break-words text-muted-foreground">
                  Licencja:{' '}
                  <span>{source.source_license ?? EMPTY_VALUE}</span> · Pobrano:{' '}
                  <span>{formatDateTime(source.retrieved_at)}</span>
                </p>
                {sourceUrl ? (
                  <a
                    href={sourceUrl}
                    target="_blank"
                    rel="noreferrer"
                    className="max-w-full text-xs break-all text-primary underline-offset-4 hover:underline"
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
  )
}

function StationReportBody({
  station,
  asOf,
  nearby,
  nearbyPending,
  nearbyError,
  retryNearby,
}: {
  station: StationDetail
  asOf: string | null
  nearby: NearbyResponse | undefined
  nearbyPending: boolean
  nearbyError: boolean
  retryNearby: () => void | Promise<unknown>
}) {
  return (
    <>
      <header className="flex min-w-0 flex-col gap-1">
        <h2 className="text-xl font-semibold break-words">
          {stationName(station)}
        </h2>
        <p className="flex min-w-0 flex-wrap items-center gap-x-2 gap-y-0.5 text-xs text-muted-foreground">
          {station.callsign ? (
            <span className="font-mono break-all">{station.callsign}</span>
          ) : null}
          <span className="break-words">
            <SourceLabel value={station.source_type} />
          </span>
        </p>
      </header>

      <section aria-labelledby="station-report-data">
        <h3
          id="station-report-data"
          className="text-base font-semibold break-words"
        >
          Dane stacji
        </h3>
        <dl className="mt-2 grid min-w-0 grid-cols-1 gap-x-4 gap-y-2 rounded-lg border border-border p-3 sm:grid-cols-2">
          <Fact label="Status">
            {labelOf('stationStatus', station.status)}
          </Fact>
          <Fact label="Rodzaj">
            {labelOf('stationKind', station.station_kind)}
          </Fact>
          <Fact label="Źródło">
            <SourceLabel value={station.source_type} />
          </Fact>
          <Fact label="Jakość danych">
            {labelOf('dataQuality', station.data_quality)}
          </Fact>
          <Fact label="Operator">
            {station.operator_name ?? EMPTY_VALUE}
          </Fact>
          <Fact label="Pozwolenie">
            <span>{station.permit_number ?? EMPTY_VALUE}</span>
            {station.permit_status ? (
              <span className="block text-xs break-words text-muted-foreground">
                Status pozwolenia: {station.permit_status}
              </span>
            ) : null}
          </Fact>
          <Fact label="Sieć">{station.network_type ?? EMPTY_VALUE}</Fact>
          <Fact label="Precyzja lokalizacji">
            {labelOf('locationPrecision', station.location_precision)}
          </Fact>
          <Fact label="Lokalizacja">
            {station.location ? (
              <>
                {station.location_name ?? EMPTY_VALUE}
                <span className="block font-mono text-xs break-all text-muted-foreground">
                  {formatStationCoordinates(station.location)}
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
      </section>

      <StationsTableSection channels={station.channels} />

      <NearbyReportSection
        asOf={asOf}
        data={nearby}
        isPending={nearbyPending}
        isError={nearbyError}
        onRetry={retryNearby}
      />

      <SourcesSection sources={station.sources} />

      <section
        aria-labelledby="station-report-attribution"
        className="rf-print-break-avoid flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3 text-sm"
      >
        <h3
          id="station-report-attribution"
          className="text-base font-semibold break-words"
        >
          Atrybucja i licencje
        </h3>
        <p
          data-testid="station-report-attribution"
          className="break-words text-muted-foreground"
        >
          Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — dane
          udostępniane na licencji CC BY 4.0, o ile źródło nie wskazuje
          inaczej. Pełne informacje o licencji każdego źródła znajdują się w
          sekcji „Źródła danych”.
        </p>
        <p className="text-xs break-words text-muted-foreground">
          Dane referencyjne — nie do nawigacji.
        </p>
      </section>
    </>
  )
}

export function StationReportPage() {
  const { id } = useParams<{ id: string }>()
  const [searchParams] = useSearchParams()
  const stationId = id ?? null
  const rawAsOf = searchParams.get('as_of')?.trim() ?? ''
  const asOf = rawAsOf || null
  const [generatedAt] = useState(() => new Date().toISOString())

  const {
    data: station,
    isPending,
    isSuccess: stationLoaded,
    isError,
    error,
    refetch,
  } = useStationDetail(stationId, asOf)
  const {
    data: nearby,
    isPending: nearbyPending,
    isError: nearbyError,
    refetch: refetchNearby,
  } = useNearby(stationId, asOf === null && stationLoaded)

  const fallbackTo = mapHref({
    station: stationId ?? '',
    asOf,
    layers: ['stations'],
  })

  const notFound = error instanceof ApiError && error.status === 404

  let content: ReactNode

  if (!stationId) {
    content = <EmptyState title="Stacja nie znaleziona" />
  } else if (isPending) {
    content = <LoadingState variant="detail" />
  } else if (isError || !station) {
    content = notFound ? (
      <EmptyState
        title="Stacja nie znaleziona"
        description={
          asOf
            ? `Stacja nieobecna w dacie ${formatDate(asOf)}.`
            : undefined
        }
      />
    ) : (
      <ErrorState
        message={apiErrorMessage(error, 'Nie udało się pobrać stacji.')}
        onRetry={() => refetch({ throwOnError: true })}
      />
    )
  } else {
    content = (
      <StationReportBody
        station={station}
        asOf={asOf}
        nearby={nearby}
        nearbyPending={nearbyPending}
        nearbyError={nearbyError}
        retryNearby={() => refetchNearby({ throwOnError: true })}
      />
    )
  }

  return (
    <main
      data-testid="station-report-page"
      className="rf-print-page mx-auto flex min-h-dvh w-full max-w-4xl min-w-0 flex-col gap-4 bg-background px-4 py-6 text-foreground sm:px-6"
    >
      <PrintControls fallbackTo={fallbackTo} />

      <header className="flex min-w-0 flex-col gap-1 border-b border-border pb-4">
        <h1 className="text-2xl font-semibold tracking-tight break-words">
          Raport stacji
        </h1>
        <p className="text-xs text-muted-foreground">
          Data wygenerowania:{' '}
          <time data-testid="report-generated-at" dateTime={generatedAt}>
            {formatDateTime(generatedAt)}
          </time>
        </p>
        {asOf ? (
          <p className="text-sm font-medium break-words">
            Migawka historyczna: {formatDate(asOf)}
          </p>
        ) : null}
      </header>

      {content}

      <footer
        data-testid="report-footer"
        className="mt-auto border-t border-border pt-3 text-xs text-muted-foreground"
      >
        <p>Wygenerowano w RF Platform — dane referencyjne</p>
      </footer>
    </main>
  )
}
