import { useEffect, useId, useRef, useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { BookOpen, Check, Copy, MapPin } from 'lucide-react'

import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { SegmentedControl } from '@/components/ui/segmented-control'
import { LazyHelpDialog } from '@/features/help/LazyHelpDialog'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  buildMapSearch,
  emptyMapSearch,
} from '@/features/map/mapSearch'
import { formatBearing, formatKm, formatMeters } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { Audibility, GeoPoint } from '@/types/api'

import {
  formatDms,
  haversineMeters,
  initialBearingDeg,
  latLonToMaidenhead,
  maidenheadToLatLon,
  parseCoordinate,
} from './geoMath'
import {
  classifyAudibility,
  erpDbwToEirpDbm,
  fsplDb,
  receivedPowerDbm,
} from './linkBudget'

export const TOOLS_VALIDATION_MESSAGES = {
  latitude: 'Szerokość geograficzna musi być liczbą od -90 do 90.',
  longitude: 'Długość geograficzna musi być liczbą od -180 do 180.',
  locator:
    'Lokator Maidenhead musi mieć parzystą długość i poprawne znaki (np. KO02MF).',
  coordinate:
    'Podaj współrzędne w formacie dziesiętnym (np. 52.2297, 21.0122) lub w stopniach (np. 52°13\'46.9"N 21°00\'44.0"E).',
  frequency: 'Częstotliwość musi być liczbą większą od zera.',
  distance: 'Odległość musi być liczbą większą od zera.',
  power: 'Moc nadawcy musi być liczbą.',
  sensitivity: 'Czułość musi być liczbą.',
  gain: 'Zysk anteny musi być liczbą.',
  loss: 'Straty muszą być liczbą.',
  point: 'Podaj współrzędne lub lokator Maidenhead.',
} as const

const AUDIBILITY_TONE: Record<Audibility, StatusTone> = {
  AUDIBLE: 'success',
  MARGINAL: 'warning',
  OUT_OF_RANGE: 'danger',
}

function parseNumber(raw: string): number | null {
  const trimmed = raw.trim().replace(',', '.')

  if (!trimmed) {
    return null
  }

  const value = Number(trimmed)

  return Number.isFinite(value) ? value : null
}

function formatDecimal(value: number | null, digits = 2): string {
  if (value === null || !Number.isFinite(value)) {
    return '—'
  }

  return value.toFixed(digits).replace('.', ',')
}

function formatCoordinatePair(point: GeoPoint): string {
  return `${point.lat.toFixed(5)}, ${point.lon.toFixed(5)}`
}

function formatDmsPair(point: GeoPoint): string {
  return `${formatDms(point.lat, 'lat')} ${formatDms(point.lon, 'lon')}`
}

function safeLocator(point: GeoPoint): string {
  try {
    return latLonToMaidenhead(point.lat, point.lon, 6)
  } catch {
    return '—'
  }
}

function parsePointOrLocator(raw: string): GeoPoint | null {
  const parsed = parseCoordinate(raw)
  if (parsed) {
    return parsed
  }

  return maidenheadToLatLon(raw)
}

function mapLinkFor(point: GeoPoint): string {
  const search = buildMapSearch({
    ...emptyMapSearch(),
    lat: point.lat,
    lon: point.lon,
    z: 11,
  }).toString()

  return search ? `/map?${search}` : '/map'
}

function formatDistance(meters: number): string {
  return meters < 1000 ? formatMeters(meters) : formatKm(meters / 1000)
}

function ToolCard({
  id,
  title,
  description,
  children,
}: {
  id: string
  title: string
  description: string
  children: ReactNode
}) {
  const headingId = `${id}-title`

  return (
    <Card className="min-w-0 gap-4 py-4">
      <CardHeader className="gap-1 px-4">
        <CardTitle as="h2" id={headingId} className="text-base font-semibold">
          {title}
        </CardTitle>
        <CardDescription>{description}</CardDescription>
      </CardHeader>
      <CardContent className="min-w-0 px-4">{children}</CardContent>
    </Card>
  )
}

function ResultRow({
  label,
  testId,
  children,
}: {
  label: string
  testId?: string
  children: ReactNode
}) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd
        data-testid={testId}
        className="min-w-0 text-sm break-words tabular-nums"
      >
        {children}
      </dd>
    </div>
  )
}

function CopyButton({
  text,
  label,
}: {
  text: string
  label: string
}) {
  const [copied, setCopied] = useState(false)
  const [feedback, setFeedback] = useState('')
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const statusId = useId()

  useEffect(() => {
    return () => {
      if (timerRef.current !== null) {
        clearTimeout(timerRef.current)
      }
    }
  }, [])

  async function handleCopy() {
    if (!text) {
      return
    }

    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('clipboard unavailable')
      }
      await navigator.clipboard.writeText(text)
      setCopied(true)
      setFeedback('Skopiowano do schowka.')
    } catch {
      setCopied(false)
      setFeedback('Nie udało się skopiować do schowka.')
    }

    if (timerRef.current !== null) {
      clearTimeout(timerRef.current)
    }
    timerRef.current = setTimeout(() => {
      setCopied(false)
      setFeedback('')
    }, 2000)
  }

  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-2">
      <Button
        type="button"
        variant="outline"
        size="sm"
        className="pointer-coarse:min-h-11"
        aria-label={label}
        aria-describedby={feedback ? statusId : undefined}
        disabled={!text}
        onClick={() => void handleCopy()}
      >
        {copied ? (
          <Check aria-hidden="true" />
        ) : (
          <Copy aria-hidden="true" />
        )}
        Kopiuj
      </Button>
      <span
        id={statusId}
        role="status"
        aria-live="polite"
        className="text-xs break-words text-muted-foreground"
      >
        {feedback}
      </span>
    </span>
  )
}

function MaidenheadCard() {
  const [latInput, setLatInput] = useState('52.2297')
  const [lonInput, setLonInput] = useState('21.0122')
  const [precision, setPrecision] = useState<'4' | '6' | '8'>('6')
  const [locatorInput, setLocatorInput] = useState('KO02mf')

  const lat = parseNumber(latInput)
  const lon = parseNumber(lonInput)
  const latError =
    lat === null || lat < -90 || lat > 90
      ? TOOLS_VALIDATION_MESSAGES.latitude
      : undefined
  const lonError =
    lon === null || lon < -180 || lon > 180
      ? TOOLS_VALIDATION_MESSAGES.longitude
      : undefined
  const validPoint =
    lat !== null && lon !== null && !latError && !lonError
      ? { lat, lon }
      : null
  const locator =
    validPoint !== null
      ? latLonToMaidenhead(
          validPoint.lat,
          validPoint.lon,
          Number(precision) as 4 | 6 | 8,
        )
      : null

  const centre = maidenheadToLatLon(locatorInput)
  const locatorError = centre ? undefined : TOOLS_VALIDATION_MESSAGES.locator

  return (
    <ToolCard
      id="tools-maidenhead"
      title="Lokator Maidenhead"
      description="Przelicz współrzędne geograficzne na lokator Maidenhead i odwrotnie."
    >
      <div className="flex min-w-0 flex-col gap-3">
        <div className="grid min-w-0 gap-3 min-[420px]:grid-cols-2">
          <Field
            id="tools-lat"
            label="Szerokość geograficzna"
            error={latError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={latInput}
                onChange={(event) => setLatInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
          <Field
            id="tools-lon"
            label="Długość geograficzna"
            error={lonError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={lonInput}
                onChange={(event) => setLonInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
          <Field id="tools-precision" label="Precyzja" className="min-w-0">
            {({ id, ...controlProps }) => (
              <Select
                value={precision}
                onValueChange={(value) =>
                  setPrecision(value as '4' | '6' | '8')
                }
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  className="pointer-coarse:min-h-11 w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value="4">4 znaki</SelectItem>
                  <SelectItem value="6">6 znaków</SelectItem>
                  <SelectItem value="8">8 znaków</SelectItem>
                </SelectContent>
              </Select>
            )}
          </Field>
        </div>

        <dl className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-border bg-muted/30 p-3">
          <ResultRow label="Lokator" testId="tools-locator-output">
            <span className="font-mono">{locator ?? '—'}</span>
          </ResultRow>
        </dl>
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <CopyButton text={locator ?? ''} label="Kopiuj lokator" />
          {validPoint ? (
            <Button
              asChild
              variant="outline"
              size="sm"
              className="pointer-coarse:min-h-11"
            >
              <Link to={mapLinkFor(validPoint)}>
                <MapPin aria-hidden="true" />
                Pokaż na mapie
              </Link>
            </Button>
          ) : null}
        </div>

        <div className="flex min-w-0 flex-col gap-3 border-t border-border pt-3">
          <Field
            id="tools-locator"
            label="Lokator Maidenhead"
            error={locatorError}
            hint="Wpisz np. KO02mf lub JO90xb."
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={locatorInput}
                onChange={(event) => setLocatorInput(event.target.value)}
                autoComplete="off"
                className="font-mono"
              />
            )}
          </Field>
          <dl className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-border bg-muted/30 p-3">
            <ResultRow
              label="Środek kwadratu (szerokość, długość)"
              testId="tools-locator-center"
            >
              {centre ? formatCoordinatePair(centre) : '—'}
            </ResultRow>
          </dl>
          <CopyButton
            text={centre ? formatCoordinatePair(centre) : ''}
            label="Kopiuj współrzędne lokatora"
          />
        </div>
      </div>
    </ToolCard>
  )
}

function CoordinatesCard() {
  const [coordinateInput, setCoordinateInput] = useState(
    '52.2297, 21.0122',
  )
  const parsed = parseCoordinate(coordinateInput)
  const error = parsed ? undefined : TOOLS_VALIDATION_MESSAGES.coordinate
  const decimalText = parsed ? formatCoordinatePair(parsed) : ''
  const dmsText = parsed ? formatDmsPair(parsed) : ''

  return (
    <ToolCard
      id="tools-coordinates"
      title="Współrzędne"
      description="Konwertuj współrzędne dziesiętne na stopnie, minuty i sekundy oraz odwrotnie."
    >
      <div className="flex min-w-0 flex-col gap-3">
        <Field
          id="tools-coordinate-input"
          label="Współrzędne (dziesiętne lub DMS)"
          error={error}
          hint={`Wpisz np. 52.2297, 21.0122 lub 52°13'46.9"N 21°00'44.0"E.`}
        >
          {({ id, ...controlProps }) => (
            <Input
              {...controlProps}
              id={id}
              value={coordinateInput}
              onChange={(event) => setCoordinateInput(event.target.value)}
              autoComplete="off"
            />
          )}
        </Field>

        <dl className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-border bg-muted/30 p-3">
          <ResultRow label="Dziesiętne" testId="tools-coord-decimal">
            <span className="font-mono">{decimalText || '—'}</span>
          </ResultRow>
          <ResultRow label="DMS" testId="tools-coord-dms">
            <span className="font-mono">{dmsText || '—'}</span>
          </ResultRow>
        </dl>

        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <CopyButton text={decimalText} label="Kopiuj współrzędne" />
          <CopyButton text={dmsText} label="Kopiuj DMS" />
        </div>
      </div>
    </ToolCard>
  )
}

const POWER_SOURCES = [
  { value: 'erp' as const, label: 'ERP (dBW)' },
  { value: 'eirp' as const, label: 'EIRP (dBm)' },
]

function LinkBudgetCard() {
  const [frequencyInput, setFrequencyInput] = useState('100')
  const [frequencyUnit, setFrequencyUnit] = useState<'MHz' | 'Hz'>('MHz')
  const [distanceInput, setDistanceInput] = useState('10')
  const [source, setSource] = useState<'erp' | 'eirp'>('erp')
  const [powerInput, setPowerInput] = useState('20')
  const [sensitivityInput, setSensitivityInput] = useState('-100')
  const [gainInput, setGainInput] = useState('0')
  const [lossInput, setLossInput] = useState('0')

  const frequency = parseNumber(frequencyInput)
  const distance = parseNumber(distanceInput)
  const power = parseNumber(powerInput)
  const sensitivity = parseNumber(sensitivityInput)
  const gain = parseNumber(gainInput)
  const loss = parseNumber(lossInput)

  const frequencyError =
    frequency === null || frequency <= 0
      ? TOOLS_VALIDATION_MESSAGES.frequency
      : undefined
  const distanceError =
    distance === null || distance <= 0
      ? TOOLS_VALIDATION_MESSAGES.distance
      : undefined
  const powerError = power === null ? TOOLS_VALIDATION_MESSAGES.power : undefined
  const sensitivityError =
    sensitivity === null ? TOOLS_VALIDATION_MESSAGES.sensitivity : undefined
  const gainError = gain === null ? TOOLS_VALIDATION_MESSAGES.gain : undefined
  const lossError = loss === null ? TOOLS_VALIDATION_MESSAGES.loss : undefined

  const valid =
    !frequencyError &&
    !distanceError &&
    !powerError &&
    !sensitivityError &&
    !gainError &&
    !lossError

  let eirpDbm: number | null = null
  let fspl: number | null = null
  let received: number | null = null
  let audibility: Audibility | null = null

  if (valid) {
    const freqHz =
      frequencyUnit === 'MHz' ? frequency! * 1_000_000 : frequency!
    eirpDbm = source === 'erp' ? erpDbwToEirpDbm(power!) : power!
    fspl = fsplDb(distance!, freqHz)
    received = receivedPowerDbm({
      eirpDbm,
      distanceKm: distance!,
      freqHz,
      gainDbi: gain!,
      lossDb: loss!,
    })
    audibility = classifyAudibility(received, sensitivity!)
  }

  return (
    <ToolCard
      id="tools-link-budget"
      title="Budżet łącza"
      description="Oblicz EIRP, straty wolnej przestrzeni, moc odbioru i słyszalność sygnału."
    >
      <div className="flex min-w-0 flex-col gap-3">
        <div className="flex min-w-0 flex-col gap-2">
          <p className="text-xs font-medium text-muted-foreground">
            Jednostka częstotliwości
          </p>
          <SegmentedControl
            value={frequencyUnit}
            onValueChange={setFrequencyUnit}
            options={[
              { value: 'MHz', label: 'MHz' },
              { value: 'Hz', label: 'Hz' },
            ]}
            ariaLabel="Jednostka częstotliwości"
          />
          <Field
            id="tools-frequency"
            label={`Częstotliwość (${frequencyUnit})`}
            error={frequencyError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={frequencyInput}
                onChange={(event) => setFrequencyInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
        </div>

        <div className="grid min-w-0 gap-3 min-[420px]:grid-cols-2">
          <Field
            id="tools-distance"
            label="Odległość (km)"
            error={distanceError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={distanceInput}
                onChange={(event) => setDistanceInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>

          <Field
            id="tools-power"
            label={source === 'erp' ? 'ERP (dBW)' : 'EIRP (dBm)'}
            error={powerError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={powerInput}
                onChange={(event) => setPowerInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>

          <Field
            id="tools-sensitivity"
            label="Czułość (dBm)"
            error={sensitivityError}
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={sensitivityInput}
                onChange={(event) =>
                  setSensitivityInput(event.target.value)
                }
                autoComplete="off"
              />
            )}
          </Field>

          <Field id="tools-gain" label="Zysk anteny (dBi)" error={gainError}>
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={gainInput}
                onChange={(event) => setGainInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>

          <Field id="tools-loss" label="Straty (dB)" error={lossError}>
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                inputMode="decimal"
                value={lossInput}
                onChange={(event) => setLossInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
        </div>

        <div className="flex min-w-0 flex-col gap-2">
          <p className="text-xs font-medium text-muted-foreground">
            Źródło mocy nadawcy
          </p>
          <SegmentedControl
            value={source}
            onValueChange={setSource}
            options={POWER_SOURCES}
            ariaLabel="Źródło mocy nadawcy"
          />
        </div>

        <dl className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-border bg-muted/30 p-3 min-[420px]:grid-cols-2">
          <ResultRow label="EIRP" testId="tools-link-eirp">
            {eirpDbm !== null ? `${formatDecimal(eirpDbm)} dBm` : '—'}
          </ResultRow>
          <ResultRow label="Strata FSPL" testId="tools-link-fspl">
            {fspl !== null ? `${formatDecimal(fspl)} dB` : '—'}
          </ResultRow>
          <ResultRow label="Moc odbioru" testId="tools-link-received">
            {received !== null ? `${formatDecimal(received)} dBm` : '—'}
          </ResultRow>
          <div className="flex min-w-0 flex-col gap-0.5">
            <dt className="text-xs text-muted-foreground">Słyszalność</dt>
            <dd className="min-w-0">
              <StatusBadge
                tone={audibility ? AUDIBILITY_TONE[audibility] : 'neutral'}
              >
                <span data-testid="tools-link-audibility">
                  {audibility ? labelOf('audibility', audibility) : '—'}
                </span>
              </StatusBadge>
            </dd>
          </div>
        </dl>
      </div>
    </ToolCard>
  )
}

function DistanceAzimuthCard() {
  const [pointAInput, setPointAInput] = useState('52.2297, 21.0122')
  const [pointBInput, setPointBInput] = useState('50.0647, 19.945')

  const pointA = parsePointOrLocator(pointAInput)
  const pointB = parsePointOrLocator(pointBInput)
  const pointAError = pointA ? undefined : TOOLS_VALIDATION_MESSAGES.point
  const pointBError = pointB ? undefined : TOOLS_VALIDATION_MESSAGES.point

  const meters =
    pointA && pointB ? haversineMeters(pointA, pointB) : null
  const bearingAB =
    pointA && pointB ? initialBearingDeg(pointA, pointB) : null
  const bearingBA =
    pointA && pointB ? initialBearingDeg(pointB, pointA) : null
  const locators =
    pointA && pointB ? `${safeLocator(pointA)} / ${safeLocator(pointB)}` : '—'

  return (
    <ToolCard
      id="tools-distance-azimuth"
      title="Odległość i azymut"
      description="Oblicz odległość i azymut między dwoma punktami lub lokatorami."
    >
      <div className="flex min-w-0 flex-col gap-3">
        <div className="grid min-w-0 gap-3 min-[420px]:grid-cols-2">
          <Field
            id="tools-point-a"
            label="Punkt A"
            error={pointAError}
            hint="Współrzędne lub lokator Maidenhead."
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={pointAInput}
                onChange={(event) => setPointAInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
          <Field
            id="tools-point-b"
            label="Punkt B"
            error={pointBError}
            hint="Współrzędne lub lokator Maidenhead."
          >
            {({ id, ...controlProps }) => (
              <Input
                {...controlProps}
                id={id}
                value={pointBInput}
                onChange={(event) => setPointBInput(event.target.value)}
                autoComplete="off"
              />
            )}
          </Field>
        </div>

        <dl className="grid min-w-0 grid-cols-1 gap-2 rounded-lg border border-border bg-muted/30 p-3 min-[420px]:grid-cols-2">
          <ResultRow label="Dystans" testId="tools-distance">
            {meters !== null ? formatDistance(meters) : '—'}
          </ResultRow>
          <ResultRow label="Azymut A → B" testId="tools-azimuth-ab">
            {bearingAB !== null ? formatBearing(bearingAB) : '—'}
          </ResultRow>
          <ResultRow label="Azymut B → A" testId="tools-azimuth-ba">
            {bearingBA !== null ? formatBearing(bearingBA) : '—'}
          </ResultRow>
          <ResultRow label="Lokatory" testId="tools-point-locators">
            <span className="font-mono">{locators}</span>
          </ResultRow>
        </dl>
      </div>
    </ToolCard>
  )
}

/** Client-side RF toolbox. No section calls the API. */
export function ToolsPage() {
  const [helpOpen, setHelpOpen] = useState(false)
  const [helpMounted, setHelpMounted] = useState(false)
  const helpTriggerRef = useRef<HTMLButtonElement>(null)

  return (
    <section
      data-testid="tools-page"
      aria-label="Narzędzia"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Narzędzia"
        description="Kalkulatory RF i przeliczniki współrzędnych działające w całości w przeglądarce. Wyniki przeliczają się na bieżąco."
        actions={
          <Button
            ref={helpTriggerRef}
            type="button"
            variant="outline"
            size="sm"
            onClick={() => {
              setHelpMounted(true)
              setHelpOpen(true)
            }}
          >
            <BookOpen aria-hidden="true" />
            Słowniczek pojęć
          </Button>
        }
      />

      <div className="grid min-w-0 gap-4 xl:grid-cols-2">
        <MaidenheadCard />
        <CoordinatesCard />
        <LinkBudgetCard />
        <DistanceAzimuthCard />
      </div>

      {helpMounted ? (
        <LazyHelpDialog
          open={helpOpen}
          onOpenChange={setHelpOpen}
          initialTab="glossary"
          onCloseAutoFocus={(event) => {
            if (helpTriggerRef.current?.isConnected) {
              event.preventDefault()
              helpTriggerRef.current.focus({ preventScroll: true })
            }
          }}
        />
      ) : null}
    </section>
  )
}
