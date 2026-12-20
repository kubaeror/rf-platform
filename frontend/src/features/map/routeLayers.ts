import {
  APPROXIMATE_ROUTE_WARNING,
  LANDING_PRECISION_LABELS,
  LANDING_PRECISION_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
} from '@/features/network/network'

import { getMapPalette, type MapPalette } from './mapPalette'
import { EXTERNAL_LANDING_LABEL } from './networkLayers'

/** MVT zoom gates shared by the route layer styles and tile sources. */
export const NETWORK_ROUTES_MIN_ZOOM = 2
export const NETWORK_LANDING_POINTS_MIN_ZOOM = 4

/** Exact layer-manager labels for the three Wave 7 route map layers. */
export const ROUTE_LAYER_LABELS = {
  fiberRoutes: 'Światłowody lądowe',
  submarineCables: 'Kable podmorskie',
  submarineLandings: 'Punkty lądowania kabli',
} as const

/** Explains the dashed approximation style used by route/cable layers. */
export const ROUTE_APPROXIMATION_NOTE =
  'Linia przerywana oznacza przybliżenie miasto–miasto (nie dokładny przebieg kabla).'

export const ROUTE_OSM_ATTRIBUTION = '© OpenStreetMap contributors (ODbL)'
export const ROUTE_OSM_URL = 'https://www.openstreetmap.org/copyright'

export const ROUTE_EMODNET_LICENSE = 'CC BY 4.0'
export const ROUTE_EMODNET_ATTRIBUTION =
  'EMODnet Human Activities (CC BY 4.0). This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer.'
export const ROUTE_EMODNET_TERMS_URL =
  'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products'

export const ROUTE_WIKIDATA_ATTRIBUTION = 'Wikidata (CC0)'
export const ROUTE_WIKIDATA_LICENSE = 'CC0'
export const ROUTE_WIKIDATA_LICENSE_URL =
  'https://www.wikidata.org/wiki/Wikidata:Licensing'

export const OPEN_FIBRE_DATA_ATTRIBUTION_NOTE =
  'OPEN_FIBRE_DATA — dane tylko po weryfikacji licencji konkretnego zbioru; brak danych w trybie pending.'

export type RouteLegendKey =
  | 'fiberRoutes'
  | 'submarineCables'
  | 'submarineLandings'

export interface RouteLegendItem {
  key: string
  label: string
  swatch: string
  shape: 'dot' | 'bar' | 'dashed'
}

export interface RouteLegendSection {
  key: RouteLegendKey
  title: string
  testId: string
  items: RouteLegendItem[]
  notes: string[]
}

const LANDING_PRECISION_LEGEND = [
  LANDING_PRECISION_LABELS.EXACT_PUBLIC,
  LANDING_PRECISION_LABELS.APPROXIMATE,
  LANDING_PRECISION_LABELS.CITY,
  LANDING_PRECISION_LABELS.UNKNOWN,
].join(' / ')

/**
 * Build the colour and line-style legends for the three route/landing layers.
 * Colours always come from the active theme palette so light/dark contrast
 * holds; every value is a Polish label (no raw enum codes).
 */
export function routeLayerLegend(
  palette: MapPalette = getMapPalette('light'),
): RouteLegendSection[] {
  const routeNotes = [
    ROUTE_APPROXIMATION_NOTE,
    APPROXIMATE_ROUTE_WARNING,
    NETWORK_ROUTES_ATTRIBUTION,
    OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ]

  return [
    {
      key: 'fiberRoutes',
      title: ROUTE_LAYER_LABELS.fiberRoutes,
      testId: 'fiber-routes-legend',
      items: [
        {
          key: 'fiber-solid',
          label: 'Linia ciągła — geometria źródłowa lub uproszczona',
          swatch: palette.fiberRoute,
          shape: 'bar',
        },
        {
          key: 'fiber-approx',
          label: 'Linia przerywana — przybliżenie miasto–miasto',
          swatch: palette.fiberRoute,
          shape: 'dashed',
        },
      ],
      notes: routeNotes,
    },
    {
      key: 'submarineCables',
      title: ROUTE_LAYER_LABELS.submarineCables,
      testId: 'submarine-cables-legend',
      items: [
        {
          key: 'cable-solid',
          label: 'Linia ciągła — geometria źródłowa lub uproszczona',
          swatch: palette.submarineCable,
          shape: 'bar',
        },
        {
          key: 'cable-approx',
          label: 'Linia przerywana — przybliżenie miasto–miasto',
          swatch: palette.submarineCable,
          shape: 'dashed',
        },
      ],
      notes: routeNotes,
    },
    {
      key: 'submarineLandings',
      title: ROUTE_LAYER_LABELS.submarineLandings,
      testId: 'submarine-landings-legend',
      items: [
        {
          key: 'landing-point',
          label: 'Punkt lądowania kabla',
          swatch: palette.landingPoint,
          shape: 'dot',
        },
        {
          key: 'landing-external',
          label: EXTERNAL_LANDING_LABEL,
          swatch: palette.externalLanding,
          shape: 'dot',
        },
      ],
      notes: [
        `Precyzja lokalizacji: ${LANDING_PRECISION_LEGEND}. Dokładna publiczna ma grubszy obrys.`,
        LANDING_PRECISION_NOTE,
        'Punkt zewnętrzny — poza Europą.',
        NETWORK_ROUTES_ATTRIBUTION,
        OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
      ],
    },
  ]
}
