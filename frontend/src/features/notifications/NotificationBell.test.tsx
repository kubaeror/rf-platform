import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { http, HttpResponse } from 'msw'
import { MemoryRouter, useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  AuthContext,
  type AuthContextValue,
} from '@/features/auth/AuthProvider'
import { useAlertStream } from '@/features/events/useAlertStream'
import { FakeEventSource } from '@/test/fakeEventSource'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { AuthUser } from '@/types/api'

import { NotificationBell } from './NotificationBell'

const toastMock = vi.hoisted(() => ({
  info: vi.fn(),
  success: vi.fn(),
  error: vi.fn(),
}))

vi.mock('sonner', () => ({ toast: toastMock }))

const USER: AuthUser = { id: 'user-1', username: 'anna', role: 'user' }

function LocationDisplay() {
  const location = useLocation()
  return (
    <span data-testid="location">{`${location.pathname}${location.search}`}</span>
  )
}

function unreadHandler(count: number) {
  return http.get('/api/v1/notifications/unread-count', () =>
    HttpResponse.json({ unread: count }),
  )
}

function makeAuthValue(user: AuthUser | null): AuthContextValue {
  return {
    user,
    isLoading: false,
    isError: false,
    isFetching: false,
    refetch: async () => {},
    login: async () => {},
    logout: async () => {},
    sessionEnded: false,
  }
}

beforeEach(() => {
  FakeEventSource.reset()
  vi.clearAllMocks()
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
  vi.restoreAllMocks()
})

describe('NotificationBell', () => {
  it('shows the unread count in the accessible label and badge, and opens /notifications', async () => {
    server.use(unreadHandler(7))
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <NotificationBell />
        <LocationDisplay />
      </>,
      { route: '/bts' },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Powiadomienia: 7 (7 nieprzeczytanych)',
    })
    const badge = screen.getByTestId('notification-badge')
    expect(badge).toHaveAttribute('data-count', '7')
    expect(badge).toHaveTextContent('7')
    expect(badge.textContent).toBe('7')

    await user.click(trigger)
    expect(await screen.findByTestId('location')).toHaveTextContent(
      '/notifications',
    )
  })

  it('caps the badge at 99+ while keeping the full count in the aria label', async () => {
    server.use(unreadHandler(150))

    renderWithProviders(<NotificationBell />, { route: '/bts' })

    const trigger = await screen.findByRole('button', {
      name: 'Powiadomienia: 99+ (150 nieprzeczytanych)',
    })
    expect(trigger).toBeInTheDocument()
    const badge = screen.getByTestId('notification-badge')
    expect(badge).toHaveAttribute('data-count', '99+')
    expect(badge).toHaveTextContent('99+')
    expect(badge.textContent).toBe('99+')
  })

  it('hides the badge at zero and still exposes a Polish label and navigation', async () => {
    server.use(unreadHandler(0))
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <NotificationBell />
        <LocationDisplay />
      </>,
      { route: '/map' },
    )

    const trigger = await screen.findByRole('button', {
      name: 'Powiadomienia: 0 (0 nieprzeczytanych)',
    })
    expect(screen.queryByTestId('notification-badge')).not.toBeInTheDocument()

    await user.click(trigger)
    expect(await screen.findByTestId('location')).toHaveTextContent(
      '/notifications',
    )
  })

  it('refreshes the unread count through the notifications prefix invalidation after an SSE alert', async () => {
    let unread = 2
    server.use(
      http.get('/api/v1/notifications/unread-count', () =>
        HttpResponse.json({ unread }),
      ),
    )
    vi.stubGlobal('EventSource', FakeEventSource)
    vi.stubEnv('VITE_FIXTURE_MODE', '')

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })

    function StreamAndBell() {
      useAlertStream()
      return (
        <>
          <NotificationBell />
          <LocationDisplay />
        </>
      )
    }

    render(
      <QueryClientProvider client={queryClient}>
        <AuthContext.Provider value={makeAuthValue(USER)}>
          <MemoryRouter initialEntries={['/bts']}>
            <StreamAndBell />
          </MemoryRouter>
        </AuthContext.Provider>
      </QueryClientProvider>,
    )

    expect(
      await screen.findByRole('button', {
        name: 'Powiadomienia: 2 (2 nieprzeczytanych)',
      }),
    ).toBeInTheDocument()
    expect(FakeEventSource.instances).toHaveLength(1)
    const source = FakeEventSource.instances[0]

    unread = 3
    await act(async () => {
      source.emitAlert({
        id: 'alert-1',
        watchdog_id: 'watchdog-1',
        event_type: 'STATION_NEW',
        entity_type: 'STATION',
        entity_id: 'station-1',
        status: 'PENDING',
        title: 'Nowa stacja: SP1ABC',
        created_at: '2026-12-18T01:02:03Z',
      })
    })

    await waitFor(() => {
      expect(
        screen.getByRole('button', {
          name: 'Powiadomienia: 3 (3 nieprzeczytanych)',
        }),
      ).toBeInTheDocument()
    })
    const badge = screen.getByTestId('notification-badge')
    expect(badge).toHaveAttribute('data-count', '3')
    expect(badge.textContent).toBe('3')
    expect(toastMock.info).toHaveBeenCalledTimes(1)
  })
})
