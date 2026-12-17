/**
 * Dependency-free linear projection for the voivodeship choropleth.
 *
 * GeoJSON Polygon/MultiPolygon lon/lat coordinates are mapped linearly into
 * an SVG viewBox with a uniform scale (aspect preserved) and centered inside a
 * small padding. Every exterior and hole ring becomes its own closed subpath
 * so a single `<path fill-rule="evenodd">` renders holes correctly.
 */

export type GeoPosition = [number, number]

export interface PolygonGeometry {
  type: 'Polygon'
  coordinates: GeoPosition[][]
}

export interface MultiPolygonGeometry {
  type: 'MultiPolygon'
  coordinates: GeoPosition[][][]
}

export type ChoroplethGeometry = PolygonGeometry | MultiPolygonGeometry

export interface ChoroplethBounds {
  minLon: number
  minLat: number
  maxLon: number
  maxLat: number
}

export const CHOROPLETH_WIDTH = 640
export const CHOROPLETH_HEIGHT = 560

const BASE_PADDING = 24

function isFiniteNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

function isPosition(value: unknown): value is GeoPosition {
  return (
    Array.isArray(value) &&
    value.length >= 2 &&
    isFiniteNumber(value[0]) &&
    isFiniteNumber(value[1])
  )
}

function extractPolygons(geometry: unknown): unknown[] | null {
  if (!geometry || typeof geometry !== 'object') {
    return null
  }

  const candidate = geometry as { type?: unknown; coordinates?: unknown }
  if (!Array.isArray(candidate.coordinates)) {
    return null
  }

  if (candidate.type === 'Polygon') {
    return [candidate.coordinates]
  }
  if (candidate.type === 'MultiPolygon') {
    return candidate.coordinates
  }

  return null
}

function collectPositions(geometry: unknown): GeoPosition[] {
  const polygons = extractPolygons(geometry)
  if (!polygons) {
    return []
  }

  const positions: GeoPosition[] = []
  for (const polygon of polygons) {
    if (!Array.isArray(polygon)) {
      continue
    }
    for (const ring of polygon) {
      if (!Array.isArray(ring)) {
        continue
      }
      for (const position of ring) {
        if (isPosition(position)) {
          positions.push([position[0], position[1]])
        }
      }
    }
  }

  return positions
}

/** Bounding box of a Polygon/MultiPolygon, or null for invalid/empty input. */
export function geometryBounds(geometry: unknown): ChoroplethBounds | null {
  const positions = collectPositions(geometry)
  if (positions.length === 0) {
    return null
  }

  let minLon = Infinity
  let minLat = Infinity
  let maxLon = -Infinity
  let maxLat = -Infinity

  for (const [lon, lat] of positions) {
    if (lon < minLon) minLon = lon
    if (lon > maxLon) maxLon = lon
    if (lat < minLat) minLat = lat
    if (lat > maxLat) maxLat = lat
  }

  return { minLon, minLat, maxLon, maxLat }
}

/** Combined bounding box across features so every path shares one projection. */
export function combinedGeometryBounds(
  geometries: readonly unknown[],
): ChoroplethBounds | null {
  let combined: ChoroplethBounds | null = null

  for (const geometry of geometries) {
    const bounds = geometryBounds(geometry)
    if (!bounds) {
      continue
    }

    if (!combined) {
      combined = { ...bounds }
    } else {
      combined.minLon = Math.min(combined.minLon, bounds.minLon)
      combined.minLat = Math.min(combined.minLat, bounds.minLat)
      combined.maxLon = Math.max(combined.maxLon, bounds.maxLon)
      combined.maxLat = Math.max(combined.maxLat, bounds.maxLat)
    }
  }

  return combined
}

function formatCoordinate(value: number): string {
  const rounded = Math.round(value * 100) / 100
  return Object.is(rounded, -0) ? '0' : String(rounded)
}

function ringPath(
  ring: unknown,
  project: (position: GeoPosition) => GeoPosition,
): string {
  if (!Array.isArray(ring)) {
    return ''
  }

  const positions = ring.filter(isPosition)
  if (positions.length === 0) {
    return ''
  }

  const first = positions[0]!
  const last = positions[positions.length - 1]!
  const closed =
    positions.length > 1 && first[0] === last[0] && first[1] === last[1]
  const points = closed ? positions.slice(0, -1) : positions
  if (points.length === 0) {
    return ''
  }

  const commands = points.map((position, index) => {
    const [x, y] = project([position[0], position[1]])
    return `${index === 0 ? 'M' : 'L'}${formatCoordinate(x)} ${formatCoordinate(y)}`
  })

  return `${commands.join(' ')} Z`
}

/**
 * Project a Polygon/MultiPolygon into an SVG path string. When `bounds` is
 * omitted the geometry's own bbox is used; pass shared bounds for a
 * multi-feature map. Invalid or empty geometry returns an empty string.
 */
export function projectGeometry(
  geometry: unknown,
  width = CHOROPLETH_WIDTH,
  height = CHOROPLETH_HEIGHT,
  bounds?: ChoroplethBounds,
): string {
  if (
    !isFiniteNumber(width) ||
    !isFiniteNumber(height) ||
    width <= 0 ||
    height <= 0
  ) {
    return ''
  }

  const polygons = extractPolygons(geometry)
  const resolvedBounds = bounds ?? geometryBounds(geometry)
  if (!polygons || !resolvedBounds) {
    return ''
  }

  const padding = Math.min(
    BASE_PADDING,
    width * 0.05,
    height * 0.05,
  )
  const innerWidth = Math.max(0, width - padding * 2)
  const innerHeight = Math.max(0, height - padding * 2)
  const spanLon = Math.max(0, resolvedBounds.maxLon - resolvedBounds.minLon)
  const spanLat = Math.max(0, resolvedBounds.maxLat - resolvedBounds.minLat)
  const scaleX = spanLon > 0 ? innerWidth / spanLon : Infinity
  const scaleY = spanLat > 0 ? innerHeight / spanLat : Infinity

  let scale = Math.min(scaleX, scaleY)
  if (!Number.isFinite(scale) || scale <= 0) {
    scale = 1
  }

  const drawnWidth = spanLon * scale
  const drawnHeight = spanLat * scale
  const offsetX = (width - drawnWidth) / 2
  const offsetY = (height - drawnHeight) / 2

  const project = ([lon, lat]: GeoPosition): GeoPosition => [
    offsetX + (lon - resolvedBounds.minLon) * scale,
    offsetY + (resolvedBounds.maxLat - lat) * scale,
  ]

  const subpaths: string[] = []
  for (const polygon of polygons) {
    if (!Array.isArray(polygon)) {
      continue
    }
    for (const ring of polygon) {
      const path = ringPath(ring, project)
      if (path) {
        subpaths.push(path)
      }
    }
  }

  return subpaths.join(' ')
}
