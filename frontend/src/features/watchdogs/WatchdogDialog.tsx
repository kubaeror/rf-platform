import { useQuery } from '@tanstack/react-query'
import { useEffect, useRef, useState } from 'react'
import type { FormEvent, RefObject } from 'react'
import { useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { btsOperatorLabel } from '@/features/bts/bts'
import { apiFetch } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import { PUSH_MESSAGES, isPushSupported } from '@/features/push/push'
import { usePushConfig } from '@/features/push/usePush'
import { WATCHDOG_EVENT_GROUPS } from '@/lib/watchdogLabels'
import type {
  GeoPoint,
  SearchResponse,
  SatellitesResponse,
  StationSummary,
  WatchdogChannelType,
  WatchdogCreateInput,
  WatchdogEventType,
  WatchdogSummary,
  WatchdogUpdateInput,
} from '@/types/api'

import {
  DEFAULT_RADIUS_METERS,
  WATCHDOG_EVENT_TYPES,
  useCreateWatchdog,
  useUpdateWatchdog,
} from './useWatchdogs'

export const WATCHDOG_VALIDATION_MESSAGES = {
  nameRequired: 'Nazwa watchdoga jest wymagana.',
  nameTooLong: 'Nazwa watchdoga może mieć najwyżej 100 znaków.',
  targetRequired: 'Adres docelowy jest wymagany.',
  discordInvalid:
    'Podaj poprawny adres webhooka Discord zaczynający się od https://discord.com/api/webhooks/ lub https://discordapp.com/api/webhooks/.',
  telegramInvalid:
    'Podaj numeryczny identyfikator czatu lub nazwę kanału Telegram (np. @kanal).',
  filterRequired:
    'Wybierz co najmniej jeden filtr celu: obszar, TERYT, częstotliwość, stacja lub BTS.',
  areaCoordinatesRequired:
    'Podaj szerokość i długość geograficzną obszaru.',
  latitudeInvalid:
    'Szerokość geograficzna musi być liczbą między -90 a 90.',
  longitudeInvalid:
    'Długość geograficzna musi być liczbą między -180 a 180.',
  radiusInvalid:
    'Promień musi być liczbą całkowitą między 100 a 500000 metrów.',
  terytInvalid: 'Kod TERYT musi mieć od 2 do 7 cyfr.',
  frequencyMinRequired: 'Podaj dolną granicę częstotliwości.',
  frequencyInvalid: 'Częstotliwość musi być liczbą większą od zera.',
  frequencyOrder:
    'Częstotliwość minimalna nie może przekraczać maksymalnej.',
  eventTypeRequired: 'Wybierz co najmniej jeden typ zdarzenia.',
  quietStartRequired: 'Podaj godzinę rozpoczęcia ciszy nocnej.',
  quietEndRequired: 'Podaj godzinę zakończenia ciszy nocnej.',
  quietSame: 'Godzina zakończenia ciszy nocnej musi różnić się od początku.',
  satelliteRequired: 'Wybierz satelitę.',
  satelliteMinElevationInvalid:
    'Minimalna elewacja musi być liczbą całkowitą od 0 do 90°.',
  satelliteNotifyBeforeInvalid:
    'Czas powiadomienia musi być liczbą całkowitą od 0 do 180 minut.',
} as const

export const QUIET_HOURS_TIMEZONE = 'Europe/Warsaw'

/** Convert minutes since local midnight (0..1439) to an HH:MM time input value. */
export function minutesToTime(minutes: number): string {
  if (!Number.isFinite(minutes)) {
    return '00:00'
  }
  const clamped = Math.min(1439, Math.max(0, Math.trunc(minutes)))
  const hours = Math.floor(clamped / 60)
  const mins = clamped % 60
  return `${String(hours).padStart(2, '0')}:${String(mins).padStart(2, '0')}`
}

/** Parse an HTML `type="time"` HH:MM value into minutes since midnight. */
export function timeToMinutes(value: string): number | null {
  const match = /^([01]\d|2[0-3]):([0-5]\d)$/.exec(value.trim())
  if (!match) {
    return null
  }
  return Number(match[1]) * 60 + Number(match[2])
}

/** Local hour (0..23) as the HH:MM label used in the digest selector. */
export function formatDigestHour(hour: number): string {
  return minutesToTime(hour * 60)
}

export function validateDiscordWebhook(raw: string): boolean {
  try {
    const url = new URL(raw.trim())
    if (
      url.protocol !== 'https:' ||
      url.username !== '' ||
      url.password !== '' ||
      url.port !== ''
    ) {
      return false
    }
    if (url.hostname !== 'discord.com' && url.hostname !== 'discordapp.com') {
      return false
    }

    const segments = url.pathname.split('/').slice(1)
    if (
      segments.length !== 4 ||
      segments[0] !== 'api' ||
      segments[1] !== 'webhooks'
    ) {
      return false
    }
    if (!/^\d+$/.test(segments[2] ?? '')) {
      return false
    }

    return /^[A-Za-z0-9._-]+$/.test(segments[3] ?? '')
  } catch {
    return false
  }
}

export function validateTelegramTarget(raw: string): boolean {
  const value = raw.trim()

  if (value.startsWith('@')) {
    return /^@[A-Za-z0-9_]+$/.test(value)
  }

  return /^-?\d+$/.test(value)
}

function parseNumber(raw: string): number | null {
  const value = raw.trim().replace(',', '.')
  if (!value) {
    return null
  }

  const parsed = Number(value)

  return Number.isFinite(parsed) ? parsed : null
}

export const WATCHDOG_STATION_DEFAULT_EVENT_TYPES: WatchdogEventType[] = [
  'STATION_NEW',
  'STATION_CHANGED',
  'STATION_EXPIRED',
  'CHANNEL_NEW',
  'CHANNEL_CHANGED',
  'CHANNEL_EXPIRED',
]

export const WATCHDOG_BTS_DEFAULT_EVENT_TYPES: WatchdogEventType[] = [
  'BTS_NEW',
  'BTS_CHANGED',
  'BTS_MATCH_CHANGED',
  'BTS_EXPIRED',
]

const TARGET_SEARCH_DEBOUNCE_MS = 250
const TARGET_SEARCH_MIN_CHARS = 2
const TARGET_SEARCH_LIMIT = 5
const SATELLITE_SEARCH_DEBOUNCE_MS = 250
const SATELLITE_SEARCH_MIN_CHARS = 2
const SATELLITE_SEARCH_LIMIT = 5
const DEFAULT_OBSERVER_CENTER = { lat: 52.2297, lon: 21.0122 }
const SATELLITE_EVENT_TYPES: WatchdogEventType[] = ['SATELLITE_PASS']

export function formatWatchdogBtsTargetLabel(
  operatorKey: string | null | undefined,
  siteKey: string,
  operatorName?: string | null,
): string {
  const operator = operatorKey?.trim()
  if (!operator) {
    return operatorName?.trim() || siteKey
  }

  return `${btsOperatorLabel(operator, operatorName)} · ${siteKey}`
}

function formatStationTargetLabel(station: StationSummary): string {
  const name = station.station_name?.trim()
  const callsign = station.callsign?.trim()

  if (name && callsign && name !== callsign) {
    return `${name} (${callsign})`
  }

  return name || callsign || station.id
}

export interface WatchdogTargetSelection {
  key: string
  label: string
}

const EMPTY_TARGET_SEARCH_RESPONSE: SearchResponse = {
  query: '',
  stations: [],
  bts_sites: [],
  operators: [],
  equipment: [],
  broadcast_sites: [],
  amateur_nodes: [],
}

function useWatchdogTargetSearch(query: string) {
  const normalizedQuery = query.trim()
  const debouncedQuery = useDebouncedValue(
    normalizedQuery,
    TARGET_SEARCH_DEBOUNCE_MS,
  )
  const enabled = debouncedQuery.length >= TARGET_SEARCH_MIN_CHARS

  const queryResult = useQuery<SearchResponse>({
    queryKey: ['watchdog-target-search', debouncedQuery],
    queryFn: ({ signal }) =>
      apiFetch<SearchResponse>('/api/v1/search', {
        query: { q: debouncedQuery, limit: TARGET_SEARCH_LIMIT },
        signal,
      }),
    enabled,
  })

  return {
    ...queryResult,
    enabled,
    debouncedQuery,
    data: queryResult.data ?? (enabled ? undefined : EMPTY_TARGET_SEARCH_RESPONSE),
  }
}

function WatchdogTargetPicker({
  kind,
  selected,
  onSelect,
  onClear,
}: {
  kind: 'station' | 'bts'
  selected: WatchdogTargetSelection | null
  onSelect: (selection: WatchdogTargetSelection) => void
  onClear: () => void
}) {
  const [query, setQuery] = useState('')
  const isStation = kind === 'station'
  const title = isStation ? 'Stacja' : 'BTS'
  const inputId = `watchdog-${kind}-search`
  const hintId = `${inputId}-hint`
  const { data, isError, isFetching, isPending, enabled, debouncedQuery } =
    useWatchdogTargetSearch(query)

  const stationOptions: WatchdogTargetSelection[] = enabled
    ? (data?.stations ?? []).slice(0, TARGET_SEARCH_LIMIT).map((station) => ({
        key: station.id,
        label: formatStationTargetLabel(station),
      }))
    : []
  const btsOptions: WatchdogTargetSelection[] = enabled
    ? (data?.bts_sites ?? [])
        .slice(0, TARGET_SEARCH_LIMIT)
        .map((site) => ({
          key: site.site_key,
          label: formatWatchdogBtsTargetLabel(
            site.operator_key,
            site.site_key,
            site.operator_name,
          ),
        }))
    : []
  const options = isStation ? stationOptions : btsOptions
  const searching = enabled && (isPending || isFetching)
  const hasSearched = enabled && !searching && !isError && data !== undefined

  return (
    <div
      data-testid={`watchdog-${kind}-picker`}
      className="flex min-w-0 flex-col gap-2 pl-6"
    >
      <Label htmlFor={inputId}>{title}</Label>
      {selected ? (
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Badge
            variant="secondary"
            data-testid={`watchdog-${kind}-target`}
            className="max-w-full whitespace-normal break-words"
          >
            {selected.label}
          </Badge>
          <Button
            type="button"
            size="sm"
            variant="outline"
            aria-label={isStation ? 'Wyczyść stację' : 'Wyczyść BTS'}
            onClick={onClear}
          >
            Wyczyść
          </Button>
        </div>
      ) : null}
      <Input
        id={inputId}
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder={
          isStation ? 'Szukaj stacji (min. 2 znaki)' : 'Szukaj BTS (min. 2 znaki)'
        }
        autoComplete="off"
        aria-describedby={hintId}
      />
      <p id={hintId} className="text-xs text-muted-foreground">
        {isStation
          ? 'Wpisz co najmniej 2 znaki, aby wyszukać stację po nazwie, callsignie lub identyfikatorze.'
          : 'Wpisz co najmniej 2 znaki, aby wyszukać stację bazową po operatorze lub identyfikatorze.'}
      </p>
      {searching ? (
        <p role="status" className="text-xs text-muted-foreground">
          Szukanie…
        </p>
      ) : null}
      {isError ? (
        <p role="alert" className="text-xs text-destructive">
          {isStation
            ? 'Nie udało się wyszukać stacji.'
            : 'Nie udało się wyszukać BTS.'}
        </p>
      ) : null}
      {hasSearched && options.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          Brak wyników dla „{debouncedQuery}”.
        </p>
      ) : null}
      {hasSearched && options.length > 0 ? (
        <ul
          aria-label={
            isStation
              ? 'Wyniki wyszukiwania stacji'
              : 'Wyniki wyszukiwania BTS'
          }
          className="flex min-w-0 flex-col gap-1"
        >
          {options.map((option) => (
            <li key={option.key} className="min-w-0">
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-auto min-h-8 max-w-full justify-start whitespace-normal text-left"
                onClick={() => {
                  onSelect({ key: option.key, label: option.label })
                  setQuery('')
                }}
              >
                {option.label}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}

export interface WatchdogSatelliteSelection {
  noradId: number
  name: string
}

function formatSatelliteTargetLabel(selection: WatchdogSatelliteSelection): string {
  return `${selection.name} · NORAD ${selection.noradId}`
}

function useWatchdogSatelliteSearch(query: string) {
  const normalizedQuery = query.trim()
  const debouncedQuery = useDebouncedValue(
    normalizedQuery,
    SATELLITE_SEARCH_DEBOUNCE_MS,
  )
  const enabled = debouncedQuery.length >= SATELLITE_SEARCH_MIN_CHARS

  const queryResult = useQuery<SatellitesResponse>({
    queryKey: ['watchdog-satellite-search', debouncedQuery],
    queryFn: ({ signal }) =>
      apiFetch<SatellitesResponse>('/api/v1/satellites', {
        query: { q: debouncedQuery, limit: SATELLITE_SEARCH_LIMIT },
        signal,
      }),
    enabled,
  })

  return {
    ...queryResult,
    enabled,
    debouncedQuery,
    data: enabled ? queryResult.data : undefined,
  }
}

function WatchdogSatellitePicker({
  selected,
  onSelect,
  onClear,
  inputRef,
}: {
  selected: WatchdogSatelliteSelection | null
  onSelect: (selection: WatchdogSatelliteSelection) => void
  onClear: () => void
  inputRef: RefObject<HTMLInputElement | null>
}) {
  const [query, setQuery] = useState('')
  const { data, isError, isFetching, isPending, enabled, debouncedQuery } =
    useWatchdogSatelliteSearch(query)
  const options = enabled
    ? (data?.items ?? []).slice(0, SATELLITE_SEARCH_LIMIT).map((satellite) => ({
        noradId: satellite.norad_cat_id,
        name: satellite.name,
      }))
    : []
  const searching = enabled && (isPending || isFetching)
  const hasSearched = enabled && !searching && !isError && data !== undefined

  return (
    <div
      data-testid="watchdog-satellite-picker"
      className="flex min-w-0 flex-col gap-2"
    >
      <Label htmlFor="watchdog-satellite-search">Satelita</Label>
      {selected ? (
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Badge
            variant="secondary"
            data-testid="watchdog-satellite-target"
            className="max-w-full whitespace-normal break-words"
          >
            {formatSatelliteTargetLabel(selected)}
          </Badge>
          <Button
            type="button"
            size="sm"
            variant="outline"
            aria-label="Wyczyść satelitę"
            onClick={onClear}
          >
            Wyczyść
          </Button>
        </div>
      ) : null}
      <Input
        ref={inputRef}
        id="watchdog-satellite-search"
        value={query}
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Szukaj satelity (min. 2 znaki)"
        autoComplete="off"
        aria-describedby="watchdog-satellite-search-hint"
      />
      <p
        id="watchdog-satellite-search-hint"
        className="text-xs text-muted-foreground"
      >
        Wpisz co najmniej 2 znaki, aby wyszukać satelitę po nazwie lub numerze
        NORAD.
      </p>
      {searching ? (
        <p role="status" className="text-xs text-muted-foreground">
          Szukanie…
        </p>
      ) : null}
      {isError ? (
        <p role="alert" className="text-xs text-destructive">
          Nie udało się wyszukać satelitów.
        </p>
      ) : null}
      {hasSearched && options.length === 0 ? (
        <p className="text-xs text-muted-foreground">
          Brak wyników dla „{debouncedQuery}”.
        </p>
      ) : null}
      {hasSearched && options.length > 0 ? (
        <ul
          aria-label="Wyniki wyszukiwania satelitów"
          className="flex min-w-0 flex-col gap-1"
        >
          {options.map((option) => (
            <li key={option.noradId} className="min-w-0">
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="h-auto min-h-8 max-w-full justify-start whitespace-normal text-left"
                onClick={() => {
                  onSelect(option)
                  setQuery('')
                }}
              >
                {formatSatelliteTargetLabel(option)}
              </Button>
            </li>
          ))}
        </ul>
      ) : null}
    </div>
  )
}

type WatchdogField =
  | 'name'
  | 'target'
  | 'satellite'
  | 'satelliteMinElevation'
  | 'satelliteNotifyBefore'
  | 'filters'
  | 'coordinates'
  | 'latitude'
  | 'longitude'
  | 'radius'
  | 'teryt'
  | 'freqMin'
  | 'freqMax'
  | 'eventTypes'
  | 'quietStart'
  | 'quietEnd'

export type WatchdogFieldErrors = Partial<Record<WatchdogField, string>>

/** Optional create-form prefill, e.g. from the map measurement panel. */
export interface WatchdogDialogPrefill {
  center: GeoPoint | null
  radiusMeters: number
}

export interface WatchdogDialogTargetPrefill {
  id: string
  label: string
}

export interface WatchdogDialogBtsPrefill {
  siteKey: string
  label: string
}

export interface WatchdogDialogSatellitePrefill {
  noradId: number
  name: string
  /** Observer coordinates; `center` is accepted as an alias. */
  observer?: GeoPoint | null
  center?: GeoPoint | null
}

export interface WatchdogDialogProps {
  open: boolean
  watchdog?: WatchdogSummary | null
  prefill?: WatchdogDialogPrefill | null
  initialStation?: WatchdogDialogTargetPrefill | null
  initialBts?: WatchdogDialogBtsPrefill | null
  initialSatellite?: WatchdogDialogSatellitePrefill | null
  onOpenChange: (open: boolean) => void
  /** Called after a successful create, e.g. to close a detail sheet behind the toast. */
  onCreated?: () => void
}

export function WatchdogDialog({
  open,
  watchdog,
  prefill = null,
  initialStation = null,
  initialBts = null,
  initialSatellite = null,
  onOpenChange,
  onCreated,
}: WatchdogDialogProps) {
  const navigate = useNavigate()
  const createWatchdog = useCreateWatchdog()
  const updateWatchdog = useUpdateWatchdog()
  const [name, setName] = useState('')
  const [channelType, setChannelType] =
    useState<WatchdogChannelType>('DISCORD_WEBHOOK')
  const pushSupported = isPushSupported()
  const pushConfig = usePushConfig({
    enabled: open && channelType === 'WEBPUSH' && pushSupported,
  })
  const [targetEndpoint, setTargetEndpoint] = useState('')
  const [targetDirty, setTargetDirty] = useState(false)
  const [areaEnabled, setAreaEnabled] = useState(false)
  const [latitude, setLatitude] = useState('')
  const [longitude, setLongitude] = useState('')
  const [radiusMeters, setRadiusMeters] = useState(
    String(DEFAULT_RADIUS_METERS),
  )
  const [terytEnabled, setTerytEnabled] = useState(false)
  const [terytCode, setTerytCode] = useState('')
  const [frequencyEnabled, setFrequencyEnabled] = useState(false)
  const [freqMinMhz, setFreqMinMhz] = useState('')
  const [freqMaxMhz, setFreqMaxMhz] = useState('')
  const [stationTarget, setStationTarget] =
    useState<WatchdogTargetSelection | null>(null)
  const [btsTarget, setBtsTarget] = useState<WatchdogTargetSelection | null>(
    null,
  )
  const [targetMode, setTargetMode] = useState<'filters' | 'satellite'>(
    'filters',
  )
  const [satelliteTarget, setSatelliteTarget] =
    useState<WatchdogSatelliteSelection | null>(null)
  const [satelliteMinElevation, setSatelliteMinElevation] = useState('10')
  const [satelliteNotifyBefore, setSatelliteNotifyBefore] = useState('15')
  const [eventTypes, setEventTypes] = useState<WatchdogEventType[]>([
    ...WATCHDOG_EVENT_TYPES,
  ])
  const [active, setActive] = useState(true)
  const [quietEnabled, setQuietEnabled] = useState(false)
  const [quietStart, setQuietStart] = useState('22:00')
  const [quietEnd, setQuietEnd] = useState('07:00')
  const [digestEnabled, setDigestEnabled] = useState(false)
  const [digestHour, setDigestHour] = useState('8')
  const [error, setError] = useState<string | null>(null)
  const [fieldErrors, setFieldErrors] = useState<WatchdogFieldErrors>({})

  const nameRef = useRef<HTMLInputElement>(null)
  const targetRef = useRef<HTMLInputElement>(null)
  const areaCheckboxRef = useRef<HTMLButtonElement>(null)
  const latitudeRef = useRef<HTMLInputElement>(null)
  const longitudeRef = useRef<HTMLInputElement>(null)
  const radiusRef = useRef<HTMLInputElement>(null)
  const terytRef = useRef<HTMLInputElement>(null)
  const freqMinRef = useRef<HTMLInputElement>(null)
  const freqMaxRef = useRef<HTMLInputElement>(null)
  const eventTypesRef = useRef<HTMLFieldSetElement>(null)
  const quietStartRef = useRef<HTMLInputElement>(null)
  const quietEndRef = useRef<HTMLInputElement>(null)
  const satelliteSearchRef = useRef<HTMLInputElement>(null)
  const satelliteMinElevationRef = useRef<HTMLInputElement>(null)
  const satelliteNotifyBeforeRef = useRef<HTMLInputElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

  const isEdit = watchdog !== null && watchdog !== undefined
  const maskedTarget =
    watchdog !== null && watchdog !== undefined && watchdog.target_masked
  const pending = createWatchdog.isPending || updateWatchdog.isPending

  const initialStationId = initialStation?.id ?? null
  const initialStationLabel = initialStation?.label ?? null
  const initialBtsKey = initialBts?.siteKey ?? null
  const initialBtsLabel = initialBts?.label ?? null
  const initialSatelliteNorad = initialSatellite?.noradId ?? null
  const initialSatelliteName = initialSatellite?.name ?? null
  const initialSatelliteObserver =
    initialSatellite?.observer ?? initialSatellite?.center ?? null
  const initialSatelliteLat = initialSatelliteObserver?.lat ?? null
  const initialSatelliteLon = initialSatelliteObserver?.lon ?? null
  const existingIsSatellite =
    watchdog !== null &&
    watchdog !== undefined &&
    watchdog.satellite_norad_id !== null &&
    watchdog.satellite_norad_id !== undefined

  const [previousSync, setPreviousSync] = useState<{
    open: boolean
    watchdog: typeof watchdog
    prefill: typeof prefill
    initialStationId: string | null
    initialStationLabel: string | null
    initialBtsKey: string | null
    initialBtsLabel: string | null
    initialSatelliteNorad: number | null
    initialSatelliteName: string | null
    initialSatelliteLat: number | null
    initialSatelliteLon: number | null
  } | null>(null)

  // Reset the form for the record being edited, during render so the first
  // paint already reflects the dialog's payload.
  if (
    !previousSync ||
    previousSync.open !== open ||
    previousSync.watchdog !== watchdog ||
    previousSync.prefill !== prefill ||
    previousSync.initialStationId !== initialStationId ||
    previousSync.initialStationLabel !== initialStationLabel ||
    previousSync.initialBtsKey !== initialBtsKey ||
    previousSync.initialBtsLabel !== initialBtsLabel ||
    previousSync.initialSatelliteNorad !== initialSatelliteNorad ||
    previousSync.initialSatelliteName !== initialSatelliteName ||
    previousSync.initialSatelliteLat !== initialSatelliteLat ||
    previousSync.initialSatelliteLon !== initialSatelliteLon
  ) {
    setPreviousSync({
      open,
      watchdog,
      prefill,
      initialStationId,
      initialStationLabel,
      initialBtsKey,
      initialBtsLabel,
      initialSatelliteNorad,
      initialSatelliteName,
      initialSatelliteLat,
      initialSatelliteLon,
    })
    setError(null)
    setFieldErrors({})
    setTargetDirty(false)

    if (open) {
      if (watchdog) {
        setName(watchdog.name)
        setChannelType(
          watchdog.channel_type === 'TELEGRAM'
            ? 'TELEGRAM'
            : watchdog.channel_type === 'WEBPUSH'
              ? 'WEBPUSH'
              : 'DISCORD_WEBHOOK',
        )
        setTargetEndpoint(
          watchdog.target_masked ? '' : (watchdog.target_endpoint ?? ''),
        )
        setAreaEnabled(watchdog.center !== null)
        setLatitude(watchdog.center ? String(watchdog.center.lat) : '')
        setLongitude(watchdog.center ? String(watchdog.center.lon) : '')
        setRadiusMeters(
          String(watchdog.radius_meters ?? DEFAULT_RADIUS_METERS),
        )
        setTerytEnabled(watchdog.teryt_code !== null)
        setTerytCode(watchdog.teryt_code ?? '')
        setFrequencyEnabled(
          watchdog.freq_min_hz !== null || watchdog.freq_max_hz !== null,
        )
        setFreqMinMhz(
          watchdog.freq_min_hz !== null
            ? String(watchdog.freq_min_hz / 1_000_000)
            : '',
        )
        setFreqMaxMhz(
          watchdog.freq_max_hz !== null
            ? String(watchdog.freq_max_hz / 1_000_000)
            : '',
        )
        setStationTarget(
          watchdog.station_id
            ? {
                key: watchdog.station_id,
                label:
                  watchdog.station_name?.trim() || watchdog.station_id,
              }
            : null,
        )
        setBtsTarget(
          watchdog.bts_site_key
            ? {
                key: watchdog.bts_site_key,
                label: formatWatchdogBtsTargetLabel(
                  watchdog.bts_operator_key,
                  watchdog.bts_site_key,
                ),
              }
            : null,
        )
        setTargetMode(existingIsSatellite ? 'satellite' : 'filters')
        setSatelliteTarget(
          existingIsSatellite && watchdog.satellite_norad_id !== null
            ? {
                noradId: watchdog.satellite_norad_id,
                name:
                  watchdog.satellite_name?.trim() ||
                  String(watchdog.satellite_norad_id),
              }
            : null,
        )
        setSatelliteMinElevation(
          String(watchdog.satellite_min_elevation_deg ?? 10),
        )
        setSatelliteNotifyBefore(
          String(watchdog.satellite_notify_before_min ?? 15),
        )
        setEventTypes(
          WATCHDOG_EVENT_TYPES.filter((type) =>
            watchdog.event_types.includes(type),
          ),
        )
        setActive(watchdog.is_active)
        const hasQuietHours =
          watchdog.quiet_hours_start_min !== null &&
          watchdog.quiet_hours_end_min !== null
        setQuietEnabled(hasQuietHours)
        setQuietStart(
          minutesToTime(watchdog.quiet_hours_start_min ?? 22 * 60),
        )
        setQuietEnd(minutesToTime(watchdog.quiet_hours_end_min ?? 7 * 60))
        setDigestEnabled(watchdog.digest_enabled)
        setDigestHour(String(watchdog.digest_hour ?? 8))
      } else {
        const hasInitialSatellite = initialSatelliteNorad !== null
        const prefillCenter = hasInitialSatellite
          ? (initialSatelliteObserver ?? prefill?.center ?? {
              lat: DEFAULT_OBSERVER_CENTER.lat,
              lon: DEFAULT_OBSERVER_CENTER.lon,
            })
          : (prefill?.center ?? null)
        const prefillStation = initialStationId
          ? {
              key: initialStationId,
              label: initialStationLabel ?? initialStationId,
            }
          : null
        const prefillBts = initialBtsKey
          ? {
              key: initialBtsKey,
              label: initialBtsLabel ?? initialBtsKey,
            }
          : null
        const defaultEventTypes = hasInitialSatellite
          ? [...SATELLITE_EVENT_TYPES]
          : prefillStation && prefillBts
            ? WATCHDOG_EVENT_TYPES.filter(
                (type) =>
                  WATCHDOG_STATION_DEFAULT_EVENT_TYPES.includes(type) ||
                  WATCHDOG_BTS_DEFAULT_EVENT_TYPES.includes(type),
              )
            : prefillStation
              ? [...WATCHDOG_STATION_DEFAULT_EVENT_TYPES]
              : prefillBts
                ? [...WATCHDOG_BTS_DEFAULT_EVENT_TYPES]
                : [...WATCHDOG_EVENT_TYPES]
        setName('')
        setChannelType('DISCORD_WEBHOOK')
        setTargetEndpoint('')
        setTargetMode(hasInitialSatellite ? 'satellite' : 'filters')
        setSatelliteTarget(
          hasInitialSatellite && initialSatelliteNorad !== null
            ? {
                noradId: initialSatelliteNorad,
                name:
                  initialSatelliteName?.trim() ||
                  String(initialSatelliteNorad),
              }
            : null,
        )
        setSatelliteMinElevation('10')
        setSatelliteNotifyBefore('15')
        setAreaEnabled(prefillCenter !== null)
        setLatitude(prefillCenter ? String(prefillCenter.lat) : '')
        setLongitude(prefillCenter ? String(prefillCenter.lon) : '')
        setRadiusMeters(
          String(prefill?.radiusMeters ?? DEFAULT_RADIUS_METERS),
        )
        setTerytEnabled(false)
        setTerytCode('')
        setFrequencyEnabled(false)
        setFreqMinMhz('')
        setFreqMaxMhz('')
        setStationTarget(prefillStation)
        setBtsTarget(prefillBts)
        setEventTypes(defaultEventTypes)
        setActive(true)
        setQuietEnabled(false)
        setQuietStart('22:00')
        setQuietEnd('07:00')
        setDigestEnabled(false)
        setDigestHour('8')
      }
    }
  }

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
    errorRef.current?.scrollIntoView?.({ block: 'center' })
  }, [error])

  function clearFieldErrors(...fields: WatchdogField[]) {
    setFieldErrors((previous) => {
      let changed = false
      const next = { ...previous }

      for (const field of fields) {
        if (next[field]) {
          delete next[field]
          changed = true
        }
      }

      return changed ? next : previous
    })
  }

  function fail(
    field: WatchdogField,
    message: string,
    element: HTMLElement | null,
  ) {
    setFieldErrors({ [field]: message })
    setError(null)
    element?.focus()
    element?.scrollIntoView?.({ block: 'center' })
  }

  // The shared error only stops applying once both halves of the pair are
  // filled; clearing it on either edit would drop the association while it
  // still describes an incomplete area. Validation is submit-scoped: after the
  // shared error clears, emptying a field again does not re-add it until the
  // next submit.
  function changeCoordinate(field: 'latitude' | 'longitude', value: string) {
    const nextLatitude = field === 'latitude' ? value : latitude
    const nextLongitude = field === 'longitude' ? value : longitude

    if (field === 'latitude') {
      setLatitude(value)
    } else {
      setLongitude(value)
    }

    clearFieldErrors(
      ...(nextLatitude.trim() && nextLongitude.trim()
        ? ([field, 'coordinates'] as const)
        : ([field] as const)),
    )
  }

  function toggleEventType(type: WatchdogEventType, checked: boolean) {
    setEventTypes((previous) =>
      checked
        ? [...previous, type]
        : previous.filter((value) => value !== type),
    )
    clearFieldErrors('eventTypes')
  }

  function changeTargetMode(nextMode: 'filters' | 'satellite') {
    setTargetMode(nextMode)
    setError(null)
    clearFieldErrors(
      'satellite',
      'satelliteMinElevation',
      'satelliteNotifyBefore',
      'filters',
      'eventTypes',
      'coordinates',
      'latitude',
      'longitude',
    )
    if (nextMode === 'satellite') {
      setEventTypes([...SATELLITE_EVENT_TYPES])
      setTerytEnabled(false)
      setTerytCode('')
      setFrequencyEnabled(false)
      setFreqMinMhz('')
      setFreqMaxMhz('')
      setStationTarget(null)
      setBtsTarget(null)
      if (!latitude.trim() || !longitude.trim()) {
        setLatitude(String(DEFAULT_OBSERVER_CENTER.lat))
        setLongitude(String(DEFAULT_OBSERVER_CENTER.lon))
        setAreaEnabled(true)
      }
      if (!satelliteMinElevation.trim()) {
        setSatelliteMinElevation('10')
      }
      if (!satelliteNotifyBefore.trim()) {
        setSatelliteNotifyBefore('15')
      }
    } else {
      setSatelliteTarget(null)
      setSatelliteMinElevation('10')
      setSatelliteNotifyBefore('15')
      setEventTypes((previous) =>
        previous.length === 1 && previous[0] === 'SATELLITE_PASS'
          ? [...WATCHDOG_EVENT_TYPES]
          : previous,
      )
    }
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)
    setFieldErrors({})

    const trimmedName = name.trim()
    if (!trimmedName) {
      fail(
        'name',
        WATCHDOG_VALIDATION_MESSAGES.nameRequired,
        nameRef.current,
      )
      return
    }
    if (trimmedName.length > 100) {
      fail(
        'name',
        WATCHDOG_VALIDATION_MESSAGES.nameTooLong,
        nameRef.current,
      )
      return
    }

    const isWebPush = channelType === 'WEBPUSH'
    const trimmedTarget = targetEndpoint.trim()
    // A masked edit has no stored endpoint in the form. Leaving the field
    // empty (even after typing and clearing it) must keep the stored target
    // rather than trying to submit an empty endpoint. WebPush watchdogs have
    // no target endpoint: subscriptions are managed separately by the browser.
    const shouldSubmitTarget =
      !isWebPush && (!maskedTarget || (targetDirty && trimmedTarget !== ''))
    if (!isWebPush) {
      if (shouldSubmitTarget) {
        if (!trimmedTarget) {
          fail(
            'target',
            WATCHDOG_VALIDATION_MESSAGES.targetRequired,
            targetRef.current,
          )
          return
        }
        if (
          channelType === 'DISCORD_WEBHOOK' &&
          !validateDiscordWebhook(trimmedTarget)
        ) {
          fail(
            'target',
            WATCHDOG_VALIDATION_MESSAGES.discordInvalid,
            targetRef.current,
          )
          return
        }
        if (
          channelType === 'TELEGRAM' &&
          !validateTelegramTarget(trimmedTarget)
        ) {
          fail(
            'target',
            WATCHDOG_VALIDATION_MESSAGES.telegramInvalid,
            targetRef.current,
          )
          return
        }
      } else if (watchdog && channelType !== watchdog.channel_type) {
        fail(
          'target',
          WATCHDOG_VALIDATION_MESSAGES.targetRequired,
          targetRef.current,
        )
        return
      }
    }

    if (targetMode === 'satellite') {
      if (!satelliteTarget) {
        fail(
          'satellite',
          WATCHDOG_VALIDATION_MESSAGES.satelliteRequired,
          satelliteSearchRef.current,
        )
        return
      }

      if (!latitude.trim() || !longitude.trim()) {
        setFieldErrors({
          coordinates: WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired,
        })
        setError(null)
        latitudeRef.current?.focus()
        latitudeRef.current?.scrollIntoView?.({ block: 'center' })
        return
      }

      const observerLat = parseNumber(latitude)
      if (observerLat === null || observerLat < -90 || observerLat > 90) {
        fail(
          'latitude',
          WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid,
          latitudeRef.current,
        )
        return
      }
      const observerLon = parseNumber(longitude)
      if (observerLon === null || observerLon < -180 || observerLon > 180) {
        fail(
          'longitude',
          WATCHDOG_VALIDATION_MESSAGES.longitudeInvalid,
          longitudeRef.current,
        )
        return
      }

      const parsedMinElevation = parseNumber(satelliteMinElevation)
      if (
        parsedMinElevation === null ||
        !Number.isInteger(parsedMinElevation) ||
        parsedMinElevation < 0 ||
        parsedMinElevation > 90
      ) {
        fail(
          'satelliteMinElevation',
          WATCHDOG_VALIDATION_MESSAGES.satelliteMinElevationInvalid,
          satelliteMinElevationRef.current,
        )
        return
      }
      const parsedNotifyBefore = parseNumber(satelliteNotifyBefore)
      if (
        parsedNotifyBefore === null ||
        !Number.isInteger(parsedNotifyBefore) ||
        parsedNotifyBefore < 0 ||
        parsedNotifyBefore > 180
      ) {
        fail(
          'satelliteNotifyBefore',
          WATCHDOG_VALIDATION_MESSAGES.satelliteNotifyBeforeInvalid,
          satelliteNotifyBeforeRef.current,
        )
        return
      }

      let satelliteQuietStart: number | null = null
      let satelliteQuietEnd: number | null = null
      if (quietEnabled) {
        const parsedStart = timeToMinutes(quietStart)
        if (parsedStart === null) {
          fail(
            'quietStart',
            WATCHDOG_VALIDATION_MESSAGES.quietStartRequired,
            quietStartRef.current,
          )
          return
        }
        const parsedEnd = timeToMinutes(quietEnd)
        if (parsedEnd === null) {
          fail(
            'quietEnd',
            WATCHDOG_VALIDATION_MESSAGES.quietEndRequired,
            quietEndRef.current,
          )
          return
        }
        if (parsedStart === parsedEnd) {
          fail(
            'quietEnd',
            WATCHDOG_VALIDATION_MESSAGES.quietSame,
            quietEndRef.current,
          )
          return
        }
        satelliteQuietStart = parsedStart
        satelliteQuietEnd = parsedEnd
      }
      const parsedDigest = Number(digestHour)
      const satelliteDigestHour =
        Number.isInteger(parsedDigest) &&
        parsedDigest >= 0 &&
        parsedDigest <= 23
          ? parsedDigest
          : 8

      const satelliteValues = {
        name: trimmedName,
        channel_type: channelType,
        center: { lat: observerLat, lon: observerLon },
        radius_meters: null,
        teryt_code: null,
        station_id: null,
        bts_site_key: null,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [...SATELLITE_EVENT_TYPES],
        is_active: active,
        quiet_hours_start_min: satelliteQuietStart,
        quiet_hours_end_min: satelliteQuietEnd,
        quiet_hours_timezone: QUIET_HOURS_TIMEZONE,
        digest_enabled: digestEnabled,
        digest_hour: satelliteDigestHour,
        satellite_norad_id: satelliteTarget.noradId,
        satellite_min_elevation_deg: parsedMinElevation,
        satellite_notify_before_min: parsedNotifyBefore,
      }

      try {
        if (watchdog) {
          const input: WatchdogUpdateInput = { ...satelliteValues }
          if (isWebPush) {
            input.target_endpoint = ''
          } else if (shouldSubmitTarget) {
            input.target_endpoint = trimmedTarget
          }
          await updateWatchdog.mutateAsync({ id: watchdog.id, input })
          toast.success('Zmiany zostały zapisane.')
        } else {
          const input: WatchdogCreateInput = {
            ...satelliteValues,
            target_endpoint: isWebPush ? '' : trimmedTarget,
          }
          await createWatchdog.mutateAsync(input)
          toast.success('Utworzono watchdog', {
            action: {
              label: 'Przejdź do watchdogów',
              onClick: () => navigate('/watchdogs'),
            },
          })
        }

        onOpenChange(false)
        if (!isEdit) {
          onCreated?.()
        }
      } catch (submitError) {
        setError(
          apiErrorMessage(
            submitError,
            isEdit
              ? 'Nie udało się zapisać zmian.'
              : 'Nie udało się utworzyć watchdoga.',
          ),
        )
      }
      return
    }

    if (
      !areaEnabled &&
      !terytEnabled &&
      !frequencyEnabled &&
      stationTarget === null &&
      btsTarget === null
    ) {
      fail(
        'filters',
        WATCHDOG_VALIDATION_MESSAGES.filterRequired,
        areaCheckboxRef.current,
      )
      return
    }

    let center: { lat: number; lon: number } | null = null
    let radius: number | null = null
    if (areaEnabled) {
      if (!latitude.trim() || !longitude.trim()) {
        setFieldErrors({
          coordinates: WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired,
        })
        setError(null)
        latitudeRef.current?.focus()
        latitudeRef.current?.scrollIntoView?.({ block: 'center' })
        return
      }

      const lat = parseNumber(latitude)
      if (lat === null || lat < -90 || lat > 90) {
        fail(
          'latitude',
          WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid,
          latitudeRef.current,
        )
        return
      }

      const lon = parseNumber(longitude)
      if (lon === null || lon < -180 || lon > 180) {
        fail(
          'longitude',
          WATCHDOG_VALIDATION_MESSAGES.longitudeInvalid,
          longitudeRef.current,
        )
        return
      }

      const parsedRadius = Number(radiusMeters.trim())
      if (
        !Number.isInteger(parsedRadius) ||
        parsedRadius < 100 ||
        parsedRadius > 500_000
      ) {
        fail(
          'radius',
          WATCHDOG_VALIDATION_MESSAGES.radiusInvalid,
          radiusRef.current,
        )
        return
      }

      center = { lat, lon }
      radius = parsedRadius
    }

    let teryt: string | null = null
    if (terytEnabled) {
      const trimmedTeryt = terytCode.trim()
      if (!/^\d{2,7}$/.test(trimmedTeryt)) {
        fail(
          'teryt',
          WATCHDOG_VALIDATION_MESSAGES.terytInvalid,
          terytRef.current,
        )
        return
      }
      teryt = trimmedTeryt
    }

    let freqMin: number | null = null
    let freqMax: number | null = null
    if (frequencyEnabled) {
      const minRaw = freqMinMhz.trim()
      if (!minRaw) {
        fail(
          'freqMin',
          WATCHDOG_VALIDATION_MESSAGES.frequencyMinRequired,
          freqMinRef.current,
        )
        return
      }

      const minMhz = parseNumber(minRaw)
      if (minMhz === null || minMhz <= 0) {
        fail(
          'freqMin',
          WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid,
          freqMinRef.current,
        )
        return
      }

      const maxRaw = freqMaxMhz.trim()
      const maxMhz = maxRaw ? parseNumber(maxRaw) : null
      if (maxRaw && maxMhz === null) {
        fail(
          'freqMax',
          WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid,
          freqMaxRef.current,
        )
        return
      }
      if (maxMhz !== null && maxMhz <= 0) {
        fail(
          'freqMax',
          WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid,
          freqMaxRef.current,
        )
        return
      }
      if (maxMhz !== null && minMhz > maxMhz) {
        fail(
          'freqMax',
          WATCHDOG_VALIDATION_MESSAGES.frequencyOrder,
          freqMaxRef.current,
        )
        return
      }

      freqMin = Math.round(minMhz * 1_000_000)
      freqMax = maxMhz === null ? null : Math.round(maxMhz * 1_000_000)
    }

    const orderedEventTypes = WATCHDOG_EVENT_TYPES.filter((type) =>
      eventTypes.includes(type),
    )
    if (orderedEventTypes.length === 0) {
      fail(
        'eventTypes',
        WATCHDOG_VALIDATION_MESSAGES.eventTypeRequired,
        eventTypesRef.current,
      )
      return
    }

    let quietStartMinutes: number | null = null
    let quietEndMinutes: number | null = null
    if (quietEnabled) {
      const parsedStart = timeToMinutes(quietStart)
      if (parsedStart === null) {
        fail(
          'quietStart',
          WATCHDOG_VALIDATION_MESSAGES.quietStartRequired,
          quietStartRef.current,
        )
        return
      }
      const parsedEnd = timeToMinutes(quietEnd)
      if (parsedEnd === null) {
        fail(
          'quietEnd',
          WATCHDOG_VALIDATION_MESSAGES.quietEndRequired,
          quietEndRef.current,
        )
        return
      }
      if (parsedStart === parsedEnd) {
        fail(
          'quietEnd',
          WATCHDOG_VALIDATION_MESSAGES.quietSame,
          quietEndRef.current,
        )
        return
      }
      quietStartMinutes = parsedStart
      quietEndMinutes = parsedEnd
    }
    const parsedDigestHour = Number(digestHour)
    const safeDigestHour =
      Number.isInteger(parsedDigestHour) &&
      parsedDigestHour >= 0 &&
      parsedDigestHour <= 23
        ? parsedDigestHour
        : 8

    const values = {
      name: trimmedName,
      channel_type: channelType,
      center,
      radius_meters: radius,
      teryt_code: teryt,
      station_id: stationTarget?.key ?? null,
      bts_site_key: btsTarget?.key ?? null,
      freq_min_hz: freqMin,
      freq_max_hz: freqMax,
      event_types: orderedEventTypes,
      is_active: active,
      quiet_hours_start_min: quietStartMinutes,
      quiet_hours_end_min: quietEndMinutes,
      quiet_hours_timezone: QUIET_HOURS_TIMEZONE,
      digest_enabled: digestEnabled,
      digest_hour: safeDigestHour,
    }

    try {
      if (watchdog) {
        const input: WatchdogUpdateInput = { ...values }
        if (existingIsSatellite) {
          input.satellite_norad_id = null
        }
        if (isWebPush) {
          input.target_endpoint = ''
        } else if (shouldSubmitTarget) {
          input.target_endpoint = trimmedTarget
        }
        await updateWatchdog.mutateAsync({ id: watchdog.id, input })
        toast.success('Zmiany zostały zapisane.')
      } else {
        const input: WatchdogCreateInput = {
          ...values,
          target_endpoint: isWebPush ? '' : trimmedTarget,
        }
        await createWatchdog.mutateAsync(input)
        toast.success('Utworzono watchdog', {
          action: {
            label: 'Przejdź do watchdogów',
            onClick: () => navigate('/watchdogs'),
          },
        })
      }

      onOpenChange(false)
      if (!isEdit) {
        onCreated?.()
      }
    } catch (submitError) {
      setError(
        apiErrorMessage(
          submitError,
          isEdit
            ? 'Nie udało się zapisać zmian.'
            : 'Nie udało się utworzyć watchdoga.',
        ),
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={onOpenChange}>
      <DialogContent size="lg">
        <DialogHeader>
          <DialogTitle>
            {isEdit ? 'Edytuj watchdoga' : 'Nowy watchdog'}
          </DialogTitle>
          <DialogDescription>
            {isEdit
              ? 'Zmień filtry, typy zdarzeń lub kanał dostarczania alertów.'
              : 'Otrzymuj powiadomienia o zmianach stacji, kanałów i przemienników.'}
          </DialogDescription>
        </DialogHeader>

        {error ? (
          <p
            ref={errorRef}
            tabIndex={-1}
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive outline-none focus:ring-3 focus:ring-ring/50 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            {error}
          </p>
        ) : null}

        <form className="flex min-w-0 flex-col gap-3" onSubmit={submit}>
          <Field id="watchdog-name" label="Nazwa" error={fieldErrors.name}>
            {({ id, ...controlProps }) => (
              <Input
                ref={nameRef}
                {...controlProps}
                id={id}
                value={name}
                onChange={(event) => {
                  setName(event.target.value)
                  clearFieldErrors('name')
                }}
                autoComplete="off"
              />
            )}
          </Field>

          <Field id="watchdog-channel" label="Kanał">
            {({ id, ...controlProps }) => (
              <Select
                value={channelType}
                onValueChange={(value) => {
                  setChannelType(value as WatchdogChannelType)
                  clearFieldErrors('target')
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="DISCORD_WEBHOOK">Discord</SelectItem>
                  <SelectItem value="TELEGRAM">Telegram</SelectItem>
                  <SelectItem value="WEBPUSH">
                    Powiadomienie w przeglądarce (WebPush)
                  </SelectItem>
                </SelectContent>
              </Select>
            )}
          </Field>

          {channelType === 'WEBPUSH' ? (
            <div
              role="note"
              className="flex min-w-0 flex-col gap-1 rounded-lg border border-border bg-muted/40 p-3 text-sm"
            >
              <p className="font-medium">Powiadomienie w przeglądarce</p>
              <p className="text-xs break-words text-muted-foreground">
                {!pushSupported
                  ? PUSH_MESSAGES.unsupported
                  : pushConfig.isPending
                    ? 'Sprawdzanie konfiguracji powiadomień…'
                    : pushConfig.isError
                      ? 'Nie udało się sprawdzić konfiguracji powiadomień. Spróbuj ponownie później.'
                      : pushConfig.data?.enabled === false
                        ? PUSH_MESSAGES.disabled
                        : 'Włącz powiadomienia w sekcji «Powiadomienia przeglądarki» powyżej'}
              </p>
            </div>
          ) : (
            <Field
              id="watchdog-target"
              label="Adres docelowy"
              error={fieldErrors.target}
            >
              {({ id, ...controlProps }) => (
                <>
                  <Input
                    ref={targetRef}
                    {...controlProps}
                    id={id}
                    value={targetEndpoint}
                    onChange={(event) => {
                      setTargetEndpoint(event.target.value)
                      setTargetDirty(true)
                      clearFieldErrors('target')
                    }}
                    placeholder={
                      maskedTarget
                        ? 'Cel ukryty'
                        : channelType === 'DISCORD_WEBHOOK'
                          ? 'https://discord.com/api/webhooks/…'
                          : '-1001234567890 lub @kanal'
                    }
                    autoComplete="off"
                  />
                  <p className="text-xs text-muted-foreground">
                    {maskedTarget
                      ? 'Cel tego watchdoga jest ukryty. Pozostaw pole puste, aby go nie zmieniać.'
                      : channelType === 'DISCORD_WEBHOOK'
                        ? 'Wklej adres webhooka z ustawień kanału Discord.'
                        : 'Podaj numeryczny identyfikator czatu lub nazwę kanału z prefiksem @.'}
                  </p>
                </>
              )}
            </Field>
          )}

          <Field id="watchdog-target-mode" label="Tryb celu">
            {({ id, ...controlProps }) => (
              <Select
                value={targetMode}
                onValueChange={(value) =>
                  changeTargetMode(value as 'filters' | 'satellite')
                }
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="filters">
                    Filtry obszaru, stacji i BTS
                  </SelectItem>
                  <SelectItem value="satellite">Przelot satelity</SelectItem>
                </SelectContent>
              </Select>
            )}
          </Field>

          {targetMode === 'satellite' ? (
            <fieldset className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted/20 p-3">
              <legend className="mb-1 text-sm font-medium">
                Przelot satelity
              </legend>
              <p className="text-xs break-words text-muted-foreground">
                Wybierz satelitę i podaj współrzędne obserwatora. Powiadomienia
                dotyczą przelotów powyżej minimalnej elewacji i są wysyłane
                przed początkiem przelotu (AOS). Promień obszaru nie dotyczy
                trybu satelitarnego.
              </p>

              <WatchdogSatellitePicker
                selected={satelliteTarget}
                onSelect={(selection) => {
                  setSatelliteTarget(selection)
                  clearFieldErrors('satellite')
                }}
                onClear={() => {
                  setSatelliteTarget(null)
                  clearFieldErrors('satellite')
                }}
                inputRef={satelliteSearchRef}
              />
              {fieldErrors.satellite ? (
                <p
                  id="watchdog-satellite-error"
                  role="alert"
                  className="text-xs text-destructive"
                >
                  {fieldErrors.satellite}
                </p>
              ) : null}

              <div className="grid min-w-0 gap-3 sm:grid-cols-2">
                <Field
                  id="watchdog-satellite-min-elevation"
                  label="Minimalna elewacja (°)"
                  hint="Zakres: 0–90°."
                  error={fieldErrors.satelliteMinElevation}
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={satelliteMinElevationRef}
                      {...controlProps}
                      id={id}
                      inputMode="numeric"
                      value={satelliteMinElevation}
                      onChange={(event) => {
                        setSatelliteMinElevation(event.target.value)
                        clearFieldErrors('satelliteMinElevation')
                      }}
                      autoComplete="off"
                    />
                  )}
                </Field>
                <Field
                  id="watchdog-satellite-notify-before"
                  label="Powiadom przed przelotem (min)"
                  hint="Zakres: 0–180 minut."
                  error={fieldErrors.satelliteNotifyBefore}
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={satelliteNotifyBeforeRef}
                      {...controlProps}
                      id={id}
                      inputMode="numeric"
                      value={satelliteNotifyBefore}
                      onChange={(event) => {
                        setSatelliteNotifyBefore(event.target.value)
                        clearFieldErrors('satelliteNotifyBefore')
                      }}
                      autoComplete="off"
                    />
                  )}
                </Field>
              </div>

              <div className="grid min-w-0 gap-3 sm:grid-cols-2">
                <Field
                  id="watchdog-observer-lat"
                  label="Szerokość geograficzna obserwatora"
                  error={fieldErrors.latitude}
                  errorId="watchdog-latitude-error"
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={latitudeRef}
                      {...controlProps}
                      id={id}
                      inputMode="decimal"
                      value={latitude}
                      aria-invalid={
                        fieldErrors.latitude || fieldErrors.coordinates
                          ? true
                          : undefined
                      }
                      aria-describedby={
                        fieldErrors.latitude
                          ? 'watchdog-latitude-error'
                          : fieldErrors.coordinates
                            ? 'watchdog-coordinates-error'
                            : controlProps['aria-describedby']
                      }
                      onChange={(event) =>
                        changeCoordinate('latitude', event.target.value)
                      }
                      autoComplete="off"
                    />
                  )}
                </Field>
                <Field
                  id="watchdog-observer-lon"
                  label="Długość geograficzna obserwatora"
                  error={fieldErrors.longitude}
                  errorId="watchdog-longitude-error"
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={longitudeRef}
                      {...controlProps}
                      id={id}
                      inputMode="decimal"
                      value={longitude}
                      aria-invalid={
                        fieldErrors.longitude || fieldErrors.coordinates
                          ? true
                          : undefined
                      }
                      aria-describedby={
                        fieldErrors.longitude
                          ? 'watchdog-longitude-error'
                          : fieldErrors.coordinates
                            ? 'watchdog-coordinates-error'
                            : controlProps['aria-describedby']
                      }
                      onChange={(event) =>
                        changeCoordinate('longitude', event.target.value)
                      }
                      autoComplete="off"
                    />
                  )}
                </Field>
              </div>
              {fieldErrors.coordinates ? (
                <p
                  id="watchdog-coordinates-error"
                  role="alert"
                  className="text-xs text-destructive"
                >
                  {fieldErrors.coordinates}
                </p>
              ) : null}
            </fieldset>
          ) : (
            <>
              <fieldset
                aria-invalid={fieldErrors.filters ? true : undefined}
                aria-describedby={
                  fieldErrors.filters ? 'watchdog-filters-error' : undefined
                }
                className="flex min-w-0 flex-col gap-2"
              >
            <legend className="mb-1 text-sm font-medium">Filtry celu</legend>
            <p className="text-xs text-muted-foreground">
              Wybierz co najmniej jeden filtr: obszar, TERYT, częstotliwość,
              stacja lub BTS. Wszystkie wybrane filtry muszą zostać spełnione.
            </p>
            {fieldErrors.filters ? (
              <p
                id="watchdog-filters-error"
                role="alert"
                className="text-xs text-destructive"
              >
                {fieldErrors.filters}
              </p>
            ) : null}

            <Checkbox
              ref={areaCheckboxRef}
              id="watchdog-area"
              label="Obszar"
              checked={areaEnabled}
              invalid={Boolean(fieldErrors.filters)}
              aria-describedby={
                fieldErrors.filters ? 'watchdog-filters-error' : undefined
              }
              onCheckedChange={(checked) => {
                setAreaEnabled(checked)
                clearFieldErrors(
                  'filters',
                  'coordinates',
                  'latitude',
                  'longitude',
                  'radius',
                )
              }}
            />
            {areaEnabled ? (
              <div className="flex min-w-0 flex-col gap-3 pl-6">
                <div className="grid min-w-0 gap-3 sm:grid-cols-2">
                  <Field
                    id="watchdog-lat"
                    label="Szerokość geograficzna"
                    error={fieldErrors.latitude}
                    errorId="watchdog-latitude-error"
                  >
                    {({ id, ...controlProps }) => (
                      <Input
                        ref={latitudeRef}
                        {...controlProps}
                        id={id}
                        inputMode="decimal"
                        value={latitude}
                        aria-invalid={
                          fieldErrors.latitude || fieldErrors.coordinates
                            ? true
                            : undefined
                        }
                        aria-describedby={
                          fieldErrors.latitude
                            ? 'watchdog-latitude-error'
                            : fieldErrors.coordinates
                              ? 'watchdog-coordinates-error'
                              : controlProps['aria-describedby']
                        }
                        onChange={(event) =>
                          changeCoordinate('latitude', event.target.value)
                        }
                        autoComplete="off"
                      />
                    )}
                  </Field>
                  <Field
                    id="watchdog-lon"
                    label="Długość geograficzna"
                    error={fieldErrors.longitude}
                    errorId="watchdog-longitude-error"
                  >
                    {({ id, ...controlProps }) => (
                      <Input
                        ref={longitudeRef}
                        {...controlProps}
                        id={id}
                        inputMode="decimal"
                        value={longitude}
                        aria-invalid={
                          fieldErrors.longitude || fieldErrors.coordinates
                            ? true
                            : undefined
                        }
                        aria-describedby={
                          fieldErrors.longitude
                            ? 'watchdog-longitude-error'
                            : fieldErrors.coordinates
                              ? 'watchdog-coordinates-error'
                              : controlProps['aria-describedby']
                        }
                        onChange={(event) =>
                          changeCoordinate('longitude', event.target.value)
                        }
                        autoComplete="off"
                      />
                    )}
                  </Field>
                </div>
                {fieldErrors.coordinates ? (
                  <p
                    id="watchdog-coordinates-error"
                    role="alert"
                    className="text-xs text-destructive"
                  >
                    {fieldErrors.coordinates}
                  </p>
                ) : null}
                <Field
                  id="watchdog-radius"
                  label="Promień (m)"
                  error={fieldErrors.radius}
                >
                  {({ id, ...controlProps }) => (
                    <>
                      <Input
                        ref={radiusRef}
                        {...controlProps}
                        id={id}
                        inputMode="numeric"
                        value={radiusMeters}
                        onChange={(event) => {
                          setRadiusMeters(event.target.value)
                          clearFieldErrors('radius')
                        }}
                        autoComplete="off"
                      />
                      <p className="text-xs text-muted-foreground">
                        Od 100 do 500000 metrów. Domyślnie 50 km.
                      </p>
                    </>
                  )}
                </Field>
              </div>
            ) : null}

            <Checkbox
              id="watchdog-teryt"
              label="TERYT"
              checked={terytEnabled}
              onCheckedChange={(checked) => {
                setTerytEnabled(checked)
                clearFieldErrors('filters', 'teryt')
              }}
            />
            {terytEnabled ? (
              <div className="flex min-w-0 flex-col gap-1.5 pl-6">
                <Field
                  id="watchdog-teryt-code"
                  label="Kod TERYT"
                  error={fieldErrors.teryt}
                  errorId="watchdog-teryt-error"
                >
                  {({ id, ...controlProps }) => (
                    <>
                      <Input
                        ref={terytRef}
                        {...controlProps}
                        id={id}
                        inputMode="numeric"
                        value={terytCode}
                        onChange={(event) => {
                          setTerytCode(event.target.value)
                          clearFieldErrors('teryt')
                        }}
                        autoComplete="off"
                      />
                      <p className="text-xs text-muted-foreground">
                        TERYT pasuje wyłącznie do stacji i kanałów UKE.
                        Przemienniki live nie mają kodu TERYT.
                      </p>
                    </>
                  )}
                </Field>
              </div>
            ) : null}

            <Checkbox
              id="watchdog-frequency"
              label="Częstotliwość"
              checked={frequencyEnabled}
              onCheckedChange={(checked) => {
                setFrequencyEnabled(checked)
                clearFieldErrors('filters', 'freqMin', 'freqMax')
              }}
            />
            {frequencyEnabled ? (
              <div className="grid min-w-0 gap-3 pl-6 sm:grid-cols-2">
                <Field
                  id="watchdog-freq-min"
                  label="Częstotliwość od (MHz)"
                  error={fieldErrors.freqMin}
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={freqMinRef}
                      {...controlProps}
                      id={id}
                      inputMode="decimal"
                      value={freqMinMhz}
                      onChange={(event) => {
                        setFreqMinMhz(event.target.value)
                        clearFieldErrors('freqMin')
                      }}
                      autoComplete="off"
                    />
                  )}
                </Field>
                <Field
                  id="watchdog-freq-max"
                  label="Częstotliwość do (MHz)"
                  error={fieldErrors.freqMax}
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={freqMaxRef}
                      {...controlProps}
                      id={id}
                      inputMode="decimal"
                      value={freqMaxMhz}
                      onChange={(event) => {
                        setFreqMaxMhz(event.target.value)
                        clearFieldErrors('freqMax')
                      }}
                      autoComplete="off"
                    />
                  )}
                </Field>
              </div>
            ) : null}

            <WatchdogTargetPicker
              kind="station"
              selected={stationTarget}
              onSelect={(selection) => {
                setStationTarget(selection)
                clearFieldErrors('filters')
              }}
              onClear={() => {
                setStationTarget(null)
                clearFieldErrors('filters')
              }}
            />

            <WatchdogTargetPicker
              kind="bts"
              selected={btsTarget}
              onSelect={(selection) => {
                setBtsTarget(selection)
                clearFieldErrors('filters')
              }}
              onClear={() => {
                setBtsTarget(null)
                clearFieldErrors('filters')
              }}
            />
          </fieldset>

          <fieldset
            ref={eventTypesRef}
            tabIndex={-1}
            aria-invalid={fieldErrors.eventTypes ? true : undefined}
            aria-describedby={
              fieldErrors.eventTypes
                ? 'watchdog-event-types-error'
                : undefined
            }
            className="flex min-w-0 flex-col gap-2 rounded-lg outline-none focus:ring-3 focus:ring-ring/50 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <legend className="mb-1 text-sm font-medium">
              Typy zdarzeń
            </legend>
            {WATCHDOG_EVENT_GROUPS.map((group) => (
              <div key={group.label} className="flex min-w-0 flex-col gap-2">
                <p className="text-sm font-medium">{group.label}</p>
                <div className="grid min-w-0 gap-2 sm:grid-cols-2">
                  {group.types.map((type) => (
                    <Checkbox
                      key={type}
                      id={`watchdog-event-${type}`}
                      label={labelOf('watchdogEvent', type)}
                      checked={eventTypes.includes(type)}
                      onCheckedChange={(checked) =>
                        toggleEventType(type, checked)
                      }
                    />
                  ))}
                </div>
                {group.label === 'BTS (warstwa pochodna)' ? (
                  <p className="text-xs text-muted-foreground">
                    Alerty BTS działają tylko z filtrem obszaru — filtry TERYT
                    i częstotliwości ich nie obejmują.
                  </p>
                ) : null}
              </div>
            ))}
                {fieldErrors.eventTypes ? (
                  <p
                    id="watchdog-event-types-error"
                    role="alert"
                    className="text-xs text-destructive"
                  >
                    {fieldErrors.eventTypes}
                  </p>
                ) : null}
              </fieldset>
            </>
          )}

          <fieldset className="flex min-w-0 flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">Harmonogram</legend>
            <Checkbox
              id="watchdog-quiet"
              label="Cisza nocna (Europe/Warsaw)"
              description="W godzinach ciszy zwykłe alerty są wstrzymywane i dostarczane po jej zakończeniu. Alert testowy przechodzi zawsze."
              checked={quietEnabled}
              onCheckedChange={(checked) => {
                setQuietEnabled(checked)
                clearFieldErrors('quietStart', 'quietEnd')
              }}
            />
            {quietEnabled ? (
              <div className="grid min-w-0 gap-3 pl-6 sm:grid-cols-2">
                <Field
                  id="watchdog-quiet-start"
                  label="Cisza od"
                  error={fieldErrors.quietStart}
                  errorId="watchdog-quiet-start-error"
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={quietStartRef}
                      {...controlProps}
                      id={id}
                      type="time"
                      value={quietStart}
                      onChange={(event) => {
                        setQuietStart(event.target.value)
                        clearFieldErrors('quietStart', 'quietEnd')
                      }}
                    />
                  )}
                </Field>
                <Field
                  id="watchdog-quiet-end"
                  label="Cisza do"
                  error={fieldErrors.quietEnd}
                  errorId="watchdog-quiet-end-error"
                >
                  {({ id, ...controlProps }) => (
                    <Input
                      ref={quietEndRef}
                      {...controlProps}
                      id={id}
                      type="time"
                      value={quietEnd}
                      onChange={(event) => {
                        setQuietEnd(event.target.value)
                        clearFieldErrors('quietStart', 'quietEnd')
                      }}
                    />
                  )}
                </Field>
              </div>
            ) : null}
            <Checkbox
              id="watchdog-digest"
              label="Dzienny digest"
              description="Połącz zwykłe alerty w jedną wiadomość dziennie o wybranej godzinie. Alert testowy jest wysyłany od razu."
              checked={digestEnabled}
              onCheckedChange={setDigestEnabled}
            />
            {digestEnabled ? (
              <div className="min-w-0 pl-6">
                <Field id="watchdog-digest-hour" label="Godzina digestu">
                  {({ id, ...controlProps }) => (
                    <Select
                      value={digestHour}
                      onValueChange={setDigestHour}
                    >
                      <SelectTrigger
                        id={id}
                        {...controlProps}
                        className="w-full min-w-0"
                      >
                        <SelectValue />
                      </SelectTrigger>
                      <SelectContent>
                        {Array.from({ length: 24 }, (_, hour) => (
                          <SelectItem key={hour} value={String(hour)}>
                            {`o ${formatDigestHour(hour)}`}
                          </SelectItem>
                        ))}
                      </SelectContent>
                    </Select>
                  )}
                </Field>
              </div>
            ) : null}
          </fieldset>

          <Checkbox
            id="watchdog-active"
            label="Watchdog aktywny"
            checked={active}
            onCheckedChange={setActive}
          />

          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              onClick={() => onOpenChange(false)}
            >
              Anuluj
            </Button>
            <Button type="submit" disabled={pending}>
              {isEdit ? 'Zapisz zmiany' : 'Utwórz watchdoga'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
