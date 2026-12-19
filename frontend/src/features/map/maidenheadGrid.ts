import type { LineString } from 'geojson'

import { latLonToMaidenhead } from '@/features/tools/geoMath'

/**
 * Client-side Maidenhead locator overlay for the current map viewport.
 *
 * Precision follows the zoom level: 2-character fields at zoom 5, 4-character
 * squares from zoom 6, and 6-character subsquares from zoom 9. If the
 * requested precision would exceed the cell cap (common at zoom 9 for a
 * country-sized viewport), the grid coarsens to 4-character cells and then to
 * 2-character fields instead of disappearing. Below zoom 5 or for invalid
 * bounds the grid stays empty so low zoom views never render a dense mesh. The
 * geometry is data-independent and works in historical mode.
 */
export const MAIDENHEAD_MIN_ZOOM = 5
export const MAIDENHEAD_SQUARE_MIN_ZOOM = 6
export const MAIDENHEAD_SUBSQUARE_MIN_ZOOM = 9
export const MAIDENHEAD_MAX_CELLS = 400

export interface MaidenheadBounds {
  west: number
  south: number
  east: number
  north: number
}

export type MaidenheadPrecision = 2 | 4 | 6

export interface MaidenheadCell {
  id: string
  bounds: [number, number, number, number]
  label: string
  labelAt: [number, number]
}

export interface MaidenheadLineFeature {
  type: 'Feature'
  properties: { id: string }
  geometry: LineString
}

export interface MaidenheadGrid {
  cells: MaidenheadCell[]
  lineFeatures: MaidenheadLineFeature[]
}

interface GridSpec {
  precision: MaidenheadPrecision
  cols: number
  rows: number
  cellWidth: number
  cellHeight: number
}

const GRID_SPECS: Record<MaidenheadPrecision, GridSpec> = {
  2: { precision: 2, cols: 18, rows: 18, cellWidth: 20, cellHeight: 10 },
  4: { precision: 4, cols: 180, rows: 180, cellWidth: 2, cellHeight: 1 },
  6: {
    precision: 6,
    cols: 4320,
    rows: 4320,
    cellWidth: 1 / 12,
    cellHeight: 1 / 24,
  },
}

export function maidenheadPrecisionForZoom(
  zoom: number,
): MaidenheadPrecision | null {
  if (!Number.isFinite(zoom) || zoom < MAIDENHEAD_MIN_ZOOM) {
    return null
  }

  if (zoom >= MAIDENHEAD_SUBSQUARE_MIN_ZOOM) {
    return 6
  }

  if (zoom >= MAIDENHEAD_SQUARE_MIN_ZOOM) {
    return 4
  }

  return 2
}

function emptyGrid(): MaidenheadGrid {
  return { cells: [], lineFeatures: [] }
}

function lineKey(
  from: [number, number],
  to: [number, number],
): string {
  const a = `${from[0].toFixed(6)},${from[1].toFixed(6)}`
  const b = `${to[0].toFixed(6)},${to[1].toFixed(6)}`
  return a <= b ? `${a}|${b}` : `${b}|${a}`
}

interface GridRange {
  spec: GridSpec
  startCol: number
  endCol: number
  startRow: number
  endRow: number
}

function gridRangeForBounds(
  bounds: MaidenheadBounds,
  precision: MaidenheadPrecision,
): GridRange | null {
  const { west, south, east, north } = bounds
  const spec = GRID_SPECS[precision]
  const epsilon = 1e-9
  const startCol = Math.max(
    0,
    Math.floor((west + 180) / spec.cellWidth),
  )
  const endCol = Math.min(
    spec.cols - 1,
    Math.max(0, Math.floor((east + 180 - epsilon) / spec.cellWidth)),
  )
  const startRow = Math.max(
    0,
    Math.floor((south + 90) / spec.cellHeight),
  )
  const endRow = Math.min(
    spec.rows - 1,
    Math.max(0, Math.floor((north + 90 - epsilon) / spec.cellHeight)),
  )

  if (startCol > endCol || startRow > endRow) {
    return null
  }

  return { spec, startCol, endCol, startRow, endRow }
}

function cellCount(range: GridRange): number {
  return (
    (range.endCol - range.startCol + 1) *
    (range.endRow - range.startRow + 1)
  )
}

function coarserPrecision(
  precision: MaidenheadPrecision,
): MaidenheadPrecision | null {
  if (precision === 6) {
    return 4
  }
  if (precision === 4) {
    return 2
  }
  return null
}

/**
 * Build the visible Maidenhead cells and the deduplicated grid lines for a
 * viewport. Invalid, out-of-range, degenerate or antimeridian-wrapping bounds
 * return an empty grid. Oversized grids coarsen to a precision within the
 * cell cap instead of rendering nothing.
 */
export function maidenheadGridForViewport(
  bounds: MaidenheadBounds,
  zoom: number,
): MaidenheadGrid {
  const requestedPrecision = maidenheadPrecisionForZoom(zoom)
  if (!requestedPrecision) {
    return emptyGrid()
  }

  const { west, south, east, north } = bounds
  if (
    !Number.isFinite(west) ||
    !Number.isFinite(south) ||
    !Number.isFinite(east) ||
    !Number.isFinite(north)
  ) {
    return emptyGrid()
  }

  if (
    west < -180 ||
    west > 180 ||
    east < -180 ||
    east > 180 ||
    south < -90 ||
    south > 90 ||
    north < -90 ||
    north > 90 ||
    west >= east ||
    south >= north
  ) {
    return emptyGrid()
  }

  let precision: MaidenheadPrecision | null = requestedPrecision
  let range: GridRange | null = null
  while (precision !== null) {
    const candidate = gridRangeForBounds(bounds, precision)
    if (!candidate) {
      return emptyGrid()
    }
    if (cellCount(candidate) <= MAIDENHEAD_MAX_CELLS) {
      range = candidate
      break
    }
    precision = coarserPrecision(precision)
  }

  if (!precision || !range) {
    return emptyGrid()
  }

  const {
    spec,
    startCol,
    endCol,
    startRow,
    endRow,
  } = range

  const cells: MaidenheadCell[] = []
  const lines = new Map<string, MaidenheadLineFeature>()
  let lineSequence = 0

  const addLine = (
    from: [number, number],
    to: [number, number],
  ): void => {
    const key = lineKey(from, to)
    if (lines.has(key)) {
      return
    }

    lineSequence += 1
    lines.set(key, {
      type: 'Feature',
      properties: { id: `maidenhead-line-${lineSequence}` },
      geometry: {
        type: 'LineString',
        coordinates: [from, to],
      },
    })
  }

  for (let row = startRow; row <= endRow; row += 1) {
    const southEdge = -90 + row * spec.cellHeight
    const northEdge = southEdge + spec.cellHeight
    const centerLat = (southEdge + northEdge) / 2

    for (let col = startCol; col <= endCol; col += 1) {
      const westEdge = -180 + col * spec.cellWidth
      const eastEdge = westEdge + spec.cellWidth
      const centerLon = (westEdge + eastEdge) / 2

      const rawLocator = latLonToMaidenhead(
        centerLat,
        centerLon,
        precision === 2 ? 4 : precision,
      )
      const id = rawLocator.slice(0, precision)

      cells.push({
        id,
        bounds: [westEdge, southEdge, eastEdge, northEdge],
        label: id.toUpperCase(),
        labelAt: [centerLon, centerLat],
      })

      addLine([westEdge, southEdge], [westEdge, northEdge])
      addLine([eastEdge, southEdge], [eastEdge, northEdge])
      addLine([westEdge, southEdge], [eastEdge, southEdge])
      addLine([westEdge, northEdge], [eastEdge, northEdge])
    }
  }

  return { cells, lineFeatures: [...lines.values()] }
}
