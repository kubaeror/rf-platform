import { describe, expect, it } from 'vitest'

import { SHORTCUT_SCOPE_LABELS, SHORTCUTS } from './shortcuts'

const VALID_SCOPES = new Set(['global', 'map', 'dialog'])
const KNOWN_KEYS = new Set([
  'Ctrl/⌘',
  'K',
  '?',
  'Esc',
  '←',
  '→',
  '↑',
  '↓',
  '+',
  '=',
  '-',
  '_',
  '0',
  'Home',
])

describe('shortcuts', () => {
  it('lists only real application bindings with their scopes', () => {
    expect(SHORTCUTS).toEqual([
      {
        keys: ['Ctrl/⌘', 'K'],
        label: 'Otwórz wyszukiwanie globalne',
        scope: 'global',
      },
      {
        keys: ['?'],
        label: 'Otwórz pomoc i skróty klawiszowe',
        scope: 'global',
      },
      {
        keys: ['Esc'],
        label: 'Zamknij okno dialogowe lub menu',
        scope: 'dialog',
      },
      {
        keys: ['←', '→', '↑', '↓'],
        label: 'Przesuń mapę',
        scope: 'map',
      },
      {
        keys: ['+', '='],
        label: 'Przybliż mapę',
        scope: 'map',
      },
      {
        keys: ['-', '_'],
        label: 'Oddal mapę',
        scope: 'map',
      },
      {
        keys: ['0', 'Home'],
        label: 'Ustaw północ',
        scope: 'map',
      },
    ])
  })

  it('uses valid scopes, non-empty Polish labels, and known keys only', () => {
    for (const shortcut of SHORTCUTS) {
      expect(VALID_SCOPES.has(shortcut.scope), shortcut.label).toBe(true)
      expect(shortcut.scope in SHORTCUT_SCOPE_LABELS).toBe(true)
      expect(shortcut.label.trim().length).toBeGreaterThan(0)
      expect(shortcut.keys.length, shortcut.label).toBeGreaterThan(0)
      for (const key of shortcut.keys) {
        expect(KNOWN_KEYS.has(key), `${shortcut.label}: ${key}`).toBe(true)
      }
    }

    expect(SHORTCUT_SCOPE_LABELS).toEqual({
      global: 'Globalne',
      map: 'Mapa',
      dialog: 'Okno dialogowe',
    })
  })
})
