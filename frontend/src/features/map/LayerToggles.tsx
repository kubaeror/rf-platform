import { LORAWAN_PENDING_TITLE } from '@/lib/lorawan'
import type { MapFilters } from '@/stores/ui'
import { useUiStore } from '@/stores/ui'

interface LayerToggle {
  key: keyof Pick<
    MapFilters,
    | 'showStations'
    | 'showLinks'
    | 'showNetworkSites'
    | 'showLiveRepeaters'
    | 'showSondes'
    | 'showAprs'
    | 'showMesh'
    | 'showMeshtastic'
    | 'showMeshcore'
    | 'showWebSdrs'
    | 'showHotspots'
    | 'showBroadband'
    | 'showOsm'
    | 'showAirports'
    | 'showNavaids'
    | 'showAirspaces'
    | 'showLorawanGateways'
    | 'showLabels'
  >
  label: string
  title?: string
}

const LAYER_TOGGLES: LayerToggle[] = [
  { key: 'showStations', label: 'Stacje' },
  { key: 'showLinks', label: 'Łącza' },
  { key: 'showNetworkSites', label: 'BTS' },
  { key: 'showLiveRepeaters', label: 'Przemienniki' },
  { key: 'showSondes', label: 'Sondy' },
  { key: 'showAprs', label: 'APRS' },
  { key: 'showMesh', label: 'Mesh' },
  { key: 'showMeshtastic', label: 'Meshtastic' },
  { key: 'showMeshcore', label: 'MeshCore' },
  { key: 'showWebSdrs', label: 'WebSDR' },
  { key: 'showHotspots', label: 'Hotspoty JST' },
  { key: 'showBroadband', label: 'SIIS 2020 (archiwalne)' },
  { key: 'showOsm', label: 'OSM / społeczność' },
  { key: 'showAirports', label: 'Lotniska' },
  { key: 'showNavaids', label: 'Navaidy' },
  { key: 'showAirspaces', label: 'Przestrzeń powietrzna' },
  {
    key: 'showLorawanGateways',
    label: 'LoRaWAN',
    title: LORAWAN_PENDING_TITLE,
  },
  { key: 'showLabels', label: 'Etykiety' },
]

/** Accessible visibility toggles for the map layers. */
export function LayerToggles() {
  const filters = useUiStore((state) => state.filters)
  const setFilters = useUiStore((state) => state.setFilters)

  return (
    <fieldset
      id="map-layer-toggles"
      className="min-w-40 rounded-lg border border-border bg-card/95 p-3 shadow-sm"
    >
      <legend className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
        Warstwy
      </legend>

      <div className="mt-1 flex flex-col gap-1.5">
        {LAYER_TOGGLES.map(({ key, label, title }) => {
          const meshChild = key === 'showMeshtastic' || key === 'showMeshcore'

          return (
            <label
              key={key}
              title={title}
              data-pending={title ? 'true' : undefined}
              className={`flex min-h-9 cursor-pointer items-center gap-2 text-sm max-lg:min-h-11 ${
                meshChild ? 'ml-4' : ''
              }`}
            >
              <input
                type="checkbox"
                checked={filters[key]}
                disabled={meshChild && !filters.showMesh}
                onChange={(event) => {
                  setFilters({
                    [key]: event.target.checked,
                  } as Partial<MapFilters>)
                }}
                className="size-4 rounded border-border accent-cyan-400"
              />
              <span>{label}</span>
            </label>
          )
        })}
      </div>
    </fieldset>
  )
}
