import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { describe, expect, it, vi } from 'vitest'

import { ADMIN_USER, REGULAR_USER } from '@/components/layout/__tests__/test-utils'
import { ConfigTestProvider } from '@/test/config'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { MaintenanceScreen } from './MaintenanceScreen'
import { MaintenanceBanner, ReadOnlyBanner } from './ReadOnlyBanner'

describe('MaintenanceScreen', () => {
  it('has one Polish h1, refresh action, and no logout for unauthenticated visitors', async () => {
    server.use(
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'authentication required' } },
          { status: 401 },
        ),
      ),
    )
    const onRefetch = vi.fn()
    renderWithProviders(
      <ConfigTestProvider
        maintenanceMode
        onRefetch={onRefetch}
      >
        <MaintenanceScreen />
      </ConfigTestProvider>,
    )

    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Trwają prace konserwacyjne…',
      }),
    ).toBeVisible()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      screen.queryByRole('button', { name: 'Wyloguj się' }),
    ).not.toBeInTheDocument()

    await userEvent.setup().click(screen.getByRole('button', { name: 'Odśwież' }))
    expect(onRefetch).toHaveBeenCalledTimes(1)
  })

  it('offers logout for a signed-in user and clears the session', async () => {
    server.use(
      http.get('/api/v1/auth/me', () => HttpResponse.json({ user: REGULAR_USER })),
    )
    const logout = vi.fn(
      () => new HttpResponse(null, { status: 204 }),
    )
    server.use(http.post('/api/v1/auth/logout', logout))

    renderWithProviders(
      <ConfigTestProvider maintenanceMode>
        <MaintenanceScreen />
      </ConfigTestProvider>,
    )

    const logoutButton = await screen.findByRole('button', {
      name: 'Wyloguj się',
    })
    await userEvent.setup().click(logoutButton)

    await waitFor(() => {
      expect(logout).toHaveBeenCalledTimes(1)
    })
    await waitFor(() => {
      expect(
        screen.queryByRole('button', { name: 'Wyloguj się' }),
      ).not.toBeInTheDocument()
    })
  })
})

describe('admin maintenance banner', () => {
  it('renders only for admins when maintenance mode is on', async () => {
    server.use(
      http.get('/api/v1/auth/me', () => HttpResponse.json({ user: ADMIN_USER })),
    )
    const { unmount } = renderWithProviders(
      <ConfigTestProvider maintenanceMode>
        <MaintenanceBanner />
      </ConfigTestProvider>,
    )

    expect(await screen.findByTestId('maintenance-banner')).toHaveTextContent(
      'Tryb konserwacji włączony',
    )
    expect(
      screen.getByRole('link', { name: 'Flagi systemu' }),
    ).toHaveAttribute('href', '/admin/flags')
    unmount()

    renderWithProviders(
      <ConfigTestProvider>
        <MaintenanceBanner />
      </ConfigTestProvider>,
    )
    expect(screen.queryByTestId('maintenance-banner')).not.toBeInTheDocument()
  })
})

describe('ReadOnlyBanner', () => {
  it('shows the Polish read-only message without an admin link for users', async () => {
    server.use(
      http.get('/api/v1/auth/me', () => HttpResponse.json({ user: REGULAR_USER })),
    )
    renderWithProviders(
      <ConfigTestProvider readOnlyMode>
        <ReadOnlyBanner />
      </ConfigTestProvider>,
    )

    const banner = await screen.findByTestId('read-only-banner')
    expect(banner).toHaveTextContent(
      'Tryb tylko do odczytu — zmiany są chwilowo wyłączone',
    )
    expect(screen.queryByRole('link', { name: 'Flagi systemu' })).toBeNull()
  })

  it('shows the admin read-only banner with the flags link', async () => {
    server.use(
      http.get('/api/v1/auth/me', () => HttpResponse.json({ user: ADMIN_USER })),
    )
    renderWithProviders(
      <ConfigTestProvider readOnlyMode>
        <ReadOnlyBanner />
      </ConfigTestProvider>,
    )

    const banner = await screen.findByTestId('read-only-banner')
    await waitFor(() => {
      expect(banner).toHaveTextContent('Tryb tylko do odczytu włączony')
    })
    expect(
      screen.getByRole('link', { name: 'Flagi systemu' }),
    ).toHaveAttribute('href', '/admin/flags')
  })

  it('renders nothing when read-only mode is off', async () => {
    renderWithProviders(
      <ConfigTestProvider>
        <ReadOnlyBanner />
      </ConfigTestProvider>,
    )
    expect(screen.queryByTestId('read-only-banner')).not.toBeInTheDocument()
  })
})
