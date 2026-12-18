import {
  act,
  fireEvent,
  renderHook,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { MapShell } from '@/components/layout/map-shell'
import { useHelpDialogShortcut } from '@/features/help/useHelpDialogShortcut'
import { renderWithProviders } from '@/test/render'
import {
  ADMIN_USER,
  REGULAR_USER,
  mockMe,
  renderWithDataRouter,
} from './test-utils'

beforeEach(() => {
  window.localStorage.clear()
})

describe('MapShell', () => {
  it('renders a collapsed-by-default icon rail, no side panel, skip link, and overlay slot', async () => {
    mockMe(ADMIN_USER)

    renderWithProviders(
      <MapShell
        overlay={
          <div data-testid="map-floating-controls">
            <button type="button">Kontrolki mapy</button>
          </div>
        }
      >
        <div data-testid="map-content">Mapa</div>
      </MapShell>,
      { route: '/map' },
    )

    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
    expect(screen.getByTestId('map-content')).toBeInTheDocument()

    const skipLink = screen.getByRole('link', { name: 'Przejdź do treści' })
    expect(skipLink).toHaveAttribute('href', '#main-content')

    const main = screen.getByRole('main')
    expect(main).toHaveAttribute('id', 'main-content')
    expect(main).toContainElement(screen.getByTestId('map-content'))

    const overlaySlot = screen.getByTestId('map-overlay-slot')
    expect(overlaySlot).toHaveClass('absolute', 'inset-0', 'pointer-events-none')
    expect(overlaySlot).toContainElement(
      screen.getByTestId('map-floating-controls'),
    )

    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(aside).toHaveAttribute('data-collapsed', 'true')
    expect(aside).toHaveClass('w-16')
    expect(
      within(aside).getByRole('navigation', { name: 'Menu główne' }),
    ).toBeInTheDocument()
    expect(
      await within(aside).findByRole('link', { name: 'Status danych' }),
    ).toHaveAttribute('href', '/admin/data-status')

    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Warstwy' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Szukaj stacji' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('tab', { name: 'Stacje' }),
    ).not.toBeInTheDocument()

    expect(
      screen.getByRole('button', { name: /motyw/i }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: /Menu użytkownika/ }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('navigation', { name: 'Nawigacja mobilna' }),
    ).toBeInTheDocument()
  })

  it('expands and collapses the desktop navigation rail', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    renderWithProviders(<MapShell />, { route: '/map' })

    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(aside).toHaveAttribute('data-collapsed', 'true')

    await user.click(
      screen.getByRole('button', { name: 'Rozwiń nawigację' }),
    )
    expect(aside).toHaveAttribute('data-collapsed', 'false')
    expect(aside).toHaveClass('w-[248px]')
    expect(
      screen.getByRole('button', { name: 'Zwiń nawigację' }),
    ).toHaveAttribute('aria-expanded', 'true')

    await user.click(screen.getByRole('button', { name: 'Zwiń nawigację' }))
    expect(aside).toHaveAttribute('data-collapsed', 'true')
  })

  it('hides admin navigation for regular users', async () => {
    mockMe(REGULAR_USER)

    renderWithProviders(<MapShell />, { route: '/map' })

    await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Użytkownik',
    })

    expect(
      screen.queryByRole('link', { name: 'Status danych' }),
    ).not.toBeInTheDocument()
    const aside = screen.getByRole('complementary', {
      name: 'Nawigacja główna',
    })
    expect(
      within(aside).getByRole('link', { name: 'BTS' }),
    ).toBeInTheDocument()
  })

  it('opens the help dialog with ? outside editable fields, closes with Escape and restores focus', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    renderWithProviders(
      <MapShell>
        <button type="button">Mapa fokus</button>
      </MapShell>,
      { route: '/map' },
    )

    const trigger = await screen.findByRole('button', { name: 'Mapa fokus' })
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
    mockMe(ADMIN_USER)
    const user = userEvent.setup()
    const removeSpy = vi.spyOn(window, 'removeEventListener')

    const { unmount } = renderWithProviders(
      <MapShell>
        <div>
          <input aria-label="Pole mapy" />
          <textarea aria-label="Opis mapy" />
          <select aria-label="Wybór mapy">
            <option value="a">A</option>
          </select>
          <div
            role="textbox"
            aria-label="Edytor mapy"
            contentEditable
            suppressContentEditableWarning
          >
            treść
          </div>
          <button type="button">Przycisk mapy</button>
        </div>
      </MapShell>,
      { route: '/map' },
    )

    const input = await screen.findByLabelText('Pole mapy')
    const textarea = screen.getByLabelText('Opis mapy')
    const select = screen.getByLabelText('Wybór mapy')
    const editor = screen.getByRole('textbox', { name: 'Edytor mapy' })
    const plainButton = screen.getByRole('button', {
      name: 'Przycisk mapy',
    })

    // Resolve the lazy chunk first so unwanted opens are synchronous.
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

    unmount()
    await waitFor(() => {
      expect(removeSpy).toHaveBeenCalledWith('keydown', expect.any(Function))
    })

    fireEvent.keyDown(document.body, { key: '?' })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 30))
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('stops invoking the help opener after unmount', () => {
    const onOpen = vi.fn()
    const button = document.createElement('button')
    document.body.appendChild(button)
    button.focus()

    const { unmount } = renderHook(() => useHelpDialogShortcut(onOpen))
    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)

    unmount()
    fireEvent.keyDown(button, { key: '?' })
    expect(onOpen).toHaveBeenCalledTimes(1)
    button.remove()
  })

  it('can render an Outlet as its map content', async () => {
    mockMe(ADMIN_USER)

    renderWithDataRouter([
      {
        element: <MapShell />,
        children: [
          {
            path: '/map',
            element: <div data-testid="outlet-map">Mapa z Outlet</div>,
          },
        ],
      },
    ], { initialEntries: ['/map'] })

    expect(await screen.findByTestId('outlet-map')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByRole('main')).toContainElement(
        screen.getByTestId('outlet-map'),
      )
    })
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
  })
})
