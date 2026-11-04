import { MapPin, Radio } from 'lucide-react'
import {
  useEffect,
  useMemo,
  useState,
  type ChangeEvent,
  type FormEvent,
  type ReactNode,
} from 'react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  useStationDetail,
  useStationList,
} from '@/features/stations/useStations'
import { ApiError } from '@/lib/api'
import { formatFrequencyHz } from '@/lib/format'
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

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-not-allowed disabled:opacity-50 dark:bg-input/30 max-lg:min-h-11'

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
  )} · ${channel.channel_role}`
}

function formatPoint(point: GeoPoint): string {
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

function Field({
  id,
  label,
  error,
  children,
}: {
  id: string
  label: string
  error?: string
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-1">
      <Label htmlFor={id}>{label}</Label>
      {children}
      {error ? (
        <p
          id={`${id}-error`}
          role="alert"
          className="text-xs text-destructive"
        >
          {error}
        </p>
      ) : null}
    </div>
  )
}

function NumberField({
  id,
  label,
  value,
  error,
  min,
  step,
  onChange,
}: {
  id: string
  label: string
  value: string
  error?: string
  min?: number
  step?: number
  onChange: (value: string) => void
}) {
  return (
    <Field id={id} label={label} error={error}>
      <Input
        id={id}
        type="number"
        inputMode="decimal"
        value={value}
        min={min}
        step={step}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? `${id}-error` : undefined}
        onChange={(event) => onChange(event.target.value)}
        className="max-lg:min-h-11"
      />
    </Field>
  )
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
  const [debouncedQuery, setDebouncedQuery] = useState('')

  useEffect(() => {
    if (search === debouncedQuery) {
      return
    }

    const timer = setTimeout(() => {
      setDebouncedQuery(search)
    }, SEARCH_DEBOUNCE_MS)

    return () => clearTimeout(timer)
  }, [debouncedQuery, search])

  const trimmedQuery = debouncedQuery.trim()

  const {
    data: station,
    isPending: stationPending,
    isError: stationError,
  } = useStationDetail(losStationId, asOf)

  // `isLoading` (pending AND fetching) stays false while the search is
  // disabled; `isPending` alone would show a false "searching" state.
  const {
    data: searchResults,
    isLoading: searchLoading,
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

  if (
    previousTarget.lat !== targetLat ||
    previousTarget.lon !== targetLon
  ) {
    setPreviousTarget({ lat: targetLat, lon: targetLon })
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

  function updateValues(next: Partial<LosFormValues>) {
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

  function handleChannelChange(event: ChangeEvent<HTMLSelectElement>) {
    const channelKey = event.target.value
    setLosChannelKey(channelKey || null)
    updateValues({ channelKey })
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    const result = validateLosForm(formValues)
    setErrors(result.errors)

    if (!result.params) {
      return
    }

    setParams(result.params)
  }

  const notFound = error instanceof ApiError && error.status === 404

  return (
    <div className="flex flex-col gap-3">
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
        className="flex flex-col gap-3"
        onSubmit={handleSubmit}
        noValidate
      >
        {losStationId ? (
          <div className="flex flex-col gap-2 rounded-lg border border-border p-2">
            <div className="flex items-start justify-between gap-2">
              <div className="min-w-0">
                <p className="truncate text-sm font-semibold">
                  {station ? stationName(station) : 'Ładowanie stacji…'}
                </p>
                {station?.location_name ? (
                  <p className="truncate text-xs text-muted-foreground">
                    {station.location_name}
                  </p>
                ) : null}
              </div>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                className="max-lg:min-h-11"
                onClick={handleClearStation}
              >
                Zmień stację
              </Button>
            </div>
            {stationError ? (
              <p role="alert" className="text-sm text-destructive">
                Nie udało się pobrać stacji.
              </p>
            ) : null}
          </div>
        ) : (
          <div className="flex flex-col gap-2">
            <Field id="los-search" label="Stacja" error={errors.stationId}>
              <Input
                id="los-search"
                type="search"
                aria-label="Szukaj stacji"
                placeholder="Szukaj po nazwie, sygnale lub id"
                value={search}
                onChange={(event) => setSearch(event.target.value)}
                className="max-lg:min-h-11"
              />
            </Field>

            {searchLoading && trimmedQuery.length > 0 ? (
              <p role="status" className="text-sm text-muted-foreground">
                Szukanie stacji…
              </p>
            ) : null}

            {trimmedQuery && searchResults ? (
              <ul className="flex flex-col gap-1">
                {searchResults.items.map((item) => (
                  <li key={item.id}>
                    <button
                      type="button"
                      data-testid="los-station-option"
                      onClick={() => handleSelectStation(item.id)}
                      className="flex w-full flex-col gap-0.5 rounded-md border border-transparent px-2 py-1 text-left transition-colors hover:bg-muted/60 focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 max-lg:min-h-11"
                    >
                      <span className="truncate text-sm font-medium">
                        {item.station_name ?? item.callsign ?? item.id}
                      </span>
                      <span className="truncate text-xs text-muted-foreground">
                        {item.location_name ?? item.id}
                      </span>
                    </button>
                  </li>
                ))}
              </ul>
            ) : null}

            {trimmedQuery &&
            !searchLoading &&
            searchResults?.items.length === 0 ? (
              <p role="status" className="text-sm text-muted-foreground">
                Brak stacji.
              </p>
            ) : null}
          </div>
        )}

        <Field id="los-channel" label="Kanał" error={errors.channelKey}>
          <select
            id="los-channel"
            aria-label="Kanał"
            value={formValues.channelKey}
            disabled={!losStationId}
            onChange={handleChannelChange}
            className={SELECT_CLASS}
          >
            <option value="">
              {losStationId ? 'Wybierz kanał' : 'Najpierw wybierz stację'}
            </option>
            {eligibleChannels.map((channel) => (
              <option key={channel.channel_key} value={channel.channel_key}>
                {channelLabel(channel)}
              </option>
            ))}
          </select>
        </Field>

        {losStationId &&
        !stationPending &&
        !stationError &&
        eligibleChannels.length === 0 ? (
          <p className="text-sm text-muted-foreground">
            Brak kanałów TX/LINK/BROADCAST.
          </p>
        ) : null}

        <div className="flex flex-col gap-2 rounded-lg border border-border p-2">
          <p className="text-xs tracking-wide text-muted-foreground uppercase">
            Punkt docelowy
          </p>
          <p className="font-mono text-xs">{formatPoint(formValues.target)}</p>
          {errors.target ? (
            <p role="alert" className="text-xs text-destructive">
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
            type="button"
            variant="outline"
            className="w-fit max-lg:min-h-11"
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

        <fieldset className="flex flex-col gap-2 rounded-lg border border-border p-2">
          <legend className="px-1 text-xs text-muted-foreground">
            Odbiornik
          </legend>
          <div className="grid grid-cols-3 gap-2">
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

        <Button type="submit" className="w-fit max-lg:min-h-11">
          <Radio aria-hidden="true" />
          Oblicz LOS
        </Button>
      </form>

      {params === null ? (
        <p role="status" className="text-sm text-muted-foreground">
          Wybierz stację, kanał i punkt docelowy.
        </p>
      ) : null}

      {isLoading ? (
        <p role="status" className="text-sm text-muted-foreground">
          Obliczanie LOS…
        </p>
      ) : null}

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          {notFound ? (
            <p>Nie znaleziono stacji lub kanału.</p>
          ) : (
            <>
              <p>Nie udało się obliczyć LOS.</p>
              {error instanceof ApiError ? <p>{error.message}</p> : null}
            </>
          )}
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {data ? <LosResult result={data} /> : null}
    </div>
  )
}
