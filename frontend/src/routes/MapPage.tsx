import { useEffect, useRef } from 'react'

import { useLiveTileVersion } from '@/features/live/useLive'
import { registerMapHandle } from '@/features/map/mapHandle'
import { MapView, type MapHandle } from '@/features/map/MapView'
import { useStationDetail } from '@/features/stations/useStations'
import { useUiStore } from '@/stores/ui'

export function MapPage() {
  const asOf = useUiStore((state) => state.asOf)
  const filters = useUiStore((state) => state.filters)
  const mapTool = useUiStore((state) => state.mapTool)
  const scanPoint = useUiStore((state) => state.scanPoint)
  const scanRadiusKm = useUiStore((state) => state.scanRadiusKm)
  const losLine = useUiStore((state) => state.losLine)
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const setMapView = useUiStore((state) => state.setMapView)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setScanPoint = useUiStore((state) => state.setScanPoint)
  const setLosTarget = useUiStore((state) => state.setLosTarget)
  const setMapTool = useUiStore((state) => state.setMapTool)

  const mapRef = useRef<MapHandle>(null)
  const liveTileVersion = useLiveTileVersion()
  const { data: selectedStation } = useStationDetail(
    selectedStationId,
    asOf,
  )

  useEffect(() => {
    registerMapHandle(mapRef.current)

    return () => {
      registerMapHandle(null)
    }
  }, [])

  return (
    <section
      data-testid="map-page"
      aria-label="Mapa"
      className="relative h-full w-full"
    >
      <MapView
        ref={mapRef}
        asOf={asOf}
        filters={filters}
        liveTileVersion={liveTileVersion}
        selectedStation={selectedStation ?? null}
        scanArea={
          scanPoint ? { ...scanPoint, radiusKm: scanRadiusKm } : null
        }
        losLine={losLine}
        tool={mapTool}
        onSelectStation={setSelectedStationId}
        onMapPoint={(point) => {
          if (mapTool === 'scan') {
            setScanPoint(point)
            // A single map click picks the receiver point; disarm the tool so
            // the next click selects stations again.
            setMapTool('none')
          } else if (mapTool === 'los') {
            setLosTarget(point)
            // The LOS target is a single point too; re-arm to pick another.
            setMapTool('none')
          }
        }}
        onViewChange={setMapView}
      />
    </section>
  )
}
