import { useEffect, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { WatchdogDialog } from '@/features/watchdogs/WatchdogDialog'
import { saveBlob } from '@/features/export/download'
import { ApiError, apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatBearing } from '@/lib/format'
import type { SatellitePass } from '@/types/api'

import { OpenDataNote } from '../OpenDataParts'
import {
  DEFAULT_MIN_ELEVATION_DEG,
  DEFAULT_OBSERVER_LABEL,
  DEFAULT_OBSERVER_LAT,
  DEFAULT_OBSERVER_LON,
  DEFAULT_PASS_HOURS,
  MAX_ELEVATION_DEG,
  MAX_PASS_HOURS,
  MIN_ELEVATION_DEG,
  MIN_PASS_HOURS,
  SATELLITE_GEOLOCATION_DENIED,
  SATELLITE_GEOLOCATION_ERROR,
  SATELLITE_GEOLOCATION_UNAVAILABLE,
  SATELLITE_NO_TLE_MESSAGE,
  SATELLITE_PREDICTION_NOTE,
  formatPassDateTime,
  formatPassDuration,
  formatSatelliteCoordinateInput,
  isSatelliteNoTleError,
  validateSatellitePassForm,
  type SatellitePassFormErrors,
  type SatellitePassRequest,
} from '../satelliteSearch'
import { useSatellitePasses } from '../useOpenData'

const passColumns: DataTableColumn<SatellitePass>[] = [
  {
    id: 'aos',
    header: 'AOS',
    mobile: 'title',
    cell: (pass) => (
      <span className="font-medium whitespace-nowrap">
        {formatPassDateTime(pass.aos_at)}
      </span>
    ),
  },
  {
    id: 'los',
    header: 'LOS',
    mobile: 'body',
    cell: (pass) => (
      <span className="whitespace-nowrap">{formatPassDateTime(pass.los_at)}</span>
    ),
  },
  {
    id: 'maxElevation',
    header: 'Maks. elewacja',
    mobile: 'meta',
    cell: (pass) => formatBearing(pass.max_elevation_deg),
  },
  {
    id: 'azimuth',
    header: 'Azymut AOS / LOS',
    mobile: 'body',
    cell: (pass) =>
      `AOS ${formatBearing(pass.aos_azimuth_deg)} · LOS ${formatBearing(
        pass.los_azimuth_deg,
      )}`,
  },
  {
    id: 'duration',
    header: 'Czas trwania',
    align: 'right',
    mobile: 'meta',
    cell: (pass) => formatPassDuration(pass.duration_secs),
  },
]

function sameRequest(
  left: SatellitePassRequest,
  right: SatellitePassRequest,
): boolean {
  return (
    left.noradId === right.noradId &&
    left.lat === right.lat &&
    left.lon === right.lon &&
    left.hours === right.hours &&
    left.minElevationDeg === right.minElevationDeg
  )
}

function parseObserverCoordinate(raw: string): number | null {
  const value = Number(raw.trim().replace(',', '.'))
  return Number.isFinite(value) ? value : null
}

export function SatellitePassesPanel({
  noradId,
  satelliteName,
  onReminderCreated,
}: {
  noradId: number
  satelliteName?: string
  onReminderCreated?: () => void
}) {
  const [lat, setLat] = useState(String(DEFAULT_OBSERVER_LAT))
  const [lon, setLon] = useState(String(DEFAULT_OBSERVER_LON))
  const [hours, setHours] = useState(String(DEFAULT_PASS_HOURS))
  const [minElevationDeg, setMinElevationDeg] = useState(
    String(DEFAULT_MIN_ELEVATION_DEG),
  )
  const [errors, setErrors] = useState<SatellitePassFormErrors>({})
  const [submitted, setSubmitted] = useState<SatellitePassRequest | null>(null)
  const [locating, setLocating] = useState(false)
  const [geoStatus, setGeoStatus] = useState<string | null>(null)
  const [geoError, setGeoError] = useState<string | null>(null)
  const [exporting, setExporting] = useState(false)
  const [reminderOpen, setReminderOpen] = useState(false)
  const mountedRef = useRef(true)

  useEffect(() => {
    mountedRef.current = true

    return () => {
      mountedRef.current = false
    }
  }, [])

  const hookParams: SatellitePassRequest = submitted ?? {
    noradId,
    lat: DEFAULT_OBSERVER_LAT,
    lon: DEFAULT_OBSERVER_LON,
    hours: DEFAULT_PASS_HOURS,
    minElevationDeg: DEFAULT_MIN_ELEVATION_DEG,
  }
  const { data, isPending, isError, error, refetch } = useSatellitePasses(
    hookParams,
    submitted !== null,
  )

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    const validation = validateSatellitePassForm(noradId, {
      lat,
      lon,
      hours,
      minElevationDeg,
    })
    setErrors(validation.errors)
    if (!validation.request) {
      return
    }

    if (submitted && sameRequest(submitted, validation.request)) {
      void refetch()
      return
    }

    setSubmitted(validation.request)
  }

  function handleUseLocation() {
    if (locating) {
      return
    }

    setGeoError(null)
    setGeoStatus(null)

    if (
      typeof navigator === 'undefined' ||
      !('geolocation' in navigator) ||
      !navigator.geolocation
    ) {
      setGeoError(SATELLITE_GEOLOCATION_UNAVAILABLE)
      return
    }

    setLocating(true)
    setGeoStatus('Pobieranie lokalizacji…')

    try {
      navigator.geolocation.getCurrentPosition(
        (position) => {
          if (!mountedRef.current) {
            return
          }

          setLocating(false)
          const nextLat = position.coords.latitude
          const nextLon = position.coords.longitude
          if (!Number.isFinite(nextLat) || !Number.isFinite(nextLon)) {
            setGeoStatus(null)
            setGeoError(SATELLITE_GEOLOCATION_ERROR)
            return
          }

          setLat(formatSatelliteCoordinateInput(nextLat))
          setLon(formatSatelliteCoordinateInput(nextLon))
          setErrors((current) => ({
            ...current,
            lat: undefined,
            lon: undefined,
          }))
          setGeoStatus('Użyto lokalizacji z urządzenia.')
        },
        (positionError) => {
          if (!mountedRef.current) {
            return
          }

          setLocating(false)
          setGeoStatus(null)
          const denied =
            positionError.code === 1 ||
            positionError.code === positionError.PERMISSION_DENIED
          setGeoError(
            denied
              ? SATELLITE_GEOLOCATION_DENIED
              : SATELLITE_GEOLOCATION_ERROR,
          )
        },
        { enableHighAccuracy: false, timeout: 10_000, maximumAge: 600_000 },
      )
    } catch {
      setLocating(false)
      setGeoStatus(null)
      setGeoError(SATELLITE_GEOLOCATION_ERROR)
    }
  }

  function handleExportIcs() {
    const validation = validateSatellitePassForm(noradId, {
      lat,
      lon,
      hours,
      minElevationDeg,
    })
    setErrors(validation.errors)
    if (!validation.request) {
      return
    }

    const request = validation.request
    setExporting(true)
    void apiDownload(
      `/api/v1/satellites/${noradId}/passes.ics`,
      {
        lat: request.lat,
        lon: request.lon,
        hours: request.hours,
        min_elevation_deg: request.minElevationDeg,
      },
      { accept: 'text/calendar' },
    )
      .then(({ blob, filename }) => {
        saveBlob(blob, filename)
        toast.success('Wyeksportowano plik .ics.')
      })
      .catch((exportError: unknown) => {
        toast.error(
          apiErrorMessage(
            exportError,
            'Nie udało się wyeksportować plików .ics.',
          ),
        )
      })
      .finally(() => {
        if (mountedRef.current) {
          setExporting(false)
        }
      })
  }

  const parsedObserverLat = parseObserverCoordinate(lat)
  const parsedObserverLon = parseObserverCoordinate(lon)
  const currentObserver =
    parsedObserverLat !== null &&
    parsedObserverLon !== null &&
    parsedObserverLat >= -90 &&
    parsedObserverLat <= 90 &&
    parsedObserverLon >= -180 &&
    parsedObserverLon <= 180
      ? { lat: parsedObserverLat, lon: parsedObserverLon }
      : { lat: DEFAULT_OBSERVER_LAT, lon: DEFAULT_OBSERVER_LON }

  const apiError = error instanceof ApiError ? error : null
  const noTle =
    isError && submitted !== null && isSatelliteNoTleError(error)
  const notFound =
    isError && submitted !== null && apiError?.status === 404
  const passes = data?.passes ?? []
  const passesEmpty =
    submitted !== null && !isPending && !isError && passes.length === 0

  return (
    <section
      aria-labelledby="satellite-passes-title"
      data-testid="satellite-passes-panel"
      className="flex min-w-0 flex-col gap-3"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h3 id="satellite-passes-title" className="text-sm font-semibold">
          Przeloty
        </h3>
        <OpenDataNote testId="satellite-prediction-note">
          {SATELLITE_PREDICTION_NOTE}
        </OpenDataNote>
      </div>

      <form
        noValidate
        onSubmit={handleSubmit}
        className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-3"
      >
        <p className="text-xs break-words text-muted-foreground">
          {`Domyślny obserwator: ${DEFAULT_OBSERVER_LABEL} (${DEFAULT_OBSERVER_LAT}, ${DEFAULT_OBSERVER_LON}).`}
        </p>

        <div className="grid min-w-0 gap-3 sm:grid-cols-2">
          <Field
            id="satellite-pass-lat"
            label="Szerokość geograficzna"
            error={errors.lat}
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                step="any"
                inputMode="decimal"
                value={lat}
                onChange={(event) => setLat(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>

          <Field
            id="satellite-pass-lon"
            label="Długość geograficzna"
            error={errors.lon}
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                step="any"
                inputMode="decimal"
                value={lon}
                onChange={(event) => setLon(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>
        </div>

        <div>
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={locating}
            aria-busy={locating || undefined}
            onClick={handleUseLocation}
          >
            Użyj mojej lokalizacji
          </Button>
        </div>

        {geoStatus ? (
          <p
            role="status"
            data-testid="satellite-geolocation-message"
            className="text-xs break-words text-muted-foreground"
          >
            {geoStatus}
          </p>
        ) : null}
        {geoError ? (
          <p
            role="alert"
            data-testid="satellite-geolocation-error"
            className="text-xs break-words text-destructive"
          >
            {geoError}
          </p>
        ) : null}

        <div className="grid min-w-0 gap-3 sm:grid-cols-2">
          <Field
            id="satellite-pass-hours"
            label="Liczba godzin"
            hint={`Zakres: ${MIN_PASS_HOURS}–${MAX_PASS_HOURS}.`}
            error={errors.hours}
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                min={MIN_PASS_HOURS}
                max={MAX_PASS_HOURS}
                step={1}
                inputMode="numeric"
                value={hours}
                onChange={(event) => setHours(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>

          <Field
            id="satellite-pass-min-elevation"
            label="Minimalna elewacja (°)"
            hint={`Zakres: ${MIN_ELEVATION_DEG}–${MAX_ELEVATION_DEG}°.`}
            error={errors.minElevationDeg}
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="number"
                min={MIN_ELEVATION_DEG}
                max={MAX_ELEVATION_DEG}
                step="any"
                inputMode="decimal"
                value={minElevationDeg}
                onChange={(event) => setMinElevationDeg(event.target.value)}
                className="w-full min-w-0"
              />
            )}
          </Field>
        </div>

        <div className="flex min-w-0 flex-wrap gap-2">
          <Button type="submit">Oblicz przeloty</Button>
          <Button
            type="button"
            variant="outline"
            onClick={handleExportIcs}
            disabled={exporting}
            aria-busy={exporting || undefined}
          >
            Eksportuj .ics
          </Button>
          <Button
            type="button"
            variant="outline"
            onClick={() => setReminderOpen(true)}
          >
            Przypomnij o przelotach
          </Button>
        </div>
      </form>

      {submitted === null ? (
        <p className="text-sm break-words text-muted-foreground">
          Wybierz obserwatora i kliknij „Oblicz przeloty”.
        </p>
      ) : noTle ? (
        <OpenDataNote
          tone="danger"
          role="alert"
          testId="satellite-passes-no-tle"
        >
          {SATELLITE_NO_TLE_MESSAGE}
        </OpenDataNote>
      ) : notFound ? (
        <EmptyState
          title="Nie znaleziono satelity"
          description="Satelita o tym numerze NORAD nie istnieje w katalogu."
        />
      ) : (
        <QueryState
          isPending={isPending}
          isError={isError}
          error={error}
          onRetry={() => refetch({ throwOnError: true })}
          errorFallback="Nie udało się obliczyć przelotów."
          isEmpty={passesEmpty}
          loading={<LoadingState variant="table" />}
          empty={
            <EmptyState
              title="Brak przelotów w wybranym oknie"
              description="Zwiększ okno czasu lub obniż minimum elewacji, aby zobaczyć więcej przelotów."
            />
          }
        >
          <div data-testid="satellite-passes-table" className="min-w-0">
            <DataTable
              rows={passes}
              columns={passColumns}
              rowKey={(pass, index) =>
                `${pass.aos_at}-${pass.los_at}-${index}`
              }
              ariaLabel="Przeloty satelity"
            />
          </div>
        </QueryState>
      )}

      {reminderOpen ? (
        <WatchdogDialog
          open={reminderOpen}
          initialSatellite={{
            noradId,
            name: satelliteName?.trim() || String(noradId),
            observer: currentObserver,
          }}
          onOpenChange={setReminderOpen}
          onCreated={onReminderCreated}
        />
      ) : null}
    </section>
  )
}
