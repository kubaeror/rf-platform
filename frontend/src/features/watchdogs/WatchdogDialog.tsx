import { useEffect, useState } from 'react'
import type { FormEvent } from 'react'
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
import type {
  WatchdogChannelType,
  WatchdogCreateInput,
  WatchdogEventType,
  WatchdogSummary,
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

function CheckboxField({
  id,
  label,
  checked,
  onCheckedChange,
}: {
  id: string
  label: string
  checked: boolean
  onCheckedChange: (checked: boolean) => void
}) {
  return (
    <div className="flex items-center gap-2">
      <input
        id={id}
        type="checkbox"
        className="size-4 rounded border-input accent-primary"
        checked={checked}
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

  const isEdit = watchdog !== null && watchdog !== undefined
  const pending = createWatchdog.isPending || updateWatchdog.isPending

  useEffect(() => {
    setError(null)

    if (!open) {
      return
    }

    if (watchdog) {
      setName(watchdog.name)
      setChannelType(
        watchdog.channel_type === 'TELEGRAM'
          ? 'TELEGRAM'
          : 'DISCORD_WEBHOOK',
      )
      setTargetEndpoint(watchdog.target_endpoint ?? '')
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
  }, [open, watchdog])

  function toggleEventType(type: WatchdogEventType, checked: boolean) {
    setEventTypes((previous) =>
      checked
        ? [...previous, type]
        : previous.filter((value) => value !== type),
    )
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const trimmedName = name.trim()
    if (!trimmedName) {
      setError(WATCHDOG_VALIDATION_MESSAGES.nameRequired)
      return
    }
    if (trimmedName.length > 100) {
      setError(WATCHDOG_VALIDATION_MESSAGES.nameTooLong)
      return
    }

    const trimmedTarget = targetEndpoint.trim()
    if (!trimmedTarget) {
      setError(WATCHDOG_VALIDATION_MESSAGES.targetRequired)
      return
    }
    if (
      channelType === 'DISCORD_WEBHOOK' &&
      !validateDiscordWebhook(trimmedTarget)
    ) {
      setError(WATCHDOG_VALIDATION_MESSAGES.discordInvalid)
      return
    }
    if (channelType === 'TELEGRAM' && !validateTelegramTarget(trimmedTarget)) {
      setError(WATCHDOG_VALIDATION_MESSAGES.telegramInvalid)
      return
    }

    if (!areaEnabled && !terytEnabled && !frequencyEnabled) {
      setError(WATCHDOG_VALIDATION_MESSAGES.filterRequired)
      return
    }

    let center: { lat: number; lon: number } | null = null
    let radius: number | null = null
    if (areaEnabled) {
      if (!latitude.trim() || !longitude.trim()) {
        setError(WATCHDOG_VALIDATION_MESSAGES.areaCoordinatesRequired)
        return
      }

      const lat = parseNumber(latitude)
      if (lat === null || lat < -90 || lat > 90) {
        setError(WATCHDOG_VALIDATION_MESSAGES.latitudeInvalid)
        return
      }

      const lon = parseNumber(longitude)
      if (lon === null || lon < -180 || lon > 180) {
        setError(WATCHDOG_VALIDATION_MESSAGES.longitudeInvalid)
        return
      }

      const parsedRadius = Number(radiusMeters.trim())
      if (
        !Number.isInteger(parsedRadius) ||
        parsedRadius < 100 ||
        parsedRadius > 500_000
      ) {
        setError(WATCHDOG_VALIDATION_MESSAGES.radiusInvalid)
        return
      }

      center = { lat, lon }
      radius = parsedRadius
    }

    let teryt: string | null = null
    if (terytEnabled) {
      const trimmedTeryt = terytCode.trim()
      if (!/^\d{2,7}$/.test(trimmedTeryt)) {
        setError(WATCHDOG_VALIDATION_MESSAGES.terytInvalid)
        return
      }
      teryt = trimmedTeryt
    }

    let freqMin: number | null = null
    let freqMax: number | null = null
    if (frequencyEnabled) {
      if (!freqMinMhz.trim()) {
        setError(WATCHDOG_VALIDATION_MESSAGES.frequencyMinRequired)
        return
      }

      const minMhz = parseNumber(freqMinMhz)
      if (minMhz === null || minMhz <= 0) {
        setError(WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid)
        return
      }

      const maxMhz = freqMaxMhz.trim() ? parseNumber(freqMaxMhz) : null
      if (maxMhz !== null && maxMhz <= 0) {
        setError(WATCHDOG_VALIDATION_MESSAGES.frequencyInvalid)
        return
      }
      if (maxMhz !== null && minMhz > maxMhz) {
        setError(WATCHDOG_VALIDATION_MESSAGES.frequencyOrder)
        return
      }

      freqMin = Math.round(minMhz * 1_000_000)
      freqMax = maxMhz === null ? null : Math.round(maxMhz * 1_000_000)
    }

    const orderedEventTypes = WATCHDOG_EVENT_TYPES.filter((type) =>
      eventTypes.includes(type),
    )
    if (orderedEventTypes.length === 0) {
      setError(WATCHDOG_VALIDATION_MESSAGES.eventTypeRequired)
      return
    }

    const input: WatchdogCreateInput = {
      name: trimmedName,
      channel_type: channelType,
      target_endpoint: trimmedTarget,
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
        await updateWatchdog.mutateAsync({ id: watchdog.id, input })
        toast.success('Zmiany zostały zapisane.')
      } else {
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
            role="alert"
            className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
          >
            {error}
          </p>
        ) : null}

        <form className="flex flex-col gap-3" onSubmit={submit}>
          <div className="flex flex-col gap-1.5">
            <Label htmlFor="watchdog-name">Nazwa</Label>
            <Input
              id="watchdog-name"
              value={name}
              onChange={(event) => setName(event.target.value)}
              autoComplete="off"
            />
          </div>

          <div className="flex flex-col gap-1.5">
            <Label id="watchdog-channel-label">Kanał</Label>
            <Select
              value={channelType}
              onValueChange={(value) =>
                setChannelType(value as WatchdogChannelType)
              }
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
              id="watchdog-target"
              value={targetEndpoint}
              onChange={(event) => setTargetEndpoint(event.target.value)}
              placeholder={
                channelType === 'DISCORD_WEBHOOK'
                  ? 'https://discord.com/api/webhooks/…'
                  : '-1001234567890 lub @kanal'
              }
              autoComplete="off"
            />
            <p className="text-xs text-muted-foreground">
              {channelType === 'DISCORD_WEBHOOK'
                ? 'Wklej adres webhooka z ustawień kanału Discord.'
                : 'Podaj numeryczny identyfikator czatu lub nazwę kanału z prefiksem @.'}
            </p>
          </div>

          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">Filtry celu</legend>
            <p className="text-xs text-muted-foreground">
              Wybierz co najmniej jeden filtr. Wszystkie wybrane filtry muszą
              zostać spełnione.
            </p>

            <CheckboxField
              id="watchdog-area"
              label="Obszar"
              checked={areaEnabled}
              onCheckedChange={setAreaEnabled}
            />
            {areaEnabled ? (
              <div className="flex flex-col gap-3 pl-6">
                <div className="grid gap-3 sm:grid-cols-2">
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="watchdog-lat">
                      Szerokość geograficzna
                    </Label>
                    <Input
                      id="watchdog-lat"
                      inputMode="decimal"
                      value={latitude}
                      onChange={(event) => setLatitude(event.target.value)}
                      autoComplete="off"
                    />
                  </div>
                  <div className="flex flex-col gap-1.5">
                    <Label htmlFor="watchdog-lon">Długość geograficzna</Label>
                    <Input
                      id="watchdog-lon"
                      inputMode="decimal"
                      value={longitude}
                      onChange={(event) => setLongitude(event.target.value)}
                      autoComplete="off"
                    />
                  </div>
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-radius">Promień (m)</Label>
                  <Input
                    id="watchdog-radius"
                    inputMode="numeric"
                    value={radiusMeters}
                    onChange={(event) => setRadiusMeters(event.target.value)}
                    autoComplete="off"
                  />
                  <p className="text-xs text-muted-foreground">
                    Od 100 do 500000 metrów. Domyślnie 50 km.
                  </p>
                </div>
              </div>
            ) : null}

            <CheckboxField
              id="watchdog-teryt"
              label="TERYT"
              checked={terytEnabled}
              onCheckedChange={setTerytEnabled}
            />
            {terytEnabled ? (
              <div className="flex flex-col gap-1.5 pl-6">
                <Label htmlFor="watchdog-teryt-code">Kod TERYT</Label>
                <Input
                  id="watchdog-teryt-code"
                  inputMode="numeric"
                  value={terytCode}
                  onChange={(event) => setTerytCode(event.target.value)}
                  autoComplete="off"
                />
                <p className="text-xs text-muted-foreground">
                  TERYT pasuje wyłącznie do stacji i kanałów UKE. Przemienniki
                  live nie mają kodu TERYT.
                </p>
              </div>
            ) : null}

            <CheckboxField
              id="watchdog-frequency"
              label="Częstotliwość"
              checked={frequencyEnabled}
              onCheckedChange={setFrequencyEnabled}
            />
            {frequencyEnabled ? (
              <div className="grid gap-3 pl-6 sm:grid-cols-2">
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-freq-min">
                    Częstotliwość od (MHz)
                  </Label>
                  <Input
                    id="watchdog-freq-min"
                    inputMode="decimal"
                    value={freqMinMhz}
                    onChange={(event) => setFreqMinMhz(event.target.value)}
                    autoComplete="off"
                  />
                </div>
                <div className="flex flex-col gap-1.5">
                  <Label htmlFor="watchdog-freq-max">
                    Częstotliwość do (MHz)
                  </Label>
                  <Input
                    id="watchdog-freq-max"
                    inputMode="decimal"
                    value={freqMaxMhz}
                    onChange={(event) => setFreqMaxMhz(event.target.value)}
                    autoComplete="off"
                  />
                </div>
              </div>
            ) : null}
          </fieldset>

          <fieldset className="flex flex-col gap-2">
            <legend className="mb-1 text-sm font-medium">
              Typy zdarzeń
            </legend>
            <div className="grid gap-2 sm:grid-cols-2">
              {WATCHDOG_EVENT_TYPES.map((type) => (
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
