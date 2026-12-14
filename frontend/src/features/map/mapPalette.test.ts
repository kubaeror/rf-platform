import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { getMapPalette, type MapPalette } from './mapPalette'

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

function paletteHexValues(palette: MapPalette): string[] {
  const values: string[] = []
  const walk = (value: unknown) => {
    if (typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value)) {
      values.push(value)
    } else if (Array.isArray(value)) {
      value.forEach(walk)
    } else if (value && typeof value === 'object') {
      Object.values(value).forEach(walk)
    }
  }
  walk(palette)

  return values
}

describe('mapPalette', () => {
  it('returns distinct light and dark palettes', () => {
    const light = getMapPalette('light')
    const dark = getMapPalette('dark')

    expect(light.theme).toBe('light')
    expect(dark.theme).toBe('dark')
    expect(light).not.toBe(dark)
    expect(light.background).not.toBe(dark.background)
    expect(light.labelText).not.toBe(dark.labelText)
    expect(light.labelHalo).not.toBe(dark.labelHalo)
    expect(light.markerStroke).not.toBe(dark.markerStroke)
  })

  it('provides accessible label text and halo contrast in both themes', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      expect(
        contrastRatio(palette.labelText, palette.labelHalo),
      ).toBeGreaterThanOrEqual(7)
      expect(contrastRatio(palette.labelHalo, palette.background)).toBeGreaterThanOrEqual(
        1,
      )
    }
  })

  it('uses valid hex colours everywhere in both palettes', () => {
    for (const theme of ['light', 'dark'] as const) {
      const values = paletteHexValues(getMapPalette(theme))
      expect(values.length).toBeGreaterThan(60)
      for (const value of values) {
        expect(value).toMatch(/^#[0-9a-f]{6}$/i)
      }
    }
  })

  it('keeps mapLayers free of raw hex colours', () => {
    const path = resolve(
      dirname(fileURLToPath(import.meta.url)),
      'mapLayers.ts',
    )
    const source = readFileSync(path, 'utf8')

    expect(source).not.toMatch(/#[0-9a-f]{3,8}\b/i)
  })
})
