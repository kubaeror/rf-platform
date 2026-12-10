import {
  LORAWAN_PENDING_TITLE,
  LORAWAN_SOURCE_PENDING,
} from '@/lib/lorawan'
import { AMATEUR_PZK_ATTRIBUTION } from '@/features/amateur/amateur'
import { ATLAS_ATTRIBUTION } from '@/features/atlas/atlas'
import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_MIN_ZOOM,
} from '@/features/satellites/satellitePositions'
import {
  CELLS_ATTRIBUTION,
  CELLS_LAYER_MIN_ZOOM,
} from '@/features/cells/cells'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import type { MapFilters } from '@/stores/ui'
import { useUiStore } from '@/stores/ui'

interface LayerToggle {
  key: keyof Pick<
    MapFilters,
    | 'showStations'
    | 'showLinks'
    | 'showBtsSites'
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
    | 'showDrapHaf'
    | 'showAirQuality'
    | 'showBroadcastSites'
    | 'showBroadcastDvbSites'
    | 'showAmateurNodes'
    | 'showMaritimeZones'
    | 'showMaritimePorts'
    | 'showMaritimeFeatures'
    | 'showMaritimeBathymetry'
    | 'showSeabedHabitats'
    | 'showHumanActivities'
    | 'showAtlasProbes'
    | 'showCellSites'
    | 'showSatellitePositions'
    | 'showLabels'
  >
  label: string
  title?: string
  pending?: boolean
}

const LAYER_TOGGLES: LayerToggle[] = [
  { key: 'showStations', label: 'Stacje' },
  { key: 'showLinks', label: 'Łącza' },
  {
    key: 'showBtsSites',
    label: 'BTS (połączone)',
    title: `BTS (połączone) — UKE (${BTS_UKE_LICENSE}) i OpenCelliD (${BTS_OPENCELLID_LICENSE}). ${BTS_OPENCELLID_ATTRIBUTION}`,
  },
  {
    key: 'showNetworkSites',
    label: 'BTS UKE (surowe / historyczne)',
    title:
      'UKE — surowe pozwolenia BTS (CC BY 4.0); warstwa diagnostyczna i historyczna',
  },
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
    pending: LORAWAN_SOURCE_PENDING,
  },
  {
    key: 'showDrapHaf',
    label: 'D-RAP HAF',
    title: 'HAF for 1 dB absorption (MHz) — NOAA SWPC (public domain)',
  },
  {
    key: 'showAirQuality',
    label: 'Jakość powietrza',
    title: 'GIOŚ - EKOINFONET — indeks AQI 0–5 (CC BY 4.0)',
  },
  {
    key: 'showBroadcastSites',
    label: 'Radiofonia DAB+',
    title: 'UKE — pozwolenia radiowe DAB+ (CC BY 4.0, dane przetworzone)',
  },
  {
    key: 'showBroadcastDvbSites',
    label: 'Telewizja DVB-T',
    title: 'UKE — pozwolenia radiowe DVB-T/T2 (CC BY 4.0, dane przetworzone)',
  },
  {
    key: 'showAmateurNodes',
    label: 'Repeatery społecznościowe',
    title: `PZK — mapa przemienników (${AMATEUR_PZK_ATTRIBUTION})`,
  },
  { key: 'showLabels', label: 'Etykiety' },
]

/** Phase C12a maritime sub-toggles; every one defaults off. */
const MARITIME_LAYER_TOGGLES: LayerToggle[] = [
  {
    key: 'showMaritimeZones',
    label: 'Strefy morskie',
    title: 'SIPAM — EEZ, morze terytorialne, strefa przyległa, linia podstawowa (CC BY 3.0 PL)',
  },
  {
    key: 'showMaritimePorts',
    label: 'Porty i przystanie',
    title: 'SIPAM — porty, redy i mariny (CC BY 3.0 PL)',
  },
  {
    key: 'showMaritimeFeatures',
    label: 'Bezpieczeństwo i infrastruktura',
    title: 'SIPAM — wraki, strefy, szlaki, kable i farmy wiatrowe (CC BY 3.0 PL)',
  },
  {
    key: 'showMaritimeBathymetry',
    label: 'Batymetria (EMODnet)',
    title: 'EMODnet DTM 2024 — nie do nawigacji (CC BY 4.0)',
  },
  {
    key: 'showSeabedHabitats',
    label: 'Siedliska denne (EMODnet)',
    title: 'EMODnet Seabed Habitats — EUSeaMap 2025, dane modelowane (CC BY 4.0)',
  },
  {
    key: 'showHumanActivities',
    label: 'Aktywność człowieka (EMODnet)',
    title: 'EMODnet Human Activities — farmy wiatrowe, rurociągi, porty (CC BY 4.0)',
  },
]

/** Phase C13a/C14a network-infrastructure layers; both default off. */
const NETWORK_LAYER_TOGGLES: LayerToggle[] = [
  {
    key: 'showAtlasProbes',
    label: 'RIPE Atlas probes',
    title: `${ATLAS_ATTRIBUTION} — lokalizacje przybliżone`,
  },
  {
    key: 'showCellSites',
    label: 'OpenCelliD (surowe)',
    title: `${CELLS_ATTRIBUTION} — pozycje szacowane, widoczne od poziomu zbliżenia ${CELLS_LAYER_MIN_ZOOM}`,
  },
]

/** Phase C4b space layer; default off. */
const SPACE_LAYER_TOGGLES: LayerToggle[] = [
  {
    key: 'showSatellitePositions',
    label: SATELLITE_POSITIONS_LAYER_LABEL,
    title: `${CELESTRAK_ATTRIBUTION} — pozycje SGP4, widoczne od poziomu zbliżenia ${SATELLITE_POSITIONS_MIN_ZOOM}`,
  },
]

/** Accessible visibility toggles for the map layers. */
export function LayerToggles() {
  return (
    <fieldset
      id="map-layer-toggles"
      className="min-w-40 rounded-lg border border-border bg-card/95 p-3 shadow-sm"
    >
      <legend className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
        Warstwy
      </legend>

      <div className="mt-1 flex flex-col gap-1.5">
        {LAYER_TOGGLES.map((toggle) => (
          <ToggleRow key={toggle.key} toggle={toggle} />
        ))}
      </div>

      <fieldset className="mt-2 border-t border-border/60 pt-2">
        <legend className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          Morze
        </legend>
        <div className="mt-1 flex flex-col gap-1.5">
          {MARITIME_LAYER_TOGGLES.map((toggle) => (
            <ToggleRow key={toggle.key} toggle={toggle} />
          ))}
        </div>
      </fieldset>

      <fieldset className="mt-2 border-t border-border/60 pt-2">
        <legend className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          Infrastruktura sieci
        </legend>
        <div className="mt-1 flex flex-col gap-1.5">
          {NETWORK_LAYER_TOGGLES.map((toggle) => (
            <ToggleRow key={toggle.key} toggle={toggle} />
          ))}
        </div>
      </fieldset>

      <fieldset className="mt-2 border-t border-border/60 pt-2">
        <legend className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          Kosmos
        </legend>
        <div className="mt-1 flex flex-col gap-1.5">
          {SPACE_LAYER_TOGGLES.map((toggle) => (
            <ToggleRow key={toggle.key} toggle={toggle} />
          ))}
        </div>
      </fieldset>
    </fieldset>
  )
}

function ToggleRow({ toggle }: { toggle: LayerToggle }) {
  const filters = useUiStore((state) => state.filters)
  const setFilters = useUiStore((state) => state.setFilters)
  const { key, label, title, pending } = toggle
  const meshChild = key === 'showMeshtastic' || key === 'showMeshcore'
  const pendingHintId = pending ? 'lorawan-toggle-pending' : undefined

  return (
    <div className={`flex flex-col ${meshChild ? 'ml-4' : ''}`}>
      <label
        title={title}
        className="flex min-h-9 cursor-pointer items-center gap-2 text-sm max-lg:min-h-11"
      >
        <input
          type="checkbox"
          aria-describedby={pendingHintId}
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
      {pending ? (
        <p
          id={pendingHintId}
          className="ml-6 text-[11px] leading-tight text-muted-foreground"
        >
          {LORAWAN_PENDING_TITLE}
        </p>
      ) : null}
    </div>
  )
}
