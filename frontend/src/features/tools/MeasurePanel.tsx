import { useEffect, useRef, useState } from 'react'
import { useNavigate } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { SegmentedControl } from '@/components/ui/segmented-control'
import {
  useMapUiActions,
  useMapUiMeasure,
} from '@/features/map/MapUiProvider'
import { MAP_POPOVER_OPEN_SHEET_SELECTOR } from '@/features/map/mapPopover'
import { ContextLinks } from '@/features/linkouts/ContextLinks'
import { formatBearing, formatKm, formatMeters } from '@/lib/format'
import type { GeoPoint } from '@/types/api'

import { haversineMeters, initialBearingDeg, latLonToMaidenhead } from './geoMath'

const MEASURE_MODES = [
  { value: 'distance' as const, label: 'Odległość' },
  { value: 'radius' as const, label: 'Promień' },
]

/** Open modal surfaces that own their own Escape handling. */
const OPEN_MODAL_SELECTOR = [
  MAP_POPOVER_OPEN_SHEET_SELECTOR,
  '[data-slot="dialog-content"][data-state="open"]',
  '[data-slot="alert-dialog-content"][data-state="open"]',
].join(', ')

function formatCoordinate(point: GeoPoint): string {
  return `${point.lat.toFixed(5)}, ${point.lon.toFixed(5)}`
}

function locatorFor(point: GeoPoint): string {
  try {
    return latLonToMaidenhead(point.lat, point.lon, 6)
  } catch {
    return '—'
  }
}

function formatDistance(meters: number): string {
  return meters < 1000 ? formatMeters(meters) : formatKm(meters / 1000)
}

function measureCoordinatesText(
  points: GeoPoint[],
  radiusMode: boolean,
): string {
  const selected = radiusMode ? points.slice(0, 1) : points

  if (selected.length === 0) {
    return ''
  }
  if (selected.length === 1) {
    return formatCoordinate(selected[0]!)
  }

  return selected
    .map(
      (point, index) =>
        `${index === 0 ? 'A' : 'B'}: ${formatCoordinate(point)}`,
    )
    .join('\n')
}

function parseDecimal(raw: string): number | null {
  const trimmed = raw.trim().replace(',', '.')

  if (!trimmed) {
    return null
  }

  const value = Number(trimmed)

  return Number.isFinite(value) ? value : null
}

/**
 * Floating map measurement panel. Shows live distance/radius results and
 * bridges a completed radius to the scanner or a prefilled watchdog.
 */
export function MeasurePanel() {
  const measure = useMapUiMeasure()
  const {
    startMeasure,
    setMeasureRadiusKm,
    clearMeasure,
    setScanPoint,
    setScanRadiusKm,
    setPanel,
    setPanelOpen,
    setMapTool,
  } = useMapUiActions()
  const navigate = useNavigate()

  const [copyFeedback, setCopyFeedback] = useState('')
  const copyTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)

  const radiusKm = measure?.radiusKm ?? null
  const [radiusInput, setRadiusInput] = useState(
    radiusKm !== null ? String(radiusKm) : '',
  )
  const [previousRadius, setPreviousRadius] = useState(radiusKm)

  if (previousRadius !== radiusKm) {
    setPreviousRadius(radiusKm)
    if (radiusKm !== null) {
      setRadiusInput(String(radiusKm))
    }
  }

  useEffect(() => {
    return () => {
      if (copyTimerRef.current !== null) {
        clearTimeout(copyTimerRef.current)
      }
    }
  }, [])

  useEffect(() => {
    if (!measure) {
      return
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape' || event.defaultPrevented) {
        return
      }

      // Let an open modal Sheet/Dialog consume its own Escape first.
      if (document.querySelector(OPEN_MODAL_SELECTOR)) {
        return
      }

      event.preventDefault()
      clearMeasure()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => window.removeEventListener('keydown', handleKeyDown)
  }, [clearMeasure, measure])

  if (!measure) {
    return null
  }

  const radiusMode = measure.mode === 'radius'
  const [pointA, pointB] = measure.points
  const centre = radiusMode ? pointA : null
  const distanceMeters =
    !radiusMode && pointA && pointB
      ? haversineMeters(pointA, pointB)
      : null
  const bearingAB =
    !radiusMode && pointA && pointB
      ? initialBearingDeg(pointA, pointB)
      : null
  const bearingBA =
    !radiusMode && pointA && pointB
      ? initialBearingDeg(pointB, pointA)
      : null

  const coordinatesText = measureCoordinatesText(measure.points, radiusMode)
  const linksPoint = radiusMode
    ? radiusKm !== null
      ? centre
      : null
    : pointB ?? null
  const parsedRadius = parseDecimal(radiusInput)
  const radiusError =
    parsedRadius === null || parsedRadius <= 0
      ? 'Promień musi być liczbą większą od zera.'
      : undefined
  const circleRadius = radiusKm ?? parsedRadius

  async function copyCoordinates() {
    if (!coordinatesText) {
      return
    }

    try {
      if (!navigator.clipboard?.writeText) {
        throw new Error('clipboard unavailable')
      }
      await navigator.clipboard.writeText(coordinatesText)
      setCopyFeedback('Skopiowano do schowka.')
    } catch {
      setCopyFeedback('Nie udało się skopiować do schowka.')
    }

    if (copyTimerRef.current !== null) {
      clearTimeout(copyTimerRef.current)
    }
    copyTimerRef.current = setTimeout(() => setCopyFeedback(''), 2000)
  }

  function handleScanArea() {
    if (!centre || radiusKm === null) {
      return
    }

    setScanPoint(centre)
    setScanRadiusKm(Math.min(500, Math.max(1, radiusKm)))
    setPanel('scanner')
    setPanelOpen(true)
    setMapTool('none')
  }

  function handleNewWatchdog() {
    if (!centre || radiusKm === null) {
      return
    }

    const radiusMeters = Math.min(
      500_000,
      Math.max(100, Math.round(radiusKm * 1000)),
    )
    navigate(
      `/watchdogs?new=1&lat=${centre.lat}&lon=${centre.lon}&radius_m=${radiusMeters}`,
    )
  }

  function changeRadius(raw: string) {
    setRadiusInput(raw)
    const value = parseDecimal(raw)
    if (value !== null && value > 0) {
      setMeasureRadiusKm(value)
    }
  }

  return (
    <section
      data-testid="measure-panel"
      aria-label="Pomiar na mapie"
      className="pointer-events-auto absolute inset-x-3 bottom-[calc(12rem+env(safe-area-inset-bottom))] z-30 flex max-h-[min(55dvh,calc(100dvh-24rem))] min-w-0 flex-col gap-2 overflow-y-auto rounded-xl border border-border bg-card/95 p-3 text-card-foreground shadow-lg backdrop-blur supports-backdrop-filter:bg-card/85 sm:inset-x-auto sm:bottom-[calc(8.75rem+env(safe-area-inset-bottom))] sm:left-3 sm:w-80 lg:bottom-[calc(5.5rem+env(safe-area-inset-bottom))]"
    >
      <div className="flex min-w-0 items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 className="text-sm font-semibold">Pomiar</h2>
          <p className="text-xs break-words text-muted-foreground">
            {radiusMode
              ? 'Zmierz promień obszaru na mapie.'
              : 'Zmierz odległość i azymut na mapie.'}
          </p>
        </div>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          className="pointer-coarse:min-h-11 shrink-0"
          onClick={clearMeasure}
        >
          Wyczyść
        </Button>
      </div>

      <SegmentedControl
        value={measure.mode}
        onValueChange={(next) => {
          if (next !== measure.mode) {
            startMeasure(next)
          }
        }}
        options={MEASURE_MODES}
        ariaLabel="Tryb pomiaru"
        className="w-fit"
      />

      {radiusMode ? (
        <div className="flex min-w-0 flex-col gap-2">
          {!centre ? (
            <p className="text-sm">Kliknij mapę, aby wskazać środek okręgu.</p>
          ) : (
            <>
              <dl className="grid min-w-0 grid-cols-1 gap-1 text-sm">
                <div className="min-w-0">
                  <dt className="text-xs text-muted-foreground">Środek</dt>
                  <dd
                    data-testid="measure-center-point"
                    className="min-w-0 break-words"
                  >
                    {formatCoordinate(centre)} · {locatorFor(centre)}
                  </dd>
                </div>
                {radiusKm !== null ? (
                  <div className="min-w-0">
                    <dt className="text-xs text-muted-foreground">Promień</dt>
                    <dd
                      data-testid="measure-radius-value"
                      className="min-w-0 font-semibold break-words"
                    >
                      {formatKm(radiusKm)}
                    </dd>
                  </div>
                ) : null}
              </dl>

              {radiusKm === null ? (
                <p className="text-sm">
                  Kliknij mapę, aby wskazać punkt na okręgu.
                </p>
              ) : (
                <div className="flex min-w-0 flex-col gap-2">
                  <Field
                    id="measure-radius"
                    label="Promień (km)"
                    error={radiusError}
                  >
                    {({ id, ...controlProps }) => (
                      <Input
                        {...controlProps}
                        id={id}
                        type="number"
                        inputMode="decimal"
                        min={0.1}
                        max={500}
                        step={0.1}
                        value={radiusInput}
                        onChange={(event) => changeRadius(event.target.value)}
                      />
                    )}
                  </Field>
                  <input
                    type="range"
                    aria-label="Regulacja promienia"
                    min={0.1}
                    max={500}
                    step={0.1}
                    value={
                      circleRadius !== null
                        ? Math.min(500, Math.max(0.1, circleRadius))
                        : 1
                    }
                    onChange={(event) => {
                      const value = parseDecimal(event.target.value)
                      if (value !== null && value > 0) {
                        setRadiusInput(String(value))
                        setMeasureRadiusKm(value)
                      }
                    }}
                    className="pointer-coarse:min-h-11 h-8 w-full min-w-0 accent-primary"
                  />
                  <div className="flex min-w-0 flex-wrap gap-2">
                    <Button
                      type="button"
                      size="sm"
                      className="pointer-coarse:min-h-11"
                      onClick={handleScanArea}
                    >
                      Skanuj obszar
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="outline"
                      className="pointer-coarse:min-h-11"
                      onClick={handleNewWatchdog}
                    >
                      Nowy watchdog
                    </Button>
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      ) : (
        <div className="flex min-w-0 flex-col gap-2">
          {!pointA ? (
            <p className="text-sm">Kliknij mapę, aby wskazać punkt A.</p>
          ) : !pointB ? (
            <>
              <p className="text-sm">Kliknij mapę, aby wskazać punkt B.</p>
              <dl className="min-w-0 text-sm">
                <dt className="text-xs text-muted-foreground">Punkt A</dt>
                <dd
                  data-testid="measure-point-a"
                  className="min-w-0 break-words"
                >
                  {formatCoordinate(pointA)} · {locatorFor(pointA)}
                </dd>
              </dl>
            </>
          ) : (
            <dl className="grid min-w-0 grid-cols-1 gap-1 text-sm">
              <div className="min-w-0">
                <dt className="text-xs text-muted-foreground">Dystans</dt>
                <dd
                  data-testid="measure-distance"
                  className="min-w-0 font-semibold break-words"
                >
                  {distanceMeters !== null
                    ? formatDistance(distanceMeters)
                    : '—'}
                </dd>
              </div>
              <div className="min-w-0">
                <dt className="text-xs text-muted-foreground">
                  Azymut A → B
                </dt>
                <dd
                  data-testid="measure-azimuth-ab"
                  className="min-w-0 break-words"
                >
                  {bearingAB !== null ? formatBearing(bearingAB) : '—'}
                </dd>
              </div>
              <div className="min-w-0">
                <dt className="text-xs text-muted-foreground">
                  Azymut B → A
                </dt>
                <dd
                  data-testid="measure-azimuth-ba"
                  className="min-w-0 break-words"
                >
                  {bearingBA !== null ? formatBearing(bearingBA) : '—'}
                </dd>
              </div>
              <div className="min-w-0">
                <dt className="text-xs text-muted-foreground">Punkt A</dt>
                <dd
                  data-testid="measure-point-a"
                  className="min-w-0 break-words"
                >
                  {formatCoordinate(pointA)} · {locatorFor(pointA)}
                </dd>
              </div>
              <div className="min-w-0">
                <dt className="text-xs text-muted-foreground">Punkt B</dt>
                <dd
                  data-testid="measure-point-b"
                  className="min-w-0 break-words"
                >
                  {formatCoordinate(pointB)} · {locatorFor(pointB)}
                </dd>
              </div>
            </dl>
          )}
        </div>
      )}

      <ContextLinks
        lat={linksPoint?.lat}
        lon={linksPoint?.lon}
        zoom={10}
        heading="Linki zewnętrzne"
        headingLevel={3}
      />

      <div className="flex min-w-0 flex-wrap items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="pointer-coarse:min-h-11"
          disabled={!coordinatesText}
          onClick={() => void copyCoordinates()}
        >
          Skopiuj współrzędne
        </Button>
        <span
          role="status"
          aria-live="polite"
          className="text-xs break-words text-muted-foreground"
        >
          {copyFeedback}
        </span>
      </div>
    </section>
  )
}
