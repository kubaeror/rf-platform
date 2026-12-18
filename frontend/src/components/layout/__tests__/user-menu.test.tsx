import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { UserMenu } from '@/components/layout/user-menu'
import {
  setOfflineCacheBackendForTests,
  writeCachedResponse,
} from '@/lib/offlineCache'
import { createMemoryOfflineCacheBackend } from '@/test/memoryOfflineCacheBackend'
import { server } from '@/test/msw'
import {
  ADMIN_USER,
  REGULAR_USER,
  mockMe,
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
  setOfflineCacheBackendForTests(null)
  vi.restoreAllMocks()
})

describe('UserMenu', () => {
  it('shows account info and actions, and mounts a single password dialog', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'] },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Administrator',
    })
    expect(trigger).toHaveTextContent('anna')

    await user.click(trigger)

    const menu = await screen.findByRole('menu')
    expect(within(menu).getByText('anna')).toBeInTheDocument()
    expect(within(menu).getByText('Administrator')).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Zrzut danych' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Powiadomienia' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Zmień hasło' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Dane lokalne' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Ustawienia' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Wyloguj' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Pomoc i skróty' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Co nowego' }),
    ).toBeInTheDocument()
    expect(
      within(menu).queryByRole('menuitem', { name: 'Watchdogi' }),
    ).not.toBeInTheDocument()
    expect(
      within(menu).queryByRole('menuitem', { name: 'Status danych' }),
    ).not.toBeInTheDocument()

    await user.click(
      within(menu).getByRole('menuitem', { name: 'Zmień hasło' }),
    )

    const dialogs = await screen.findAllByRole('dialog')
    expect(dialogs).toHaveLength(1)
    expect(dialogs[0]).toHaveTextContent('Zmiana hasła')
    expect(screen.getByLabelText('Obecne hasło')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Zmień hasło' }),
    )
    expect(await screen.findAllByRole('dialog')).toHaveLength(1)
  })

  it('shows the regular user role label', async () => {
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Użytkownik',
    })

    await user.click(trigger)
    expect(await screen.findByText('Użytkownik')).toBeInTheDocument()
  })

  it('closes on navigation', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    const { router } = renderWithDataRouter(
      [
        { path: '/bts', element: <UserMenu /> },
        { path: '/watchdogs', element: <div>Watchdogi</div> },
      ],
      { initialEntries: ['/bts'] },
    )

    await user.click(
      await screen.findByRole('button', { name: /Menu użytkownika/ }),
    )
    expect(await screen.findByRole('menu')).toBeInTheDocument()

    await act(async () => {
      await router.navigate('/watchdogs')
    })

    await waitFor(() => {
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    })
  })

  it('logs out and navigates to /login', async () => {
    mockMe(ADMIN_USER)
    let logoutCalls = 0

    server.use(
      http.post('/api/v1/auth/logout', () => {
        logoutCalls += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )
    const user = userEvent.setup()

    const { router } = renderWithDataRouter(
      [
        { path: '/bts', element: <UserMenu /> },
        { path: '/login', element: <div data-testid="login-route">Login</div> },
      ],
      { initialEntries: ['/bts'] },
    )

    await user.click(
      await screen.findByRole('button', { name: /Menu użytkownika/ }),
    )
    await user.click(
      await screen.findByRole('menuitem', { name: 'Wyloguj' }),
    )

    await waitFor(() => {
      expect(logoutCalls).toBe(1)
    })
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/login')
    })
    expect(screen.getByTestId('login-route')).toBeInTheDocument()
  })

  it('supports keyboard navigation with Escape closing the menu', async () => {
    mockMe(ADMIN_USER)
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'] },
    )

    const trigger = await screen.findByRole('button', {
      name: /Menu użytkownika/,
    })
    trigger.focus()
    await user.keyboard('{Enter}')

    expect(await screen.findByRole('menu')).toBeInTheDocument()
    expect(
      screen.getByRole('menuitem', { name: 'Zmień hasło' }),
    ).toHaveFocus()

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    })
  })
  it('opens the Dane lokalne dialog from the menu and restores focus on close', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Użytkownik',
    })
    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Dane lokalne' }),
    )

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(
      within(dialog).getByText(
        'Cache zawiera wyłącznie wybrane dane referencyjne: stacje, BTS, dane otwarte, live, propagację, pokrycie. Nie zapisuje konta, watchdogów, alertów, danych admina ani sesji.',
      ),
    ).toBeInTheDocument()

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('refreshes Dane lokalne stats when reopened after new entries appear', async () => {
    setOfflineCacheBackendForTests(createMemoryOfflineCacheBackend())
    mockMe(REGULAR_USER)
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Użytkownik',
    })
    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Dane lokalne' }),
    )

    const firstDialog = await screen.findByRole('dialog', {
      name: 'Dane lokalne',
    })
    expect(
      await within(firstDialog).findByTestId('cache-stats'),
    ).toHaveTextContent('Liczba wpisów: 0')
    expect(
      within(firstDialog).getByRole('button', {
        name: 'Eksportuj cache do JSON',
      }),
    ).toBeDisabled()

    await user.click(
      within(firstDialog).getByRole('button', { name: 'Zamknij' }),
    )
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await writeCachedResponse(
      '/api/v1/bts',
      { path: '/api/v1/bts', url: '/api/v1/bts' },
      { items: ['added-while-closed'] },
    )
    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Dane lokalne' }),
    )

    const reopened = await screen.findByRole('dialog', {
      name: 'Dane lokalne',
    })
    await waitFor(() => {
      expect(
        within(reopened).getByTestId('cache-stats'),
      ).toHaveTextContent('Liczba wpisów: 1')
    })
    expect(
      within(reopened).getByRole('button', {
        name: 'Eksportuj cache do JSON',
      }),
    ).toBeEnabled()
  })

  it('opens the help dialog from the Pomoc i skróty menu item and restores focus to the trigger', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()

    renderWithDataRouter(
      [{ path: '/bts', element: <UserMenu /> }],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Menu użytkownika: anna, Użytkownik',
    })
    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Pomoc i skróty' }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(
      within(dialog).getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(
      within(dialog).getByRole('button', { name: 'Zamknij' }),
    ).toBeVisible()

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('navigates to /settings from the Ustawienia menu item', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()
    const { router } = renderWithDataRouter(
      [
        { path: '/bts', element: <UserMenu /> },
        {
          path: '/settings',
          element: <div data-testid="settings-route">Ustawienia</div>,
        },
      ],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    await user.click(
      await screen.findByRole('button', { name: /Menu użytkownika/ }),
    )
    await user.click(
      await screen.findByRole('menuitem', { name: 'Ustawienia' }),
    )

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/settings')
    })
    expect(screen.getByTestId('settings-route')).toBeInTheDocument()
  })

  it('navigates to /changelog from the Co nowego menu item', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()
    const { router } = renderWithDataRouter(
      [
        { path: '/bts', element: <UserMenu /> },
        {
          path: '/changelog',
          element: <div data-testid="changelog-route">Co nowego</div>,
        },
      ],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    await user.click(
      await screen.findByRole('button', { name: /Menu użytkownika/ }),
    )
    await user.click(
      await screen.findByRole('menuitem', { name: 'Co nowego' }),
    )

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/changelog')
    })
    expect(screen.getByTestId('changelog-route')).toBeInTheDocument()
  })

  it('navigates to /export from the Zrzut danych menu item', async () => {
    mockMe(REGULAR_USER)
    const user = userEvent.setup()
    const { router } = renderWithDataRouter(
      [
        { path: '/bts', element: <UserMenu /> },
        { path: '/export', element: <div data-testid="export-route">Eksport</div> },
      ],
      { initialEntries: ['/bts'], user: REGULAR_USER },
    )

    await user.click(
      await screen.findByRole('button', { name: /Menu użytkownika/ }),
    )
    await user.click(
      await screen.findByRole('menuitem', { name: 'Zrzut danych' }),
    )
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/export')
    })
    expect(screen.getByTestId('export-route')).toBeInTheDocument()
  })

})
