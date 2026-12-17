import type { FeatureCollection, LineString, Point, Polygon } from 'geojson'
import type {
  AddLayerObject,
  GeoJSONSource,
  Map as MapLibreMap,
} from 'maplibre-gl'

import { circlePolygon } from '@/lib/geo'

import { LAYER_IDS, OVERLAY_SOURCE_IDS } from './mapLayers'
import type { MapPalette } from './mapPalette'
import type { MeasureState } from './mapUiState'

function emptyFeatureCollection(): FeatureCollection {
  return { type: 'FeatureCollection', features: [] }
}

/** Build the A–B measurement line when both points are present. */
export function measureLineGeoJson(
  measure: MeasureState | null,
): FeatureCollection<LineString> {
  if (
    !measure ||
    measure.mode !== 'distance' ||
    measure.points.length < 2
  ) {
    return { type: 'FeatureCollection', features: [] }
  }

  const [from, to] = measure.points as [
    { lat: number; lon: number },
    { lat: number; lon: number },
  ]

  return {
    type: 'FeatureCollection',
    features: [
      {
        type: 'Feature',
        properties: {},
        geometry: {
          type: 'LineString',
          coordinates: [
            [from.lon, from.lat],
            [to.lon, to.lat],
          ],
        },
      },
    ],
  }
}

/** Build the radius circle using the shared great-circle ring helper. */
export function measureCircleGeoJson(
  measure: MeasureState | null,
): FeatureCollection<Polygon> {
  if (
    !measure ||
    measure.mode !== 'radius' ||
    measure.points.length === 0 ||
    measure.radiusKm === null ||
    !Number.isFinite(measure.radiusKm) ||
    measure.radiusKm <= 0
  ) {
    return { type: 'FeatureCollection', features: [] }
  }

  const centre = measure.points[0]!
  const ring = circlePolygon(centre.lat, centre.lon, measure.radiusKm)

  if (ring.length === 0) {
    return { type: 'FeatureCollection', features: [] }
  }

  return {
    type: 'FeatureCollection',
    features: [
      {
        type: 'Feature',
        properties: { radius_km: measure.radiusKm },
        geometry: {
          type: 'Polygon',
          coordinates: [[...ring, ring[0]!]],
        },
      },
    ],
  }
}

/** Build marker points for the current measurement. */
export function measurePointsGeoJson(
  measure: MeasureState | null,
): FeatureCollection<Point> {
  if (!measure || measure.points.length === 0) {
    return { type: 'FeatureCollection', features: [] }
  }

  return {
    type: 'FeatureCollection',
    features: measure.points.map((point, index) => ({
      type: 'Feature' as const,
      properties: {
        kind:
          measure.mode === 'radius'
            ? 'center'
            : index === 0
              ? 'a'
              : 'b',
      },
      geometry: {
        type: 'Point' as const,
        coordinates: [point.lon, point.lat],
      },
    })),
  }
}

export function measureLineLayer(
  palette: MapPalette,
): AddLayerObject {
  return {
    id: LAYER_IDS.measureLine,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.measureLine,
    layout: {
      'line-cap': 'round',
      'line-join': 'round',
    },
    paint: {
      'line-color': palette.overlay.measure,
      'line-width': 3,
      'line-opacity': 0.95,
      'line-dasharray': [2, 1.2],
    },
  }
}

export function measureCircleLayer(
  palette: MapPalette,
): AddLayerObject {
  return {
    id: LAYER_IDS.measureCircle,
    type: 'line',
    source: OVERLAY_SOURCE_IDS.measureCircle,
    paint: {
      'line-color': palette.overlay.measure,
      'line-width': 2.5,
      'line-opacity': 0.95,
    },
  }
}

export function measurePointsLayer(
  palette: MapPalette,
): AddLayerObject {
  return {
    id: LAYER_IDS.measurePoints,
    type: 'circle',
    source: OVERLAY_SOURCE_IDS.measurePoints,
    paint: {
      'circle-radius': 5,
      'circle-color': palette.overlay.measure,
      'circle-stroke-width': 2,
      'circle-stroke-color': palette.markerStroke,
    },
  }
}

/**
 * Add the ephemeral measurement sources and layers to the live map instance.
 * They are intentionally absent from the base style and removed again when
 * the measurement closes.
 */
export function addMeasureOverlay(
  map: MapLibreMap,
  palette: MapPalette,
): void {
  map.addSource(OVERLAY_SOURCE_IDS.measureLine, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.measureCircle, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addSource(OVERLAY_SOURCE_IDS.measurePoints, {
    type: 'geojson',
    data: emptyFeatureCollection(),
  })
  map.addLayer(measureCircleLayer(palette))
  map.addLayer(measureLineLayer(palette))
  map.addLayer(measurePointsLayer(palette))
}

function setSourceData(
  map: MapLibreMap,
  sourceId: string,
  data: FeatureCollection,
): void {
  const source = map.getSource(sourceId) as GeoJSONSource | undefined
  source?.setData(data)
}

/** Push the current measurement geometry into the three overlay sources. */
export function setMeasureOverlayData(
  map: MapLibreMap,
  measure: MeasureState | null,
): void {
  setSourceData(map, OVERLAY_SOURCE_IDS.measureLine, measureLineGeoJson(measure))
  setSourceData(
    map,
    OVERLAY_SOURCE_IDS.measureCircle,
    measureCircleGeoJson(measure),
  )
  setSourceData(
    map,
    OVERLAY_SOURCE_IDS.measurePoints,
    measurePointsGeoJson(measure),
  )
}

/** Remove the ephemeral measurement layers and sources from the map. */
export function removeMeasureOverlay(map: MapLibreMap): void {
  for (const layerId of [
    LAYER_IDS.measurePoints,
    LAYER_IDS.measureLine,
    LAYER_IDS.measureCircle,
  ]) {
    if (typeof map.getLayer === 'function' && map.getLayer(layerId)) {
      map.removeLayer(layerId)
    }
  }
  for (const sourceId of [
    OVERLAY_SOURCE_IDS.measurePoints,
    OVERLAY_SOURCE_IDS.measureLine,
    OVERLAY_SOURCE_IDS.measureCircle,
  ]) {
    if (typeof map.getSource === 'function' && map.getSource(sourceId)) {
      map.removeSource(sourceId)
    }
  }
}
