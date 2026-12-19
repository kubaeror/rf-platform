import { describe, expect, it } from 'vitest'

import {
  BTS_CLUSTERS_GRID_DEGREES,
  BTS_CLUSTERS_LAYER_LABEL,
  BTS_CLUSTERS_MAX_FEATURES,
  BTS_CLUSTERS_MAX_ZOOM,
  BTS_CLUSTERS_MIN_ZOOM,
  BTS_HEATMAP_LAYER_LABEL,
  btsClusterCellDegrees,
  btsClusterCellForPoint,
} from './btsDensity'
import { getMapPalette } from './mapPalette'

function relativeLuminance(hex: string): number {
  const value = hex.replace('#', '')
  const channels = [0, 2, 4].map((offset) => {
    const channel = Number.parseInt(value.slice(offset, offset + 2), 16) / 255

    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4
  })

  return channels[0]! * 0.2126 + channels[1]! * 0.7152 + channels[2]! * 0.0722
}

function contrastRatio(first: string, second: string): number {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second))
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second))

  return (lighter + 0.05) / (darker + 0.05)
}

describe('btsDensity grid', () => {
  it('matches the backend zoom-dependent aggregation cells for zooms 5–9', () => {
    expect(BTS_CLUSTERS_MIN_ZOOM).toBe(5)
    expect(BTS_CLUSTERS_MAX_ZOOM).toBe(9)
    expect(BTS_CLUSTERS_MAX_FEATURES).toBe(3000)
    expect(BTS_CLUSTERS_GRID_DEGREES).toEqual({
      5: 0.5,
      6: 0.5,
      7: 0.1,
      8: 0.1,
      9: 0.01,
    })
    expect(btsClusterCellDegrees(5)).toBe(0.5)
    expect(btsClusterCellDegrees(7)).toBe(0.1)
    expect(btsClusterCellDegrees(9)).toBe(0.01)
    expect(btsClusterCellDegrees(4)).toBeNull()
    expect(btsClusterCellDegrees(10)).toBeNull()
    expect(btsClusterCellDegrees(7.5)).toBeNull()
    expect(btsClusterCellDegrees(Number.NaN)).toBeNull()
  })

  it('floors points into stable cells and refuses points outside the zoom range', () => {
    expect(btsClusterCellForPoint(21.0, 52.2, 9)).toEqual({
      x: 2100,
      y: 5220,
    })
    expect(btsClusterCellForPoint(21.05, 52.2563, 9)).toEqual({
      x: 2105,
      y: 5225,
    })
    expect(btsClusterCellForPoint(21.05, 52.2563, 7)).toEqual({
      x: 210,
      y: 522,
    })
    expect(btsClusterCellForPoint(21.0, 52.2, 4)).toBeNull()
    expect(btsClusterCellForPoint(Number.NaN, 52.2, 7)).toBeNull()
  })
})

describe('btsDensity labels', () => {
  it('uses the documented Polish toggle and legend labels', () => {
    expect(BTS_CLUSTERS_LAYER_LABEL).toBe('BTS — klastry (zoom < 10)')
    expect(BTS_HEATMAP_LAYER_LABEL).toBe('BTS — zagęszczenie (heatmapa)')
  })
})

describe('btsDensity palette contrast', () => {
  it('keeps cluster count text readable on the cluster fill in both themes', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const { fill, text } = palette.btsClusters

      expect(fill).toMatch(/^#[0-9a-f]{6}$/i)
      expect(text).toMatch(/^#[0-9a-f]{6}$/i)
      expect(contrastRatio(fill, text), theme).toBeGreaterThanOrEqual(4.5)
      expect(contrastRatio(fill, palette.background), theme).toBeGreaterThanOrEqual(2)
    }
  })

  it('keeps every opaque heatmap stop distinct from the map background', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const { transparent, ...stops } = palette.btsHeatmap

      expect(transparent).toMatch(/^rgba\(/)
      const values = Object.values(stops)
      expect(new Set(values).size).toBe(values.length)
      for (const stop of values) {
        expect(stop).toMatch(/^#[0-9a-f]{6}$/i)
        expect(contrastRatio(stop, palette.background), `${theme} ${stop}`).toBeGreaterThanOrEqual(2)
      }
    }
  })
})
