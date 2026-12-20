import type { Theme } from '@/theme/theme'

/** Map-wide configuration shared by the imperative MapLibre helpers. */

const DEFAULT_LIGHT_STYLE_URL =
  'https://tiles.openfreemap.org/styles/positron'
const DEFAULT_DARK_STYLE_URL = 'https://tiles.openfreemap.org/styles/dark'

/**
 * Runtime overrides injected by the deterministic fixture server
 * (`scripts/fixtures/fixture-server.mjs`) so Playwright/Lighthouse exercise
 * the map without external tile requests. They are honored only when the
 * bundle is built with `VITE_FIXTURE_MODE=true` (the fixture Playwright and
 * Lighthouse builds set it); production and Docker builds leave the flag unset
 * and ignore any injected globals in favor of the build-time Vite variables.
 */
interface RuntimeMapStyleConfig {
  __RF_MAP_STYLE_LIGHT_URL__?: string
  __RF_MAP_STYLE_DARK_URL__?: string
}

/** Resolve the MapLibre style for the active UI theme. */
export function getMapStyleUrl(theme: Theme): string {
  const runtime = globalThis as typeof globalThis & RuntimeMapStyleConfig
  // Vite folds this to a constant at build time so production bundles drop
  // the runtime override branch entirely.
  const useFixtureOverrides = import.meta.env.VITE_FIXTURE_MODE === 'true'

  if (theme === 'dark') {
    const fixtureUrl = useFixtureOverrides
      ? runtime.__RF_MAP_STYLE_DARK_URL__
      : undefined

    return (
      fixtureUrl ??
      import.meta.env.VITE_MAP_STYLE_DARK_URL ??
      DEFAULT_DARK_STYLE_URL
    )
  }

  const fixtureUrl = useFixtureOverrides
    ? runtime.__RF_MAP_STYLE_LIGHT_URL__
    : undefined

  return (
    fixtureUrl ??
    import.meta.env.VITE_MAP_STYLE_LIGHT_URL ??
    DEFAULT_LIGHT_STYLE_URL
  )
}

/** Font family for MapLibre symbol labels (provided by OpenFreeMap glyphs). */
export const MAP_TEXT_FONT = 'Noto Sans Regular'

/**
 * Polish translations for MapLibre's built-in controls and popup chrome.
 * Passed through `MapOptions.locale` so native control titles/labels are
 * localized alongside the custom React control rail.
 */
export const POLISH_MAP_LOCALE: Record<string, string> = {
  'AttributionControl.ToggleAttribution': 'Pokaż lub ukryj atrybucję',
  'AttributionControl.MapFeedback': 'Przekaż opinię o mapie',
  'FullscreenControl.Enter': 'Włącz pełny ekran',
  'FullscreenControl.Exit': 'Wyłącz pełny ekran',
  'GeolocateControl.FindMyLocation': 'Znajdź moją lokalizację',
  'GeolocateControl.LocationNotAvailable': 'Lokalizacja jest niedostępna',
  'LogoControl.Title': 'Logo MapLibre',
  'Map.Title': 'Mapa',
  'Marker.Title': 'Znacznik mapy',
  'NavigationControl.ResetBearing': 'Ustaw północ',
  'NavigationControl.ZoomIn': 'Przybliż mapę',
  'NavigationControl.ZoomOut': 'Oddal mapę',
  'Popup.Close': 'Zamknij okno',
  'ScaleControl.Feet': 'ft',
  'ScaleControl.Meters': 'm',
  'ScaleControl.Kilometers': 'km',
  'ScaleControl.Miles': 'mi',
  'ScaleControl.NauticalMiles': 'nm',
  'GlobeControl.Enable': 'Włącz widok globusa',
  'GlobeControl.Disable': 'Wyłącz widok globusa',
  'TerrainControl.Enable': 'Włącz rzeźbę terenu',
  'TerrainControl.Disable': 'Wyłącz rzeźbę terenu',
  'CooperativeGesturesHandler.WindowsHelpText':
    'Użyj Ctrl i kółka myszy, aby zmienić zbliżenie mapy',
  'CooperativeGesturesHandler.MacHelpText':
    'Użyj ⌘ i kółka myszy, aby zmienić zbliżenie mapy',
  'CooperativeGesturesHandler.MobileHelpText':
    'Użyj dwóch palców, aby przesunąć mapę',
}

/** Allowed URL `coverageMetric` values (mirrors backend validation). */
export const COVERAGE_METRICS = ['gigabit', 'ftth', '5g', 'fwa'] as const
export type CoverageMetric = (typeof COVERAGE_METRICS)[number]
export const DEFAULT_COVERAGE_METRIC: CoverageMetric = 'gigabit'
export const COVERAGE_METRIC_PROPERTIES: Readonly<
  Record<CoverageMetric, string>
> = {
  gigabit: 'gigabit_pct',
  ftth: 'ftth_pct',
  '5g': '5g_pct',
  fwa: 'fwa_pct',
}

export function isCoverageMetric(value: string): value is CoverageMetric {
  return (COVERAGE_METRICS as readonly string[]).includes(value)
}

export function coverageMetricProperty(metric: CoverageMetric): string {
  return COVERAGE_METRIC_PROPERTIES[metric]
}

/** MVT sources stop at this zoom; MapLibre overzooms beyond it. */
export const MAX_ZOOM = 14

/** The interactive map may zoom past the source maximum. */
export const MAP_MAX_ZOOM = 18

export const TILE_SIZE = 512

/**
 * The unified BTS layer only renders from this zoom. The MVT SQL keeps
 * OpenCelliD-only/ambiguous sites out below zoom 10, so the country view shows
 * UKE-derived and matched sites only.
 */
export const BTS_SITES_LAYER_MIN_ZOOM = 6

/** BTS site labels appear at the same zoom as the existing station labels. */
export const BTS_SITES_LABEL_MIN_ZOOM = 10

/** Poland's bounding box as `[west, south, east, north]`. */
export const POLAND_BOUNDS: [number, number, number, number] = [
  14.1, 49.0, 24.2, 54.9,
]

/**
 * MVT source identifiers. Most match the backend layer names so a tile can be
 * traced from the network request back to the style source. `osm` is a
 * client-side source id for the `external_sites` tile layer filtered with
 * `source=OSM`, so it can coexist with the hotspot source.
 */
export const SOURCE_IDS = {
  stations: 'stations',
  links: 'links',
  network_sites: 'network_sites',
  liveRepeaters: 'live_repeaters',
  liveSondes: 'live_sondes',
  liveAprs: 'live_aprs',
  meshNodes: 'mesh_nodes',
  webSdrs: 'web_sdrs',
  externalSites: 'external_sites',
  osm: 'osm',
  broadbandSites: 'broadband_sites',
  airports: 'airports',
  navaids: 'navaids',
  airspaces: 'airspaces',
  lorawanGateways: 'lorawan_gateways',
  airQuality: 'air_quality',
  broadcastSites: 'broadcast_sites',
  broadcastDvbSites: 'broadcast_dvb_sites',
  amateurNodes: 'amateur_nodes',
  maritimeZones: 'maritime_zones',
  maritimePorts: 'maritime_ports',
  maritimeFeatures: 'maritime_features',
  bathymetry: 'bathymetry',
  seabedHabitats: 'seabed_habitats',
  humanActivities: 'human_activities',
  atlasProbes: 'atlas_probes',
  cellSites: 'cell_sites',
  btsSites: 'bts_sites',
  btsClusters: 'bts_clusters',
  satellitePositions: 'satellite_positions',
  networkCities: 'network-cities',
  networkCityBoundaries: 'network-city-boundaries',
  networkFacilities: 'network-facilities',
  networkIxps: 'network-ixps',
  networkRoutes: 'network-routes',
  networkLandingPoints: 'network-landing-points',
  networkPerformance: 'network-performance',
  networkCoverage: 'network-coverage',
  networkAsnPresence: 'network-asn-presence',
  networkOutageEvents: 'network-outage-events',
} as const
