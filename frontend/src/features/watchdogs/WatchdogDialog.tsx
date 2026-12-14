import { useEffect, useRef, useState } from 'react'
import type { FormEvent, Ref } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { WATCHDOG_EVENT_GROUPS } from '@/lib/watchdogLabels'
import type {
  WatchdogChannelType,
  WatchdogCreateInput,
  WatchdogEventType,
  WatchdogSummary,
  WatchdogUpdateInput,
} from '@/types/api'

import {
  DEFAULT_RADIUS_METERS,
  WATCHDOG_EVENT_LABELS,
  WATCHDOG_EVENT_TYPES,
  useCreateWatchdog,
  useUpdateWatchdog,
  watchdogErrorMessage,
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
    'Wybierz co najmniej jeden filtr celu: obszar, TERYT lub częstotliwość.',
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
} as const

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

type WatchdogField =
  | 'name'
  | 'target'
  | 'filters'
  | 'coordinates'
  | 'latitude'
  | 'longitude'
  | 'radius'
  | 'teryt'
  | 'freqMin'
  | 'freqMax'
  | 'eventTypes'

type WatchdogFieldErrors = Partial<Record<WatchdogField, string>>

function FieldError({
  id,
  message,
}: {
  id: string
  message?: string
}) {
  if (!message) {
    return null
  }

  return (
    <p id={id} role="alert" className="text-xs text-destructive">
      {message}
    </p>
  )
}

function CheckboxField({
  id,
  label,
  checked,
  onCheckedChange,
  inputRef,
  describedBy,
  invalid,
}: {
  id: string
  label: string
  checked: boolean
  onCheckedChange: (checked: boolean) => void
  inputRef?: Ref<HTMLInputElement>
  describedBy?: string
  invalid?: boolean
}) {
  return (
    <div className="flex items-center gap-2">
      <input
        ref={inputRef}
        id={id}
        type="checkbox"
        className="size-4 rounded border-input accent-primary"
        checked={checked}
        aria-invalid={invalid ? true : undefined}
        aria-describedby={describedBy}
        onChange={(event) => onCheckedChange(event.target.checked)}
      />
      <Label htmlFor={id}>{label}</Label>
    </div>
  )
}

export interface WatchdogDialogProps {
  open: boolean
  watchdog?: WatchdogSummary | null
  onOpenChange: (open: boolean) => void
}

export function WatchdogDialog({
  open,
  watchdog,
  onOpenChange,
}: WatchdogDialogProps) {
  const createWatchdog = useCreateWatchdog()
  const updateWatchdog = useUpdateWatchdog()

  const [name, setName] = useState('')
  const [channelType, setChannelType] =
    useState<WatchdogChannelType>('DISCORD_WEBHOOK')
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
  const [eventTypes, setEventTypes] = useState<WatchdogEventType[]>([
    ...WATCHDOG_EVENT_TYPES,
  ])
  const [active, setActive] = useState(true)
  const [error, setError] = useState<string | null>(null)
  const [fieldErrors, setFieldErrors] = useState<WatchdogFieldErrors>({})

  const nameRef = useRef<HTMLInputElement>(null)
  const targetRef = useRef<HTMLInputElement>(null)
  const areaCheckboxRef = useRef<HTMLInputElement>(null)
  const latitudeRef = useRef<HTMLInputElement>(null)
  const longitudeRef = useRef<HTMLInputElement>(null)
  const radiusRef = useRef<HTMLInputElement>(null)
  const terytRef = useRef<HTMLInputElement>(null)
  const freqMinRef = useRef<HTMLInputElement>(null)
  const freqMaxRef = useRef<HTMLInputElement>(null)
  const eventTypesRef = useRef<HTMLFieldSetElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

  const isEdit = watchdog !== null && watchdog !== undefined
  const maskedTarget =
    watchdog !== null && watchdog !== undefined && watchdog.target_masked
  const pending = createWatchdog.isPending || updateWatchdog.isPending

  const [previousSync, setPreviousSync] = useState<{
    open: boolean
    watchdog: typeof watchdog
  } | null>(null)

  // Reset the form for the record being edited, during render so the first
  // paint already reflects the dialog's payload.
  if (
    !previousSync ||
    previousSync.open !== open ||
    previousSync.watchdog !== watchdog
  ) {
    setPreviousSync({ open, watchdog })
    setError(null)
    setFieldErrors({})
    setTargetDirty(false)

    if (open) {
      if (watchdog) {
        setName(watchdog.name)
        setChannelType(
          watchdog.channel_type === 'TELEGRAM'
            ? 'TELEGRAM'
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
        setEventTypes(
          WATCHDOG_EVENT_TYPES.filter((type) =>
            watchdog.event_types.includes(type),
          ),
        )
        setActive(watchdog.is_active)
      } else {
        setName('')
        setChannelType('DISCORD_WEBHOOK')
        setTargetEndpoint('')
        setAreaEnabled(false)
        setLatitude('')
        setLongitude('')
        setRadiusMeters(String(DEFAULT_RADIUS_METERS))
        setTerytEnabled(false)
        setTerytCode('')
        setFrequencyEnabled(false)
        setFreqMinMhz('')
        setFreqMaxMhz('')
        setEventTypes([...WATCHDOG_EVENT_TYPES])
        setActive(true)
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

    const trimmedTarget = targetEndpoint.trim()
    // A masked edit has no stored endpoint in the form. Leaving the field
    // empty (even after typing and clearing it) must keep the stored target
    // rather than trying to submit an empty endpoint.
    const shouldSubmitTarget =
      !maskedTarget || (targetDirty && trimmedTarget !== '')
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

    if (!areaEnabled && !terytEnabled && !frequencyEnabled) {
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

    const values = {
      name: trimmedName,
      channel_type: channelType,
      center,
      radius_meters: radius,
      teryt_code: teryt,
      freq_min_hz: freqMin,
      freq_max_hz: freqMax,
      event_types: orderedEventTypes,
      is_active: active,
    }

    try {
      if (watchdog) {
        const input: WatchdogUpdateInput = { ...values }
        if (shouldSubmitTarget) {
          input.target_endpoint = trimmedTarget
        }
        await updateWatchdog.mutateAsync({ id: watchdog.id, input })
        toast.success('Zmiany zostały zapisane.')
      } else {
        const input: WatchdogCreateInput = {
          ...values,
          target_endpoint: trimmedTarget,
        }
        await createWatchdog.mutateAsync(input)
        toast.success('Watchdog został utworzony.')
      }

      onOpenChange(false)
    } catch (submitError) {
      setError(
        watchdogErrorMessage(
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
      <DialogContent className="max-h-[90vh] overflow-y-auto sm:max-w-lg">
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

        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="watchdog-name">Nazwa</Label>
            <Input
              ref={nameRef}
              id="watchdog-name"
              value={name}
              aria-invalid={fieldErrors.name ? true : undefined}
              aria-describedby={
                fieldErrors.name ? 'watchdog-name-error' : undefined
              }
              onChange={(event) => {
                setName(event.target.value)
                clearFieldErrors('name')
              }}
              autoComplete="off"
            />
            <FieldError
              id="watchdog-name-error"
              message={fieldErrors.name}
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label id="watchdog-channel-label">Kanał</Label>
            <Select
              value={channelType}
              onValueChange={(value) => {
                setChannelType(value as WatchdogChannelType)
                clearFieldErrors('target')
              }}
            >
              <SelectTrigger
                aria-labelledby="watchdog-channel-label"
                className="w-full"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="DISCORD_WEBHOOK">Discord</SelectItem>
                <SelectItem value="TELEGRAM">Telegram</SelectItem>
              </SelectContent>
            </Select>
          </div>

          <div className="flex flex-col gap-1.5">
            <Label htmlFor="watchdog-target">Adres docelowy</Label>
            <Input
              ref={targetRef}
              id="watchdog-target"
              value={targetEndpoint}
              aria-invalid={fieldErrors.target ? true : undefined}
              aria-describedby={
                fieldErrors.target ? 'watchdog-target-error' : undefined
              }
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
            <FieldError
              id="watchdog-target-error"
              message={fieldErrors.target}
            />
          </div>

          <fieldset
            aria-invalid={fieldErrors.filters ? true : undefined}
            aria-describedby={
              fieldErrors.filters ? 'watchdog-filters-error' : undefined
            }
            className="flex flex-col gap-2"
          >
            <legend className="mb-1 text-sm font-medium">Filtry celu</legend>
            <p className="text-xs text-muted-foreground">
              Wybierz co najmniej jeden filtr. Wszystkie wybrane filtry muszą
              zostać spełnione.
            </p>
            <FieldError
              id="watchdog-filters-error"
              message={fieldErrors.filters}
            />

            <CheckboxField
              id="watchdog-area"
              label="Obszar"
              checked={areaEnabled}
              inputRef={areaCheckboxRef}
              invalid={Boolean(fieldErrors.filters)}
              describedBy={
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
              <div className="flex flex-col gap-3 pl-6">
                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="watchdog-lat">
                      Szerokość geograficzna
                    </Label>
                    <Input
                      ref={latitudeRef}
                      id="watchdog-lat"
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
                            : undefined
                      }
                      onChange={(event) =>
                        changeCoordinate('latitude', event.target.value)
                      }
                      autoComplete="off"
                    />
                    <FieldError
                      id="watchdog-latitude-error"
                      message={fieldErrors.latitude}
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="watchdog-lon">Długość geograficzna</Label>
                    <Input
                      ref={longitudeRef}
                      id="watchdog-lon"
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
                            : undefined
                      }
                      onChange={(event) =>
                        changeCoordinate('longitude', event.target.value)
                      }
                      autoComplete="off"
                    />
                    <FieldError
                      id="watchdog-longitude-error"
                      message={fieldErrors.longitude}
                    />
                  </div>
                </div>
                <FieldError
                  id="watchdog-coordinates-error"
                  message={fieldErrors.coordinates}
                />
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-radius">Promień (m)</Label>
                  <Input
                    ref={radiusRef}
                    id="watchdog-radius"
                    inputMode="numeric"
                    value={radiusMeters}
                    aria-invalid={fieldErrors.radius ? true : undefined}
                    aria-describedby={
                      fieldErrors.radius
                        ? 'watchdog-radius-error'
                        : undefined
                    }
                    onChange={(event) => {
                      setRadiusMeters(event.target.value)
                      clearFieldErrors('radius')
                    }}
                    autoComplete="off"
                  />
                  <p className="text-xs text-muted-foreground">
                    Od 100 do 500000 metrów. Domyślnie 50 km.
                  </p>
                  <FieldError
                    id="watchdog-radius-error"
                    message={fieldErrors.radius}
                  />
                </div>
              </div>
            ) : null}

            <CheckboxField
              id="watchdog-teryt"
              label="TERYT"
              checked={terytEnabled}
              onCheckedChange={(checked) => {
                setTerytEnabled(checked)
                clearFieldErrors('filters', 'teryt')
              }}
            />
            {terytEnabled ? (
              <div className="flex flex-col gap-1.5 pl-6">
                <Label htmlFor="watchdog-teryt-code">Kod TERYT</Label>
                <Input
                  ref={terytRef}
                  id="watchdog-teryt-code"
                  inputMode="numeric"
                  value={terytCode}
                  aria-invalid={fieldErrors.teryt ? true : undefined}
                  aria-describedby={
                    fieldErrors.teryt
                      ? 'watchdog-teryt-error'
                      : undefined
                  }
                  onChange={(event) => {
                    setTerytCode(event.target.value)
                    clearFieldErrors('teryt')
                  }}
                  autoComplete="off"
                />
                <p className="text-xs text-muted-foreground">
                  TERYT pasuje wyłącznie do stacji i kanałów UKE. Przemienniki
                  live nie mają kodu TERYT.
                </p>
                <FieldError
                  id="watchdog-teryt-error"
                  message={fieldErrors.teryt}
                />
              </div>
            ) : null}

            <CheckboxField
              id="watchdog-frequency"
              label="Częstotliwość"
              checked={frequencyEnabled}
              onCheckedChange={(checked) => {
                setFrequencyEnabled(checked)
                clearFieldErrors('filters', 'freqMin', 'freqMax')
              }}
            />
            {frequencyEnabled ? (
              <div className="grid gap-3 pl-6 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-freq-min">
                    Częstotliwość od (MHz)
                  </Label>
                  <Input
                    ref={freqMinRef}
                    id="watchdog-freq-min"
                    inputMode="decimal"
                    value={freqMinMhz}
                    aria-invalid={fieldErrors.freqMin ? true : undefined}
                    aria-describedby={
                      fieldErrors.freqMin
                        ? 'watchdog-freq-min-error'
                        : undefined
                    }
                    onChange={(event) => {
                      setFreqMinMhz(event.target.value)
                      clearFieldErrors('freqMin')
                    }}
                    autoComplete="off"
                  />
                  <FieldError
                    id="watchdog-freq-min-error"
                    message={fieldErrors.freqMin}
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-freq-max">
                    Częstotliwość do (MHz)
                  </Label>
                  <Input
                    ref={freqMaxRef}
                    id="watchdog-freq-max"
                    inputMode="decimal"
                    value={freqMaxMhz}
                    aria-invalid={fieldErrors.freqMax ? true : undefined}
                    aria-describedby={
                      fieldErrors.freqMax
                        ? 'watchdog-freq-max-error'
                        : undefined
                    }
                    onChange={(event) => {
                      setFreqMaxMhz(event.target.value)
                      clearFieldErrors('freqMax')
                    }}
                    autoComplete="off"
                  />
                  <FieldError
                    id="watchdog-freq-max-error"
                    message={fieldErrors.freqMax}
                  />
                </div>
              </div>
            ) : null}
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
            className="flex flex-col gap-2 rounded-lg outline-none focus:ring-3 focus:ring-ring/50 focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            <legend className="mb-1 text-sm font-medium">
              Typy zdarzeń
            </legend>
            {WATCHDOG_EVENT_GROUPS.map((group) => (
              <div key={group.label} className="flex flex-col gap-2">
                <p className="text-sm font-medium">{group.label}</p>
                <div className="grid gap-2 sm:grid-cols-2">
                  {group.types.map((type) => (
                    <CheckboxField
                      key={type}
                      id={`watchdog-event-${type}`}
                      label={WATCHDOG_EVENT_LABELS[type] ?? type}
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
            <FieldError
              id="watchdog-event-types-error"
              message={fieldErrors.eventTypes}
            />
          </fieldset>

          <CheckboxField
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
