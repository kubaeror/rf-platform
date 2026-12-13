import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/App'
import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

function mockViewport(desktop: boolean) {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: desktop,
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(() => false),
    })),
  )
}

function meHandler(role: 'admin' | 'user') {
  return http.get('/api/v1/auth/me', () =>
    HttpResponse.json({
      user: { id: 'user-1', username: 'anna', role },
    }),
  )
}

beforeEach(() => {
  useUiStore.setState(useUiStore.getInitialState(), true)
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AppShell on desktop', () => {
  it('shows the persistent panel with three tabs and switches panels', async () => {
    mockViewport(true)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    expect(await screen.findByTestId('side-panel')).toBeInTheDocument()

    const tabs = screen.getAllByRole('tab')
    expect(tabs.map((tab) => tab.textContent)).toEqual([
      'Stacje',
      'Live',
      'Skaner',
      'LOS',
    ])
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj stacji' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Skaner' }))

    expect(screen.getByRole('tab', { name: 'Skaner' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByTestId('panel-content')).toHaveTextContent('Skaner kanałów')
  })
})

describe('AppShell top-bar actions', () => {
  it('focuses the station search field from the top bar', async () => {
    mockViewport(true)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    const trigger = await screen.findByRole('button', {
      name: 'Szukaj stacji',
    })
    await user.click(trigger)

    await waitFor(() => {
      expect(
        screen.getByRole('searchbox', { name: 'Szukaj stacji' }),
      ).toHaveFocus()
    })
  })

  it('opens and closes the map layer toggles from the top bar', async () => {
    mockViewport(true)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    const trigger = await screen.findByRole('button', { name: 'Warstwy' })
    const findToggles = () =>
      screen.findByRole('checkbox', { name: 'Etykiety', hidden: true })
    const toggles = () =>
      screen.getByRole('checkbox', { name: 'Etykiety', hidden: true })

    expect(trigger).toHaveAttribute('aria-expanded', 'true')
    expect(await findToggles()).toBeVisible()

    await user.click(trigger)

    expect(trigger).toHaveAttribute('aria-expanded', 'false')
    expect(toggles()).not.toBeVisible()

    await user.click(trigger)

    expect(trigger).toHaveAttribute('aria-expanded', 'true')
    expect(toggles()).toBeVisible()
  })

  it('opens the tablet panel and focuses search from the top bar', async () => {
    mockViewport(false)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    await user.click(
      await screen.findByRole('button', { name: 'Szukaj stacji' }),
    )

    const sheet = await screen.findByRole('dialog')
    const search = within(sheet).getByRole('searchbox', {
      name: 'Szukaj stacji',
    })

    await waitFor(() => {
      expect(search).toHaveFocus()
    })
  })
})

describe('AppShell on tablet', () => {
  it('hides the persistent panel and opens it as a sheet', async () => {
    mockViewport(false)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    expect(await screen.findByTestId('app-shell')).toBeInTheDocument()
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Otwórz panel' }))

    const sheet = await screen.findByRole('dialog')
    expect(within(sheet).getByRole('tab', { name: 'Stacje' })).toBeInTheDocument()

    await user.click(
      within(sheet).getByRole('button', { name: 'Zamknij panel' }),
    )

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })
})

describe('AppShell touch targets on tablet', () => {
  it('gives the primary tablet controls 44px minimum sizing', async () => {
    mockViewport(false)
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    const openPanel = await screen.findByRole('button', {
      name: 'Otwórz panel',
    })
    expect(openPanel).toHaveClass('max-lg:min-h-11', 'max-lg:min-w-11')
    expect(
      screen.getByRole('button', { name: 'Szukaj stacji' }),
    ).toHaveClass('max-lg:min-h-11')
    expect(screen.getByRole('button', { name: 'Warstwy' })).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:min-w-11',
    )
    expect(screen.getByRole('button', { name: /tester/ })).toHaveClass(
      'max-lg:min-h-11',
    )

    await user.click(openPanel)

    const sheet = await screen.findByRole('dialog')
    expect(
      within(sheet).getByRole('button', { name: 'Zamknij panel' }),
    ).toHaveClass('max-lg:min-h-11', 'max-lg:min-w-11')
    expect(within(sheet).getByRole('tablist')).toHaveClass(
      'max-lg:min-h-11',
    )

    for (const tab of within(sheet).getAllByRole('tab')) {
      expect(tab).toHaveClass('max-lg:min-h-11')
    }
  })
})

describe('UserMenu', () => {
  it('shows the username and role and opens the change-password dialog', async () => {
    mockViewport(true)
    server.use(meHandler('admin'))
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    const trigger = await screen.findByRole('button', { name: /anna/ })
    expect(trigger).toHaveTextContent('anna')
    expect(trigger).toHaveTextContent('Administrator')

    await user.click(trigger)
    await user.click(
      await screen.findByRole('menuitem', { name: 'Zmień hasło' }),
    )

    expect(await screen.findByRole('dialog')).toHaveTextContent('Zmiana hasła')
    expect(screen.getByLabelText('Obecne hasło')).toBeInTheDocument()
  })

  it('logs out from the user menu', async () => {
    mockViewport(true)
    let logoutCalls = 0

    server.use(
      http.post('/api/v1/auth/logout', () => {
        logoutCalls += 1
        return new HttpResponse(null, { status: 204 })
      }),
    )
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    await user.click(await screen.findByRole('button', { name: /tester/ }))
    await user.click(await screen.findByRole('menuitem', { name: 'Wyloguj' }))

    await waitFor(() => {
      expect(logoutCalls).toBe(1)
    })
    expect(
      await screen.findByRole('heading', { name: 'Zaloguj się' }),
    ).toBeInTheDocument()
  })
})

describe('admin navigation', () => {
  it('shows admin links for an admin', async () => {
    mockViewport(true)
    server.use(meHandler('admin'))
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    await user.click(await screen.findByRole('button', { name: /anna/ }))

    expect(
      await screen.findByRole('menuitem', { name: 'Użytkownicy' }),
    ).toHaveAttribute('href', '/admin/users')
    expect(
      screen.getByRole('menuitem', { name: 'Historia importów' }),
    ).toHaveAttribute('href', '/admin/ingest-runs')
    expect(
      screen.getByRole('menuitem', { name: 'Workery' }),
    ).toHaveAttribute('href', '/admin/workers')
    expect(
      screen.getByRole('menuitem', { name: 'Jakość BTS' }),
    ).toHaveAttribute('href', '/admin/bts/quality')
  })

  it('hides admin links for a normal user', async () => {
    mockViewport(true)
    server.use(meHandler('user'))
    const user = userEvent.setup()

    renderWithProviders(<App />, { route: '/map' })

    await user.click(await screen.findByRole('button', { name: /anna/ }))
    await screen.findByRole('menuitem', { name: 'Zmień hasło' })

    expect(screen.getByText('Użytkownik')).toBeInTheDocument()
    expect(
      screen.queryByRole('menuitem', { name: 'Użytkownicy' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('menuitem', { name: 'Historia importów' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('menuitem', { name: 'Workery' }),
    ).not.toBeInTheDocument()
  })
})
