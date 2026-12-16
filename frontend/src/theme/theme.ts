export type Theme = 'light' | 'dark'

export const THEME_STORAGE_KEY = 'ui-theme'

/** Browser chrome color matched to the `--background` token of each theme. */
export const THEME_META_COLORS: Record<Theme, string> = {
  light: 'oklch(99% .003 225)',
  dark: 'oklch(14.5% .008 225)',
}

export function isTheme(value: unknown): value is Theme {
  return value === 'light' || value === 'dark'
}

export function resolveTheme(
  stored: string | null,
  prefersDark: boolean,
): Theme {
  if (isTheme(stored)) {
    return stored
  }

  return prefersDark ? 'dark' : 'light'
}

export function applyTheme(theme: Theme): void {
  if (typeof document === 'undefined') {
    return
  }

  const root = document.documentElement
  root.classList.remove('light', 'dark')
  root.classList.add(theme)
  root.style.colorScheme = theme

  let meta = document.querySelector<HTMLMetaElement>(
    'meta[name="theme-color"]',
  )

  if (!meta) {
    meta = document.createElement('meta')
    meta.name = 'theme-color'
    document.head.appendChild(meta)
  }

  meta.content = THEME_META_COLORS[theme]
}
