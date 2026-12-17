import { describe, expect, it } from 'vitest'

import {
  combinedGeometryBounds,
  geometryBounds,
  projectGeometry,
  type ChoroplethGeometry,
} from './choroplethProjection'

function coordinatesFromPath(path: string): Array<[number, number]> {
  const matches = path.match(/-?\d+(?:\.\d+)?/g) ?? []
  const values = matches.map(Number)
  const points: Array<[number, number]> = []
  for (let index = 0; index + 1 < values.length; index += 2) {
    points.push([values[index]!, values[index + 1]!])
  }
  return points
}

function subpathCoordinates(path: string): Array<Array<[number, number]>> {
  return path
    .split(/M/)
    .slice(1)
    .map((part) => coordinatesFromPath(`M${part}`))
}

describe('choroplethProjection', () => {
  it('projects a Polygon linearly with aspect preserved and centered', () => {
    const geometry: ChoroplethGeometry = {
      type: 'Polygon',
      coordinates: [
        [
          [14, 50],
          [24, 50],
          [24, 55],
          [14, 55],
          [14, 50],
        ],
      ],
    }

    const path = projectGeometry(geometry, 640, 560)
    const points = coordinatesFromPath(path)

    expect(path.startsWith('M')).toBe(true)
    expect(path.endsWith('Z')).toBe(true)
    expect(points).toHaveLength(4)
    expect(points.every(([x]) => x >= 0 && x <= 640)).toBe(true)
    expect(points.every(([, y]) => y >= 0 && y <= 560)).toBe(true)

    const xs = points.map(([x]) => x)
    const ys = points.map(([, y]) => y)
    const projectedWidth = Math.max(...xs) - Math.min(...xs)
    const projectedHeight = Math.max(...ys) - Math.min(...ys)

    // Source bbox is 10 x 5 degrees (aspect 2:1).
    expect(projectedWidth / projectedHeight).toBeCloseTo(2, 2)
    // Centered inside the 24px padded 640x560 viewBox.
    expect(Math.min(...xs)).toBeCloseTo(24, 1)
    expect(Math.max(...xs)).toBeCloseTo(616, 1)
    expect(Math.min(...ys)).toBeCloseTo(132, 1)
    expect(Math.max(...ys)).toBeCloseTo(428, 1)
  })

  it('handles MultiPolygon rings and holes with evenodd-compatible subpaths', () => {
    const geometry: ChoroplethGeometry = {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [0, 0],
            [4, 0],
            [4, 4],
            [0, 4],
            [0, 0],
          ],
          [
            [1, 1],
            [3, 1],
            [3, 3],
            [1, 3],
            [1, 1],
          ],
        ],
        [
          [
            [6, 0],
            [10, 0],
            [10, 4],
            [6, 4],
            [6, 0],
          ],
        ],
      ],
    }

    const path = projectGeometry(geometry, 640, 560)
    const rings = subpathCoordinates(path)

    expect(rings).toHaveLength(3)
    expect(rings.every((ring) => ring.length === 4)).toBe(true)
    expect((path.match(/M/g) ?? []).length).toBe(3)
    expect((path.match(/Z/g) ?? []).length).toBe(3)

    const [outer, hole, second] = rings
    expect(hole![0]![0]).toBeGreaterThan(outer![0]![0])
    expect(hole![0]![0]).toBeLessThan(outer![2]![0])
    expect(second![0]![0]).toBeGreaterThan(outer![2]![0])
  })

  it('computes bounding boxes for a single geometry and a combined feature set', () => {
    const first: ChoroplethGeometry = {
      type: 'Polygon',
      coordinates: [
        [
          [-5, 49],
          [2, 49],
          [2, 53],
          [-5, 53],
          [-5, 49],
        ],
      ],
    }
    const second: ChoroplethGeometry = {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [10, 50],
            [24, 50],
            [24, 55],
            [10, 55],
            [10, 50],
          ],
        ],
      ],
    }

    expect(geometryBounds(first)).toEqual({
      minLon: -5,
      minLat: 49,
      maxLon: 2,
      maxLat: 53,
    })
    expect(geometryBounds(second)).toEqual({
      minLon: 10,
      minLat: 50,
      maxLon: 24,
      maxLat: 55,
    })
    expect(combinedGeometryBounds([first, second])).toEqual({
      minLon: -5,
      minLat: 49,
      maxLon: 24,
      maxLat: 55,
    })
    expect(combinedGeometryBounds([])).toBeNull()
  })

  it('uses shared bounds so separate features stay in one coordinate space', () => {
    const west: ChoroplethGeometry = {
      type: 'Polygon',
      coordinates: [
        [
          [0, 0],
          [1, 0],
          [1, 1],
          [0, 1],
          [0, 0],
        ],
      ],
    }
    const east: ChoroplethGeometry = {
      type: 'Polygon',
      coordinates: [
        [
          [9, 0],
          [10, 0],
          [10, 1],
          [9, 1],
          [9, 0],
        ],
      ],
    }
    const bounds = combinedGeometryBounds([west, east])
    const westPoints = coordinatesFromPath(
      projectGeometry(west, 640, 560, bounds ?? undefined),
    )
    const eastPoints = coordinatesFromPath(
      projectGeometry(east, 640, 560, bounds ?? undefined),
    )

    expect(Math.max(...westPoints.map(([x]) => x))).toBeLessThan(
      Math.min(...eastPoints.map(([x]) => x)),
    )
    expect(westPoints.length).toBeGreaterThan(0)
    expect(eastPoints.length).toBeGreaterThan(0)
  })

  it('returns empty paths and null bounds for invalid or empty geometries', () => {
    expect(geometryBounds(null)).toBeNull()
    expect(geometryBounds({ type: 'Polygon', coordinates: [] })).toBeNull()
    expect(
      geometryBounds({
        type: 'Point',
        coordinates: [21, 52],
      }),
    ).toBeNull()
    expect(projectGeometry(null)).toBe('')
    expect(projectGeometry({ type: 'Polygon', coordinates: [] })).toBe('')
    expect(
      projectGeometry({
        type: 'Polygon',
        coordinates: [[[5, 5]]],
      }),
    ).toContain('M')
  })

  it('never emits NaN for degenerate geometries', () => {
    const path = projectGeometry(
      {
        type: 'Polygon',
        coordinates: [
          [
            [21, 52],
            [21, 52],
            [21, 52],
          ],
        ],
      },
      640,
      560,
    )

    expect(path).not.toContain('NaN')
    expect(path).toContain('M')
  })
})
