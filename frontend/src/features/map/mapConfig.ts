import type { Theme } from '@/theme/theme'

/** Map-wide configuration shared by the imperative MapLibre helpers. */

const DEFAULT_LIGHT_STYLE_URL =
  'https://tiles.openfreemap.org/styles/positron'
const DEFAULT_DARK_STYLE_URL = 'https://tiles.openfreemap.org/styles/dark'

/** Resolve the MapLibre style for the active UI theme. */
export function getMapStyleUrl(theme: Theme): string {
  if (theme === 'dark') {
    return import.meta.env.VITE_MAP_STYLE_DARK_URL ?? DEFAULT_DARK_STYLE_URL
  }

  return import.meta.env.VITE_MAP_STYLE_LIGHT_URL ?? DEFAULT_LIGHT_STYLE_URL
}

/** Transitional default until MapView switches styles with the theme (Task 7). */
export const MAP_STYLE_URL = getMapStyleUrl('dark')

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
  satellitePositions: 'satellite_positions',
} as const
