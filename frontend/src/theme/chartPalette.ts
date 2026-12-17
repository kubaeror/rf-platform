import { useContext } from 'react'

import { ThemeContext } from './ThemeProvider'
import type { Theme } from './theme'

/**
 * Theme-aware palette for sparklines, the Kp gauge and any future charts.
 *
 * Colours are explicit per theme so SVG attributes repaint when `useTheme`
 * switches light/dark. Light values are darker for contrast on light cards;
 * dark values are brighter on dark cards. No component outside this module
 * should contain raw hex colours.
 */
export interface ChartPalette {
  theme: Theme
  /** Card/surface behind charts, matching the theme's `--card` token. */
  background: string
  series: {
    primary: string
    speed: string
    density: string
    bt: string
    bzNorth: string
    bzSouth: string
    xray: string
    proton: string
    f107: string
    ssn: string
  }
  baseline: string
  gaugeTrack: string
  kp: {
    missing: string
    quiet: string
    unsettled: string
    active: string
    storm: string
    severe: string
  }
  /** Five sequential choropleth classes, from lowest to highest. */
  choropleth: readonly [string, string, string, string, string]
}

export const LIGHT_CHART_PALETTE: ChartPalette = {
  theme: 'light',
  background: '#fafcfd',
  series: {
    primary: '#0891b2',
    speed: '#0891b2',
    density: '#059669',
    bt: '#7c3aed',
    bzNorth: '#64748b',
    bzSouth: '#e11d48',
    xray: '#d97706',
    proton: '#e11d48',
    f107: '#d97706',
    ssn: '#65a30d',
  },
  baseline: '#64748b',
  gaugeTrack: '#cbd5e1',
  kp: {
    missing: '#64748b',
    quiet: '#16a34a',
    unsettled: '#a16207',
    active: '#ea580c',
    storm: '#c2410c',
    severe: '#dc2626',
  },
  choropleth: ['#4f93b0', '#2a7a99', '#0e7490', '#155e75', '#164e63'],
}

export const DARK_CHART_PALETTE: ChartPalette = {
  theme: 'dark',
  background: '#121719',
  series: {
    primary: '#22d3ee',
    speed: '#22d3ee',
    density: '#34d399',
    bt: '#a78bfa',
    bzNorth: '#94a3b8',
    bzSouth: '#fb7185',
    xray: '#fbbf24',
    proton: '#fb7185',
    f107: '#fbbf24',
    ssn: '#a3e635',
  },
  baseline: '#94a3b8',
  gaugeTrack: '#334155',
  kp: {
    missing: '#94a3b8',
    quiet: '#22c55e',
    unsettled: '#facc15',
    active: '#fb923c',
    storm: '#f97316',
    severe: '#ef4444',
  },
  choropleth: ['#0e7490', '#0ea5e9', '#22d3ee', '#67e8f9', '#cffafe'],
}

/** Resolve the chart palette for the active UI theme. */
export function getChartPalette(theme: Theme): ChartPalette {
  return theme === 'dark' ? DARK_CHART_PALETTE : LIGHT_CHART_PALETTE
}

/** Map a Kp value to the severity colour token in the active palette. */
export function kpBandColour(
  value: number | null | undefined,
  palette: ChartPalette,
): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return palette.kp.missing
  }
  if (value < 4) {
    return palette.kp.quiet
  }
  if (value < 5) {
    return palette.kp.unsettled
  }
  if (value < 6) {
    return palette.kp.active
  }
  if (value < 7) {
    return palette.kp.storm
  }

  return palette.kp.severe
}

/**
 * Read the active theme palette even outside a ThemeProvider (direct component
 * tests render without the app wrapper); falls back to the light palette.
 */
export function useChartPalette(): ChartPalette {
  const context = useContext(ThemeContext)

  return getChartPalette(context?.theme ?? 'light')
}
