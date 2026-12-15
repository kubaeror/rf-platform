import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it } from 'vitest'

import {
  DARK_CHART_PALETTE,
  LIGHT_CHART_PALETTE,
  getChartPalette,
  kpBandColour,
  useChartPalette,
  type ChartPalette,
} from './chartPalette'
import { ThemeProvider, useTheme } from './ThemeProvider'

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

function paletteHexValues(palette: ChartPalette): string[] {
  const values: string[] = []
  const walk = (value: unknown) => {
    if (typeof value === 'string') {
      if (value !== palette.theme) {
        values.push(value)
      }
    } else if (Array.isArray(value)) {
      value.forEach(walk)
    } else if (value && typeof value === 'object') {
      Object.values(value).forEach(walk)
    }
  }
  walk(palette)

  return values
}

function PaletteProbe() {
  const palette = useChartPalette()
  const { toggleTheme } = useTheme()

  return (
    <div>
      <span data-testid="theme">{palette.theme}</span>
      <span data-testid="series">{palette.series.primary}</span>
      <span data-testid="kp">{palette.kp.quiet}</span>
      <span data-testid="baseline">{palette.baseline}</span>
      <button type="button" onClick={toggleTheme}>
        Zmień motyw
      </button>
    </div>
  )
}

describe('chartPalette', () => {
  it('returns distinct light and dark palettes', () => {
    const light = getChartPalette('light')
    const dark = getChartPalette('dark')

    expect(light).toBe(LIGHT_CHART_PALETTE)
    expect(dark).toBe(DARK_CHART_PALETTE)
    expect(light.theme).toBe('light')
    expect(dark.theme).toBe('dark')
    expect(light.series).not.toEqual(dark.series)
    expect(light.kp).not.toEqual(dark.kp)
    expect(light.baseline).not.toBe(dark.baseline)
    expect(light.gaugeTrack).not.toBe(dark.gaugeTrack)
  })

  it('uses valid hex colours for every chart token', () => {
    for (const palette of [LIGHT_CHART_PALETTE, DARK_CHART_PALETTE]) {
      const values = paletteHexValues(palette)
      expect(values.length).toBeGreaterThan(10)
      for (const value of values) {
        expect(value).toMatch(/^#[0-9a-f]{6}$/i)
      }
    }
  })

  it('keeps the light Kp unsettled token at least 3:1 against the light card background', () => {
    // Matches the light --card token: oklch(99% .002 225).
    expect(LIGHT_CHART_PALETTE.background).toBe('#fafcfd')
    expect(
      contrastRatio(
        LIGHT_CHART_PALETTE.kp.unsettled,
        LIGHT_CHART_PALETTE.background,
      ),
    ).toBeGreaterThanOrEqual(3)
  })

  it('maps every Kp severity band and missing input to a palette token', () => {
    for (const palette of [LIGHT_CHART_PALETTE, DARK_CHART_PALETTE]) {
      expect(kpBandColour(null, palette)).toBe(palette.kp.missing)
      expect(kpBandColour(Number.NaN, palette)).toBe(palette.kp.missing)
      expect(kpBandColour(0, palette)).toBe(palette.kp.quiet)
      expect(kpBandColour(3.9, palette)).toBe(palette.kp.quiet)
      expect(kpBandColour(4, palette)).toBe(palette.kp.unsettled)
      expect(kpBandColour(4.9, palette)).toBe(palette.kp.unsettled)
      expect(kpBandColour(5, palette)).toBe(palette.kp.active)
      expect(kpBandColour(5.9, palette)).toBe(palette.kp.active)
      expect(kpBandColour(6, palette)).toBe(palette.kp.storm)
      expect(kpBandColour(6.9, palette)).toBe(palette.kp.storm)
      expect(kpBandColour(7, palette)).toBe(palette.kp.severe)
      expect(kpBandColour(9, palette)).toBe(palette.kp.severe)
    }
  })

  it('updates the palette when the theme changes', async () => {
    const user = userEvent.setup()
    window.localStorage.clear()

    render(
      <ThemeProvider>
        <PaletteProbe />
      </ThemeProvider>,
    )

    expect(screen.getByTestId('theme')).toHaveTextContent('light')
    expect(screen.getByTestId('series')).toHaveTextContent(
      LIGHT_CHART_PALETTE.series.primary,
    )
    expect(screen.getByTestId('kp')).toHaveTextContent(
      LIGHT_CHART_PALETTE.kp.quiet,
    )

    await user.click(screen.getByRole('button', { name: 'Zmień motyw' }))

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(screen.getByTestId('series')).toHaveTextContent(
      DARK_CHART_PALETTE.series.primary,
    )
    expect(screen.getByTestId('kp')).toHaveTextContent(
      DARK_CHART_PALETTE.kp.quiet,
    )
  })
})
