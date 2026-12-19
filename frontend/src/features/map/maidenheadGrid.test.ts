import { describe, expect, it } from 'vitest'

import { latLonToMaidenhead } from '@/features/tools/geoMath'
import { getMapPalette } from './mapPalette'

import {
  MAIDENHEAD_MAX_CELLS,
  maidenheadGridForViewport,
  maidenheadPrecisionForZoom,
} from './maidenheadGrid'

describe('maidenheadPrecisionForZoom', () => {
  it('switches between 2, 4 and 6 character cells at zoom 5/6/9', () => {
    expect(maidenheadPrecisionForZoom(4.99)).toBeNull()
    expect(maidenheadPrecisionForZoom(5)).toBe(2)
    expect(maidenheadPrecisionForZoom(5.9)).toBe(2)
    expect(maidenheadPrecisionForZoom(6)).toBe(4)
    expect(maidenheadPrecisionForZoom(8.9)).toBe(4)
    expect(maidenheadPrecisionForZoom(9)).toBe(6)
    expect(maidenheadPrecisionForZoom(14)).toBe(6)
    expect(maidenheadPrecisionForZoom(Number.NaN)).toBeNull()
    expect(maidenheadPrecisionForZoom(Number.POSITIVE_INFINITY)).toBeNull()
  })
})

describe('maidenheadGridForViewport', () => {
  it('returns an empty grid below zoom 5 and for invalid or degenerate bounds', () => {
    const poland = { west: 14, south: 49, east: 24.2, north: 54.9 }

    expect(maidenheadGridForViewport(poland, 4)).toEqual({
      cells: [],
      lineFeatures: [],
    })
    expect(
      maidenheadGridForViewport(
        { west: 21, south: 52, east: 21, north: 52.5 },
        8,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
    expect(
      maidenheadGridForViewport(
        { west: 25, south: 49, east: 14, north: 54.9 },
        8,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
    expect(
      maidenheadGridForViewport(
        { west: Number.NaN, south: 49, east: 24, north: 55 },
        8,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
    expect(
      maidenheadGridForViewport(
        { west: 14, south: -95, east: 24, north: -90 },
        8,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
  })

  it('coarsens oversized grids instead of rendering nothing', () => {
    expect(MAIDENHEAD_MAX_CELLS).toBe(400)

    const polandAtZoom9 = maidenheadGridForViewport(
      { west: 14, south: 49, east: 24.2, north: 54.9 },
      9,
    )
    expect(polandAtZoom9.cells.length).toBeGreaterThan(0)
    expect(polandAtZoom9.cells.length).toBeLessThanOrEqual(
      MAIDENHEAD_MAX_CELLS,
    )
    expect(polandAtZoom9.cells.every((cell) => cell.id.length === 4)).toBe(
      true,
    )
    expect(
      polandAtZoom9.cells.every((cell) => cell.label === cell.id.toUpperCase()),
    ).toBe(true)
    expect(polandAtZoom9.lineFeatures.length).toBeGreaterThan(0)

    // A world-spanning viewport at zoom 7 also coarsens, down to 2-character
    // fields (18 x 18 = 324 cells) instead of returning an empty grid.
    const world = maidenheadGridForViewport(
      { west: -180, south: -90, east: 180, north: 90 },
      7,
    )
    expect(world.cells).toHaveLength(18 * 18)
    expect(world.cells.every((cell) => cell.id.length === 2)).toBe(true)
    expect(world.lineFeatures.length).toBeGreaterThan(0)
  })

  it('falls back to 4-character cells at zoom 9 for common large viewports', () => {
    // At 6-character precision this viewport covers 30 x 18 = 540 cells,
    // which exceeds the 400-cell cap.
    const result = maidenheadGridForViewport(
      { west: 21, south: 52, east: 23.5, north: 52.75 },
      9,
    )

    expect(result.cells.length).toBeGreaterThan(0)
    expect(result.cells.length).toBeLessThanOrEqual(MAIDENHEAD_MAX_CELLS)
    expect(result.cells.every((cell) => cell.id.length === 4)).toBe(true)
    expect(result.cells.every((cell) => cell.label === cell.id.toUpperCase())).toBe(
      true,
    )
    for (const cell of result.cells) {
      expect(cell.bounds[2] - cell.bounds[0]).toBeCloseTo(2, 10)
      expect(cell.bounds[3] - cell.bounds[1]).toBeCloseTo(1, 10)
      expect(
        latLonToMaidenhead(cell.labelAt[1], cell.labelAt[0], 4),
      ).toBe(cell.id)
    }
    expect(result.lineFeatures.length).toBeGreaterThan(0)
  })

  it('builds 2-character fields at zoom 5 with exact bounds and labels', () => {
    const result = maidenheadGridForViewport(
      { west: 14, south: 49, east: 24.2, north: 54.9 },
      5,
    )

    const ko = result.cells.find((cell) => cell.id === 'KO')
    expect(ko).toMatchObject({
      id: 'KO',
      label: 'KO',
      bounds: [20, 50, 40, 60],
      labelAt: [30, 55],
    })
    expect(result.cells.every((cell) => cell.id.length === 2)).toBe(true)
    expect(result.lineFeatures.length).toBeGreaterThan(0)
  })

  it('builds 4-character squares at zoom 6-8 around Warsaw', () => {
    const result = maidenheadGridForViewport(
      { west: 20.5, south: 52.2, east: 21.5, north: 52.8 },
      7,
    )

    expect(result.cells).toHaveLength(1)
    const cell = result.cells[0]!
    expect(cell.id).toBe('KO02')
    expect(cell.label).toBe('KO02')
    expect(cell.bounds).toEqual([20, 52, 22, 53])
    expect(cell.labelAt).toEqual([21, 52.5])
    expect(
      latLonToMaidenhead(cell.labelAt[1], cell.labelAt[0], 4),
    ).toBe('KO02')
    expect(result.lineFeatures).toHaveLength(4)
  })

  it('builds 6-character subsquares at zoom 9+ matching Wave 1 locators', () => {
    const result = maidenheadGridForViewport(
      { west: 21.0, south: 52.2, east: 21.1, north: 52.25 },
      10,
    )

    expect(result.cells.length).toBeGreaterThan(0)
    for (const cell of result.cells) {
      expect(cell.id).toHaveLength(6)
      expect(cell.label).toBe(cell.id.toUpperCase())
      expect(cell.bounds[2] - cell.bounds[0]).toBeCloseTo(1 / 12, 10)
      expect(cell.bounds[3] - cell.bounds[1]).toBeCloseTo(1 / 24, 10)
      expect(cell.labelAt[0]).toBeCloseTo(
        (cell.bounds[0] + cell.bounds[2]) / 2,
        10,
      )
      expect(cell.labelAt[1]).toBeCloseTo(
        (cell.bounds[1] + cell.bounds[3]) / 2,
        10,
      )
      expect(
        latLonToMaidenhead(cell.labelAt[1], cell.labelAt[0], 6),
      ).toBe(cell.id)
      const [w, s, e, n] = cell.bounds
      expect(w).toBeLessThan(cell.labelAt[0])
      expect(cell.labelAt[0]).toBeLessThan(e)
      expect(s).toBeLessThan(cell.labelAt[1])
      expect(cell.labelAt[1]).toBeLessThan(n)
    }
    expect(result.cells.some((cell) => cell.id === 'KO02mf')).toBe(true)
  })

  it('deduplicates shared edges between adjacent cells', () => {
    const result = maidenheadGridForViewport(
      { west: 20.1, south: 52.1, east: 23.9, north: 53.9 },
      7,
    )

    // Covers a 2x2 square block: 12 unique edges (shared ones deduped from 16).
    expect(result.cells.map((cell) => cell.id).sort()).toEqual([
      'KO02',
      'KO03',
      'KO12',
      'KO13',
    ])
    expect(result.lineFeatures).toHaveLength(12)
    for (const feature of result.lineFeatures) {
      expect(feature.type).toBe('Feature')
      expect(feature.geometry.type).toBe('LineString')
      expect(feature.geometry.coordinates).toHaveLength(2)
      expect(feature.properties.id).toMatch(/^maidenhead-line-\d+$/)
    }
  })

  it('rejects wrapped or out-of-range antimeridian bounds instead of clamping', () => {
    expect(
      maidenheadGridForViewport(
        { west: 179, south: 49, east: 181, north: 50 },
        7,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
    expect(
      maidenheadGridForViewport(
        { west: -190, south: 49, east: -170, north: 50 },
        7,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
    expect(
      maidenheadGridForViewport(
        { west: 14, south: 49, east: 24, north: 91 },
        7,
      ),
    ).toEqual({ cells: [], lineFeatures: [] })
  })

  it('accepts bounds touching the poles and the 180° meridian safely', () => {
    const result = maidenheadGridForViewport(
      { west: 179.5, south: 89, east: 180, north: 90 },
      7,
    )
    expect(result.cells.length).toBeGreaterThan(0)
    for (const cell of result.cells) {
      expect(cell.bounds[2]).toBeLessThanOrEqual(180)
      expect(cell.bounds[3]).toBeLessThanOrEqual(90)
      expect(Number.isFinite(cell.labelAt[0])).toBe(true)
      expect(Number.isFinite(cell.labelAt[1])).toBe(true)
    }
  })
})


describe('Maidenhead grid palette', () => {
  it('uses theme-specific readable line/label tokens', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      expect(palette.maidenheadGrid.line).toMatch(/^#[0-9a-f]{6}$/i)
      expect(palette.maidenheadGrid.label).toMatch(/^#[0-9a-f]{6}$/i)
      expect(palette.maidenheadGrid.halo).toMatch(/^#[0-9a-f]{6}$/i)
      expect(palette.maidenheadGrid.line).not.toBe(
        palette.maidenheadGrid.halo,
      )
    }
    expect(getMapPalette('light').maidenheadGrid.line).not.toBe(
      getMapPalette('dark').maidenheadGrid.line,
    )
  })
})
