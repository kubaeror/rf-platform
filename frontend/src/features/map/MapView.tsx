import {
  forwardRef,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from 'react'
import type {
  ErrorEvent as MapLibreErrorEvent,
  Map as MapLibreMap,
  MapGeoJSONFeature,
  MapMouseEvent,
  MapOptions,
  Popup,
} from 'maplibre-gl'

import 'maplibre-gl/dist/maplibre-gl.css'
import maplibreWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'

import { drapPopupHtml } from '@/features/propagation/drapLayer'
import { SPACE_WEATHER_ATTRIBUTION } from '@/features/propagation/format'
import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_LICENSE,
  airQualityPopupHtml,
  fetchAirQualityStationDetail,
} from '@/features/environment/airQuality'
import {
  DAB_ATTRIBUTION,
  DAB_LAYER_LABEL,
  DAB_SCOPE_LEGEND,
  dabSitePopupHtml,
  fetchDabSiteDetail,
} from '@/features/broadcast/dab'
import {
  DVB_ATTRIBUTION,
  DVB_LAYER_LABEL,
  DVB_SCOPE_LEGEND,
  dvbSitePopupHtml,
  fetchDvbSiteDetail,
} from '@/features/broadcast/dvb'
import {
  AMATEUR_LAYER_LABEL,
  AMATEUR_PZK_ATTRIBUTION,
  AMATEUR_STATUS_LEGEND,
  amateurNodePopupHtml,
  fetchAmateurNodeDetail,
} from '@/features/amateur/amateur'
import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_LAYER_LABEL,
  ATLAS_STATUS_LEGEND,
  atlasProbePopupHtml,
} from '@/features/atlas/atlas'
import { BTS_OPENCELLID_ATTRIBUTION } from '@/features/bts/bts'
import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_LAYER_LABEL,
  CELLS_SCOPE_NOTE,
  CELLS_ZOOM_NOTE,
  CELL_RADIO_LEGEND,
  cellSitePopupHtml,
} from '@/features/cells/cells'
import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_NOTE,
  satellitePositionPopupHtml,
} from '@/features/satellites/satellitePositions'
import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_WARNING,
  MARITIME_DEPTH_LEGEND,
  MARITIME_EUNIS_LEVEL2_LEGEND,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HABITATS_MODELLED,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_RESTRICTION_LEGEND,
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_WIND_STATUS_LEGEND,
  bathymetryPopupHtml,
  habitatPopupHtml,
  maritimeFeaturePopupHtml,
} from '@/features/maritime/maritime'
import { UNAUTHORIZED_EVENT } from '@/lib/api'
import {
  formatLorawanAltitude,
  formatLorawanEui,
  formatLorawanFrequencyPlanSource,
  formatLorawanOnline,
  formatLorawanSourceUpdated,
  LORAWAN_ATTRIBUTION,
} from '@/lib/lorawan'
import {
  useUiStore,
  type LiveSelection,
  type MapFilters,
  type MapViewRequest,
} from '@/stores/ui'
import type {
  GeoPoint,
  PropagationDrapFeatureCollection,
  StationDetail,
} from '@/types/api'

import { LayerToggles } from './LayerToggles'
import { MapControls } from './MapControls'
import { MAP_MAX_ZOOM, MAP_STYLE_URL, POLAND_BOUNDS } from './mapConfig'
import {
  addLayers,
  applyFilters,
  applyVisibility,
  LAYER_IDS,
  losLineGeoJson,
  OVERLAY_SOURCE_IDS,
  scanAreaGeoJson,
  selectedStationGeoJson,
  setGeoJsonSourceData,
  sondeTrackGeoJson,
  type LosLine,
  type ScanArea,
  type SondeTrack,
} from './mapLayers'
import {
  addDataSources,
  syncLiveSourceTiles,
  syncSatelliteSourceTiles,
  syncSourceTiles,
} from './mapSources'

export interface MapViewState {
  lat: number
  lon: number
  zoom: number
  bbox: string
}

export interface MapViewProps {
  asOf: string | null
  /** A map view restored from the URL; only used for the initial camera. */
  initialView?: { lat: number; lon: number; zoom: number }
  /** An explicit camera move, e.g. from a URL popstate. */
  viewRequest?: MapViewRequest | null
  filters: MapFilters
  liveTileVersion: number
  liveSelection: LiveSelection | null
  selectedStation: StationDetail | null
  sondeTrack: SondeTrack | null
  drapGrid: PropagationDrapFeatureCollection | null
  scanArea: ScanArea | null
  losLine: LosLine | null
  tool: 'none' | 'scan' | 'los'
  onSelectStation: (id: string) => void
  onSelectLive: (selection: LiveSelection) => void
  onSelectBts: (siteKey: string) => void
  onMapPoint: (point: GeoPoint) => void
  onViewChange: (view: MapViewState) => void
}

export interface MapHandle {
  flyTo(point: GeoPoint, zoom?: number): void
}

const CLICKABLE_LAYERS = [
  LAYER_IDS.networkSiteCircles,
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
  LAYER_IDS.externalSiteCircles,
  LAYER_IDS.osmSiteCircles,
  LAYER_IDS.broadbandSiteCircles,
  LAYER_IDS.airportCircles,
  LAYER_IDS.airportLabels,
  LAYER_IDS.navaidCircles,
  LAYER_IDS.navaidLabels,
  LAYER_IDS.airspaceFill,
  LAYER_IDS.airspaceLines,
  LAYER_IDS.lorawanGatewayClusters,
  LAYER_IDS.lorawanGatewayCircles,
  LAYER_IDS.drapHaf,
  LAYER_IDS.airQualityCircles,
  LAYER_IDS.broadcastSiteCircles,
  LAYER_IDS.broadcastDvbSiteCircles,
  LAYER_IDS.amateurNodeCircles,
  LAYER_IDS.maritimeZoneFill,
  LAYER_IDS.maritimeZoneLines,
  LAYER_IDS.maritimePortFill,
  LAYER_IDS.maritimePortLines,
  LAYER_IDS.maritimePortCircles,
  LAYER_IDS.maritimeFeatureAreaFill,
  LAYER_IDS.maritimeFeatureAreaLines,
  LAYER_IDS.maritimeFeatureRouteLines,
  LAYER_IDS.maritimeFeatureCableLines,
  LAYER_IDS.maritimeFeatureWreckCircles,
  LAYER_IDS.bathymetryLines,
  LAYER_IDS.seabedHabitatFill,
  LAYER_IDS.seabedHabitatLines,
  LAYER_IDS.humanActivityAreaFill,
  LAYER_IDS.humanActivityAreaLines,
  LAYER_IDS.humanActivityPipelineLines,
  LAYER_IDS.humanActivityPointCircles,
  LAYER_IDS.atlasProbeCircles,
  LAYER_IDS.cellSiteCircles,
  LAYER_IDS.satellitePositionCircles,
  LAYER_IDS.stationCircles,
  LAYER_IDS.stationLabels,
  LAYER_IDS.linkLines,
  LAYER_IDS.expiredLinkLines,
  LAYER_IDS.liveRepeaterCircles,
  LAYER_IDS.liveRepeaterLabels,
  LAYER_IDS.liveAprsCircles,
  LAYER_IDS.liveAprsLabels,
  LAYER_IDS.meshNodeCirclesMeshtastic,
  LAYER_IDS.meshNodeCirclesMeshcore,
  LAYER_IDS.meshNodeLabelsMeshtastic,
  LAYER_IDS.meshNodeLabelsMeshcore,
  LAYER_IDS.liveSondeCircles,
  LAYER_IDS.liveSondeLabels,
  LAYER_IDS.webSdrCircles,
  LAYER_IDS.webSdrLabels,
]

const STATION_LAYERS = new Set<string>([
  LAYER_IDS.stationCircles,
  LAYER_IDS.stationLabels,
  LAYER_IDS.linkLines,
  LAYER_IDS.expiredLinkLines,
])

const LIVE_REPEATER_LAYERS = new Set<string>([
  LAYER_IDS.liveRepeaterCircles,
  LAYER_IDS.liveRepeaterLabels,
])

const LIVE_SONDE_LAYERS = new Set<string>([
  LAYER_IDS.liveSondeCircles,
  LAYER_IDS.liveSondeLabels,
])

const LIVE_APRS_LAYERS = new Set<string>([
  LAYER_IDS.liveAprsCircles,
  LAYER_IDS.liveAprsLabels,
])

const MESH_NODE_LAYERS = new Set<string>([
  LAYER_IDS.meshNodeCirclesMeshtastic,
  LAYER_IDS.meshNodeCirclesMeshcore,
  LAYER_IDS.meshNodeLabelsMeshtastic,
  LAYER_IDS.meshNodeLabelsMeshcore,
])

const LIVE_WEBSDR_LAYERS = new Set<string>([
  LAYER_IDS.webSdrCircles,
  LAYER_IDS.webSdrLabels,
])

const BTS_SITE_LAYERS = new Set<string>([
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
])

const MARITIME_FEATURE_LAYERS = new Set<string>([
  LAYER_IDS.maritimeZoneFill,
  LAYER_IDS.maritimeZoneLines,
  LAYER_IDS.maritimePortFill,
  LAYER_IDS.maritimePortLines,
  LAYER_IDS.maritimePortCircles,
  LAYER_IDS.maritimeFeatureAreaFill,
  LAYER_IDS.maritimeFeatureAreaLines,
  LAYER_IDS.maritimeFeatureRouteLines,
  LAYER_IDS.maritimeFeatureCableLines,
  LAYER_IDS.maritimeFeatureWreckCircles,
  LAYER_IDS.humanActivityAreaFill,
  LAYER_IDS.humanActivityAreaLines,
  LAYER_IDS.humanActivityPipelineLines,
  LAYER_IDS.humanActivityPointCircles,
])

const MARITIME_BATHYMETRY_LAYERS = new Set<string>([
  LAYER_IDS.bathymetryLines,
])

const MARITIME_HABITAT_LAYERS = new Set<string>([
  LAYER_IDS.seabedHabitatFill,
  LAYER_IDS.seabedHabitatLines,
])

const HOVER_THROTTLE_MS = 50
const MOVEEND_DEBOUNCE_MS = 300

function reportMapFailure(message: string, error: unknown): void {
  if (import.meta.env.DEV && import.meta.env.MODE !== 'test') {
    console.error(message, error)
  }
}

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function escapeHtml(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return '—'
  }

  return String(value).replace(/[&<>"']/g, (character) => {
    return HTML_ESCAPES[character] ?? character
  })
}

function networkSitePopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows: [string, unknown][] = [
    ['Kategoria', properties.site_category],
    ['Typ sieci', properties.network_type],
    ['Identyfikator', properties.site_ref],
    ['Status', properties.status],
    ['Lokalizacja', properties.location_name],
  ]

  const body = rows
    .map(([label, value]) => {
      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`
    })
    .join('')

  return `<div class="rf-popup"><dl>${body}</dl></div>`
}

// Older cached hotspot tiles may not carry a licence; the catalogue value is
// the fallback. The tile query now also emits licence and attribution.
const HOTSPOT_LICENSE = 'CC0 1.0'
const BROADBAND_ARCHIVAL_NOTE = 'SIIS 2020 — dane archiwalne'

function popupRowsHtml(rows: [string, unknown][]): string {
  return rows
    .map(([label, value]) => {
      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`
    })
    .join('')
}

function hotspotPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Nazwa', properties.name],
    ['Miasto', properties.city],
    ['Gmina', properties.commune],
    ['Ulica', properties.street],
    ['Źródło', properties.source],
    ['Licencja', properties.license ?? HOTSPOT_LICENSE],
    ['Atrybucja', properties.attribution],
  ]

  return `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl></div>`
}

function osmPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Nazwa', properties.name],
    ['Operator', properties.operator],
    ['Kategoria', properties.category],
    ['Źródło', properties.source],
    ['Licencja', properties.license],
    ['Atrybucja', properties.attribution],
  ]

  return `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl></div>`
}

function broadbandPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Nazwa', properties.name],
    ['Operator', properties.operator_name],
    ['Data migawki', properties.snapshot_date],
    ['Źródło', properties.source],
    ['Licencja', properties.license],
    ['Atrybucja', properties.attribution],
  ]

  return (
    `<div class="rf-popup">` +
    `<p class="rf-popup__warning">${BROADBAND_ARCHIVAL_NOTE}</p>` +
    `<dl>${popupRowsHtml(rows)}</dl>` +
    `</div>`
  )
}

/** Formats a stored hertz value as MHz (or kHz for low-band navaids). */
function frequencyLabel(value: unknown): string | null {
  const hertz = Number(value)
  if (!Number.isFinite(hertz) || hertz <= 0) {
    return null
  }
  if (hertz < 30_000_000) {
    return `${(hertz / 1_000).toFixed(0)} kHz`
  }
  return `${(hertz / 1_000_000).toFixed(3)} MHz`
}

/** Formats a stored metre value, keeping a valid zero. */
function metresLabel(value: unknown): string | null {
  if (value === null || value === undefined || value === '') {
    return null
  }
  const metres = Number(value)
  if (!Number.isFinite(metres)) {
    return null
  }
  return `${metres} m`
}

function airportPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['ICAO', properties.icao ?? properties.ident],
    ['IATA', properties.iata],
    ['Nazwa', properties.name],
    ['Typ', properties.airport_type],
    ['Gmina', properties.municipality],
    ['Elewacja', metresLabel(properties.elevation_m)],
    ['Źródło', properties.source],
    ['Licencja', properties.license],
    ['Atrybucja', properties.attribution],
  ]

  return `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl></div>`
}

function navaidPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Identyfikator', properties.ident],
    ['Nazwa', properties.name],
    ['Typ', properties.navaid_type],
    ['Częstotliwość', frequencyLabel(properties.frequency_hz)],
    ['Elewacja', metresLabel(properties.elevation_m)],
    ['Powiązane lotnisko', properties.associated_airport],
    ['Źródło', properties.source],
    ['Licencja', properties.license],
    ['Atrybucja', properties.attribution],
  ]

  return `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl></div>`
}

function airspacePopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Nazwa', properties.name],
    ['Typ', properties.airspace_type],
    ['Klasa', properties.airspace_class],
    ['Dolna granica', metresLabel(properties.lower_limit_m)],
    ['Górna granica', metresLabel(properties.upper_limit_m)],
    ['Źródło', properties.source],
    ['Licencja', properties.license],
    ['Atrybucja', properties.attribution],
  ]

  return (
    `<div class="rf-popup">` +
    `<p class="rf-popup__warning">Dane referencyjne — nie do nawigacji.</p>` +
    `<dl>${popupRowsHtml(rows)}</dl>` +
    `</div>`
  )
}

function lorawanNetworkLabel(properties: Record<string, unknown>): string | null {
  const netId = properties.net_id
  const tenantId = properties.tenant_id

  if (netId === null || netId === undefined || netId === '') {
    return tenantId === null || tenantId === undefined || tenantId === ''
      ? null
      : String(tenantId)
  }

  return tenantId === null || tenantId === undefined || tenantId === ''
    ? String(netId)
    : `${netId} / ${tenantId}`
}

/**
 * Packet Broker popup. Only the Task 3 MVT fields are read: no owner, contact,
 * or raw payload is available here. `source_updated_at` is the registry update
 * time and must never be labelled "last seen".
 */
function lorawanPopupHtml(properties: Record<string, unknown>): string {
  const rows: [string, unknown][] = [
    ['Bramka', properties.gateway_id],
    ['Identyfikator', properties.external_id],
    ['Sieć', lorawanNetworkLabel(properties)],
    ['EUI', formatLorawanEui(properties.eui)],
    ['Status', formatLorawanOnline(properties.online)],
    ['Umiejscowienie anteny', properties.antenna_placement],
    ['Liczba anten', properties.antenna_count],
    ['Wysokość', formatLorawanAltitude(properties.altitude_m)],
    ['Plan częstotliwości', properties.frequency_plan],
    ['Źródło planu', formatLorawanFrequencyPlanSource(properties.frequency_plan_source)],
    ['Aktualizacja źródła', formatLorawanSourceUpdated(properties.source_updated_at)],
    ['Atrybucja', LORAWAN_ATTRIBUTION],
  ]

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__warning">Lokalizacja publiczna opublikowana przez ` +
    `operatora sieci. Brak danych właściciela lub kontaktu.</p></div>`
  )
}

function meshNodePopupHtml(properties: Record<string, unknown>): string {
  const lastSeen =
    typeof properties.last_seen === 'number'
      ? new Date(properties.last_seen * 1000).toLocaleString('pl-PL')
      : null
  const battery =
    typeof properties.battery_pct === 'number'
      ? `${properties.battery_pct}%`
      : null
  const confidence =
    typeof properties.confidence === 'number'
      ? properties.confidence.toFixed(2)
      : null
  const rows: [string, unknown][] = [
    ['Nazwa', properties.long_name ?? properties.short_name],
    ['Źródło', properties.source],
    ['Rola', properties.role],
    ['Node ID', properties.node_id],
    ['Bateria', battery],
    ['Pewność', confidence],
    ['Ostatnio widziany', lastSeen],
  ]

  return (
    `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl>` +
    `<p class="rf-popup__warning">Dane: Meshtastic MQTT via MeshMap.net; ` +
    `MeshCore Map. Niepowiązane z projektami Meshtastic/MeshCore.</p></div>`
  )
}

function featureProperty(
  feature: MapGeoJSONFeature,
  key: string,
): string | null {
  const value = feature.properties?.[key]

  if (typeof value === 'string' || typeof value === 'number') {
    return String(value)
  }

  return null
}

function featureStationId(feature: MapGeoJSONFeature): string | null {
  return featureProperty(feature, 'id')
}

function liveSelectionFromFeature(
  feature: MapGeoJSONFeature,
): LiveSelection | null {
  const layerId = feature.layer?.id ?? ''

  if (LIVE_REPEATER_LAYERS.has(layerId)) {
    const id = featureProperty(feature, 'id')

    return id ? { kind: 'repeater', id } : null
  }

  if (LIVE_SONDE_LAYERS.has(layerId)) {
    const serial = featureProperty(feature, 'serial')

    return serial ? { kind: 'sonde', serial } : null
  }

  if (LIVE_APRS_LAYERS.has(layerId)) {
    const callsign = featureProperty(feature, 'callsign')

    return callsign ? { kind: 'aprs', callsign } : null
  }

  if (LIVE_WEBSDR_LAYERS.has(layerId)) {
    const id = featureProperty(feature, 'id')

    return id ? { kind: 'websdr', id } : null
  }

  return null
}

export const MapView = forwardRef<MapHandle, MapViewProps>(function MapView(
  {
    asOf,
    initialView,
    viewRequest,
    filters,
    liveTileVersion,
    liveSelection,
    selectedStation,
    sondeTrack,
    drapGrid,
    scanArea,
    losLine,
    tool,
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
  },
  ref,
) {
  const containerRef = useRef<HTMLDivElement | null>(null)
  const mapRef = useRef<MapLibreMap | null>(null)
  const popupRef = useRef<Popup | null>(null)
  // Guards the async air-quality detail enrichment: a later click must not be
  // overwritten by an earlier station's response.
  const popupRequestSeqRef = useRef(0)
  // The style-load handler adds the live sources with the current polling
  // version. Track it so the first ready effect does not re-apply the same
  // template and make MapLibre request every live tile twice.
  const appliedLiveTileVersionRef = useRef<number | null>(null)
  // A deep link can request a fly-to before MapLibre finishes loading.
  const pendingFlyRef = useRef<{ point: GeoPoint; zoom?: number } | null>(null)
  // The URL view is only a starting camera: keep the first value it had and
  // never follow later store updates, which the map itself produces.
  const initialViewRef = useRef(initialView)
  const initialViewAppliedRef = useRef(initialView !== undefined)
  // Only URL-driven requests move an existing map; ordinary `mapView` updates
  // come from the map itself and must never be echoed back as camera moves.
  const appliedViewRequestSeqRef = useRef<number | null>(null)

  if (initialView !== undefined && initialViewRef.current === undefined) {
    initialViewRef.current = initialView
  }
  // MapLibre fires `moveend` for every drag/zoom step; collapse them into one
  // view update so the station-list query does not refetch on every step.
  const moveEndTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const layersOpen = useUiStore((state) => state.layersOpen)
  const clearMapViewRequest = useUiStore(
    (state) => state.clearMapViewRequest,
  )
  const [ready, setReady] = useState(false)
  const [failed, setFailed] = useState(false)
  const [satelliteTileVersion, setSatelliteTileVersion] = useState(0)

  // The imperative map handlers read the latest props without re-binding.
  const asOfRef = useRef(asOf)
  const filtersRef = useRef(filters)
  const liveTileVersionRef = useRef(liveTileVersion)
  const selectedStationRef = useRef(selectedStation)
  const scanAreaRef = useRef(scanArea)
  const losLineRef = useRef(losLine)
  const toolRef = useRef(tool)
  const callbacksRef = useRef({
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
  })

  asOfRef.current = asOf
  filtersRef.current = filters
  liveTileVersionRef.current = liveTileVersion
  selectedStationRef.current = selectedStation
  scanAreaRef.current = scanArea
  losLineRef.current = losLine
  toolRef.current = tool
  callbacksRef.current = {
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
  }

  useEffect(() => {
    const container = containerRef.current
    if (!container) {
      return
    }

    let cancelled = false
    let map: MapLibreMap | null = null
    let styleReady = false

    void (async () => {
      try {
        const maplibregl = await import('maplibre-gl')
        if (cancelled) {
          return
        }

        // MapLibre derives its worker URL from its own module URL. Vite emits
        // the app chunk under a hashed name, so the default sibling worker
        // would 404. Point MapLibre at the worker asset Vite actually emits.
        maplibregl.setWorkerUrl(maplibreWorkerUrl)

        const initial = initialViewRef.current
        const options: MapOptions = initial
          ? {
              container,
              style: MAP_STYLE_URL,
              center: [initial.lon, initial.lat],
              zoom: initial.zoom,
              maxZoom: MAP_MAX_ZOOM,
              attributionControl: false,
            }
          : {
              container,
              style: MAP_STYLE_URL,
              bounds: POLAND_BOUNDS,
              fitBoundsOptions: { padding: 24 },
              maxZoom: MAP_MAX_ZOOM,
              attributionControl: false,
            }

        const instance = new maplibregl.Map(options)
        if (initial) {
          initialViewAppliedRef.current = true
        }
        map = instance
        mapRef.current = instance

        instance.addControl(new maplibregl.NavigationControl(), 'top-right')
        instance.addControl(
          new maplibregl.ScaleControl({ unit: 'metric' }),
          'bottom-left',
        )
        instance.addControl(
          new maplibregl.AttributionControl({ compact: true }),
          'bottom-right',
        )

        const handleError = (event: MapLibreErrorEvent) => {
          const status = (event.error as { status?: number } | undefined)?.status

          if (status === 401) {
            if (typeof window !== 'undefined') {
              window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
            }
            return
          }

          // A style URL that fails to load never fires `style.load`; surface it
          // instead of leaving an empty base map behind.
          if (!styleReady) {
            reportMapFailure('Map style failed to load', event.error)
            if (!cancelled) {
              setFailed(true)
            }
          }
        }

        // Register before waiting for the style so a failed style fetch is not
        // swallowed by the async load.
        instance.on('error', handleError)

        const handleStyleLoad = () => {
          if (cancelled) {
            return
          }

          styleReady = true
          setFailed(false)

          try {
            addDataSources(
              instance,
              asOfRef.current,
              liveTileVersionRef.current,
            )
            appliedLiveTileVersionRef.current = liveTileVersionRef.current
            addLayers(instance)
            applyFilters(instance, filtersRef.current)
            applyVisibility(instance, filtersRef.current, asOfRef.current)
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.selectedStation,
              selectedStationGeoJson(selectedStationRef.current),
            )
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.scanArea,
              scanAreaGeoJson(scanAreaRef.current),
            )
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.losLine,
              losLineGeoJson(losLineRef.current),
            )

            const handleClick = (event: MapMouseEvent) => {
              // An armed tool owns the next click: it must not be swallowed by
              // a station or link under the cursor.
              if (toolRef.current !== 'none') {
                callbacksRef.current.onMapPoint({
                  lat: event.lngLat.lat,
                  lon: event.lngLat.lng,
                })
                return
              }

              const features = instance.queryRenderedFeatures(event.point, {
                layers: CLICKABLE_LAYERS,
              })

              const openPopup = (html: string): number => {
                popupRef.current?.remove()
                popupRequestSeqRef.current += 1
                const popup = new maplibregl.Popup({
                  closeButton: true,
                  offset: 12,
                })
                  .setLngLat(event.lngLat)
                  .setHTML(html)
                  .addTo(instance)
                popupRef.current = popup

                return popupRequestSeqRef.current
              }

              // Station and live markers are drawn above the BTS/network
              // circles, so they win a mixed click. This keeps the existing
              // "station marker wins" invariant and matches LAYER_ORDER.
              const station = features.find((feature) =>
                STATION_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (station) {
                const stationId = featureStationId(station)
                if (stationId) {
                  callbacksRef.current.onSelectStation(stationId)
                }
                return
              }

              const meshNode = features.find((feature) =>
                MESH_NODE_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (meshNode) {
                openPopup(meshNodePopupHtml(meshNode.properties ?? {}))
                return
              }

              for (const feature of features) {
                const selection = liveSelectionFromFeature(feature)

                if (selection) {
                  callbacksRef.current.onSelectLive(selection)
                  return
                }
              }

              const externalSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.externalSiteCircles,
              )

              if (externalSite) {
                openPopup(hotspotPopupHtml(externalSite.properties ?? {}))
                return
              }

              const osmSite = features.find(
                (feature) => feature.layer?.id === LAYER_IDS.osmSiteCircles,
              )

              if (osmSite) {
                openPopup(osmPopupHtml(osmSite.properties ?? {}))
                return
              }

              const broadbandSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.broadbandSiteCircles,
              )

              if (broadbandSite) {
                openPopup(broadbandPopupHtml(broadbandSite.properties ?? {}))
                return
              }

              const airQuality = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.airQualityCircles,
              )

              if (airQuality) {
                const properties = airQuality.properties ?? {}
                const sequence = openPopup(
                  airQualityPopupHtml(properties),
                )
                const stationId = featureProperty(airQuality, 'id')

                // The MVT only carries the overall index; fetch the detail for
                // the pollutant sub-index categories and enrich the popup.
                if (stationId) {
                  void fetchAirQualityStationDetail(stationId)
                    .then((detail) => {
                      if (popupRequestSeqRef.current !== sequence) {
                        return
                      }
                      popupRef.current?.setHTML(
                        airQualityPopupHtml(properties, detail),
                      )
                    })
                    .catch(() => {
                      // The base popup already shows station/category/time.
                    })
                }
                return
              }

              const broadcastDvbSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.broadcastDvbSiteCircles,
              )

              if (broadcastDvbSite) {
                const properties = broadcastDvbSite.properties ?? {}
                const sequence = openPopup(dvbSitePopupHtml(properties))
                const siteId = featureProperty(broadcastDvbSite, 'site_id')

                // The tile carries the site summary only; fetch the current
                // transmitters for frequency, system, bandwidth and validity.
                if (siteId) {
                  void fetchDvbSiteDetail(siteId)
                    .then((detail) => {
                      if (popupRequestSeqRef.current !== sequence) {
                        return
                      }
                      popupRef.current?.setHTML(
                        dvbSitePopupHtml(properties, detail),
                      )
                    })
                    .catch(() => {
                      // The base popup already shows the site summary.
                    })
                }
                return
              }

              const broadcastSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.broadcastSiteCircles,
              )

              if (broadcastSite) {
                const properties = broadcastSite.properties ?? {}
                const sequence = openPopup(dabSitePopupHtml(properties))
                const siteId = featureProperty(broadcastSite, 'site_id')

                // The tile carries the site summary only; fetch the current
                // transmitters for frequency, polarization and validity.
                if (siteId) {
                  void fetchDabSiteDetail(siteId)
                    .then((detail) => {
                      if (popupRequestSeqRef.current !== sequence) {
                        return
                      }
                      popupRef.current?.setHTML(
                        dabSitePopupHtml(properties, detail),
                      )
                    })
                    .catch(() => {
                      // The base popup already shows the site summary.
                    })
                }
                return
              }

              const amateurNode = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.amateurNodeCircles,
              )

              if (amateurNode) {
                const properties = amateurNode.properties ?? {}
                const sequence = openPopup(amateurNodePopupHtml(properties))
                const nodeId = featureProperty(amateurNode, 'node_id')

                // The MVT carries the marker fields only; fetch the node detail
                // for the network name, location, updated time and provenance.
                if (nodeId) {
                  void fetchAmateurNodeDetail('PZK', nodeId)
                    .then((detail) => {
                      if (popupRequestSeqRef.current !== sequence) {
                        return
                      }
                      popupRef.current?.setHTML(
                        amateurNodePopupHtml(properties, detail),
                      )
                    })
                    .catch(() => {
                      // The base popup already shows callsign/modes/frequencies.
                    })
                }
                return
              }

              const atlasProbe = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.atlasProbeCircles,
              )

              if (atlasProbe) {
                openPopup(atlasProbePopupHtml(atlasProbe.properties ?? {}))
                return
              }

              const cellSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.cellSiteCircles,
              )

              if (cellSite) {
                openPopup(cellSitePopupHtml(cellSite.properties ?? {}))
                return
              }

              const satellitePosition = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.satellitePositionCircles,
              )

              if (satellitePosition) {
                openPopup(
                  satellitePositionPopupHtml(satellitePosition.properties ?? {}),
                )
                return
              }

              const maritimeFeature = features.find((feature) =>
                MARITIME_FEATURE_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (maritimeFeature) {
                openPopup(
                  maritimeFeaturePopupHtml(maritimeFeature.properties ?? {}),
                )
                return
              }

              const maritimeBathymetry = features.find((feature) =>
                MARITIME_BATHYMETRY_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (maritimeBathymetry) {
                openPopup(
                  bathymetryPopupHtml(maritimeBathymetry.properties ?? {}),
                )
                return
              }

              const maritimeHabitat = features.find((feature) =>
                MARITIME_HABITAT_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (maritimeHabitat) {
                openPopup(habitatPopupHtml(maritimeHabitat.properties ?? {}))
                return
              }

              const airport = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.airportCircles ||
                  feature.layer?.id === LAYER_IDS.airportLabels,
              )

              if (airport) {
                openPopup(airportPopupHtml(airport.properties ?? {}))
                return
              }

              // The unified BTS layer renders below the point layers checked
              // above (external sites, broadband, airports, ...), so a click
              // on overlapping features favours those first. The BTS layer is
              // the primary BTS entry point: a click on it opens the React
              // popover (and selects the site) instead of the raw network-site
              // tile popup, and it still outranks the raw `networkSiteCircles`
              // rendered below it.
              const btsSite = features.find((feature) =>
                BTS_SITE_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (btsSite) {
                const siteKey = featureProperty(btsSite, 'site_key')

                if (siteKey) {
                  callbacksRef.current.onSelectBts(siteKey)
                }
                return
              }

              const networkSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.networkSiteCircles,
              )

              if (networkSite) {
                openPopup(networkSitePopupHtml(networkSite.properties ?? {}))
                return
              }

              const navaid = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.navaidCircles ||
                  feature.layer?.id === LAYER_IDS.navaidLabels,
              )

              if (navaid) {
                openPopup(navaidPopupHtml(navaid.properties ?? {}))
                return
              }

              const airspace = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.airspaceFill ||
                  feature.layer?.id === LAYER_IDS.airspaceLines,
              )

              if (airspace) {
                openPopup(airspacePopupHtml(airspace.properties ?? {}))
                return
              }

              const lorawanGateway = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.lorawanGatewayCircles ||
                  feature.layer?.id === LAYER_IDS.lorawanGatewayClusters,
              )

              if (lorawanGateway) {
                openPopup(lorawanPopupHtml(lorawanGateway.properties ?? {}))
                return
              }

              // D-RAP is a background fill: every point or area layer wins.
              const drapCell = features.find(
                (feature) => feature.layer?.id === LAYER_IDS.drapHaf,
              )

              if (drapCell) {
                openPopup(drapPopupHtml(drapCell.properties ?? {}))
              }
            }

            let lastHoverAt = 0
            const handleMouseMove = (event: MapMouseEvent) => {
              const now = Date.now()
              if (now - lastHoverAt < HOVER_THROTTLE_MS) {
                return
              }
              lastHoverAt = now

              if (toolRef.current !== 'none') {
                instance.getCanvas().style.cursor = 'crosshair'
                return
              }

              const features = instance.queryRenderedFeatures(event.point, {
                layers: CLICKABLE_LAYERS,
              })
              instance.getCanvas().style.cursor =
                features.length > 0 ? 'pointer' : ''
            }

            const handleMoveEnd = () => {
              if (moveEndTimerRef.current !== null) {
                clearTimeout(moveEndTimerRef.current)
              }

              moveEndTimerRef.current = setTimeout(() => {
                moveEndTimerRef.current = null
                // The effect may have torn down between scheduling and firing
                // (e.g. a no-op clearTimeout); never report from a dead map.
                if (cancelled) {
                  return
                }
                const center = instance.getCenter()
                const [[west, south], [east, north]] = instance
                  .getBounds()
                  .toArray()

                callbacksRef.current.onViewChange({
                  lat: center.lat,
                  lon: center.lng,
                  zoom: instance.getZoom(),
                  bbox: `${west},${south},${east},${north}`,
                })
              }, MOVEEND_DEBOUNCE_MS)
            }

            instance.on('click', handleClick)
            instance.on('mousemove', handleMouseMove)
            instance.on('moveend', handleMoveEnd)

            setReady(true)
          } catch (error) {
            reportMapFailure('Map layer setup failed', error)
            if (!cancelled) {
              setFailed(true)
            }
          }
        }

        instance.once('style.load', handleStyleLoad)
      } catch (error) {
        reportMapFailure('Map initialisation failed', error)
        if (!cancelled) {
          setFailed(true)
        }
      }
    })()

    return () => {
      cancelled = true
      if (moveEndTimerRef.current !== null) {
        clearTimeout(moveEndTimerRef.current)
        moveEndTimerRef.current = null
      }
      popupRef.current?.remove()
      popupRef.current = null
      mapRef.current = null
      map?.remove()
    }
  }, [])

  useEffect(() => {
    const map = mapRef.current
    if (!map || initialView === undefined || initialViewAppliedRef.current) {
      return
    }

    // A URL view can land a render after the map was constructed (the URL is
    // read in an effect). Apply it once and let later store updates be ignored.
    initialViewAppliedRef.current = true
    map.jumpTo({
      center: [initialView.lon, initialView.lat],
      zoom: initialView.zoom,
    })
  }, [initialView])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready || !viewRequest) {
      return
    }

    if (appliedViewRequestSeqRef.current === viewRequest.seq) {
      return
    }

    appliedViewRequestSeqRef.current = viewRequest.seq
    map.jumpTo({
      center: [viewRequest.lon, viewRequest.lat],
      zoom: viewRequest.zoom,
    })

    // Consume the request so a fresh map instance cannot replay a stale URL
    // camera. The seq check keeps an older instance from clearing a newer one.
    clearMapViewRequest(viewRequest.seq)
  }, [clearMapViewRequest, ready, viewRequest])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    syncSourceTiles(map, asOf, filtersRef.current)
  }, [asOf, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready || asOf !== null) {
      return
    }

    // The sources were created with this version during style load; syncing
    // again would request the same tiles a second time.
    if (appliedLiveTileVersionRef.current === liveTileVersion) {
      return
    }

    appliedLiveTileVersionRef.current = liveTileVersion
    const rebuilt = syncLiveSourceTiles(map, liveTileVersion)

    // The fallback rebuild appends visible layers; restore the toggles after
    // it. A plain `setTiles` leaves the existing visibility untouched.
    if (rebuilt) {
      applyVisibility(map, filtersRef.current, asOf)
    }
  }, [asOf, liveTileVersion, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    applyFilters(map, filters)
    applyVisibility(map, filters, asOf)
  }, [filters, asOf, ready])

  useEffect(() => {
    if (!ready || asOf !== null || !filters.showSatellitePositions) {
      return
    }

    const timer = window.setInterval(() => {
      setSatelliteTileVersion((version) => version + 1)
    }, 10_000)
    return () => window.clearInterval(timer)
  }, [asOf, filters.showSatellitePositions, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready || asOf !== null || !filters.showSatellitePositions) {
      return
    }

    syncSatelliteSourceTiles(map, satelliteTileVersion)
    applyVisibility(map, filtersRef.current, asOf)
  }, [asOf, filters.showSatellitePositions, ready, satelliteTileVersion])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.selectedStation,
      selectedStationGeoJson(selectedStation),
    )
  }, [selectedStation, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.scanArea,
      scanAreaGeoJson(scanArea),
    )
  }, [scanArea, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.losLine,
      losLineGeoJson(losLine),
    )
  }, [losLine, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    // Live data has no historical view. The serial check also prevents a
    // cached track from the previous selection painting for one frame.
    const selectedSonde =
      asOf === null && liveSelection?.kind === 'sonde'
        ? liveSelection.serial
        : null
    const positions =
      selectedSonde && sondeTrack?.serial === selectedSonde
        ? sondeTrack.positions
        : null

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.sondeTrack,
      sondeTrackGeoJson(positions, selectedSonde),
    )
  }, [asOf, liveSelection, ready, sondeTrack])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.drapHaf,
      drapGrid ?? { type: 'FeatureCollection', features: [] },
    )
  }, [drapGrid, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    map.getCanvas().style.cursor = tool === 'none' ? '' : 'crosshair'
  }, [tool, ready])

  useEffect(() => {
    if (!ready) {
      return
    }

    const pending = pendingFlyRef.current
    if (!pending) {
      return
    }

    pendingFlyRef.current = null
    const map = mapRef.current
    if (!map) {
      return
    }

    map.flyTo({
      center: [pending.point.lon, pending.point.lat],
      zoom: pending.zoom ?? Math.max(map.getZoom(), 12),
    })
  }, [ready])

  useImperativeHandle(
    ref,
    () => ({
      flyTo(point: GeoPoint, zoom?: number) {
        const map = mapRef.current
        if (!map) {
          pendingFlyRef.current = { point, zoom }
          return
        }

        map.flyTo({
          center: [point.lon, point.lat],
          zoom: zoom ?? Math.max(map.getZoom(), 12),
        })
      },
    }),
    [],
  )

  return (
    <div
      data-testid="map-view"
      className="relative h-full w-full overflow-hidden bg-slate-950"
    >
      <div
        ref={containerRef}
        data-testid="map-canvas"
        role="application"
        aria-label="Mapa stacji"
        className="absolute! inset-0"
      />

      <div className="pointer-events-none absolute top-3 left-3 z-10 flex max-h-[calc(100%-1.5rem)] flex-col gap-2 overflow-y-auto">
        <div className="pointer-events-auto">
          <MapControls />
        </div>
        <div className="pointer-events-auto" hidden={!layersOpen}>
          <LayerToggles />
        </div>
      </div>

      <div
        data-testid="map-bottom-legends"
        className="pointer-events-none absolute bottom-12 left-3 z-10 flex max-w-sm flex-col gap-2"
      >
        {asOf === null &&
        (filters.showMaritimeZones ||
          filters.showMaritimePorts ||
          filters.showMaritimeFeatures ||
          filters.showMaritimeBathymetry ||
          filters.showSeabedHabitats ||
          filters.showHumanActivities) ? (
          <div
            data-testid="maritime-map-attribution"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            {filters.showMaritimeZones ||
            filters.showMaritimePorts ||
            filters.showMaritimeFeatures ? (
              <p>{MARITIME_SIPAM_ATTRIBUTION}</p>
            ) : null}
            {filters.showMaritimeBathymetry ? (
              <p>{MARITIME_BATHYMETRY_ATTRIBUTION}</p>
            ) : null}
            {filters.showSeabedHabitats ? (
              <p>{MARITIME_HABITATS_ATTRIBUTION}</p>
            ) : null}
            {filters.showHumanActivities ? (
              <p>{MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION}</p>
            ) : null}
          </div>
        ) : null}

        {filters.showMaritimeBathymetry && asOf === null ? (
          <div
            data-testid="maritime-bathymetry-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">Batymetria</p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {MARITIME_DEPTH_LEGEND.map((entry) => (
                <li key={entry.key} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block h-0.5 w-4"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{MARITIME_BATHYMETRY_WARNING}</p>
          </div>
        ) : null}

        {filters.showSeabedHabitats && asOf === null ? (
          <div
            data-testid="maritime-habitats-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              Siedliska denne (EUNIS)
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {MARITIME_EUNIS_LEVEL2_LEGEND.map((entry) => (
                <li key={entry.code} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-sm"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{MARITIME_HABITATS_MODELLED}</p>
          </div>
        ) : null}

        {filters.showMaritimeFeatures && asOf === null ? (
          <div
            data-testid="maritime-restrictions-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              Bezpieczeństwo i infrastruktura
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {MARITIME_RESTRICTION_LEGEND.map((entry) => (
                <li key={entry.type} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {filters.showHumanActivities && asOf === null ? (
          <div
            data-testid="maritime-wind-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              Aktywność człowieka (EMODnet)
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {MARITIME_WIND_STATUS_LEGEND.map((entry) => (
                <li key={entry.status} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
          </div>
        ) : null}

        {filters.showAmateurNodes && asOf === null ? (
          <div
            data-testid="amateur-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {AMATEUR_LAYER_LABEL}
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {AMATEUR_STATUS_LEGEND.map((entry) => (
                <li key={entry.status} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{AMATEUR_PZK_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showAtlasProbes && asOf === null ? (
          <div
            data-testid="atlas-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {ATLAS_LAYER_LABEL}
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {ATLAS_STATUS_LEGEND.map((entry) => (
                <li key={entry.status} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{ATLAS_APPROXIMATE_NOTE}</p>
            <p>{ATLAS_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showCellSites && asOf === null ? (
          <div
            data-testid="cells-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {CELLS_LAYER_LABEL}
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {CELL_RADIO_LEGEND.map((entry) => (
                <li key={entry.radio} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{CELLS_ZOOM_NOTE}</p>
            <p>{CELLS_APPROXIMATE_NOTE}</p>
            <p>{CELLS_SCOPE_NOTE}</p>
            <p>{CELLS_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showBtsSites && asOf === null ? (
          <div
            data-testid="bts-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              BTS (połączone)
            </p>
            <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showSatellitePositions && asOf === null ? (
          <div
            data-testid="satellite-positions-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {SATELLITE_POSITIONS_LAYER_LABEL}
            </p>
            <p>{SATELLITE_POSITIONS_NOTE}</p>
            <p>{CELESTRAK_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showBroadcastDvbSites && asOf === null ? (
          <div
            data-testid="dvb-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {DVB_LAYER_LABEL}
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {DVB_SCOPE_LEGEND.map((entry) => (
                <li key={entry.scope} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{DVB_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showBroadcastSites && asOf === null ? (
          <div
            data-testid="dab-map-legend"
            className="pointer-events-none max-w-sm rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground"
          >
            <p className="mb-1 font-semibold text-foreground">
              {DAB_LAYER_LABEL}
            </p>
            <ul className="flex flex-wrap gap-x-3 gap-y-1">
              {DAB_SCOPE_LEGEND.map((entry) => (
                <li key={entry.scope} className="flex items-center gap-1">
                  <span
                    aria-hidden="true"
                    className="inline-block size-2 rounded-full"
                    style={{ backgroundColor: entry.color }}
                  />
                  {entry.label}
                </li>
              ))}
            </ul>
            <p className="mt-1">{DAB_ATTRIBUTION}</p>
          </div>
        ) : null}

        {filters.showAirQuality && asOf === null ? (
          <p
            data-testid="air-quality-map-attribution"
            className="pointer-events-none max-w-xs rounded-md border border-border bg-card/95 px-2 py-1 text-[11px] text-muted-foreground"
          >
            {`${AIR_QUALITY_ATTRIBUTION} · ${AIR_QUALITY_LICENSE} · dane przetworzone i zagregowane`}
          </p>
        ) : null}

        {filters.showDrapHaf && asOf === null ? (
          <p
            data-testid="drap-map-attribution"
            className="pointer-events-none max-w-xs rounded-md border border-border bg-card/95 px-2 py-1 text-[11px] text-muted-foreground"
          >
            {SPACE_WEATHER_ATTRIBUTION}
          </p>
        ) : null}
      </div>

      {failed ? (
        <div
          role="status"
          className="absolute inset-x-4 bottom-4 z-10 mx-auto max-w-sm rounded-lg border border-border bg-card/95 px-4 py-3 text-sm text-muted-foreground"
        >
          Nie udało się załadować mapy. Odśwież stronę, aby spróbować ponownie.
        </div>
      ) : null}
    </div>
  )
})
