import { Download, MapPin, Radar } from 'lucide-react'
import { useMemo, useState, type FormEvent } from 'react'

import { Button } from '@/components/ui/button'
import { exportChirp } from '@/features/chirp/exportChirp'
import { useUiStore } from '@/stores/ui'
import type { ScanParams } from '@/types/api'

import {
  MAX_RADIUS_KM,
  MIN_RADIUS_KM,
  ScanFilters,
  initialScanFormValues,
  validateScanForm,
  type ScanFormErrors,
  type ScanFormValues,
} from './ScanFilters'
import { ScanResults } from './ScanResults'

/**
 * The scanner tab: receiver point, filters, results and CHIRP export.
 *
 * The point comes from a map click (`scanPoint`) or the live map centre until
 * the user pins a point by hand. "Wskaż na mapie" arms the map scan tool; the
 * resulting click writes `scanPoint` and resets the tool to `none`. Submitting
 * also writes the query point back to the store so the map marker and radius
 * circle always match the scan.
 */
export function ScannerPanel() {
  const scanPoint = useUiStore((state) => state.scanPoint)
  const mapView = useUiStore((state) => state.mapView)
  const scanRadiusKm = useUiStore((state) => state.scanRadiusKm)
  const asOf = useUiStore((state) => state.asOf)
  const setMapTool = useUiStore((state) => state.setMapTool)
  const setScanPoint = useUiStore((state) => state.setScanPoint)
  const setScanRadiusKm = useUiStore((state) => state.setScanRadiusKm)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setPanel = useUiStore((state) => state.setPanel)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

  const [values, setValues] = useState<ScanFormValues>(() =>
    initialScanFormValues(
      scanPoint ?? { lat: mapView.lat, lon: mapView.lon },
      scanRadiusKm,
    ),
  )
  const [pointEdited, setPointEdited] = useState(false)
  const [errors, setErrors] = useState<ScanFormErrors>({})
  // The submitted form values without a date. The query date always comes from
  // the store so results and the CHIRP export follow the time-travel control.
  const [submitted, setSubmitted] = useState<ScanParams | null>(null)
  const [scanNonce, setScanNonce] = useState(0)

  const queryParams = useMemo<ScanParams | null>(
    () => (submitted ? { ...submitted, as_of: asOf ?? undefined } : null),
    [asOf, submitted],
  )

  const scanLat = scanPoint?.lat
  const scanLon = scanPoint?.lon
  const mapLat = mapView.lat
  const mapLon = mapView.lon
  const [previousScanCoords, setPreviousScanCoords] = useState<{
    lat: number | undefined
    lon: number | undefined
  }>({ lat: scanLat, lon: scanLon })

  // Mirror a point picked on the map into the form. Adjusting during render
  // avoids a frame where the form still shows the previous point.
  if (
    previousScanCoords.lat !== scanLat ||
    previousScanCoords.lon !== scanLon
  ) {
    setPreviousScanCoords({ lat: scanLat, lon: scanLon })

    if (scanLat !== undefined && scanLon !== undefined) {
      setValues((previous) => {
        const lat = String(scanLat)
        const lon = String(scanLon)

        if (previous.lat === lat && previous.lon === lon) {
          return previous
        }

        return { ...previous, lat, lon }
      })
    }
  }

  // Until the user pins a point, follow the live map centre so a default-centre
  // scan uses where the map is now rather than where it was at mount time.
  const [previousFollow, setPreviousFollow] = useState({
    mapLat,
    mapLon,
    pointEdited,
    scanLat,
    scanLon,
  })

  if (
    previousFollow.mapLat !== mapLat ||
    previousFollow.mapLon !== mapLon ||
    previousFollow.pointEdited !== pointEdited ||
    previousFollow.scanLat !== scanLat ||
    previousFollow.scanLon !== scanLon
  ) {
    setPreviousFollow({ mapLat, mapLon, pointEdited, scanLat, scanLon })

    if (scanLat === undefined && scanLon === undefined && !pointEdited) {
      const lat = String(mapLat)
      const lon = String(mapLon)

      setValues((previous) => {
        if (previous.lat === lat && previous.lon === lon) {
          return previous
        }

        return { ...previous, lat, lon }
      })
    }
  }

  function updateValues(next: Partial<ScanFormValues>) {
    setErrors((previous) => {
      const remaining = { ...previous }

      for (const key of Object.keys(next) as Array<keyof ScanFormValues>) {
        delete remaining[key]
      }

      return remaining
    })

    if (next.lat !== undefined || next.lon !== undefined) {
      setPointEdited(true)
    }

    if (next.radiusKm !== undefined) {
      const radius = Number(next.radiusKm.replace(',', '.'))

      if (
        Number.isFinite(radius) &&
        radius >= MIN_RADIUS_KM &&
        radius <= MAX_RADIUS_KM
      ) {
        // Keep the map circle in step with the form while the user types.
        setScanRadiusKm(radius)
      }
    }

    setValues((previous) => ({ ...previous, ...next }))
  }

  function focusFirstInvalid(nextErrors: ScanFormErrors) {
    const order: Array<[keyof ScanFormValues, string]> = [
      ['lat', 'scan-lat'],
      ['lon', 'scan-lon'],
      ['radiusKm', 'scan-radius'],
      ['freqMinMhz', 'scan-freq-min'],
      ['freqMaxMhz', 'scan-freq-max'],
      ['sensitivityDbm', 'scan-sensitivity'],
      ['gainDbi', 'scan-gain'],
      ['lossDb', 'scan-loss'],
    ]

    for (const [key, id] of order) {
      if (nextErrors[key]) {
        const field = document.getElementById(id)
        if (field instanceof HTMLElement) {
          field.focus()
        }
        return
      }
    }
  }

  function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()

    const result = validateScanForm(values)
    setErrors(result.errors)

    if (!result.params) {
      focusFirstInvalid(result.errors)
      return
    }

    if (result.params.radius_km !== undefined) {
      setScanRadiusKm(result.params.radius_km)
    }

    // The map marker and radius circle derive from `scanPoint`, so a manual
    // point edit or a default-centre scan must write the query point back.
    setScanPoint({
      lat: result.params.lat,
      lon: result.params.lon,
    })

    setSubmitted(result.params)
    setScanNonce((nonce) => nonce + 1)
  }

  function handleSelectStation(stationId: string) {
    setSelectedStationId(stationId)
    setPanel('stations')
    setPanelOpen(true)
  }

  function handleExport() {
    if (!queryParams) {
      return
    }

    void exportChirp(queryParams)
  }

  return (
    <div className="flex flex-col gap-3">
      <div className="flex items-start justify-between gap-2">
        <div>
          <h2 className="flex items-center gap-1.5 text-sm font-semibold">
            <Radar aria-hidden="true" className="size-4" />
            Skaner kanałów
          </h2>
          <p className="mt-1 text-xs text-muted-foreground">
            Punkt odbiornika i promień skanowania na mapie.
          </p>
        </div>
      </div>

      <form
        className="flex flex-col gap-3"
        onSubmit={handleSubmit}
        noValidate
      >
        <ScanFilters
          value={values}
          errors={errors}
          onChange={updateValues}
        />

        <div className="flex flex-wrap gap-2">
          <Button
            type="button"
            variant="outline"
            onClick={() => setMapTool('scan')}
          >
            <MapPin aria-hidden="true" />
            Wskaż na mapie
          </Button>
          <Button type="submit">
            <Radar aria-hidden="true" />
            Skanuj
          </Button>
        </div>
      </form>

      <ScanResults
        key={`${JSON.stringify(submitted)}:${scanNonce}`}
        filters={queryParams}
        onSelectStation={handleSelectStation}
      />

      <Button
        type="button"
        variant="outline"
        disabled={queryParams === null}
        onClick={handleExport}
      >
        <Download aria-hidden="true" />
        Eksport CHIRP
      </Button>
    </div>
  )
}
