import { act, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { ThemeProvider, useTheme } from './ThemeProvider'
import { ThemeToggle } from './ThemeToggle'
import { applyTheme, resolveTheme, THEME_STORAGE_KEY } from './theme'

type ChangeListener = (event: MediaQueryListEvent) => void

function installMatchMedia(initialDark: boolean) {
  const listeners = new Set<ChangeListener>()
  const mediaQuery = {
    matches: initialDark,
    media: '(prefers-color-scheme: dark)',
    onchange: null,
    addEventListener: vi.fn((event: string, listener: ChangeListener) => {
      if (event === 'change') {
        listeners.add(listener)
      }
    }),
    removeEventListener: vi.fn((event: string, listener: ChangeListener) => {
      if (event === 'change') {
        listeners.delete(listener)
      }
    }),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => false),
  }

  vi.stubGlobal(
    'matchMedia',
    vi.fn(() => mediaQuery),
  )

  return {
    mediaQuery,
    setDark(dark: boolean) {
      mediaQuery.matches = dark
      for (const listener of [...listeners]) {
        listener({
          matches: dark,
          media: mediaQuery.media,
        } as MediaQueryListEvent)
      }
    },
  }
}

function ThemeProbe() {
  const { theme, setTheme } = useTheme()

  return (
    <div>
      <span data-testid="theme">{theme}</span>
      <button type="button" onClick={() => setTheme('dark')}>
        Ustaw ciemny
      </button>
    </div>
  )
}

function themeColorMeta() {
  return document.querySelector<HTMLMetaElement>('meta[name="theme-color"]')
}

beforeEach(() => {
  window.localStorage.clear()
  document.documentElement.className = ''
  document.documentElement.style.colorScheme = ''
  document.head.innerHTML = '<meta name="theme-color" content="" />'
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
  window.localStorage.clear()
  document.documentElement.className = ''
  document.documentElement.style.colorScheme = ''
  document.head.innerHTML = ''
})

describe('resolveTheme', () => {
  it('uses a stored valid theme regardless of the system preference', () => {
    expect(resolveTheme('light', true)).toBe('light')
    expect(resolveTheme('dark', false)).toBe('dark')
  })

  it('falls back to the system preference when nothing is stored', () => {
    expect(resolveTheme(null, true)).toBe('dark')
    expect(resolveTheme(null, false)).toBe('light')
  })

  it('treats invalid stored values as absent', () => {
    expect(resolveTheme('system', true)).toBe('dark')
    expect(resolveTheme('', false)).toBe('light')
    expect(resolveTheme('DARK', false)).toBe('light')
  })
})

describe('applyTheme', () => {
  it('sets the html theme class, color-scheme, and meta theme-color', () => {
    applyTheme('dark')

    expect(document.documentElement).toHaveClass('dark')
    expect(document.documentElement).not.toHaveClass('light')
    expect(document.documentElement.style.colorScheme).toBe('dark')
    expect(themeColorMeta()).toHaveAttribute(
      'content',
      'oklch(14.5% .008 225)',
    )

    applyTheme('light')

    expect(document.documentElement).toHaveClass('light')
    expect(document.documentElement).not.toHaveClass('dark')
    expect(document.documentElement.style.colorScheme).toBe('light')
    expect(themeColorMeta()).toHaveAttribute('content', 'oklch(99% .003 225)')
  })
})

describe('ThemeProvider', () => {
  it('applies a stored dark theme on mount and updates meta theme-color', () => {
    installMatchMedia(false)
    window.localStorage.setItem(THEME_STORAGE_KEY, 'dark')

    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    )

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(document.documentElement).toHaveClass('dark')
    expect(document.documentElement.style.colorScheme).toBe('dark')
    expect(themeColorMeta()).toHaveAttribute(
      'content',
      'oklch(14.5% .008 225)',
    )
  })

  it('applies and persists an explicit theme selection', async () => {
    installMatchMedia(false)
    const user = userEvent.setup()

    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    )

    await user.click(screen.getByRole('button', { name: 'Ustaw ciemny' }))

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
    expect(document.documentElement).toHaveClass('dark')
    expect(document.documentElement.style.colorScheme).toBe('dark')
    expect(themeColorMeta()).toHaveAttribute(
      'content',
      'oklch(14.5% .008 225)',
    )
  })

  it('follows system changes while no explicit choice is stored', () => {
    const media = installMatchMedia(false)

    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    )

    expect(screen.getByTestId('theme')).toHaveTextContent('light')

    act(() => {
      media.setDark(true)
    })

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(document.documentElement).toHaveClass('dark')
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBeNull()
  })

  it('ignores system changes after an explicit choice', async () => {
    const media = installMatchMedia(false)
    const user = userEvent.setup()

    render(
      <ThemeProvider>
        <ThemeProbe />
      </ThemeProvider>,
    )

    await user.click(screen.getByRole('button', { name: 'Ustaw ciemny' }))

    act(() => {
      media.setDark(false)
    })

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
    expect(document.documentElement).toHaveClass('dark')
  })
})

describe('ThemeToggle', () => {
  it('switches and persists the theme with a Polish accessible name', async () => {
    installMatchMedia(false)
    const user = userEvent.setup()

    render(
      <ThemeProvider>
        <ThemeProbe />
        <ThemeToggle />
      </ThemeProvider>,
    )

    const toggle = screen.getByRole('button', { name: /motyw/i })
    expect(toggle).toHaveAccessibleName('Przełącz na ciemny motyw')
    expect(toggle).toHaveClass('pointer-coarse:size-11')
    expect(toggle).not.toHaveClass('max-lg:min-w-11')

    await user.click(toggle)

    expect(screen.getByTestId('theme')).toHaveTextContent('dark')
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe('dark')
    expect(document.documentElement).toHaveClass('dark')
    expect(toggle).toHaveAccessibleName('Przełącz na jasny motyw')

    await user.click(toggle)

    expect(screen.getByTestId('theme')).toHaveTextContent('light')
    expect(window.localStorage.getItem(THEME_STORAGE_KEY)).toBe('light')
    expect(document.documentElement).toHaveClass('light')
    expect(toggle).toHaveAccessibleName('Przełącz na ciemny motyw')
  })
})
