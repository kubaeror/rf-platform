import { render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  MOBILE_SHEET_QUERY,
  useMobileSheet,
} from './analysisPanelContext'

function MobileProbe() {
  return <span data-testid="mobile-sheet">{String(useMobileSheet())}</span>
}

function setViewportWidth(width: number) {
  Object.defineProperty(window, 'innerWidth', {
    configurable: true,
    writable: true,
    value: width,
  })
}

function stubMatchMediaForWidth(width: number) {
  const matchMedia = vi.fn((query: string) => {
    const match = /max-width:\s*(\d+)px/.exec(query)

    return {
      matches: match ? width <= Number(match[1]) : false,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    }
  })
  vi.stubGlobal('matchMedia', matchMedia)
  return matchMedia
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('mobile analysis sheet breakpoint', () => {
  it('matches the Tailwind sm breakpoint at 640px', () => {
    expect(MOBILE_SHEET_QUERY).toBe('(max-width: 639px)')
  })

  it.each([
    [639, true],
    [640, false],
    [641, false],
  ])('treats %ipx as mobile=%s using matchMedia', (width, mobile) => {
    setViewportWidth(width)
    stubMatchMediaForWidth(width)

    render(<MobileProbe />)

    expect(screen.getByTestId('mobile-sheet')).toHaveTextContent(String(mobile))
  })

  it.each([
    [639, true],
    [640, false],
    [641, false],
  ])(
    'falls back to window.innerWidth at %ipx when matchMedia is unavailable',
    (width, mobile) => {
      setViewportWidth(width)
      vi.stubGlobal('matchMedia', undefined)

      render(<MobileProbe />)

      expect(screen.getByTestId('mobile-sheet')).toHaveTextContent(
        String(mobile),
      )
    },
  )
})
