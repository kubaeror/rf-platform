import {
  DECLARED_IXP_CAPACITY_NOTE,
  EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION,
  PEERINGDB_ATTRIBUTION_NOTE,
  boundaryTypeLabel,
} from '@/features/network/network'

import { getMapPalette, type MapPalette } from './mapPalette'

/** MVT zoom gates shared by the network layer definitions and source specs. */
export const NETWORK_CITIES_MIN_ZOOM = 4
export const NETWORK_CITY_BOUNDARIES_MIN_ZOOM = 5
export const NETWORK_FACILITIES_MIN_ZOOM = 5
export const NETWORK_IXPS_MIN_ZOOM = 4
export const NETWORK_CITY_LABELS_MIN_ZOOM = 7

/** City marker radii: interpolated by zoom and population/facility weight. */
export const NETWORK_CITY_MIN_RADIUS = 4
export const NETWORK_CITY_MAX_RADIUS = 12
/** Facility circles grow from 5 to 6 px; IXP circles stay slightly larger. */
export const NETWORK_FACILITY_MIN_RADIUS = 5
export const NETWORK_FACILITY_MAX_RADIUS = 6
export const NETWORK_IXP_RADIUS = 6

/** Exact layer-manager labels for the four Europe network map layers. */
export const NETWORK_LAYER_LABELS = {
  cities: 'Miasta — sieć',
  cityBoundaries: 'Granice miast / obszary miejskie',
  facilities: 'Centra danych i obiekty',
  ixps: 'Punkty wymiany (IXP)',
} as const

/** Caveat shown in every network layer title/legend. */
export const NETWORK_DATA_INCOMPLETE_NOTE =
  'dane źródłowe mogą być niepełne'

/** Shown when a facility or IXP only has a city-centroid location. */
export const NETWORK_CITY_LOCATION_WARNING =
  'Lokalizacja przybliżona — punkt miasta, nie dokładny adres obiektu.'

export const NETWORK_GEONAMES_ATTRIBUTION = '© GeoNames (CC BY 4.0)'
export const NETWORK_GHSL_ATTRIBUTION =
  '© European Union, JRC — GHSL UCDB R2024A (CC BY 4.0)'
export const NETWORK_OSM_ATTRIBUTION =
  '© OpenStreetMap contributors (ODbL)'
export const NETWORK_GISCO_ATTRIBUTION = `${EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION}; Eurostat/GISCO`
export const NETWORK_GISCO_NONCOMMERCIAL_NOTE =
  'Eurostat/GISCO — użycie wyłącznie niekomercyjne.'
export const NETWORK_PEERINGDB_ATTRIBUTION = 'PeeringDB'
export const NETWORK_PEERINGDB_AUP_URL =
  'https://www.peeringdb.com/aup'
export const NETWORK_PEERINGDB_AUP_NOTE =
  'AUP: użycie badawcze/niekomercyjne, bez bulk pass-on; pełna atrybucja'
export const NETWORK_WIKIDATA_ATTRIBUTION = 'Wikidata (CC0)'

export const NETWORK_GEOGRAPHIC_SOURCE_LINKS = {
  geonames: 'https://www.geonames.org/',
  ghsl: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
  osm: 'https://www.openstreetmap.org/copyright',
  gisco:
    'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
} as const

export const NETWORK_OPERATOR_SOURCE_LINKS = {
  peeringdb: NETWORK_PEERINGDB_AUP_URL,
  osm: NETWORK_GEOGRAPHIC_SOURCE_LINKS.osm,
  wikidata: 'https://www.wikidata.org/',
} as const

/** Full PeeringDB legal note combining the attribution name and AUP terms. */
export const NETWORK_PEERINGDB_FULL_NOTE = `${PEERINGDB_ATTRIBUTION_NOTE}. ${NETWORK_PEERINGDB_AUP_NOTE}.`

export type NetworkLegendKey =
  | 'cities'
  | 'cityBoundaries'
  | 'facilities'
  | 'ixps'

export interface NetworkLegendItem {
  key: string
  label: string
  swatch: string
  shape: 'dot' | 'bar'
}

export interface NetworkLegendSection {
  key: NetworkLegendKey
  title: string
  testId: string
  items: NetworkLegendItem[]
  notes: string[]
}

/**
 * Build the colour/size legend for the four Europe network layers. Colours
 * always come from the active theme palette so light/dark contrast holds.
 */
export function networkLayerLegend(
  palette: MapPalette = getMapPalette('light'),
): NetworkLegendSection[] {
  return [
    {
      key: 'cities',
      title: NETWORK_LAYER_LABELS.cities,
      testId: 'network-cities-legend',
      items: [
        {
          key: 'city-small',
          label:
            'Miasto — mniejsza populacja i mniej obiektów (mniejszy punkt)',
          swatch: palette.networkCity,
          shape: 'dot',
        },
        {
          key: 'city-large',
          label:
            'Miasto — większa populacja lub więcej obiektów (większy punkt)',
          swatch: palette.networkCity,
          shape: 'dot',
        },
      ],
      notes: [
        'Rozmiar punktu zależy od populacji i liczby obiektów; etykiety miast są widoczne od poziomu zbliżenia 7.',
      ],
    },
    {
      key: 'cityBoundaries',
      title: NETWORK_LAYER_LABELS.cityBoundaries,
      testId: 'network-city-boundaries-legend',
      items: [
        {
          key: 'boundary',
          label:
            'Granica administracyjna / obszar miejski — intensywność zależna od typu granicy',
          swatch: palette.networkBoundary,
          shape: 'bar',
        },
      ],
      notes: [
        `Typy granic: ${(
          ['ADMIN', 'URBAN_AREA', 'METRO', 'MUNICIPALITY'] as const
        )
          .map((code) => boundaryTypeLabel(code))
          .join(', ')}; warstwa widoczna od poziomu zbliżenia 5.`,
      ],
    },
    {
      key: 'facilities',
      title: NETWORK_LAYER_LABELS.facilities,
      testId: 'network-facilities-legend',
      items: [
        {
          key: 'facility',
          label: 'Centrum danych lub inny obiekt sieciowy',
          swatch: palette.networkFacility,
          shape: 'dot',
        },
      ],
      notes: [
        'Promień punktu 5–6 px; warstwa widoczna od poziomu zbliżenia 5.',
      ],
    },
    {
      key: 'ixps',
      title: NETWORK_LAYER_LABELS.ixps,
      testId: 'network-ixps-legend',
      items: [
        {
          key: 'ixp',
          label: 'Punkt wymiany ruchu (IXP)',
          swatch: palette.networkIxp,
          shape: 'dot',
        },
      ],
      notes: [
        'Warstwa widoczna od poziomu zbliżenia 4.',
        DECLARED_IXP_CAPACITY_NOTE,
      ],
    },
  ]
}
