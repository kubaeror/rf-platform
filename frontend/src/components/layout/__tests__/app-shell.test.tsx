import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { RouteObject } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { SIDEBAR_STORAGE_KEY, AppShell } from '@/components/layout/app-shell'
import { renderApp } from '@/test/render'
import {
  ADMIN_USER,
  REGULAR_USER,
  renderWithDataRouter,
} from './test-utils'

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  window.localStorage.clear()
})

afterEach(() => {
  window.localStorage.clear()
  vi.restoreAllMocks()
})

function shellRoutes(): RouteObject[] {
  return [
    {
      element: <AppShell />,
      children: [
        {
          path: '/map',
          element: <div data-testid="route-map">Mapa content</div>,
          handle: { title: 'Mapa', breadcrumb: 'Mapa' },
        },
        {
          path: '/bts',
          element: <div data-testid="route-bts">BTS content</div>,
          handle: { title: 'BTS — stacje bazowe', breadcrumb: 'BTS' },
        },
        {
          path: '/analytics',
          element: <div data-testid="route-analytics">Pokrycie content</div>,
          handle: { title: 'Pokrycie', breadcrumb: 'Pokrycie' },
        },
        {
          path: '/watchdogs',
          element: <div data-testid="route-watchdogs">Watchdogi content</div>,
          handle: { title: 'Watchdogi', breadcrumb: 'Watchdogi' },
        },
        {
          path: '/open-data',
          element: (
            <div data-testid="route-open-data">Dane otwarte content</div>
          ),
          handle: { title: 'Dane otwarte', breadcrumb: 'Dane otwarte' },
        },
        {
          path: '/admin/data-status',
          element: (
            <div data-testid="route-data-status">Status danych content</div>
          ),
          handle: { title: 'Status danych', breadcrumb: 'Status danych' },
        },
        {
          path: '/admin/bts',
          element: <div data-testid="route-admin-bts">Przegląd BTS</div>,
          handle: { title: 'Przegląd BTS', breadcrumb: 'Przegląd BTS' },
        },
        {
          path: '/admin/bts/quality',
          element: <div data-testid="route-bts-quality">Jakość BTS</div>,
          handle: { title: 'Jakość warstwy BTS', breadcrumb: 'Jakość BTS' },
        },
        {
          path: '/form',
          element: (
            <div data-testid="route-form">
              <label>
                Pole tekstowe
                <input aria-label="Pole tekstowe" />
              </label>
              <label>
                Pole opisu
                <textarea aria-label="Pole opisu" />
              </label>
              <label>
                Lista
                <select aria-label="Lista">
                  <option value="jeden">Jeden</option>
                </select>
              </label>
              <div
                role="textbox"
                aria-label="Edytor"
                contentEditable
                suppressContentEditableWarning
              >
                treść
              </div>
              <button type="button">Przycisk testowy</button>
            </div>
          ),
          handle: { title: 'Formularz', breadcrumb: 'Formularz' },
        },
      ],
    },
  ]
}

describe('AppShell layout', () => {
  it('renders labeled landmarks, skip link, header controls and main content', async () => {
    renderWithDataRouter(shellRoutes(), { initialEntries: ['/bts'] })

    expect(await screen.findByTestId('route-bts')).toBeInTheDocument()

    const skipLink = screen.getByRole('link', { name: 'Przejdź do treści' })
    expect(skipLink).toHaveAttribute('href', '#main-content')

    const main = screen.getByRole('main')
    expect(main).toHaveAttribute('id', 'main-content')
    expect(main).toHaveAttribute('tabindex', '-1')
    expect(main).toHaveClass('lg:pb-6')
    expect(main.className).toContain('safe-area-inset-bottom')
    expect(main).toContainElement(screen.getByTestId('route-bts'))

    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(aside).toHaveClass('hidden', 'lg:flex')
    expect(
      within(aside).getByRole('navigation', { name: 'Menu główne' }),
    ).toBeInTheDocument()

    const banner = screen.getByRole('banner')
    expect(
      within(banner).getByRole('navigation', { name: 'Ścieżka nawigacji' }),
    ).toBeInTheDocument()
    expect(
      within(banner).getByRole('button', { name: /motyw/i }),
    ).toBeInTheDocument()
    expect(
      await within(banner).findByRole('button', { name: /Menu użytkownika/ }),
    ).toBeInTheDocument()

    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Warstwy' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('searchbox', { name: 'Szukaj stacji' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('tab', { name: 'Stacje' }),
    ).not.toBeInTheDocument()
  })

  it('persists sidebar collapse state and restores it on remount', async () => {
    const user = userEvent.setup()
    const first = renderWithDataRouter(shellRoutes(), {
      initialEntries: ['/bts'],
    })

    await screen.findByTestId('route-bts')

    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(aside).toHaveAttribute('data-collapsed', 'false')
    expect(aside).toHaveClass('w-[248px]')

    await user.click(
      screen.getByRole('button', { name: 'Zwiń nawigację' }),
    )

    expect(aside).toHaveAttribute('data-collapsed', 'true')
    expect(aside).toHaveClass('w-16')
    expect(window.localStorage.getItem(SIDEBAR_STORAGE_KEY)).toBe('true')
    expect(
      screen.getByRole('button', { name: 'Rozwiń nawigację' }),
    ).toHaveAttribute('aria-expanded', 'false')
    expect(
      within(aside).getByRole('link', { name: 'Watchdogi' }),
    ).toBeInTheDocument()

    first.unmount()

    renderWithDataRouter(shellRoutes(), { initialEntries: ['/bts'] })
    await screen.findByTestId('route-bts')

    const restoredAside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(restoredAside).toHaveAttribute('data-collapsed', 'true')

    await user.click(
      screen.getByRole('button', { name: 'Rozwiń nawigację' }),
    )

    expect(restoredAside).toHaveAttribute('data-collapsed', 'false')
    expect(window.localStorage.getItem(SIDEBAR_STORAGE_KEY)).toBe('false')
  })

  it('handles unavailable localStorage safely', async () => {
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => {
      throw new Error('storage blocked')
    })
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => {
      throw new Error('storage blocked')
    })
    const user = userEvent.setup()

    renderWithDataRouter(shellRoutes(), { initialEntries: ['/bts'] })
    await screen.findByTestId('route-bts')

    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(aside).toHaveAttribute('data-collapsed', 'false')

    await user.click(
      screen.getByRole('button', { name: 'Zwiń nawigację' }),
    )
    expect(aside).toHaveAttribute('data-collapsed', 'true')
  })

  it('renders the mobile bottom nav and opens the More sheet with full admin nav', async () => {
    const user = userEvent.setup()
    const { router } = renderWithDataRouter(shellRoutes(), {
      initialEntries: ['/bts'],
      user: ADMIN_USER,
    })

    await screen.findByTestId('route-bts')

    const mobileNav = screen.getByRole('navigation', {
      name: 'Nawigacja mobilna',
    })
    expect(mobileNav).toHaveClass(
      'fixed',
      'bottom-0',
      'lg:hidden',
      'pb-[env(safe-area-inset-bottom)]',
    )

    const expectedItems: Array<[string, string]> = [
      ['Mapa', '/map'],
      ['BTS', '/bts'],
      ['Dane', '/open-data'],
      ['Watchdogi', '/watchdogs'],
    ]

    for (const [label, href] of expectedItems) {
      expect(
        within(mobileNav).getByRole('link', { name: label }),
      ).toHaveAttribute('href', href)
    }
    expect(
      within(mobileNav).getByRole('link', { name: 'BTS' }),
    ).toHaveAttribute('aria-current', 'page')

    const moreButton = within(mobileNav).getByRole('button', {
      name: 'Więcej',
    })
    expect(moreButton).toHaveAttribute('aria-haspopup', 'dialog')
    expect(moreButton).toHaveAttribute('aria-expanded', 'false')
    expect(moreButton).toHaveClass('pointer-coarse:min-h-11')

    await user.click(moreButton)

    const dialog = await screen.findByRole('dialog', { name: 'Więcej' })
    const sheetNav = within(dialog).getByRole('navigation', {
      name: 'Wszystkie strony',
    })

    expect(
      within(sheetNav).getByRole('link', { name: 'Status danych' }),
    ).toHaveAttribute('href', '/admin/data-status')
    expect(
      within(sheetNav).getByRole('link', { name: 'Użytkownicy' }),
    ).toHaveAttribute('href', '/admin/users')
    expect(
      within(sheetNav).getByRole('link', { name: 'Propagacja' }),
    ).toHaveAttribute('href', '/propagation')

    await user.click(
      within(sheetNav).getByRole('link', { name: 'Status danych' }),
    )

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/admin/data-status')
    })
  })

  it('hides admin links in the More sheet for regular users', async () => {
    const user = userEvent.setup()
    renderWithDataRouter(shellRoutes(), {
      initialEntries: ['/bts'],
      user: REGULAR_USER,
    })

    await screen.findByRole('button', { name: /Menu użytkownika/ })

    await user.click(
      screen.getByRole('button', {
        name: 'Więcej',
      }),
    )

    const dialog = await screen.findByRole('dialog', { name: 'Więcej' })
    const sheetNav = within(dialog).getByRole('navigation', {
      name: 'Wszystkie strony',
    })

    expect(
      within(sheetNav).getByRole('link', { name: 'BTS' }),
    ).toBeInTheDocument()
    expect(
      within(sheetNav).queryByRole('link', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
    expect(
      within(sheetNav).queryByRole('link', { name: 'Użytkownicy' }),
    ).not.toBeInTheDocument()
  })

  it('opens the help dialog with ? outside editable fields, closes with Escape and restores focus', async () => {
    const user = userEvent.setup()
    renderWithDataRouter(shellRoutes(), { initialEntries: ['/bts'] })

    await screen.findByTestId('route-bts')
    const trigger = screen.getByRole('button', { name: 'Szukaj (Ctrl+K)' })
    trigger.focus()

    fireEvent.keyDown(trigger, { key: '?' })

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(
      within(dialog).getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toHaveAttribute('aria-selected', 'true')

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('ignores ? in editable fields and modifier/repeat keys, opens on plain ?, and cleans up its listener', async () => {
    const user = userEvent.setup()
    const removeSpy = vi.spyOn(window, 'removeEventListener')
    const first = renderWithDataRouter(shellRoutes(), {
      initialEntries: ['/form'],
    })

    await screen.findByTestId('route-form')
    const input = screen.getByLabelText('Pole tekstowe')
    const textarea = screen.getByLabelText('Pole opisu')
    const select = screen.getByLabelText('Lista')
    const editor = screen.getByRole('textbox', { name: 'Edytor' })
    const plainButton = screen.getByRole('button', {
      name: 'Przycisk testowy',
    })

    // Open once to resolve the lazy dialog chunk, then close it so any
    // unwanted open below is observable synchronously.
    plainButton.focus()
    fireEvent.keyDown(plainButton, { key: '?' })
    expect(
      await screen.findByRole('dialog', { name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(plainButton).toHaveFocus()
    })

    for (const target of [input, textarea, select, editor]) {
      target.focus()
      fireEvent.keyDown(target, { key: '?' })
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    }

    plainButton.focus()
    expect(document.activeElement).toBe(plainButton)
    const excludedEvents: Array<[string, KeyboardEventInit]> = [
      ['Ctrl+?', { key: '?', ctrlKey: true }],
      ['Meta+?', { key: '?', metaKey: true }],
      ['Alt+?', { key: '?', altKey: true }],
      ['repeat ?', { key: '?', repeat: true }],
    ]
    for (const [label, init] of excludedEvents) {
      fireEvent.keyDown(plainButton, init)
      expect(screen.queryByRole('dialog'), label).not.toBeInTheDocument()
    }

    fireEvent.keyDown(plainButton, { key: '?' })
    expect(
      await screen.findByRole('dialog', { name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()

    first.unmount()
    await waitFor(() => {
      expect(removeSpy).toHaveBeenCalledWith('keydown', expect.any(Function))
    })

    fireEvent.keyDown(document.body, { key: '?' })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 30))
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('does not stack help over another open Radix dialog', async () => {
    const user = userEvent.setup()
    renderWithDataRouter(shellRoutes(), { initialEntries: ['/bts'] })

    await screen.findByTestId('route-bts')
    const searchButton = screen.getByRole('button', { name: 'Szukaj (Ctrl+K)' })

    searchButton.focus()
    fireEvent.keyDown(searchButton, { key: '?' })
    expect(
      await screen.findByRole('dialog', { name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await user.click(searchButton)
    const palette = await screen.findByRole('dialog', {
      name: 'Wyszukiwanie globalne',
    })
    const close = within(palette).getByRole('button', { name: 'Zamknij' })
    close.focus()
    expect(document.activeElement).toBe(close)

    fireEvent.keyDown(close, { key: '?' })
    expect(
      screen.queryByRole('dialog', { name: 'Pomoc i skróty' }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('dialog', { name: 'Wyszukiwanie globalne' }),
    ).toBeInTheDocument()

    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    searchButton.focus()
    fireEvent.keyDown(searchButton, { key: '?' })
    expect(
      await screen.findByRole('dialog', { name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()
  })

  it('supports keyboard navigation with Enter and the collapse button', async () => {
    const user = userEvent.setup()
    const { router } = renderWithDataRouter(shellRoutes(), {
      initialEntries: ['/analytics'],
    })

    await screen.findByTestId('route-analytics')

    const sidebarNav = screen.getByRole('navigation', { name: 'Menu główne' })
    const watchdogLink = within(sidebarNav).getByRole('link', {
      name: 'Watchdogi',
    })
    watchdogLink.focus()
    await user.keyboard('{Enter}')

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/watchdogs')
    })
    expect(
      within(sidebarNav).getByRole('link', { name: 'Watchdogi' }),
    ).toHaveAttribute('aria-current', 'page')

    const collapse = screen.getByRole('button', { name: 'Zwiń nawigację' })
    collapse.focus()
    await user.keyboard('{Enter}')

    expect(
      screen.getByRole('complementary', { name: 'Nawigacja główna' }),
    ).toHaveAttribute('data-collapsed', 'true')
  })
})

describe('AppShell router integration', () => {
  it('renders non-map protected routes inside the new content shell', async () => {
    renderApp({ route: '/admin/users', user: REGULAR_USER })

    await screen.findByTestId('access-denied')

    expect(screen.getByRole('main')).toHaveAttribute('id', 'main-content')
    expect(
      screen.getByRole('complementary', { name: 'Nawigacja główna' }),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(
      screen.getByRole('navigation', { name: 'Ścieżka nawigacji' }),
    ).toHaveTextContent('Użytkownicy')
  })

  it('renders /map inside the map shell and non-map routes in the content shell', async () => {
    const { router } = renderApp({ route: '/map', user: REGULAR_USER })

    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument()

    await act(async () => {
      await router.navigate('/admin/users')
    })

    expect(await screen.findByTestId('access-denied')).toBeInTheDocument()
    expect(await screen.findByTestId('app-shell')).toBeInTheDocument()
    expect(screen.queryByTestId('map-shell')).not.toBeInTheDocument()
    expect(screen.getByRole('main')).toHaveAttribute('id', 'main-content')
  })
})
