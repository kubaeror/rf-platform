import { act, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { describe, expect, it, vi } from 'vitest'

import { ADMIN_USER, REGULAR_USER } from '@/components/layout/__tests__/test-utils'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'

import {
  APP_CONFIG_QUERY_KEY,
  APP_CONFIG_REFETCH_INTERVAL_MS,
  DEFAULT_APP_CONFIG,
  useAppConfig,
} from './useAppConfig'
import { ConfigProvider } from './ConfigProvider'

function Probe() {
  const { config, isLoading, isError, refetch } = useAppConfig()
  return (
    <div>
      <output data-testid="config-loading">{String(isLoading)}</output>
      <output data-testid="config-error">{String(isError)}</output>
      <output data-testid="config-maintenance">
        {String(config.maintenance_mode)}
      </output>
      <output data-testid="config-readonly">
        {String(config.read_only_mode)}
      </output>
      <output data-testid="config-experimental">
        {String(config.features.experimental_map_layers)}
      </output>
      <output data-testid="config-version">{config.version ?? 'null'}</output>
      <button
        type="button"
        onClick={() => {
          void refetch()
        }}
      >
        Odśwież konfigurację
      </button>
    </div>
  )
}

const SERVER_CONFIG = {
  maintenance_mode: false,
  read_only_mode: true,
  features: { experimental_map_layers: true },
  version: '0.1.0',
}

function renderProvider() {
  return renderWithProviders(
    <ConfigProvider>
      <Probe />
    </ConfigProvider>,
  )
}

describe('ConfigProvider', () => {
  it('renders children immediately with fail-open defaults, then applies server config', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/config', async () => {
        await pending
        return HttpResponse.json(SERVER_CONFIG)
      }),
    )

    renderProvider()

    expect(screen.getByTestId('config-maintenance')).toHaveTextContent('false')
    expect(screen.getByTestId('config-readonly')).toHaveTextContent('false')
    expect(screen.getByTestId('config-experimental')).toHaveTextContent('false')
    expect(screen.getByTestId('config-version')).toHaveTextContent('null')

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(screen.getByTestId('config-loading')).toHaveTextContent('false')
      expect(screen.getByTestId('config-readonly')).toHaveTextContent('true')
      expect(screen.getByTestId('config-experimental')).toHaveTextContent(
        'true',
      )
      expect(screen.getByTestId('config-version')).toHaveTextContent('0.1.0')
      expect(screen.getByTestId('config-error')).toHaveTextContent('false')
    })
  })

  it('keeps fail-open defaults on error and exposes refetch recovery', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/config', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw config failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(SERVER_CONFIG)
      }),
    )

    renderProvider()

    await waitFor(() => {
      expect(screen.getByTestId('config-error')).toHaveTextContent('true')
    })
    expect(screen.getByTestId('config-maintenance')).toHaveTextContent('false')
    expect(screen.getByTestId('config-readonly')).toHaveTextContent('false')
    expect(screen.getByTestId('config-version')).toHaveTextContent('null')

    await userEvent.setup().click(
      screen.getByRole('button', { name: 'Odśwież konfigurację' }),
    )
    await waitFor(() => {
      expect(screen.getByTestId('config-error')).toHaveTextContent('false')
      expect(screen.getByTestId('config-readonly')).toHaveTextContent('true')
      expect(screen.getByTestId('config-version')).toHaveTextContent('0.1.0')
    })
    expect(calls).toBe(2)
  })

  it('uses the documented 30 second refetch interval and documented defaults', () => {
    expect(APP_CONFIG_QUERY_KEY).toEqual(['config'])
    expect(APP_CONFIG_REFETCH_INTERVAL_MS).toBe(30_000)
    expect(DEFAULT_APP_CONFIG).toEqual({
      maintenance_mode: false,
      read_only_mode: false,
      features: { experimental_map_layers: false },
      version: null,
    })
  })

  it('shows the maintenance screen on /login for unauthenticated visitors via public config', async () => {
    server.use(
      http.get('/api/v1/config', () =>
        HttpResponse.json({
          ...SERVER_CONFIG,
          maintenance_mode: true,
          read_only_mode: false,
        }),
      ),
    )

    renderApp({ route: '/login', user: null })

    expect(await screen.findByTestId('maintenance-screen')).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 1,
        name: 'Trwają prace konserwacyjne…',
      }),
    ).toBeVisible()
    expect(
      screen.getByRole('button', { name: 'Odśwież' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: 'Wyloguj się' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('login-page')).not.toBeInTheDocument()
  })

  it('lets an admin bypass maintenance and shows the yellow banner with flags link', async () => {
    server.use(
      http.get('/api/v1/config', () =>
        HttpResponse.json({ ...SERVER_CONFIG, maintenance_mode: true }),
      ),
    )

    renderApp({ route: '/changelog', user: ADMIN_USER })

    expect(await screen.findByTestId('maintenance-banner')).toBeInTheDocument()
    expect(screen.getByTestId('maintenance-banner')).toHaveTextContent(
      'Tryb konserwacji włączony',
    )
    expect(
      screen
        .getByTestId('maintenance-banner')
        .querySelector('a'),
    ).toHaveAttribute('href', '/admin/flags')
    expect(screen.queryByTestId('maintenance-screen')).not.toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Co nowego' }),
    ).toBeVisible()
  })

  it('shows the maintenance screen to a logged-in regular user with logout, and recovers after refresh', async () => {
    let maintenance = true
    server.use(
      http.get('/api/v1/config', () =>
        HttpResponse.json({
          ...SERVER_CONFIG,
          maintenance_mode: maintenance,
          read_only_mode: false,
        }),
      ),
    )

    renderApp({ route: '/changelog', user: REGULAR_USER })

    expect(await screen.findByTestId('maintenance-screen')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Wyloguj się' }),
    ).toBeVisible()
    expect(
      screen.queryByRole('heading', { level: 1, name: 'Co nowego' }),
    ).not.toBeInTheDocument()

    maintenance = false
    await userEvent.setup().click(screen.getByRole('button', { name: 'Odśwież' }))

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Co nowego' }),
    ).toBeVisible()
    expect(screen.queryByTestId('maintenance-screen')).not.toBeInTheDocument()
  })

  it('shows the read-only banner for regular users and admins in the shell', async () => {
    server.use(
      http.get('/api/v1/config', () =>
        HttpResponse.json({ ...SERVER_CONFIG, read_only_mode: true }),
      ),
    )

    const regular = renderApp({ route: '/changelog', user: REGULAR_USER })
    const userBanner = await screen.findByTestId('read-only-banner')
    expect(userBanner).toHaveTextContent(
      'Tryb tylko do odczytu — zmiany są chwilowo wyłączone',
    )
    expect(userBanner.querySelector('a')).toBeNull()
    regular.unmount()

    vi.restoreAllMocks()
    renderApp({ route: '/changelog', user: ADMIN_USER })
    const adminBanner = await screen.findByTestId('read-only-banner')
    await waitFor(() => {
      expect(adminBanner).toHaveTextContent('Tryb tylko do odczytu włączony')
    })
    expect(adminBanner.querySelector('a')).toHaveAttribute(
      'href',
      '/admin/flags',
    )
  })
})
