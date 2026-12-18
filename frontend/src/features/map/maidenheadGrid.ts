import type { LineString } from 'geojson'

import { latLonToMaidenhead } from '@/features/tools/geoMath'

/**
 * Client-side Maidenhead locator overlay for the current map viewport.
 *
 * Precision follows the zoom level: 2-character fields at zoom 5, 4-character
 * squares from zoom 6, and 6-character subsquares from zoom 9. Below zoom 5
 * or above the cell cap the grid stays empty so low zoom views never render a
 * dense mesh. The geometry is data-independent and works in historical mode.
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

/**
 * Build the visible Maidenhead cells and the deduplicated grid lines for a
 * viewport. Invalid, degenerate, antimeridian-crossing or oversized bounds
 * return an empty grid.
 */
export function maidenheadGridForViewport(
  bounds: MaidenheadBounds,
  zoom: number,
): MaidenheadGrid {
  const precision = maidenheadPrecisionForZoom(zoom)
  if (!precision) {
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

  const clampedWest = Math.max(-180, west)
  const clampedEast = Math.min(180, east)
  const clampedSouth = Math.max(-90, south)
  const clampedNorth = Math.min(90, north)
  if (
    clampedWest >= clampedEast ||
    clampedSouth >= clampedNorth
  ) {
    return emptyGrid()
  }

  const spec = GRID_SPECS[precision]
  const epsilon = 1e-9
  const startCol = Math.max(
    0,
    Math.floor((clampedWest + 180) / spec.cellWidth),
  )
  const endCol = Math.min(
    spec.cols - 1,
    Math.max(0, Math.floor((clampedEast + 180 - epsilon) / spec.cellWidth)),
  )
  const startRow = Math.max(
    0,
    Math.floor((clampedSouth + 90) / spec.cellHeight),
  )
  const endRow = Math.min(
    spec.rows - 1,
    Math.max(0, Math.floor((clampedNorth + 90 - epsilon) / spec.cellHeight)),
  )
  if (startCol > endCol || startRow > endRow) {
    return emptyGrid()
  }

  const colCount = endCol - startCol + 1
  const rowCount = endRow - startRow + 1
  if (colCount * rowCount > MAIDENHEAD_MAX_CELLS) {
    return emptyGrid()
  }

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
