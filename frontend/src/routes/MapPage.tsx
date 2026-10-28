import { MapView } from '@/features/map/MapView'
import { useUiStore } from '@/stores/ui'

export function MapPage() {
  const asOf = useUiStore((state) => state.asOf)
  const filters = useUiStore((state) => state.filters)
  const mapTool = useUiStore((state) => state.mapTool)
  const scanPoint = useUiStore((state) => state.scanPoint)
  const scanRadiusKm = useUiStore((state) => state.scanRadiusKm)
  const setMapView = useUiStore((state) => state.setMapView)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setScanPoint = useUiStore((state) => state.setScanPoint)
  const setLosTarget = useUiStore((state) => state.setLosTarget)

  return (
    <section
      data-testid="map-page"
      aria-label="Mapa"
      className="relative h-full w-full"
    >
      <MapView
        asOf={asOf}
        filters={filters}
        selectedStation={null}
        scanArea={
          scanPoint ? { ...scanPoint, radiusKm: scanRadiusKm } : null
        }
        losLine={null}
        tool={mapTool}
        onSelectStation={setSelectedStationId}
        onMapPoint={(point) => {
          if (mapTool === 'scan') {
            setScanPoint(point)
          } else if (mapTool === 'los') {
            setLosTarget(point)
          }
        }}
        onViewChange={setMapView}
      />
    </section>
  )
}
