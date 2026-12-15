import { MapPin, Radio } from 'lucide-react'
import {
  useEffect,
  useMemo,
  useState,
  type FormEvent,
} from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  useStationDetail,
  useStationList,
} from '@/features/stations/useStations'
import { ApiError } from '@/lib/api'
import { formatFrequencyHz } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import { useUiStore } from '@/stores/ui'
import type {
  ChannelSummary,
  GeoPoint,
  LosParams,
  StationDetail,
} from '@/types/api'

import { LosResult } from './LosResult'
import { useLos } from './useLos'

/** Channel roles that can carry a station-to-point path. */
export const LOS_CHANNEL_ROLES = ['TX', 'LINK', 'BROADCAST'] as const

const SEARCH_DEBOUNCE_MS = 250
const SEARCH_LIMIT = 10

/** LOS form state; numeric values are the raw controlled-input strings. */
export interface LosFormValues {
  stationId: string
  channelKey: string
  target: GeoPoint
  targetHeightM: string
  sensitivityDbm: string
  gainDbi: string
  lossDb: string
}

export type LosFormErrors = Partial<Record<keyof LosFormValues, string>>

/** Initial values, anchored on the picked target or the live map centre. */
export function initialLosFormValues(
  target: GeoPoint,
  stationId = '',
  channelKey = '',
): LosFormValues {
  return {
    stationId,
    channelKey,
    target,
    targetHeightM: '2',
    sensitivityDbm: '-100',
    gainDbi: '0',
    lossDb: '0',
  }
}

/**
 * Parse a controlled numeric input. An empty string means "not provided";
 * an unparsable value is returned as `NaN` so validation can flag it.
 */
function parseNumber(raw: string): number | undefined {
  const trimmed = raw.trim()

  if (!trimmed) {
    return undefined
  }

  return Number(trimmed.replace(',', '.'))
}

/**
 * Validate the LOS form and build the request params.
 *
 * Returns `params: null` whenever any field is invalid, so an invalid submit
 * never reaches the API.
 */
export function validateLosForm(values: LosFormValues): {
  errors: LosFormErrors
  params: LosParams | null
} {
  const errors: LosFormErrors = {}

  if (!values.stationId) {
    errors.stationId = 'Wybierz stację.'
  }

  if (!values.channelKey) {
    errors.channelKey = 'Wybierz kanał.'
  }

  const { lat, lon } = values.target
  if (
    !Number.isFinite(lat) ||
    !Number.isFinite(lon) ||
    lat < -90 ||
    lat > 90 ||
    lon < -180 ||
    lon > 180
  ) {
    errors.target = 'Wskaż punkt docelowy na mapie.'
  }

  const targetHeight = parseNumber(values.targetHeightM)
  if (
    targetHeight === undefined ||
    !Number.isFinite(targetHeight) ||
    targetHeight < 0
  ) {
    errors.targetHeightM =
      'Wysokość docelowa musi być liczbą nieujemną.'
  }

  const sensitivity = parseNumber(values.sensitivityDbm)
  if (sensitivity !== undefined && !Number.isFinite(sensitivity)) {
    errors.sensitivityDbm = 'Podaj poprawną liczbę.'
  }

  const gain = parseNumber(values.gainDbi)
  if (gain !== undefined && !Number.isFinite(gain)) {
    errors.gainDbi = 'Podaj poprawną liczbę.'
  }

  const loss = parseNumber(values.lossDb)
  if (loss !== undefined && !Number.isFinite(loss)) {
    errors.lossDb = 'Podaj poprawną liczbę.'
  }

  if (Object.keys(errors).length > 0) {
    return { errors, params: null }
  }

  const params: LosParams = {
    station_id: values.stationId,
    channel_key: values.channelKey,
    lat,
    lon,
    target_height_m: targetHeight!,
  }

  if (sensitivity !== undefined) {
    params.sensitivity_dbm = sensitivity
  }
  if (gain !== undefined) {
    params.gain_dbi = gain
  }
  if (loss !== undefined) {
    params.loss_db = loss
  }

  return { errors, params }
}

function stationName(station: StationDetail): string {
  return station.station_name ?? station.callsign ?? station.id
}

function channelLabel(channel: ChannelSummary): string {
  return `${channel.channel_key} · ${formatFrequencyHz(
    channel.freq_tx_hz,
  )} · ${labelOf('channelRole', channel.channel_role)}`
}

function formatPoint(point: GeoPoint): string {
  if (!Number.isFinite(point.lat) || !Number.isFinite(point.lon)) {
    return '—'
  }

  return `${point.lat.toFixed(4)}, ${point.lon.toFixed(4)}`
}

function isEligibleChannel(channel: ChannelSummary): boolean {
  return (LOS_CHANNEL_ROLES as readonly string[]).includes(
    channel.channel_role,
  )
}

/**
 * Pick the channel shown in the form. A non-empty list validates the current
 * and store keys as before; while a detail refetch temporarily empties the
 * list, keep the existing selection instead of collapsing the select to an
 * empty value.
 */
export function resolveChannelKey(
  channelKeys: readonly string[],
  currentKey: string,
  storeKey: string | null | undefined,
): string {
  if (channelKeys.length === 0) {
    return currentKey || storeKey || ''
  }

  if (currentKey && channelKeys.includes(currentKey)) {
    return currentKey
  }

  if (storeKey && channelKeys.includes(storeKey)) {
    return storeKey
  }

  return channelKeys[0] ?? ''
}

function NumberField({
  id,
  label,
  value,
  error,
  min,
  max,
  step,
  onChange,
}: {
  id: string
  label: string
  value: string
  error?: string
  min?: number
  max?: number
  step?: number
  onChange: (value: string) => void
}) {
  return (
    <Field id={id} label={label} error={error} className="min-w-0">
      {(controlProps) => (
        <Input
          {...controlProps}
          type="number"
          inputMode="decimal"
          value={value}
          min={min}
          max={max}
          step={step}
          onChange={(event) => onChange(event.target.value)}
        />
      )}
    </Field>
  )
}

function focusFirstInvalid(
  errors: LosFormErrors,
  stationSelected: boolean,
) {
  const order: Array<[keyof LosFormValues, string]> = [
    [
      'stationId',
      stationSelected ? 'los-station-change' : 'los-search',
    ],
    ['channelKey', 'los-channel'],
    ['target', 'los-target-lat'],
    ['targetHeightM', 'los-target-height'],
    ['sensitivityDbm', 'los-sensitivity'],
    ['gainDbi', 'los-gain'],
    ['lossDb', 'los-loss'],
  ]

  for (const [key, id] of order) {
    if (errors[key]) {
      const field = document.getElementById(id)
      if (field instanceof HTMLElement) {
        field.focus()
      }
      return
    }
  }
}

/**
 * The LOS tab: pick a station and channel (or search for one), choose a target
 * point on the map, and calculate the geometric path.
 *
 * The target follows `losTarget` once a point is picked, otherwise it follows
 * the live map centre. Any input change clears the previous result and its map
 * overlay so the displayed answer always matches the form.
 */
export function LosPanel() {
  const losStationId = useUiStore((state) => state.losStationId)
  const losChannelKey = useUiStore((state) => state.losChannelKey)
  const losTarget = useUiStore((state) => state.losTarget)
  const mapTool = useUiStore((state) => state.mapTool)
  const asOf = useUiStore((state) => state.asOf)
  const mapView = useUiStore((state) => state.mapView)
  const setLosStationId = useUiStore((state) => state.setLosStationId)
  const setLosChannelKey = useUiStore((state) => state.setLosChannelKey)
  const setLosLine = useUiStore((state) => state.setLosLine)
  const setMapTool = useUiStore((state) => state.setMapTool)

  const [values, setValues] = useState<LosFormValues>(() =>
    initialLosFormValues(
      losTarget ?? { lat: mapView.lat, lon: mapView.lon },
      losStationId ?? '',
      losChannelKey ?? '',
    ),
  )
  const [errors, setErrors] = useState<LosFormErrors>({})
  const [params, setParams] = useState<LosParams | null>(null)
  const [search, setSearch] = useState('')
  const debouncedQuery = useDebouncedValue(search, SEARCH_DEBOUNCE_MS)
  const trimmedQuery = debouncedQuery.trim()

  const {
    data: station,
    isPending: stationPending,
    isError: stationError,
    refetch: refetchStation,
  } = useStationDetail(losStationId, asOf)

  // `isLoading` (pending AND fetching) stays false while the search is
  // disabled; `isPending` alone would show a false "searching" state.
  const {
    data: searchResults,
    isLoading: searchLoading,
    isError: searchError,
    error: searchErrorObj,
    refetch: refetchSearch,
  } = useStationList(
    { q: trimmedQuery || undefined, limit: SEARCH_LIMIT },
    { enabled: !losStationId && trimmedQuery.length > 0 },
  )

  const eligibleChannels = useMemo(
    () => (station?.channels ?? []).filter(isEligibleChannel),
    [station],
  )

  const queryParams = useMemo<LosParams | null>(
    () =>
      params
        ? { ...params, as_of: asOf ?? undefined }
        : null,
    [asOf, params],
  )

  // Disabled queries report `isPending` but are not fetching; only show the
  // loading state for a real in-flight request.
  const { data, isLoading, isError, error, refetch } =
    useLos(queryParams)

  // Mirror externally selected station/channel values into the form while
  // rendering, so the controls never show a stale selection for one frame.
  const [previousLosStationId, setPreviousLosStationId] =
    useState(losStationId)

  if (previousLosStationId !== losStationId) {
    setPreviousLosStationId(losStationId)

    const stationId = losStationId ?? ''
    setValues((previous) =>
      previous.stationId === stationId
        ? previous
        : { ...previous, stationId },
    )
    setParams(null)
  }

  const [previousLosChannelKey, setPreviousLosChannelKey] =
    useState(losChannelKey)

  if (previousLosChannelKey !== losChannelKey) {
    setPreviousLosChannelKey(losChannelKey)

    const channelKey = losChannelKey ?? ''
    setValues((previous) =>
      previous.channelKey === channelKey
        ? previous
        : { ...previous, channelKey },
    )
    setParams(null)
  }

  // Follow the picked target, or the live map centre until one is picked.
  const targetLat = losTarget?.lat ?? mapView.lat
  const targetLon = losTarget?.lon ?? mapView.lon
  const [previousTarget, setPreviousTarget] = useState({
    lat: targetLat,
    lon: targetLon,
  })
  const [targetLatText, setTargetLatText] = useState(String(targetLat))
  const [targetLonText, setTargetLonText] = useState(String(targetLon))

  if (
    previousTarget.lat !== targetLat ||
    previousTarget.lon !== targetLon
  ) {
    setPreviousTarget({ lat: targetLat, lon: targetLon })
    setTargetLatText(String(targetLat))
    setTargetLonText(String(targetLon))
    setValues((previous) =>
      previous.target.lat === targetLat &&
      previous.target.lon === targetLon
        ? previous
        : { ...previous, target: { lat: targetLat, lon: targetLon } },
    )
    setParams(null)
  }

  // Preselect the first usable channel once the station detail arrives. The
  // derived value is used for rendering and submission, and the effect only
  // publishes it to the shared store.
  const channelKeys = eligibleChannels.map((channel) => channel.channel_key)
  const fallbackChannelKey = resolveChannelKey(
    channelKeys,
    values.channelKey,
    losChannelKey,
  )

  const formValues: LosFormValues =
    fallbackChannelKey === values.channelKey
      ? values
      : { ...values, channelKey: fallbackChannelKey }

  useEffect(() => {
    if (!losStationId || !fallbackChannelKey) {
      return
    }

    if (losChannelKey === fallbackChannelKey) {
      return
    }

    setLosChannelKey(fallbackChannelKey)
  }, [fallbackChannelKey, losChannelKey, losStationId, setLosChannelKey])

  // Publish the successful result as the map overlay.
  useEffect(() => {
    if (!queryParams || !data || !station?.location) {
      setLosLine(null)
      return
    }

    setLosLine({
      from: station.location,
      to: { lat: queryParams.lat, lon: queryParams.lon },
      clear: data.los_clear,
    })
  }, [data, queryParams, setLosLine, station?.location])

  function clearFieldErrors(next: Partial<LosFormValues>) {
    setErrors((previous) => {
      const remaining = { ...previous }

      for (const key of Object.keys(next) as Array<keyof LosFormValues>) {
        delete remaining[key]
      }

      return remaining
    })
  }

  function updateValues(next: Partial<LosFormValues>) {
    clearFieldErrors(next)
    setValues((previous) => ({ ...previous, ...next }))
    setParams(null)
  }

  function handleSelectStation(stationId: string) {
    setLosStationId(stationId)
    setLosChannelKey(null)
    setValues((previous) => ({
      ...previous,
      stationId,
      channelKey: '',
    }))
    setErrors({})
    setParams(null)
  }

  function handleClearStation() {
    setLosStationId(null)
    setLosChannelKey(null)
    setValues((previous) => ({
      ...previous,
      stationId: '',
      channelKey: '',
    }))
    setErrors({})
    setParams(null)
  }

  function handleChannelChange(channelKey: string) {
    setLosChannelKey(channelKey || null)
    updateValues({ channelKey })
  }

  function parseCoordinate(raw: string): number {
    const trimmed = raw.trim()
    if (!trimmed) {
      return Number.NaN
    }

    return Number(trimmed.replace(',', '.'))
  }

  function updateTargetCoordinates(
    nextLatText: string,
    nextLonText: string,
  ) {
    setTargetLatText(nextLatText)
    setTargetLonText(nextLonText)
    updateValues({
      target: {
        lat: parseCoordinate(nextLatText),
        lon: parseCoordinate(nextLonText),
      },
    })
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    const result = validateLosForm(formValues)
    setErrors(result.errors)

    if (!result.params) {
      focusFirstInvalid(result.errors, Boolean(losStationId))
      return
    }

    setParams(result.params)
  }

  const notFound = error instanceof ApiError && error.status === 404

  return (
    <div className="flex min-w-0 flex-col gap-3">
      <header>
        <h2 className="flex items-center gap-1.5 text-sm font-semibold">
          <Radio aria-hidden="true" className="size-4" />
          LOS stacja–punkt
        </h2>
        <p className="mt-1 text-xs text-muted-foreground">
          Zasięg geometryczny bez terenu i DEM.
        </p>
      </header>

      <form
        className="flex min-w-0 flex-col gap-3"
        onSubmit={handleSubmit}
        noValidate
      >
        {losStationId ? (
          <div className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-2">
            <div className="flex min-w-0 items-start justify-between gap-2">
              <div className="min-w-0">
                {stationPending ? (
                  <LoadingState variant="inline" />
                ) : (
                  <p className="truncate text-sm font-semibold">
                    {station ? stationName(station) : 'Ładowanie stacji…'}
                  </p>
                )}
                {station?.location_name ? (
                  <p className="truncate text-xs text-muted-foreground">
                    {station.location_name}
                  </p>
                ) : null}
              </div>
              <Button
                id="los-station-change"
                type="button"
                variant="ghost"
                size="sm"
                onClick={handleClearStation}
              >
                Zmień stację
              </Button>
            </div>
            {stationError ? (
              <ErrorState
                message="Nie udało się pobrać stacji."
                onRetry={() => void refetchStation()}
              />
            ) : null}
          </div>
        ) : (
          <div className="flex min-w-0 flex-col gap-2">
            <Field
              id="los-search"
              label="Stacja"
              error={errors.stationId}
              className="min-w-0"
            >
              {(controlProps) => (
                <Input
                  {...controlProps}
                  type="search"
                  aria-label="Szukaj stacji"
                  placeholder="Szukaj po nazwie, sygnale lub id"
                  value={search}
                  onChange={(event) => setSearch(event.target.value)}
                />
              )}
            </Field>

            {trimmedQuery.length > 0 ? (
              <QueryState
                isPending={searchLoading}
                isError={searchError}
                error={searchErrorObj}
                onRetry={() => void refetchSearch()}
                errorFallback="Nie udało się wyszukać stacji."
                loading={<LoadingState variant="inline" />}
                isEmpty={
                  !searchLoading &&
                  !searchError &&
                  searchResults?.items.length === 0
                }
                empty={<EmptyState title="Brak stacji." />}
              >
                {searchResults && searchResults.items.length > 0 ? (
                  <ul className="flex min-w-0 flex-col gap-1">
                    {searchResults.items.map((item) => (
                      <li key={item.id} className="min-w-0">
                        <button
                          type="button"
                          data-testid="los-station-option"
                          onClick={() => handleSelectStation(item.id)}
                          className="pointer-coarse:min-h-11 flex w-full min-w-0 flex-col gap-0.5 rounded-md border border-transparent px-2 py-1 text-left transition-colors hover:bg-muted/60 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50"
                        >
                          <span className="truncate text-sm font-medium">
                            {item.station_name ??
                              item.callsign ??
                              item.id}
                          </span>
                          <span className="truncate text-xs text-muted-foreground">
                            {item.location_name ?? item.id}
                          </span>
                        </button>
                      </li>
                    ))}
                  </ul>
                ) : null}
              </QueryState>
            ) : null}
          </div>
        )}

        <Field
          id="los-channel"
          label="Kanał"
          error={errors.channelKey}
          className="min-w-0"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={formValues.channelKey}
              onValueChange={handleChannelChange}
              disabled={!losStationId}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Kanał"
                className="w-full min-w-0"
              >
                <SelectValue
                  placeholder={
                    losStationId
                      ? 'Wybierz kanał'
                      : 'Najpierw wybierz stację'
                  }
                />
              </SelectTrigger>
              <SelectContent>
                {eligibleChannels.map((channel) => (
                  <SelectItem
                    key={channel.channel_key}
                    value={channel.channel_key}
                  >
                    {channelLabel(channel)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        {losStationId &&
        !stationPending &&
        !stationError &&
        eligibleChannels.length === 0 ? (
          <EmptyState title="Brak kanałów TX/LINK/BROADCAST." />
        ) : null}

        <div className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-2">
          <p className="text-xs tracking-wide text-muted-foreground uppercase">
            Punkt docelowy
          </p>
          <p className="font-mono text-xs break-all">
            {formatPoint(formValues.target)}
          </p>
          <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-2">
            <Field
              id="los-target-lat"
              label="Szerokość docelowa"
              hint="Możesz też wskazać punkt na mapie."
              className="min-w-0"
            >
              {(controlProps) => (
                <Input
                  {...controlProps}
                  type="number"
                  inputMode="decimal"
                  min={-90}
                  max={90}
                  step={0.000001}
                  value={targetLatText}
                  aria-invalid={errors.target ? true : undefined}
                  aria-describedby={
                    errors.target
                      ? 'los-target-error'
                      : controlProps['aria-describedby']
                  }
                  onChange={(event) =>
                    updateTargetCoordinates(
                      event.target.value,
                      targetLonText,
                    )
                  }
                />
              )}
            </Field>
            <Field
              id="los-target-lon"
              label="Długość docelowa"
              className="min-w-0"
            >
              {(controlProps) => (
                <Input
                  {...controlProps}
                  type="number"
                  inputMode="decimal"
                  min={-180}
                  max={180}
                  step={0.000001}
                  value={targetLonText}
                  aria-invalid={errors.target ? true : undefined}
                  aria-describedby={
                    errors.target
                      ? 'los-target-error'
                      : controlProps['aria-describedby']
                  }
                  onChange={(event) =>
                    updateTargetCoordinates(
                      targetLatText,
                      event.target.value,
                    )
                  }
                />
              )}
            </Field>
          </div>
          {errors.target ? (
            <p id="los-target-error" role="alert" className="text-xs text-destructive">
              {errors.target}
            </p>
          ) : null}

          <NumberField
            id="los-target-height"
            label="Wysokość docelowa (m)"
            value={formValues.targetHeightM}
            error={errors.targetHeightM}
            min={0}
            step={0.1}
            onChange={(targetHeightM) => updateValues({ targetHeightM })}
          />

          <Button
            id="los-target-pick"
            type="button"
            variant="outline"
            className="w-fit"
            onClick={() => setMapTool('los')}
          >
            <MapPin aria-hidden="true" />
            Wskaż na mapie
          </Button>

          {mapTool === 'los' ? (
            <p role="status" className="text-xs text-muted-foreground">
              Kliknij punkt docelowy na mapie.
            </p>
          ) : null}
        </div>

        <fieldset className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-2">
          <legend className="px-1 text-xs text-muted-foreground">
            Odbiornik
          </legend>
          <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-3">
            <NumberField
              id="los-sensitivity"
              label="Czułość (dBm)"
              value={formValues.sensitivityDbm}
              error={errors.sensitivityDbm}
              step={1}
              onChange={(sensitivityDbm) =>
                updateValues({ sensitivityDbm })
              }
            />
            <NumberField
              id="los-gain"
              label="Zysk (dBi)"
              value={formValues.gainDbi}
              error={errors.gainDbi}
              step={0.1}
              onChange={(gainDbi) => updateValues({ gainDbi })}
            />
            <NumberField
              id="los-loss"
              label="Straty (dB)"
              value={formValues.lossDb}
              error={errors.lossDb}
              step={0.1}
              onChange={(lossDb) => updateValues({ lossDb })}
            />
          </div>
        </fieldset>

        <Button type="submit" className="w-fit">
          <Radio aria-hidden="true" />
          Oblicz LOS
        </Button>
      </form>

      {params === null ? (
        <EmptyState title="Wybierz stację, kanał i punkt docelowy." />
      ) : (
        <QueryState
          isPending={isLoading}
          isError={isError && !notFound}
          error={error}
          onRetry={() => void refetch()}
          errorFallback="Nie udało się obliczyć LOS."
          loading={<LoadingState variant="detail" />}
          isEmpty={isError && notFound}
          empty={
            <ErrorState
              message="Nie znaleziono stacji lub kanału."
              onRetry={() => void refetch()}
            />
          }
        >
          {data ? <LosResult result={data} /> : null}
        </QueryState>
      )}
    </div>
  )
}
