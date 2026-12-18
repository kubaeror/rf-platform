export type ShortcutScope = 'global' | 'map' | 'dialog'

export interface ShortcutDefinition {
  /** Keycaps rendered in order inside `<kbd>` elements. */
  keys: string[]
  label: string
  scope: ShortcutScope
}

/**
 * Keyboard shortcuts implemented by the current application. Keep this list
 * in sync with `useSearchPaletteShortcut`/the shell help listener, the map
 * keyboard handler in `MapView.tsx`, and Radix dialog/menu Escape handling.
 */
export const SHORTCUTS: readonly ShortcutDefinition[] = [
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
]

export const SHORTCUT_SCOPE_LABELS: Record<ShortcutScope, string> = {
  global: 'Globalne',
  map: 'Mapa',
  dialog: 'Okno dialogowe',
}
