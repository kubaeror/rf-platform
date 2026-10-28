import type { ChangeEvent, ReactNode } from 'react'

import { Input } from '@/components/ui/input'
import { Label } from '@/components/ui/label'
import { SOURCE_TYPES } from '@/features/stations/StationFilters'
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

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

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
    <Field id={id} label={label} error={error}>
      <Input
        id={id}
        type="number"
        inputMode="decimal"
        value={value}
        min={min}
        max={max}
        step={step}
        aria-invalid={error ? true : undefined}
        aria-describedby={error ? `${id}-error` : undefined}
        onChange={(event) => onChange(event.target.value)}
        className="max-lg:min-h-11"
      />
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
  function handleSelect(
    key: 'status' | 'sourceType',
    event: ChangeEvent<HTMLSelectElement>,
  ) {
    onChange({ [key]: event.target.value })
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="grid grid-cols-2 gap-2">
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
        <Field id="scan-modulation" label="Modulacja">
          <Input
            id="scan-modulation"
            value={value.modulation}
            placeholder="np. FM"
            onChange={(event) =>
              onChange({ modulation: event.target.value })
            }
            className="max-lg:min-h-11"
          />
        </Field>
        <Field id="scan-status" label="Status kanału">
          <select
            id="scan-status"
            aria-label="Status kanału"
            value={value.status}
            onChange={(event) => handleSelect('status', event)}
            className={SELECT_CLASS}
          >
            <option value="">Status: wszystkie</option>
            {SCAN_STATUSES.map((status) => (
              <option key={status.value} value={status.value}>
                {status.label}
              </option>
            ))}
          </select>
        </Field>
        <Field id="scan-source" label="Źródło">
          <select
            id="scan-source"
            aria-label="Źródło"
            value={value.sourceType}
            onChange={(event) => handleSelect('sourceType', event)}
            className={SELECT_CLASS}
          >
            <option value="">Źródło: wszystkie</option>
            {SOURCE_TYPES.map((sourceType) => (
              <option key={sourceType} value={sourceType}>
                {sourceType}
              </option>
            ))}
          </select>
        </Field>
      </div>

      <fieldset className="flex flex-col gap-2 rounded-lg border border-border p-2">
        <legend className="px-1 text-xs text-muted-foreground">
          Budżet łącza
        </legend>
        <div className="grid grid-cols-3 gap-2">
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
