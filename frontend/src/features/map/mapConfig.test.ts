import { afterEach, describe, expect, it, vi } from 'vitest'

import { getMapStyleUrl } from './mapConfig'

afterEach(() => {
  vi.unstubAllEnvs()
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
})
