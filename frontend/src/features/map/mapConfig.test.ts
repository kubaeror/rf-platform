import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  getMapStyleUrl,
  MAP_TEXT_FONT,
  POLISH_MAP_LOCALE,
} from './mapConfig'

afterEach(() => {
  vi.unstubAllEnvs()
  delete (
    globalThis as typeof globalThis & {
      __RF_MAP_STYLE_LIGHT_URL__?: string
      __RF_MAP_STYLE_DARK_URL__?: string
    }
  ).__RF_MAP_STYLE_LIGHT_URL__
  delete (
    globalThis as typeof globalThis & {
      __RF_MAP_STYLE_LIGHT_URL__?: string
      __RF_MAP_STYLE_DARK_URL__?: string
    }
  ).__RF_MAP_STYLE_DARK_URL__
})

describe('getMapStyleUrl', () => {
  it('defaults to the light positron and dark map styles', () => {
    expect(getMapStyleUrl('light')).toBe(
      'https://tiles.openfreemap.org/styles/positron',
    )
    expect(getMapStyleUrl('dark')).toBe(
      'https://tiles.openfreemap.org/styles/dark',
    )
  })

  it('uses the configured light and dark style URLs', () => {
    vi.stubEnv('VITE_MAP_STYLE_LIGHT_URL', 'https://styles.example.test/light')
    vi.stubEnv('VITE_MAP_STYLE_DARK_URL', 'https://styles.example.test/dark')

    expect(getMapStyleUrl('light')).toBe('https://styles.example.test/light')
    expect(getMapStyleUrl('dark')).toBe('https://styles.example.test/dark')
  })

  it('ignores runtime fixture style overrides in production builds', () => {
    const runtime = globalThis as typeof globalThis & {
      __RF_MAP_STYLE_LIGHT_URL__?: string
      __RF_MAP_STYLE_DARK_URL__?: string
    }
    runtime.__RF_MAP_STYLE_LIGHT_URL__ = 'http://127.0.0.1:4173/light.json'
    runtime.__RF_MAP_STYLE_DARK_URL__ = 'http://127.0.0.1:4173/dark.json'

    expect(getMapStyleUrl('light')).toBe(
      'https://tiles.openfreemap.org/styles/positron',
    )
    expect(getMapStyleUrl('dark')).toBe(
      'https://tiles.openfreemap.org/styles/dark',
    )

    vi.stubEnv('VITE_MAP_STYLE_LIGHT_URL', 'https://styles.example.test/light')
    vi.stubEnv('VITE_MAP_STYLE_DARK_URL', 'https://styles.example.test/dark')
    expect(getMapStyleUrl('light')).toBe('https://styles.example.test/light')
    expect(getMapStyleUrl('dark')).toBe('https://styles.example.test/dark')
  })

  it('honors runtime fixture style overrides only in explicit fixture builds', () => {
    vi.stubEnv('VITE_FIXTURE_MODE', 'true')
    const runtime = globalThis as typeof globalThis & {
      __RF_MAP_STYLE_LIGHT_URL__?: string
      __RF_MAP_STYLE_DARK_URL__?: string
    }
    runtime.__RF_MAP_STYLE_LIGHT_URL__ = 'http://127.0.0.1:4173/light.json'
    runtime.__RF_MAP_STYLE_DARK_URL__ = 'http://127.0.0.1:4173/dark.json'

    expect(getMapStyleUrl('light')).toBe('http://127.0.0.1:4173/light.json')
    expect(getMapStyleUrl('dark')).toBe('http://127.0.0.1:4173/dark.json')
  })

  it('falls back to configured styles when fixture mode omits runtime overrides', () => {
    vi.stubEnv('VITE_FIXTURE_MODE', 'true')
    vi.stubEnv('VITE_MAP_STYLE_LIGHT_URL', 'https://styles.example.test/light')
    vi.stubEnv('VITE_MAP_STYLE_DARK_URL', 'https://styles.example.test/dark')

    expect(getMapStyleUrl('light')).toBe('https://styles.example.test/light')
    expect(getMapStyleUrl('dark')).toBe('https://styles.example.test/dark')
  })

  it('centralizes the OpenFreeMap-compatible label font', () => {
    expect(MAP_TEXT_FONT).toBe('Noto Sans Regular')
  })

  it('provides Polish MapLibre control and popup locale strings', () => {
    expect(POLISH_MAP_LOCALE['NavigationControl.ZoomIn']).toBe(
      'Przybliż mapę',
    )
    expect(POLISH_MAP_LOCALE['NavigationControl.ZoomOut']).toBe(
      'Oddal mapę',
    )
    expect(POLISH_MAP_LOCALE['NavigationControl.ResetBearing']).toBe(
      'Ustaw północ',
    )
    expect(POLISH_MAP_LOCALE['GeolocateControl.FindMyLocation']).toBe(
      'Znajdź moją lokalizację',
    )
    expect(POLISH_MAP_LOCALE['Popup.Close']).toBe('Zamknij okno')
    expect(POLISH_MAP_LOCALE['AttributionControl.ToggleAttribution']).toMatch(
      /atrybucj/i,
    )
  })
})
