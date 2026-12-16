import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { SOURCE_TYPES } from '@/features/stations/StationFilters'
import { labelOf } from '@/lib/labels'
import type { GeoPoint, ScanParams } from '@/types/api'

/** Scanner form state; every value is the raw controlled-input string. */
export interface ScanFormValues {
  lat: string
  lon: string
  radiusKm: string
  freqMinMhz: string
  freqMaxMhz: string
  modulation: string
  status: string
  sourceType: string
  sensitivityDbm: string
  gainDbi: string
  lossDb: string
}

export type ScanFormErrors = Partial<Record<keyof ScanFormValues, string>>

export const SCAN_STATUSES = [
  { value: 'ACTIVE', label: 'Aktywna' },
  { value: 'EXPIRED', label: 'Wygasła' },
] as const

export const DEFAULT_RADIUS_KM = 50
export const MIN_RADIUS_KM = 1
export const MAX_RADIUS_KM = 500

const ALL_VALUE = '__all__'

/** Initial form values, anchored on the receiver point. */
export function initialScanFormValues(
  point: GeoPoint,
  radiusKm = DEFAULT_RADIUS_KM,
): ScanFormValues {
  return {
    lat: String(point.lat),
    lon: String(point.lon),
    radiusKm: String(radiusKm),
    freqMinMhz: '',
    freqMaxMhz: '',
    modulation: '',
    status: '',
    sourceType: '',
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

function isInvalidNumber(value: number | undefined): boolean {
  return value === undefined || Number.isNaN(value)
}

/**
 * Validate the scanner form and convert MHz to Hz.
 *
 * Returns `params: null` whenever any field is invalid so a submit never
 * reaches the API with bad input.
 */
export function validateScanForm(values: ScanFormValues): {
  errors: ScanFormErrors
  params: ScanParams | null
} {
  const errors: ScanFormErrors = {}

  const lat = parseNumber(values.lat)
  if (isInvalidNumber(lat) || lat! < -90 || lat! > 90) {
    errors.lat = 'Szerokość geograficzna musi być liczbą od -90 do 90.'
  }

  const lon = parseNumber(values.lon)
  if (isInvalidNumber(lon) || lon! < -180 || lon! > 180) {
    errors.lon = 'Długość geograficzna musi być liczbą od -180 do 180.'
  }

  const radius = parseNumber(values.radiusKm)
  if (
    isInvalidNumber(radius) ||
    radius! < MIN_RADIUS_KM ||
    radius! > MAX_RADIUS_KM
  ) {
    errors.radiusKm = 'Promień musi być liczbą od 1 do 500 km.'
  }

  const freqMin = parseNumber(values.freqMinMhz)
  if (freqMin !== undefined && (Number.isNaN(freqMin) || freqMin < 0)) {
    errors.freqMinMhz = 'Częstotliwość musi być liczbą nieujemną.'
  }

  const freqMax = parseNumber(values.freqMaxMhz)
  if (freqMax !== undefined && (Number.isNaN(freqMax) || freqMax < 0)) {
    errors.freqMaxMhz = 'Częstotliwość musi być liczbą nieujemną.'
  }

  if (
    !errors.freqMinMhz &&
    !errors.freqMaxMhz &&
    freqMin !== undefined &&
    freqMax !== undefined &&
    freqMin > freqMax
  ) {
    errors.freqMinMhz =
      'Częstotliwość minimalna nie może przekraczać maksymalnej.'
  }

  const sensitivity = parseNumber(values.sensitivityDbm)
  if (sensitivity !== undefined && Number.isNaN(sensitivity)) {
    errors.sensitivityDbm = 'Podaj poprawną liczbę.'
  }

  const gain = parseNumber(values.gainDbi)
  if (gain !== undefined && Number.isNaN(gain)) {
    errors.gainDbi = 'Podaj poprawną liczbę.'
  }

  const loss = parseNumber(values.lossDb)
  if (loss !== undefined && Number.isNaN(loss)) {
    errors.lossDb = 'Podaj poprawną liczbę.'
  }

  if (Object.keys(errors).length > 0) {
    return { errors, params: null }
  }

  const params: ScanParams = {
    lat: lat!,
    lon: lon!,
    radius_km: radius!,
    modulation: values.modulation.trim() || undefined,
    status: values.status || undefined,
    source_type: values.sourceType || undefined,
  }

  if (freqMin !== undefined) {
    params.freq_min_hz = Math.round(freqMin * 1_000_000)
  }
  if (freqMax !== undefined) {
    params.freq_max_hz = Math.round(freqMax * 1_000_000)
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

export interface ScanFiltersProps {
  value: ScanFormValues
  errors: ScanFormErrors
  onChange: (next: Partial<ScanFormValues>) => void
}

export function ScanFilters({
  value,
  errors,
  onChange,
}: ScanFiltersProps) {
  return (
    <div className="flex min-w-0 flex-col gap-3">
      <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-2">
        <NumberField
          id="scan-lat"
          label="Szerokość geograficzna"
          value={value.lat}
          error={errors.lat}
          min={-90}
          max={90}
          step={0.000001}
          onChange={(lat) => onChange({ lat })}
        />
        <NumberField
          id="scan-lon"
          label="Długość geograficzna"
          value={value.lon}
          error={errors.lon}
          min={-180}
          max={180}
          step={0.000001}
          onChange={(lon) => onChange({ lon })}
        />
        <NumberField
          id="scan-radius"
          label="Promień (km)"
          value={value.radiusKm}
          error={errors.radiusKm}
          min={MIN_RADIUS_KM}
          max={MAX_RADIUS_KM}
          step={1}
          onChange={(radiusKm) => onChange({ radiusKm })}
        />
        <NumberField
          id="scan-freq-min"
          label="Częstotliwość od (MHz)"
          value={value.freqMinMhz}
          error={errors.freqMinMhz}
          min={0}
          step={0.000001}
          onChange={(freqMinMhz) => onChange({ freqMinMhz })}
        />
        <NumberField
          id="scan-freq-max"
          label="Częstotliwość do (MHz)"
          value={value.freqMaxMhz}
          error={errors.freqMaxMhz}
          min={0}
          step={0.000001}
          onChange={(freqMaxMhz) => onChange({ freqMaxMhz })}
        />
        <Field id="scan-modulation" label="Modulacja" className="min-w-0">
          {(controlProps) => (
            <Input
              {...controlProps}
              value={value.modulation}
              placeholder="np. FM"
              onChange={(event) =>
                onChange({ modulation: event.target.value })
              }
            />
          )}
        </Field>
        <Field id="scan-status" label="Status kanału" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={value.status || ALL_VALUE}
              onValueChange={(next) =>
                onChange({ status: next === ALL_VALUE ? '' : next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Status kanału"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>
                  Status: wszystkie
                </SelectItem>
                {SCAN_STATUSES.map((status) => (
                  <SelectItem key={status.value} value={status.value}>
                    {status.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field id="scan-source" label="Źródło" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={value.sourceType || ALL_VALUE}
              onValueChange={(next) =>
                onChange({ sourceType: next === ALL_VALUE ? '' : next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Źródło"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Źródło: wszystkie</SelectItem>
                {SOURCE_TYPES.map((sourceType) => (
                  <SelectItem key={sourceType} value={sourceType}>
                    {labelOf('sourceType', sourceType)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </div>

      <fieldset className="flex min-w-0 flex-col gap-2 rounded-lg border border-border p-2">
        <legend className="px-1 text-xs text-muted-foreground">
          Budżet łącza
        </legend>
        <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-3">
          <NumberField
            id="scan-sensitivity"
            label="Czułość (dBm)"
            value={value.sensitivityDbm}
            error={errors.sensitivityDbm}
            step={1}
            onChange={(sensitivityDbm) => onChange({ sensitivityDbm })}
          />
          <NumberField
            id="scan-gain"
            label="Zysk (dBi)"
            value={value.gainDbi}
            error={errors.gainDbi}
            step={0.1}
            onChange={(gainDbi) => onChange({ gainDbi })}
          />
          <NumberField
            id="scan-loss"
            label="Straty (dB)"
            value={value.lossDb}
            error={errors.lossDb}
            step={0.1}
            onChange={(lossDb) => onChange({ lossDb })}
          />
        </div>
      </fieldset>
    </div>
  )
}
