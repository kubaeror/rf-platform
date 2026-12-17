import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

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

function cssRuleBody(css: string, selector: string): string {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, '')
  const escaped = selector.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const match = new RegExp(
    `(?:^|\\})\\s*${escaped}\\s*\\{([^}]*)\\}`,
    'm',
  ).exec(clean)

  if (!match) {
    throw new Error(`Missing CSS rule for ${selector}`)
  }

  return match[1]!
}

function cssTokenValue(body: string, property: string): string {
  const escaped = property.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')
  const match = new RegExp(
    `(?:^|;)\\s*${escaped}\\s*:\\s*([^;]+);`,
  ).exec(body)

  if (!match) {
    throw new Error(`Missing CSS token ${property}`)
  }

  return match[1]!.trim()
}

function parseOklchAlpha(value: string): number {
  const token = value.trim()
  const match = /^([+-]?(?:\d+\.?\d*|\.\d+))(%?)$/.exec(token)

  if (!match) {
    throw new Error(`Invalid OKLCH alpha component: ${token}`)
  }

  const numeric = Number.parseFloat(match[1]!)
  const alpha = match[2] === '%' ? numeric / 100 : numeric

  if (!Number.isFinite(alpha) || alpha < 0 || alpha > 1) {
    throw new Error(`OKLCH alpha out of range: ${token}`)
  }

  return alpha
}

/**
 * Convert an opaque CSS `oklch()` colour to a 6-digit sRGB hex string. Handles
 * the compact syntax in index.css (percentage lightness, leading-dot chroma,
 * optional `deg` unit, whitespace before `%`, and an optional opaque alpha
 * component). Translucent colours are rejected so contrast ratios are never
 * computed with alpha silently discarded.
 */
function oklchToHex(value: string): string {
  const match = /^oklch\(\s*([^)]+?)\s*\)$/i.exec(value.trim())

  if (!match) {
    throw new Error(`Unsupported OKLCH colour: ${value}`)
  }

  const parts = match[1]!.split('/')
  if (parts.length > 2) {
    throw new Error(`Unsupported OKLCH colour: ${value}`)
  }

  const [colorPart, alphaPart] = parts
  if (alphaPart !== undefined && parseOklchAlpha(alphaPart) !== 1) {
    throw new Error(`Non-opaque OKLCH colours are not supported: ${value}`)
  }

  const tokens = colorPart!
    .replace(/\s*%/g, '%')
    .trim()
    .split(/\s+/)

  if (tokens.length < 3) {
    throw new Error(`Incomplete OKLCH colour: ${value}`)
  }

  const lightnessToken = tokens[0]!
  let lightness = Number.parseFloat(lightnessToken)
  if (lightnessToken.endsWith('%')) {
    lightness /= 100
  } else if (lightness > 1) {
    lightness /= 100
  }
  const chroma = Number.parseFloat(tokens[1]!)
  const hue = Number.parseFloat(tokens[2]!.replace(/deg$/i, ''))

  if (
    !Number.isFinite(lightness) ||
    !Number.isFinite(chroma) ||
    !Number.isFinite(hue)
  ) {
    throw new Error(`Invalid OKLCH colour: ${value}`)
  }

  const hueRadians = (hue * Math.PI) / 180
  const a = chroma * Math.cos(hueRadians)
  const b = chroma * Math.sin(hueRadians)
  const lPrime = lightness + 0.3963377774 * a + 0.2158037573 * b
  const mPrime = lightness - 0.1055613458 * a - 0.0638541728 * b
  const sPrime = lightness - 0.0894841775 * a - 1.291485548 * b
  const l = lPrime ** 3
  const m = mPrime ** 3
  const s = sPrime ** 3
  const linear = [
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s,
  ].map((channel) => Math.min(1, Math.max(0, channel)))

  return (
    '#' +
    linear
      .map((channel) => {
        const encoded =
          channel <= 0.0031308
            ? 12.92 * channel
            : 1.055 * channel ** (1 / 2.4) - 0.055
        return Math.round(Math.min(1, Math.max(0, encoded)) * 255)
          .toString(16)
          .padStart(2, '0')
      })
      .join('')
  )
}

function themeCardHex(css: string, selector: string): string {
  return oklchToHex(cssTokenValue(cssRuleBody(css, selector), '--card'))
}

const THEME_CSS = readFileSync(
  resolve(dirname(fileURLToPath(import.meta.url)), '../index.css'),
  'utf8',
)
const LIGHT_CARD = themeCardHex(THEME_CSS, ':root')
const DARK_CARD = themeCardHex(THEME_CSS, '.dark')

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

describe('oklchToHex alpha contract', () => {
  it('accepts opaque alpha components and rejects translucent colours', () => {
    const opaque = oklchToHex('oklch(99% .002 225)')

    expect(opaque).toMatch(/^#[0-9a-f]{6}$/)
    expect(oklchToHex('oklch(99% .002 225 / 1)')).toBe(opaque)
    expect(oklchToHex('oklch(99% .002 225 / 1.0)')).toBe(opaque)
    expect(oklchToHex('oklch(99% .002 225 / 100%)')).toBe(opaque)

    expect(() => oklchToHex('oklch(99% .002 225 / .45)')).toThrow(
      /Non-opaque OKLCH colours are not supported/,
    )
    expect(() => oklchToHex('oklch(99% .002 225 / 50%)')).toThrow(
      /Non-opaque OKLCH colours are not supported/,
    )
    expect(() => oklchToHex('oklch(99% .002 225 / 0)')).toThrow(
      /Non-opaque OKLCH colours are not supported/,
    )
    expect(() => oklchToHex('oklch(99% .002 225 / nope)')).toThrow(
      /Invalid OKLCH alpha component/,
    )
    expect(() => oklchToHex('oklch(99% .002 225 / 120%)')).toThrow(
      /OKLCH alpha out of range/,
    )
  })
})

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

  it('derives the light and dark card backgrounds from index.css tokens', () => {
    expect(LIGHT_CARD).toMatch(/^#[0-9a-f]{6}$/)
    expect(DARK_CARD).toMatch(/^#[0-9a-f]{6}$/)
    expect(LIGHT_CARD).not.toBe(DARK_CARD)
    expect(LIGHT_CHART_PALETTE.background.toLowerCase()).toBe(LIGHT_CARD)
    expect(DARK_CHART_PALETTE.background.toLowerCase()).toBe(DARK_CARD)
  })

  it('keeps Kp and series chart tokens at least 3:1 against both CSS card backgrounds', () => {
    for (const [theme, palette, card] of [
      ['light', LIGHT_CHART_PALETTE, LIGHT_CARD],
      ['dark', DARK_CHART_PALETTE, DARK_CARD],
    ] as const) {
      expect(
        contrastRatio(palette.kp.unsettled, card),
        `${theme} Kp unsettled`,
      ).toBeGreaterThanOrEqual(3)

      for (const [name, colour] of Object.entries(palette.kp)) {
        expect(
          contrastRatio(colour, card),
          `${theme} kp.${name}`,
        ).toBeGreaterThanOrEqual(3)
      }

      for (const [name, colour] of Object.entries(palette.series)) {
        expect(
          contrastRatio(colour, card),
          `${theme} series.${name}`,
        ).toBeGreaterThanOrEqual(3)
      }

      expect(
        contrastRatio(palette.baseline, card),
        `${theme} baseline`,
      ).toBeGreaterThanOrEqual(3)
    }
  })

  it('keeps five distinct choropleth classes at least 3:1 against both card backgrounds', () => {
    for (const [theme, palette, card] of [
      ['light', LIGHT_CHART_PALETTE, LIGHT_CARD],
      ['dark', DARK_CHART_PALETTE, DARK_CARD],
    ] as const) {
      expect(palette.choropleth).toHaveLength(5)
      expect(new Set(palette.choropleth).size).toBe(5)

      for (const [index, colour] of palette.choropleth.entries()) {
        expect(
          contrastRatio(colour, card),
          `${theme} choropleth[${index}]`,
        ).toBeGreaterThanOrEqual(3)
      }
    }
    expect(LIGHT_CHART_PALETTE.choropleth).not.toEqual(
      DARK_CHART_PALETTE.choropleth,
    )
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
