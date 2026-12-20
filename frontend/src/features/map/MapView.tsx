import {
  forwardRef,
  useCallback,
  useEffect,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
} from 'react'
import type {
  ErrorEvent as MapLibreErrorEvent,
  Map as MapLibreMap,
  MapGeoJSONFeature,
  MapMouseEvent,
  MapOptions,
  Popup,
} from 'maplibre-gl'
import { AlertTriangle, Compass, Loader2, LocateFixed, Minus, Plus } from 'lucide-react'

import 'maplibre-gl/dist/maplibre-gl.css'
import maplibreWorkerUrl from 'maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url'

import { Button } from '@/components/ui/button'
import { useAppConfig } from '@/features/config/useAppConfig'
import { useTheme } from '@/theme/ThemeProvider'

import { drapPopupHtml } from '@/features/propagation/drapLayer'
import {
  airQualityPopupHtml,
  fetchAirQualityStationDetail,
} from '@/features/environment/airQuality'
import {
  dabSitePopupHtml,
  fetchDabSiteDetail,
} from '@/features/broadcast/dab'
import {
  dvbSitePopupHtml,
  fetchDvbSiteDetail,
} from '@/features/broadcast/dvb'
import {
  amateurNodePopupHtml,
  fetchAmateurNodeDetail,
} from '@/features/amateur/amateur'
import { atlasProbePopupHtml } from '@/features/atlas/atlas'
import { cellSitePopupHtml } from '@/features/cells/cells'
import { satellitePositionPopupHtml } from '@/features/satellites/satellitePositions'
import {
  bathymetryPopupHtml,
  habitatPopupHtml,
  maritimeFeaturePopupHtml,
} from '@/features/maritime/maritime'
import { UNAUTHORIZED_EVENT } from '@/lib/api'
import type {
  GeoPoint,
  NetworkPath,
  PropagationDrapFeatureCollection,
  StationDetail,
} from '@/types/api'
import {
  GRAPH_GATED_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  formatCapacityGbps,
  formatKnownLengthKm,
} from '@/features/network/network'

import { captureMapSnapshot } from './mapSnapshot'
import { MapControls } from './MapControls'
import { MapLayersButton } from './LayerManager'
import { MapAttributionsButton } from './MapAttributions'
import { MapFeatureObjectsButton } from './MapFeaturePanel'
import {
  addMeasureOverlay,
  removeMeasureOverlay,
  setMeasureOverlayData,
} from './MapMeasureOverlay'
import { canonicalFeatureLayerId, filterExperimentalLayers } from './layerCatalog'
import { BTS_CLUSTERS_MAX_ZOOM } from './btsDensity'
import { maidenheadGridForViewport } from './maidenheadGrid'
import { useMapUiActions } from './MapUiProvider'
import type {
  LiveSelection,
  MapFilters,
  MeasureState,
  MapViewRequest,
} from './mapUiState'
import {
  getMapStyleUrl,
  MAP_MAX_ZOOM,
  POLAND_BOUNDS,
  POLISH_MAP_LOCALE,
} from './mapConfig'
import {
  DEFAULT_COVERAGE_METRIC,
  PATH_HIGHLIGHT_NOTICE,
  pathHighlightFeatureCollection,
  type CoverageMetric,
} from './networkLayers'
import {
  BTS_CLUSTER_ZOOM_ACTION_ATTR,
  buildFeaturePopupHtml,
  buildFeatureSummary,
  isNetworkLayer,
  withPopupContextLinks,
  type MapFeatureSummary,
} from './mapFeatureDetails'
import type { MapHandle } from './mapHandle'
import {
  addLayers,
  addMaidenheadGridOverlay,
  applyCoverageMetricPaint,
  applyFilters,
  applyVisibility,
  LAYER_IDS,
  LAYER_ORDER,
  losLineGeoJson,
  OVERLAY_SOURCE_IDS,
  removeMaidenheadGridOverlay,
  scanAreaGeoJson,
  selectedStationGeoJson,
  setGeoJsonSourceData,
  setMaidenheadGridData,
  sondeTrackGeoJson,
  type LosLine,
  type ScanArea,
  type SondeTrack,
} from './mapLayers'
import { getMapPalette, type MapPalette } from './mapPalette'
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

export type MapPathHighlightStatus =
  | 'idle'
  | 'invalid'
  | 'loading'
  | 'error'
  | 'gated'
  | 'empty'
  | 'out-of-range'
  | 'ready'

export interface MapPathHighlightState {
  status: MapPathHighlightStatus
  selectedPath: NetworkPath | null
  pathIndex: number
  pathsCount: number
  maxHops: number
  fromCityId: number | null
  toCityId: number | null
}

export interface MapViewProps {
  asOf: string | null
  /** A map view restored from the URL; only used for the initial camera. */
  initialView?: { lat: number; lon: number; zoom: number }
  /** An explicit camera move, e.g. from a URL popstate. */
  viewRequest?: MapViewRequest | null
  filters: MapFilters
  /** URL-owned coverage metric selecting the fill property (default gigabit). */
  coverageMetric?: CoverageMetric
  /** Client-fetched path highlight state; null when inactive/historical. */
  pathHighlight?: MapPathHighlightState | null
  liveTileVersion: number
  liveSelection: LiveSelection | null
  selectedStation: StationDetail | null
  sondeTrack: SondeTrack | null
  drapGrid: PropagationDrapFeatureCollection | null
  scanArea: ScanArea | null
  losLine: LosLine | null
  /** Ephemeral distance/radius measurement overlay; null when closed. */
  measure?: MeasureState | null
  tool: 'none' | 'scan' | 'los' | 'measure'
  onSelectStation: (id: string) => void
  onSelectLive: (selection: LiveSelection) => void
  onSelectBts: (siteKey: string) => void
  onMapPoint: (point: GeoPoint) => void
  onViewChange: (view: MapViewState) => void
  /**
   * Render the built-in floating MapControls, layer chip/manager and feature
   * list trigger inside MapView. MapPage turns this off because
   * MapShellControls owns that floating chrome.
   */
  showBuiltInControls?: boolean
}

export type { MapHandle } from './mapHandle'
export type { MapFeatureSummary } from './mapFeatureDetails'

const KEYBOARD_PAN_PX = 80
const MAP_KEYBOARD_INSTRUCTIONS =
  'Mapa stacji. Użyj strzałek, aby przesuwać mapę, klawiszy plus i minus, aby zmieniać zbliżenie, oraz klawisza 0 lub Home, aby ustawić północ.'

const CLICKABLE_LAYERS = [
  LAYER_IDS.networkSiteCircles,
  LAYER_IDS.btsClusterCircles,
  LAYER_IDS.btsClusterLabels,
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
  LAYER_IDS.networkCityCircles,
  LAYER_IDS.networkCityLabels,
  LAYER_IDS.networkCityBoundaryFill,
  LAYER_IDS.networkCityBoundaryLines,
  LAYER_IDS.networkFacilityCircles,
  LAYER_IDS.networkIxpCircles,
  LAYER_IDS.fiberRouteLines,
  LAYER_IDS.fiberRouteApproxLines,
  LAYER_IDS.submarineCableLines,
  LAYER_IDS.submarineCableApproxLines,
  LAYER_IDS.submarineLandingCircles,
  LAYER_IDS.networkPerformanceDeclared,
  LAYER_IDS.networkPerformanceMeasured,
  LAYER_IDS.networkCoverageFill,
  LAYER_IDS.networkAsnPresenceCircles,
  LAYER_IDS.networkOutageEventsCircles,
  LAYER_IDS.pathHighlightLines,
  LAYER_IDS.pathHighlightApproxLines,
  LAYER_IDS.pathHighlightEndpoints,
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

const BTS_CLUSTER_LAYERS = new Set<string>([
  LAYER_IDS.btsClusterCircles,
  LAYER_IDS.btsClusterLabels,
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

const OVERLAY_LAYER_IDS = new Set<string>([
  LAYER_IDS.selectedHalo,
  LAYER_IDS.scanCircle,
  LAYER_IDS.sondeTrackLine,
  LAYER_IDS.sondeHalo,
  LAYER_IDS.losLine,
  LAYER_IDS.losTarget,
  LAYER_IDS.maidenheadGridLines,
  LAYER_IDS.maidenheadGridLabels,
])

const HOVER_THROTTLE_MS = 50
const MOVEEND_DEBOUNCE_MS = 300

function reportMapFailure(message: string, error: unknown): void {
  if (import.meta.env.DEV && import.meta.env.MODE !== 'test') {
    console.error(message, error)
  }
}

function isWebglFailure(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error ?? '')

  return /webgl|context creation|failed to create.*context|could not initialize/i.test(
    message,
  )
}

type LinearRing = readonly (readonly number[])[]

function finitePoint(point: readonly number[]): [number, number] | null {
  const lng = point[0]
  const lat = point[1]
  if (
    typeof lng !== 'number' ||
    typeof lat !== 'number' ||
    !Number.isFinite(lng) ||
    !Number.isFinite(lat)
  ) {
    return null
  }

  return [lng, lat]
}

function normalizedRing(ring: LinearRing): [number, number][] {
  const points: [number, number][] = []
  for (const point of ring) {
    const finite = finitePoint(point)
    if (finite) {
      points.push(finite)
    }
  }

  return points
}

function pointInRing(
  x: number,
  y: number,
  ring: readonly [number, number][],
): boolean {
  let inside = false
  for (
    let index = 0, previous = ring.length - 1;
    index < ring.length;
    previous = index++
  ) {
    const [xi, yi] = ring[index]!
    const [xj, yj] = ring[previous]!
    if ((yi > y) !== (yj > y)) {
      const intersectionX = ((xj - xi) * (y - yi)) / (yj - yi) + xi
      if (x < intersectionX) {
        inside = !inside
      }
    }
  }

  return inside
}

function pointOnRingBoundary(
  x: number,
  y: number,
  ring: readonly [number, number][],
): boolean {
  for (let index = 0; index < ring.length; index++) {
    const [ax, ay] = ring[index]!
    const [bx, by] = ring[(index + 1) % ring.length]!
    const cross = (x - ax) * (by - ay) - (y - ay) * (bx - ax)
    if (Math.abs(cross) > 1e-12) {
      continue
    }

    if (
      x >= Math.min(ax, bx) - 1e-12 &&
      x <= Math.max(ax, bx) + 1e-12 &&
      y >= Math.min(ay, by) - 1e-12 &&
      y <= Math.max(ay, by) + 1e-12
    ) {
      return true
    }
  }

  return false
}

function pointInPolygon(
  x: number,
  y: number,
  outer: readonly [number, number][],
  holes: readonly (readonly [number, number][])[],
): boolean {
  if (!pointInRing(x, y, outer) || pointOnRingBoundary(x, y, outer)) {
    return false
  }

  for (const hole of holes) {
    if (pointInRing(x, y, hole) || pointOnRingBoundary(x, y, hole)) {
      return false
    }
  }

  return true
}

function ringCentroid(
  ring: readonly [number, number][],
): [number, number] | null {
  if (ring.length < 3) {
    return null
  }

  let twiceArea = 0
  let sumX = 0
  let sumY = 0
  for (let index = 0; index < ring.length; index++) {
    const [x1, y1] = ring[index]!
    const [x2, y2] = ring[(index + 1) % ring.length]!
    const cross = x1 * y2 - x2 * y1
    twiceArea += cross
    sumX += (x1 + x2) * cross
    sumY += (y1 + y2) * cross
  }

  if (Math.abs(twiceArea) < 1e-12) {
    return null
  }

  const x = sumX / (3 * twiceArea)
  const y = sumY / (3 * twiceArea)
  return Number.isFinite(x) && Number.isFinite(y) ? [x, y] : null
}

/**
 * Find an interior point for a possibly concave polygon by scanning horizontal
 * lines between distinct vertex latitudes. Unlike a vertex average, every
 * chosen midpoint is validated against the outer ring and all holes.
 */
function scanlineInteriorPoint(
  outer: readonly [number, number][],
  holes: readonly (readonly [number, number][])[],
): [number, number] | null {
  const rings = [outer, ...holes].filter((ring) => ring.length >= 3)
  const latitudes = [
    ...new Set(rings.flatMap((ring) => ring.map(([, lat]) => lat))),
  ].sort((a, b) => a - b)

  let best: [number, number] | null = null
  let bestWidth = -1

  for (let index = 0; index < latitudes.length - 1; index++) {
    const y = (latitudes[index]! + latitudes[index + 1]!) / 2
    if (y <= latitudes[index]! || y >= latitudes[index + 1]!) {
      continue
    }

    const intersections: number[] = []
    for (const ring of rings) {
      for (let edge = 0; edge < ring.length; edge++) {
        const [x1, y1] = ring[edge]!
        const [x2, y2] = ring[(edge + 1) % ring.length]!
        if ((y1 > y) === (y2 > y)) {
          continue
        }

        const x = x1 + ((y - y1) * (x2 - x1)) / (y2 - y1)
        if (Number.isFinite(x)) {
          intersections.push(x)
        }
      }
    }

    intersections.sort((a, b) => a - b)
    for (let edge = 0; edge < intersections.length - 1; edge++) {
      const width = intersections[edge + 1]! - intersections[edge]!
      if (width <= bestWidth) {
        continue
      }

      const x = (intersections[edge]! + intersections[edge + 1]!) / 2
      if (pointInPolygon(x, y, outer, holes)) {
        best = [x, y]
        bestWidth = width
      }
    }
  }

  return best
}

function polygonInteriorPoint(
  rings: readonly LinearRing[],
): [number, number] | null {
  const outer = normalizedRing(rings[0] ?? [])
  if (outer.length === 0) {
    return null
  }
  if (outer.length < 3) {
    return outer[0]!
  }

  const holes = rings
    .slice(1)
    .map(normalizedRing)
    .filter((ring) => ring.length >= 3)
  const centroid = ringCentroid(outer)
  if (centroid && pointInPolygon(centroid[0], centroid[1], outer, holes)) {
    return centroid
  }

  return scanlineInteriorPoint(outer, holes) ?? outer[0]!
}

function featureLngLat(feature: MapGeoJSONFeature): [number, number] | null {
  const candidate = feature as unknown as {
    lngLat?: { lng?: number; lat?: number } | [number, number]
  }
  if (candidate.lngLat) {
    if (Array.isArray(candidate.lngLat)) {
      const [lng, lat] = candidate.lngLat
      if (Number.isFinite(lng) && Number.isFinite(lat)) {
        return [lng, lat]
      }
    } else if (
      typeof candidate.lngLat.lng === 'number' &&
      typeof candidate.lngLat.lat === 'number' &&
      Number.isFinite(candidate.lngLat.lng) &&
      Number.isFinite(candidate.lngLat.lat)
    ) {
      return [candidate.lngLat.lng, candidate.lngLat.lat]
    }
  }

  const geometry = feature.geometry
  if (!geometry) {
    return null
  }

  if (geometry.type === 'Point') {
    const [lng, lat] = geometry.coordinates
    return Number.isFinite(lng) && Number.isFinite(lat) ? [lng, lat] : null
  }

  if (geometry.type === 'MultiPoint' && geometry.coordinates.length > 0) {
    const [lng, lat] = geometry.coordinates[0]!
    return Number.isFinite(lng) && Number.isFinite(lat) ? [lng, lat] : null
  }

  if (geometry.type === 'LineString' && geometry.coordinates.length > 0) {
    const coords = geometry.coordinates
    const middle = coords[Math.floor(coords.length / 2)]!
    return [middle[0], middle[1]]
  }

  if (geometry.type === 'MultiLineString' && geometry.coordinates.length > 0) {
    const middle =
      geometry.coordinates[0]![
        Math.floor(geometry.coordinates[0]!.length / 2)
      ]!
    return [middle[0], middle[1]]
  }

  if (geometry.type === 'Polygon' && geometry.coordinates.length > 0) {
    return polygonInteriorPoint(geometry.coordinates)
  }

  if (geometry.type === 'MultiPolygon' && geometry.coordinates.length > 0) {
    for (const polygon of geometry.coordinates) {
      const point = polygonInteriorPoint(polygon)
      if (point) {
        return point
      }
    }
    return null
  }

  return null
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
    coverageMetric = DEFAULT_COVERAGE_METRIC,
    pathHighlight = null,
    liveTileVersion,
    liveSelection,
    selectedStation,
    sondeTrack,
    drapGrid,
    scanArea,
    losLine,
    measure = null,
    tool,
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
    showBuiltInControls = true,
  },
  ref,
) {
  const { theme } = useTheme()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(filters, experimentalMapLayers),
    [filters, experimentalMapLayers],
  )
  const palette = getMapPalette(theme)
  const paletteRef = useRef<MapPalette>(palette)
  const themeRef = useRef(theme)
  const styleReadyRef = useRef(false)
  const viewportListenersRef = useRef<Set<() => void>>(new Set())
  const previousThemeRef = useRef(theme)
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
  // never follow later provider updates, which the map itself produces.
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
  const { clearMapViewRequest } = useMapUiActions()
  const [ready, setReady] = useState(false)
  const [error, setError] = useState<'load' | 'webgl' | null>(null)
  const [retryNonce, setRetryNonce] = useState(0)
  const [satelliteTileVersion, setSatelliteTileVersion] = useState(0)
  const satelliteTileVersionRef = useRef(satelliteTileVersion)
  satelliteTileVersionRef.current = satelliteTileVersion
  const appliedSatelliteTileVersionRef = useRef<number | null>(null)

  // The imperative map handlers read the latest props without re-binding.
  const asOfRef = useRef(asOf)
  const filtersRef = useRef(effectiveFilters)
  const coverageMetricRef = useRef(coverageMetric)
  const pathHighlightRef = useRef(pathHighlight)
  const liveTileVersionRef = useRef(liveTileVersion)
  const liveSelectionRef = useRef(liveSelection)
  const selectedStationRef = useRef(selectedStation)
  const sondeTrackRef = useRef(sondeTrack)
  const drapGridRef = useRef(drapGrid)
  const scanAreaRef = useRef(scanArea)
  const losLineRef = useRef(losLine)
  const measureRef = useRef(measure)
  const measureLayersAddedRef = useRef(false)
  const maidenheadGridAddedRef = useRef(false)
  const toolRef = useRef(tool)
  const callbacksRef = useRef({
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
  })

  themeRef.current = theme
  paletteRef.current = palette
  asOfRef.current = asOf
  filtersRef.current = effectiveFilters
  coverageMetricRef.current = coverageMetric
  pathHighlightRef.current = pathHighlight
  liveTileVersionRef.current = liveTileVersion
  liveSelectionRef.current = liveSelection
  selectedStationRef.current = selectedStation
  sondeTrackRef.current = sondeTrack
  drapGridRef.current = drapGrid
  scanAreaRef.current = scanArea
  losLineRef.current = losLine
  measureRef.current = measure
  toolRef.current = tool
  callbacksRef.current = {
    onSelectStation,
    onSelectLive,
    onSelectBts,
    onMapPoint,
    onViewChange,
  }

  const syncMaidenheadGrid = useCallback((instance: MapLibreMap) => {
    if (!filtersRef.current.showMaidenheadGrid) {
      return
    }

    const zoom =
      typeof instance.getZoom === 'function' ? instance.getZoom() : 0
    const bounds =
      typeof instance.getBounds === 'function'
        ? instance.getBounds().toArray()
        : null
    if (!Array.isArray(bounds) || bounds.length < 2) {
      setMaidenheadGridData(instance, {
        cells: [],
        lineFeatures: [],
      })
      return
    }

    const [[west, south], [east, north]] = bounds
    if (
      typeof west !== 'number' ||
      typeof south !== 'number' ||
      typeof east !== 'number' ||
      typeof north !== 'number'
    ) {
      setMaidenheadGridData(instance, {
        cells: [],
        lineFeatures: [],
      })
      return
    }

    const grid = maidenheadGridForViewport(
      { west, south, east, north },
      zoom,
    )
    setMaidenheadGridData(instance, grid)
  }, [])

  const zoomIn = useCallback(() => {
    mapRef.current?.zoomIn()
  }, [])

  const zoomOut = useCallback(() => {
    mapRef.current?.zoomOut()
  }, [])

  const resetNorth = useCallback(() => {
    mapRef.current?.resetNorth()
  }, [])

  const retry = useCallback(() => {
    setReady(false)
    setError(null)
    setRetryNonce((value) => value + 1)
  }, [])

  const queryVisibleFeatures = useCallback((): MapFeatureSummary[] => {
    const map = mapRef.current
    if (!map || !styleReadyRef.current) {
      return []
    }

    const isStyleLoaded = (
      map as unknown as { isStyleLoaded?: () => boolean }
    ).isStyleLoaded
    if (typeof isStyleLoaded === 'function' && !isStyleLoaded.call(map)) {
      return []
    }

    const availableLayers = LAYER_ORDER.filter((layerId) => {
      if (OVERLAY_LAYER_IDS.has(layerId)) {
        return false
      }
      return typeof map.getLayer === 'function' ? Boolean(map.getLayer(layerId)) : true
    })
    if (availableLayers.length === 0) {
      return []
    }

    const features = map.queryRenderedFeatures({
      layers: availableLayers,
    }) as MapGeoJSONFeature[]
    const summaries: MapFeatureSummary[] = []
    const seen = new Set<string>()

    for (const feature of features) {
      const rawLayerId = feature.layer?.id ?? 'unknown'
      const layerId = canonicalFeatureLayerId(rawLayerId)
      const properties = (feature.properties ?? {}) as Record<string, unknown>
      const lngLat = featureLngLat(feature)
      if (!lngLat) {
        continue
      }

      const summary = buildFeatureSummary(
        layerId,
        properties,
        lngLat,
        `${layerId}:${lngLat[0]},${lngLat[1]}`,
      )
      const key = `${summary.layerId}:${summary.id}`
      if (seen.has(key)) {
        continue
      }
      seen.add(key)
      summaries.push(summary)
    }

    return summaries
  }, [])

  const handleKeyboard = useCallback(
    (event: ReactKeyboardEvent<HTMLDivElement>) => {
      const target = event.target as HTMLElement | null
      if (
        target &&
        (target.tagName === 'INPUT' ||
          target.tagName === 'TEXTAREA' ||
          target.tagName === 'SELECT' ||
          target.isContentEditable ||
          target.closest('[contenteditable="true"]'))
      ) {
        return
      }

      if (event.ctrlKey || event.metaKey || event.altKey) {
        return
      }

      const map = mapRef.current
      if (!map) {
        return
      }

      switch (event.key) {
        case 'ArrowLeft':
          event.preventDefault()
          map.panBy([-KEYBOARD_PAN_PX, 0], { duration: 0 })
          break
        case 'ArrowRight':
          event.preventDefault()
          map.panBy([KEYBOARD_PAN_PX, 0], { duration: 0 })
          break
        case 'ArrowUp':
          event.preventDefault()
          map.panBy([0, -KEYBOARD_PAN_PX], { duration: 0 })
          break
        case 'ArrowDown':
          event.preventDefault()
          map.panBy([0, KEYBOARD_PAN_PX], { duration: 0 })
          break
        case '+':
        case '=':
          event.preventDefault()
          map.zoomIn()
          break
        case '-':
        case '_':
          event.preventDefault()
          map.zoomOut()
          break
        case '0':
        case 'Home':
          event.preventDefault()
          map.resetNorth()
          break
      }
    },
    [],
  )

  useEffect(() => {
    const container = containerRef.current
    if (!container) {
      return
    }

    let cancelled = false
    let map: MapLibreMap | null = null
    let interactionBound = false
    let webglContextError = false
    const subscriptions: Array<() => void> = []
    styleReadyRef.current = false

    const handleWebglContextError = () => {
      webglContextError = true
      if (!cancelled) {
        setReady(false)
        setError('webgl')
      }
    }
    container.addEventListener(
      'webglcontextcreationerror',
      handleWebglContextError,
      true,
    )

    void (async () => {
      try {
        const maplibregl = await import('maplibre-gl')
        if (cancelled) {
          return
        }

        const maybeSupported = (
          maplibregl as unknown as { supported?: () => boolean }
        ).supported
        if (typeof maybeSupported === 'function' && !maybeSupported()) {
          if (!cancelled) {
            setReady(false)
            setError('webgl')
          }
          return
        }

        // MapLibre derives its worker URL from its own module URL. Vite emits
        // the app chunk under a hashed name, so the default sibling worker
        // would 404. Point MapLibre at the worker asset Vite actually emits.
        maplibregl.setWorkerUrl(maplibreWorkerUrl)

        const initial = initialViewRef.current
        const styleUrl = getMapStyleUrl(themeRef.current)
        const options: MapOptions = initial
          ? {
              container,
              style: styleUrl,
              center: [initial.lon, initial.lat],
              zoom: initial.zoom,
              maxZoom: MAP_MAX_ZOOM,
              attributionControl: false,
              keyboard: false,
              locale: POLISH_MAP_LOCALE,
              // Keeps the WebGL buffer readable for the PNG export button.
              canvasContextAttributes: { preserveDrawingBuffer: true },
            }
          : {
              container,
              style: styleUrl,
              bounds: POLAND_BOUNDS,
              fitBoundsOptions: { padding: 24 },
              maxZoom: MAP_MAX_ZOOM,
              attributionControl: false,
              keyboard: false,
              locale: POLISH_MAP_LOCALE,
              // Keeps the WebGL buffer readable for the PNG export button.
              canvasContextAttributes: { preserveDrawingBuffer: true },
            }

        const instance = new maplibregl.Map(options)
        if (webglContextError) {
          instance.remove()
          if (!cancelled) {
            setReady(false)
            setError('webgl')
          }
          return
        }
        if (initial) {
          initialViewAppliedRef.current = true
        }
        map = instance
        mapRef.current = instance

        instance.addControl(
          new maplibregl.ScaleControl({ unit: 'metric' }),
          'bottom-left',
        )
        instance.addControl(
          new maplibregl.AttributionControl({ compact: true }),
          'bottom-right',
        )

        const notifyCurrentViewport = () => {
          for (const listener of viewportListenersRef.current) {
            listener()
          }
        }

        const bindEvent = (
          type: Parameters<MapLibreMap['on']>[0],
          handler: (event: never) => void,
        ) => {
          const subscription = instance.on(
            type,
            handler as never,
          ) as unknown as { unsubscribe?: () => void } | undefined
          if (subscription && typeof subscription.unsubscribe === 'function') {
            subscriptions.push(() => subscription.unsubscribe?.())
          } else {
            subscriptions.push(() => {
              instance.off?.(type, handler as never)
            })
          }
        }

        const markFailure = (message: string, failure: unknown) => {
          reportMapFailure(message, failure)
          if (!cancelled) {
            setReady(false)
            setError(
              webglContextError || isWebglFailure(failure)
                ? 'webgl'
                : 'load',
            )
          }
        }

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
          if (!styleReadyRef.current) {
            markFailure('Map style failed to load', event.error)
          }
        }

        // Register before waiting for the style so a failed style fetch is not
        // swallowed by the async load.
        bindEvent('error', handleError as (event: never) => void)
        bindEvent('idle', notifyCurrentViewport as (event: never) => void)
        bindEvent(
          'sourcedata',
          notifyCurrentViewport as (event: never) => void,
        )

        const handleStyleLoad = () => {
          if (cancelled) {
            return
          }

          styleReadyRef.current = true
          setError(null)

          try {
            const activePalette = paletteRef.current
            addDataSources(
              instance,
              asOfRef.current,
              liveTileVersionRef.current,
            )
            appliedLiveTileVersionRef.current = liveTileVersionRef.current
            addLayers(instance, activePalette)
            // A theme style switch recreates every source. Restore the
            // current SGP4 polling version (including version 0) after the
            // layers exist so the next tick is the only request that changes
            // it.
            syncSatelliteSourceTiles(
              instance,
              satelliteTileVersionRef.current,
              activePalette,
            )
            appliedSatelliteTileVersionRef.current =
              satelliteTileVersionRef.current
            applyFilters(instance, filtersRef.current)
            applyVisibility(instance, filtersRef.current, asOfRef.current)
            applyCoverageMetricPaint(
              instance,
              activePalette,
              coverageMetricRef.current,
            )
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.pathHighlight,
              pathHighlightFeatureCollection(
                filtersRef.current.showPathHighlight &&
                  asOfRef.current === null
                  ? pathHighlightRef.current?.selectedPath ?? null
                  : null,
              ),
            )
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
            const selectedSonde =
              asOfRef.current === null &&
              liveSelectionRef.current?.kind === 'sonde'
                ? liveSelectionRef.current.serial
                : null
            const sondePositions =
              selectedSonde &&
              sondeTrackRef.current?.serial === selectedSonde
                ? sondeTrackRef.current.positions
                : null
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.sondeTrack,
              sondeTrackGeoJson(sondePositions, selectedSonde),
            )
            setGeoJsonSourceData(
              instance,
              OVERLAY_SOURCE_IDS.drapHaf,
              drapGridRef.current ?? {
                type: 'FeatureCollection',
                features: [],
              },
            )
            maidenheadGridAddedRef.current = false
            if (filtersRef.current.showMaidenheadGrid) {
              addMaidenheadGridOverlay(instance, activePalette)
              maidenheadGridAddedRef.current = true
              syncMaidenheadGrid(instance)
            }
            measureLayersAddedRef.current = false
            if (measureRef.current) {
              addMeasureOverlay(instance, activePalette)
              measureLayersAddedRef.current = true
              setMeasureOverlayData(instance, measureRef.current)
            }
            instance.getCanvas().style.cursor =
              toolRef.current === 'none' ? '' : 'crosshair'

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

              const openPopup = (
                rawHtml: string,
                onReady?: (popup: Popup) => void,
              ): number => {
                popupRef.current?.remove()
                popupRequestSeqRef.current += 1
                const zoom =
                  typeof instance.getZoom === 'function'
                    ? instance.getZoom()
                    : undefined
                const html = withPopupContextLinks(rawHtml, {
                  point: {
                    lat: event.lngLat.lat,
                    lon: event.lngLat.lng,
                  },
                  zoom,
                })
                const popup = new maplibregl.Popup({
                  closeButton: true,
                  offset: 12,
                })
                  .setLngLat(event.lngLat)
                  .setHTML(html)
                  .addTo(instance)
                popupRef.current = popup
                onReady?.(popup)

                return popupRequestSeqRef.current
              }

              const popupContextFor = (feature: MapGeoJSONFeature) => {
                const coords = featureLngLat(feature) ?? [
                  event.lngLat.lng,
                  event.lngLat.lat,
                ]
                const zoom =
                  typeof instance.getZoom === 'function'
                    ? instance.getZoom()
                    : undefined

                return {
                  point: { lat: coords[1], lon: coords[0] },
                  zoom,
                }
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
                openPopup(
                  buildFeaturePopupHtml(
                    meshNode.layer?.id ?? LAYER_IDS.meshNodeCirclesMeshtastic,
                    meshNode.properties ?? {},
                    popupContextFor(meshNode),
                  ),
                )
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
                openPopup(
                  buildFeaturePopupHtml(
                    LAYER_IDS.externalSiteCircles,
                    externalSite.properties ?? {},
                    popupContextFor(externalSite),
                  ),
                )
                return
              }

              const osmSite = features.find(
                (feature) => feature.layer?.id === LAYER_IDS.osmSiteCircles,
              )

              if (osmSite) {
                openPopup(
                  buildFeaturePopupHtml(
                    LAYER_IDS.osmSiteCircles,
                    osmSite.properties ?? {},
                    popupContextFor(osmSite),
                  ),
                )
                return
              }

              const broadbandSite = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.broadbandSiteCircles,
              )

              if (broadbandSite) {
                openPopup(
                  buildFeaturePopupHtml(
                    LAYER_IDS.broadbandSiteCircles,
                    broadbandSite.properties ?? {},
                    popupContextFor(broadbandSite),
                  ),
                )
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

              const networkFeature = features.find((feature) =>
                isNetworkLayer(feature.layer?.id ?? ''),
              )

              if (networkFeature) {
                openPopup(
                  buildFeaturePopupHtml(
                    networkFeature.layer?.id ?? LAYER_IDS.networkCityCircles,
                    networkFeature.properties ?? {},
                    popupContextFor(networkFeature),
                  ),
                )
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
                openPopup(
                  buildFeaturePopupHtml(
                    airport.layer?.id ?? LAYER_IDS.airportCircles,
                    airport.properties ?? {},
                    popupContextFor(airport),
                  ),
                )
                return
              }

              // Low-zoom BTS clusters render above the unified site markers
              // and own the click: open the count popup with its "Przybliż"
              // action, which flies to zoom 10 where individual sites appear.
              const btsCluster = features.find((feature) =>
                BTS_CLUSTER_LAYERS.has(feature.layer?.id ?? ''),
              )

              if (btsCluster) {
                const point = featureLngLat(btsCluster) ?? [
                  event.lngLat.lng,
                  event.lngLat.lat,
                ]
                openPopup(
                  buildFeaturePopupHtml(
                    btsCluster.layer?.id ?? LAYER_IDS.btsClusterCircles,
                    btsCluster.properties ?? {},
                  ),
                  (popup) => {
                    const element = (
                      popup as unknown as {
                        getElement?: () => HTMLElement | undefined
                      }
                    ).getElement?.()
                    const action = element?.querySelector<HTMLButtonElement>(
                      `[${BTS_CLUSTER_ZOOM_ACTION_ATTR}]`,
                    )
                    action?.addEventListener('click', (clickEvent) => {
                      clickEvent.stopPropagation()
                      popup.remove()
                      // Always land on zoom 10 where individual BTS sites
                      // replace the low-zoom clusters (never jump to z11 from
                      // a cluster clicked at z9).
                      instance.flyTo({
                        center: [point[0], point[1]],
                        zoom: Math.min(
                          MAP_MAX_ZOOM,
                          BTS_CLUSTERS_MAX_ZOOM + 1,
                        ),
                      })
                    })
                  },
                )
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
                openPopup(
                  buildFeaturePopupHtml(
                    LAYER_IDS.networkSiteCircles,
                    networkSite.properties ?? {},
                    popupContextFor(networkSite),
                  ),
                )
                return
              }

              const navaid = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.navaidCircles ||
                  feature.layer?.id === LAYER_IDS.navaidLabels,
              )

              if (navaid) {
                openPopup(
                  buildFeaturePopupHtml(
                    navaid.layer?.id ?? LAYER_IDS.navaidCircles,
                    navaid.properties ?? {},
                    popupContextFor(navaid),
                  ),
                )
                return
              }

              const airspace = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.airspaceFill ||
                  feature.layer?.id === LAYER_IDS.airspaceLines,
              )

              if (airspace) {
                openPopup(
                  buildFeaturePopupHtml(
                    airspace.layer?.id ?? LAYER_IDS.airspaceFill,
                    airspace.properties ?? {},
                    popupContextFor(airspace),
                  ),
                )
                return
              }

              const lorawanGateway = features.find(
                (feature) =>
                  feature.layer?.id === LAYER_IDS.lorawanGatewayCircles ||
                  feature.layer?.id === LAYER_IDS.lorawanGatewayClusters,
              )

              if (lorawanGateway) {
                openPopup(
                  buildFeaturePopupHtml(
                    lorawanGateway.layer?.id ??
                      LAYER_IDS.lorawanGatewayCircles,
                    lorawanGateway.properties ?? {},
                    popupContextFor(lorawanGateway),
                  ),
                )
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
              notifyCurrentViewport()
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
                if (filtersRef.current.showMaidenheadGrid) {
                  syncMaidenheadGrid(instance)
                }
              }, MOVEEND_DEBOUNCE_MS)
            }

            if (!interactionBound) {
              interactionBound = true
              bindEvent('click', handleClick as (event: never) => void)
              bindEvent(
                'mousemove',
                handleMouseMove as (event: never) => void,
              )
              bindEvent(
                'moveend',
                handleMoveEnd as (event: never) => void,
              )
            }

            setReady(true)
            notifyCurrentViewport()
          } catch (error) {
            markFailure('Map layer setup failed', error)
          }
        }

        bindEvent('style.load', handleStyleLoad as (event: never) => void)
      } catch (error) {
        reportMapFailure('Map initialisation failed', error)
        if (!cancelled) {
          setReady(false)
          setError(
            webglContextError || isWebglFailure(error) ? 'webgl' : 'load',
          )
        }
      }
    })()

    return () => {
      cancelled = true
      if (moveEndTimerRef.current !== null) {
        clearTimeout(moveEndTimerRef.current)
        moveEndTimerRef.current = null
      }
      container.removeEventListener(
        'webglcontextcreationerror',
        handleWebglContextError,
        true,
      )
      for (const unsubscribe of subscriptions) {
        unsubscribe()
      }
      subscriptions.length = 0
      styleReadyRef.current = false
      measureLayersAddedRef.current = false
      maidenheadGridAddedRef.current = false
      popupRef.current?.remove()
      popupRef.current = null
      mapRef.current = null
      map?.remove()
    }
  }, [retryNonce, syncMaidenheadGrid])

  // Switch the base style with the UI theme. MapLibre keeps the camera; the
  // persistent `style.load` handler re-adds our sources, layers, filters,
  // visibility and overlay data with the new palette.
  useEffect(() => {
    if (previousThemeRef.current === theme) {
      return
    }
    previousThemeRef.current = theme

    const map = mapRef.current
    if (!map || typeof map.setStyle !== 'function') {
      return
    }

    styleReadyRef.current = false
    measureLayersAddedRef.current = false
    try {
      map.setStyle(getMapStyleUrl(theme))
    } catch (failure) {
      reportMapFailure('Map style switch failed', failure)
      setReady(false)
      setError(isWebglFailure(failure) ? 'webgl' : 'load')
    }
  }, [theme])

  useEffect(() => {
    const map = mapRef.current
    if (!map || initialView === undefined || initialViewAppliedRef.current) {
      return
    }

    // A URL view can land a render after the map was constructed (the URL is
    // read in an effect). Apply it once and let later provider updates be ignored.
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

    syncSourceTiles(map, asOf, filtersRef.current, paletteRef.current)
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
    const rebuilt = syncLiveSourceTiles(
      map,
      liveTileVersion,
      paletteRef.current,
    )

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

    applyFilters(map, effectiveFilters)
    applyVisibility(map, effectiveFilters, asOf)
  }, [effectiveFilters, asOf, ready])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    applyCoverageMetricPaint(map, paletteRef.current, coverageMetric)
  }, [coverageMetric, ready, theme])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready) {
      return
    }

    setGeoJsonSourceData(
      map,
      OVERLAY_SOURCE_IDS.pathHighlight,
      pathHighlightFeatureCollection(
        asOf === null && effectiveFilters.showPathHighlight
          ? pathHighlight?.selectedPath ?? null
          : null,
      ),
    )
  }, [
    asOf,
    effectiveFilters.showPathHighlight,
    pathHighlight,
    ready,
  ])

  useEffect(() => {
    if (
      !ready ||
      asOf !== null ||
      !effectiveFilters.showSatellitePositions
    ) {
      return
    }

    const timer = window.setInterval(() => {
      setSatelliteTileVersion((version) => version + 1)
    }, 10_000)
    return () => window.clearInterval(timer)
  }, [asOf, effectiveFilters.showSatellitePositions, ready])

  useEffect(() => {
    const map = mapRef.current
    if (
      !map ||
      !ready ||
      asOf !== null ||
      !effectiveFilters.showSatellitePositions
    ) {
      return
    }

    if (appliedSatelliteTileVersionRef.current !== satelliteTileVersion) {
      appliedSatelliteTileVersionRef.current = satelliteTileVersion
      syncSatelliteSourceTiles(map, satelliteTileVersion, paletteRef.current)
    }
    applyVisibility(map, filtersRef.current, asOf)
  }, [
    asOf,
    effectiveFilters.showSatellitePositions,
    ready,
    satelliteTileVersion,
  ])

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
    if (!map || !ready || !styleReadyRef.current) {
      return
    }

    if (effectiveFilters.showMaidenheadGrid) {
      if (!maidenheadGridAddedRef.current) {
        addMaidenheadGridOverlay(map, paletteRef.current)
        maidenheadGridAddedRef.current = true
      }
      syncMaidenheadGrid(map)
    } else if (maidenheadGridAddedRef.current) {
      removeMaidenheadGridOverlay(map)
      maidenheadGridAddedRef.current = false
    }
  }, [effectiveFilters.showMaidenheadGrid, ready, syncMaidenheadGrid])

  useEffect(() => {
    const map = mapRef.current
    if (!map || !ready || !styleReadyRef.current) {
      return
    }

    if (measure) {
      if (!measureLayersAddedRef.current) {
        addMeasureOverlay(map, paletteRef.current)
        measureLayersAddedRef.current = true
      }
      setMeasureOverlayData(map, measure)
    } else if (measureLayersAddedRef.current) {
      setMeasureOverlayData(map, null)
      removeMeasureOverlay(map)
      measureLayersAddedRef.current = false
    }
  }, [measure, ready])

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

  const flyTo = useCallback((point: GeoPoint, zoom?: number) => {
    const map = mapRef.current
    if (!map) {
      pendingFlyRef.current = { point, zoom }
      return
    }

    map.flyTo({
      center: [point.lon, point.lat],
      zoom: zoom ?? Math.max(map.getZoom(), 12),
    })
  }, [])

  useImperativeHandle(
    ref,
    () => ({
      flyTo,
      zoomIn,
      zoomOut,
      resetNorth,
      queryVisibleFeatures,
      subscribeViewport(listener: () => void) {
        viewportListenersRef.current.add(listener)
        return () => {
          viewportListenersRef.current.delete(listener)
        }
      },
      captureSnapshot(options) {
        const map = mapRef.current
        if (!map) {
          return Promise.reject(
            new Error('Mapa nie jest gotowa do zapisu.'),
          )
        }

        return captureMapSnapshot(map, options)
      },
    }),
    [flyTo, queryVisibleFeatures, resetNorth, zoomIn, zoomOut],
  )

  const geolocationSupported =
    typeof navigator !== 'undefined' && Boolean(navigator.geolocation)

  const handleGeolocate = () => {
    if (
      typeof navigator === 'undefined' ||
      !navigator.geolocation
    ) {
      return
    }

    navigator.geolocation.getCurrentPosition(
      (position) => {
        const map = mapRef.current
        if (!map) {
          return
        }
        map.flyTo({
          center: [position.coords.longitude, position.coords.latitude],
          zoom: Math.max(map.getZoom(), 12),
        })
      },
      () => {
        // Permission denied/unavailable: keep the current view.
      },
    )
  }

  return (
    <div
      data-testid="map-view"
      className="relative h-full w-full overflow-hidden bg-background"
      style={{ backgroundColor: palette.background }}
    >
      {/* The map viewport is intentionally a focusable labelled region with
          arrow/zoom shortcuts; it avoids role="application" so assistive tech
          keeps browse semantics, which is why the two interaction rules are
          scoped off for this single element. */}
      {/* eslint-disable jsx-a11y/no-noninteractive-element-interactions */}
      <div
        ref={containerRef}
        data-testid="map-canvas"
        role="region"
        tabIndex={0}
        aria-label="Mapa stacji"
        aria-describedby="map-keyboard-instructions"
        onKeyDown={handleKeyboard}
        className="absolute! inset-0 outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-inset"
      />
      {/* eslint-enable jsx-a11y/no-noninteractive-element-interactions */}
      <p id="map-keyboard-instructions" className="sr-only">
        {MAP_KEYBOARD_INSTRUCTIONS}
      </p>

      {ready &&
      !error &&
      asOf === null &&
      effectiveFilters.showPathHighlight &&
      pathHighlight &&
      pathHighlight.status !== 'idle' ? (
        <div
          data-testid="map-path-highlight-status"
          role={pathHighlight.status === 'error' ? 'alert' : 'status'}
          aria-live="polite"
          className="pointer-events-none absolute bottom-10 left-3 z-10 flex max-w-[min(24rem,calc(100%-1.5rem))] flex-col gap-1 rounded-lg border border-border bg-card/95 p-2 text-xs text-card-foreground shadow-sm backdrop-blur"
        >
          <p className="font-semibold">Podświetlenie ścieżki</p>
          {pathHighlight.status === 'invalid' ? (
            <p>
              Podaj poprawne, różne identyfikatory miast początkowego i
              końcowego (pathFrom / pathTo).
            </p>
          ) : null}
          {pathHighlight.status === 'loading' ? <p>Ładowanie ścieżki…</p> : null}
          {pathHighlight.status === 'error' ? (
            <p>Nie udało się pobrać ścieżki. Spróbuj ponownie.</p>
          ) : null}
          {pathHighlight.status === 'gated' ? <p>{GRAPH_GATED_NOTE}</p> : null}
          {pathHighlight.status === 'empty' ? (
            <p>Brak ścieżek dla wybranych miast.</p>
          ) : null}
          {pathHighlight.status === 'out-of-range' ? (
            <p>Nie znaleziono ścieżki o wybranym indeksie.</p>
          ) : null}
          {pathHighlight.status === 'ready' && pathHighlight.selectedPath ? (
            <>
              <p>{PATH_HIGHLIGHT_NOTICE}</p>
              <p>
                {`Ścieżka ${pathHighlight.pathIndex + 1} z ${pathHighlight.pathsCount} · ` +
                  `${pathHighlight.selectedPath.hops} przeskoków · ` +
                  `${formatKnownLengthKm(pathHighlight.selectedPath.total_length_km)} · ` +
                  `bottleneck: ${formatCapacityGbps(pathHighlight.selectedPath.bottleneck_capacity_gbps)}`}
              </p>
              <p>
                {pathHighlight.selectedPath.complete_capacity
                  ? PATH_COMPLETE_CAPACITY_NOTE
                  : PATH_INCOMPLETE_CAPACITY_NOTE}
              </p>
              {pathHighlight.selectedPath.has_approximate_segment ? (
                <p>{PATH_APPROXIMATE_WARNING}</p>
              ) : null}
            </>
          ) : null}
        </div>
      ) : null}

      {!ready && !error ? (
        <div
          role="status"
          aria-live="polite"
          data-testid="map-loading"
          className="absolute inset-0 z-20 flex flex-col items-center justify-center gap-3 bg-background p-6 text-sm text-muted-foreground"
        >
          <Loader2 aria-hidden="true" className="size-6 animate-spin" />
          <p>Ładowanie mapy…</p>
        </div>
      ) : null}

      {error ? (
        <div
          role="alert"
          data-testid="map-error"
          className="absolute inset-0 z-20 flex items-center justify-center bg-background p-4"
        >
          <div className="flex max-w-sm flex-col gap-3 rounded-lg border border-border bg-card p-4 text-sm text-card-foreground shadow-sm">
            <div className="flex items-start gap-2">
              <AlertTriangle
                aria-hidden="true"
                className="mt-0.5 size-5 shrink-0 text-destructive"
              />
              <p>
                {error === 'webgl'
                  ? 'Mapa nie może zostać wyświetlona, ponieważ WebGL jest niedostępny w tej przeglądarce. Włącz akcelerację sprzętową lub użyj innej przeglądarki.'
                  : 'Nie udało się załadować mapy. Sprawdź połączenie z siecią i spróbuj ponownie.'}
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              <Button type="button" onClick={retry}>
                Spróbuj ponownie
              </Button>
              {error === 'webgl' ? (
                <Button
                  type="button"
                  variant="outline"
                  onClick={() => window.location.reload()}
                >
                  Odśwież stronę
                </Button>
              ) : null}
            </div>
          </div>
        </div>
      ) : null}

      {showBuiltInControls ? (
        <div className="pointer-events-none absolute top-3 left-3 z-10 flex max-h-[calc(100%-1.5rem)] max-w-[calc(100%-1.5rem)] flex-col gap-2 overflow-y-auto">
          <div className="pointer-events-auto flex flex-wrap items-center gap-1.5">
            <MapLayersButton
              legendFilters={effectiveFilters}
              legendAsOf={asOf}
              legendCoverageMetric={coverageMetric}
            />
            <MapFeatureObjectsButton />
            <MapAttributionsButton filters={effectiveFilters} asOf={asOf} />
          </div>
          <div className="pointer-events-auto w-fit">
            <MapControls />
          </div>
        </div>
      ) : null}

      {ready && !error ? (
        <>
          <div
            role="group"
            aria-label="Sterowanie mapą"
            className="pointer-events-auto absolute top-1/2 right-3 z-10 flex -translate-y-1/2 flex-col gap-2"
          >
            <Button
              type="button"
              variant="secondary"
              size="icon-lg"
              aria-label="Przybliż mapę"
              title="Przybliż mapę"
              onClick={zoomIn}
              className="shadow-sm"
            >
              <Plus aria-hidden="true" />
            </Button>
            <Button
              type="button"
              variant="secondary"
              size="icon-lg"
              aria-label="Oddal mapę"
              title="Oddal mapę"
              onClick={zoomOut}
              className="shadow-sm"
            >
              <Minus aria-hidden="true" />
            </Button>
            {geolocationSupported ? (
              <Button
                type="button"
                variant="secondary"
                size="icon-lg"
                aria-label="Pokaż moją lokalizację"
                title="Pokaż moją lokalizację"
                onClick={handleGeolocate}
                className="shadow-sm"
              >
                <LocateFixed aria-hidden="true" />
              </Button>
            ) : null}
            <Button
              type="button"
              variant="secondary"
              size="icon-lg"
              aria-label="Ustaw północ"
              title="Ustaw północ"
              onClick={resetNorth}
              className="shadow-sm"
            >
              <Compass aria-hidden="true" />
            </Button>
          </div>

        </>
      ) : null}
    </div>
  )
})
