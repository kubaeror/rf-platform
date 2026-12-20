import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { ConfigProvider } from '@/features/config/ConfigProvider'
import { useAppConfig } from '@/features/config/useAppConfig'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { FeatureFlagRow, PublicConfigResponse } from '@/types/api'

import { FlagsPage } from './FlagsPage'
import { FLAGS_QUERY_KEY } from './useFlags'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
  },
}))

const DESCRIPTIONS: Record<string, string> = {
  experimental_map_layers:
    'Pokazuj eksperymentalne warstwy mapy (BTS klastry/heatmapa, siatka Maidenhead, offline pack).',
  maintenance_mode:
    'Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503 (admini mają dostęp).',
  read_only_mode:
    'Tryb tylko do odczytu: mutacje zwykłych użytkowników zwracają 503 (admini mogą zapisywać).',
}

function makeFlag(
  key: keyof typeof DESCRIPTIONS,
  overrides: Partial<FeatureFlagRow> = {},
): FeatureFlagRow {
  return {
    key,
    enabled: false,
    description: DESCRIPTIONS[key] ?? '',
    updated_by_username: null,
    updated_at: '2026-12-14T12:00:00Z',
    ...overrides,
  }
}

function makeFlags(overrides: Partial<Record<keyof typeof DESCRIPTIONS, Partial<FeatureFlagRow>>> = {}) {
  return [
    makeFlag('experimental_map_layers', overrides.experimental_map_layers),
    makeFlag('maintenance_mode', overrides.maintenance_mode),
    makeFlag('read_only_mode', overrides.read_only_mode),
  ]
}

interface FlagsFixture {
  patches: Array<{ key: string; body: Record<string, unknown> }>
  flags: () => FeatureFlagRow[]
  config: () => PublicConfigResponse
}

function flagsFixture(
  initial: Partial<Record<keyof typeof DESCRIPTIONS, Partial<FeatureFlagRow>>> = {},
  options: { failFirstGet?: boolean; failPatch?: boolean; empty?: boolean } = {},
): FlagsFixture {
  let flags = options.empty ? [] : makeFlags(initial)
  let gets = 0
  const patches: Array<{ key: string; body: Record<string, unknown> }> = []

  const config = (): PublicConfigResponse => ({
    maintenance_mode:
      flags.find((flag) => flag.key === 'maintenance_mode')?.enabled ?? false,
    read_only_mode:
      flags.find((flag) => flag.key === 'read_only_mode')?.enabled ?? false,
    features: {
      experimental_map_layers:
        flags.find((flag) => flag.key === 'experimental_map_layers')?.enabled ??
        false,
    },
    version: '0.1.0',
  })

  server.use(
    http.get('/api/v1/admin/flags', () => {
      gets += 1
      if (options.failFirstGet && gets === 1) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw flags failure' } },
          { status: 500 },
        )
      }
      return HttpResponse.json({ flags })
    }),
    http.patch('/api/v1/admin/flags/:key', async ({ params, request }) => {
      const key = String(params.key)
      const body = (await request.json()) as Record<string, unknown>
      patches.push({ key, body })
      if (options.failPatch) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw patch failure' } },
          { status: 500 },
        )
      }
      const flag = flags.find((entry) => entry.key === key)
      if (!flag) {
        return HttpResponse.json(
          {
            error: {
              code: 'feature_flag_not_found',
              message: 'unknown feature flag',
            },
          },
          { status: 404 },
        )
      }
      const updated = {
        ...flag,
        enabled: body.enabled === true,
        updated_by_username: 'anna',
        updated_at: '2026-12-14T12:30:00Z',
      }
      flags = flags.map((entry) => (entry.key === key ? updated : entry))
      return HttpResponse.json(updated)
    }),
    http.get('/api/v1/config', () => HttpResponse.json(config())),
  )

  return { patches, flags: () => flags, config }
}

function renderFlags() {
  return renderWithProviders(<FlagsPage />, { route: '/admin/flags' })
}

function ConfigProbe() {
  const { config } = useAppConfig()
  return (
    <output data-testid="config-probe">
      maintenance={String(config.maintenance_mode)};experimental=
      {String(config.features.experimental_map_layers)}
    </output>
  )
}

beforeEach(() => {
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
})

describe('FlagsPage', () => {
  it('lists flags with descriptions, switches, metadata, audit link, and heading hierarchy', async () => {
    const fixture = flagsFixture({
      maintenance_mode: { updated_by_username: 'anna' },
    })
    const { container } = renderFlags()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Flagi systemu' }),
    ).toBeVisible()
    expect(screen.getByTestId('page-header')).toBeVisible()
    await screen.findByTestId('flag-row-experimental_map_layers')
    expect(
      screen.getByTestId('flags-audit-link'),
    ).toHaveAttribute('href', '/admin/audit')
    expect(screen.getByTestId('flags-audit-link')).toHaveTextContent(
      'Dziennik audytu',
    )

    for (const [key, label] of [
      ['experimental_map_layers', 'Eksperymentalne warstwy mapy'],
      ['maintenance_mode', 'Tryb konserwacji'],
      ['read_only_mode', 'Tryb tylko do odczytu'],
    ] as const) {
      const row = screen.getByTestId(`flag-row-${key}`)
      expect(row).toHaveTextContent(DESCRIPTIONS[key]!)
      const checkbox = screen.getByRole('checkbox', { name: label })
      expect(checkbox).not.toBeChecked()
      expect(checkbox).toHaveAttribute('id', `flag-toggle-${key}`)
      expect(screen.getByTestId(`flag-status-${key}`)).toHaveTextContent(
        'Wyłączona',
      )
    }
    expect(screen.getByTestId('flag-updated-maintenance_mode')).toHaveTextContent(
      /anna/,
    )
    expect(
      screen.getByTestId('flag-updated-experimental_map_layers'),
    ).toHaveTextContent('—')
    expect(fixture.patches).toEqual([])
    expect(container.querySelectorAll('h1')).toHaveLength(1)
  })

  it('toggles a non-dangerous flag immediately and updates the row and toast', async () => {
    const fixture = flagsFixture()
    renderFlags()
    const user = userEvent.setup()

    const toggle = await screen.findByRole('checkbox', {
      name: 'Eksperymentalne warstwy mapy',
    })
    await user.click(toggle)

    await waitFor(() => {
      expect(toggle).toBeChecked()
    })
    expect(fixture.patches).toEqual([
      { key: 'experimental_map_layers', body: { enabled: true } },
    ])
    expect(screen.getByTestId('flag-status-experimental_map_layers')).toHaveTextContent(
      'Włączona',
    )
    expect(
      screen.getByTestId('flag-updated-experimental_map_layers'),
    ).toHaveTextContent(/anna/)
    expect(toast.success).toHaveBeenCalledWith(
      'Zapisano flagę „Eksperymentalne warstwy mapy”.',
    )

    await user.click(toggle)
    await waitFor(() => {
      expect(toggle).not.toBeChecked()
    })
    expect(fixture.patches[1]).toEqual({
      key: 'experimental_map_layers',
      body: { enabled: false },
    })
  })

  it('requires confirmation before enabling maintenance mode and supports cancel', async () => {
    const fixture = flagsFixture()
    renderFlags()
    const user = userEvent.setup()

    const toggle = await screen.findByRole('checkbox', {
      name: 'Tryb konserwacji',
    })
    await user.click(toggle)

    const dialog = await screen.findByRole('alertdialog', {
      name: 'Włączyć tryb konserwacji?',
    })
    expect(dialog).toHaveTextContent(
      'Użytkownicy stracą dostęp do aplikacji i API',
    )
    expect(dialog).toHaveTextContent('Administratorzy nadal mają pełny dostęp.')
    expect(toggle).not.toBeChecked()
    expect(fixture.patches).toEqual([])

    await user.click(screen.getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(
        screen.queryByRole('alertdialog', { name: 'Włączyć tryb konserwacji?' }),
      ).not.toBeInTheDocument()
    })
    expect(toggle).not.toBeChecked()
    expect(fixture.patches).toEqual([])

    await user.click(toggle)
    await screen.findByRole('alertdialog', {
      name: 'Włączyć tryb konserwacji?',
    })
    await user.click(
      screen.getByRole('button', { name: 'Włącz tryb konserwacji' }),
    )
    await waitFor(() => {
      expect(toggle).toBeChecked()
    })
    expect(fixture.patches).toEqual([
      { key: 'maintenance_mode', body: { enabled: true } },
    ])
    expect(toast.success).toHaveBeenCalledWith(
      'Zapisano flagę „Tryb konserwacji”.',
    )
  })

  it('confirms read-only mode with access wording, and disables it without confirmation', async () => {
    const fixture = flagsFixture({ read_only_mode: { enabled: true } })
    renderFlags()
    const user = userEvent.setup()

    const toggle = await screen.findByRole('checkbox', {
      name: 'Tryb tylko do odczytu',
    })
    expect(toggle).toBeChecked()

    await user.click(toggle)
    await waitFor(() => {
      expect(toggle).not.toBeChecked()
    })
    expect(
      screen.queryByRole('alertdialog'),
    ).not.toBeInTheDocument()
    expect(fixture.patches).toEqual([
      { key: 'read_only_mode', body: { enabled: false } },
    ])

    await user.click(toggle)
    const dialog = await screen.findByRole('alertdialog', {
      name: 'Włączyć tryb tylko do odczytu?',
    })
    expect(dialog).toHaveTextContent(
      'Użytkownicy stracą dostęp do zapisywania zmian',
    )
    await user.click(
      screen.getByRole('button', { name: 'Włącz tryb tylko do odczytu' }),
    )
    await waitFor(() => {
      expect(toggle).toBeChecked()
    })
    expect(fixture.patches[1]).toEqual({
      key: 'read_only_mode',
      body: { enabled: true },
    })
  })

  it('shows a Polish toast and keeps the old state when PATCH fails', async () => {
    const fixture = flagsFixture(
      {},
      { failPatch: true },
    )
    renderFlags()
    const user = userEvent.setup()

    const toggle = await screen.findByRole('checkbox', {
      name: 'Eksperymentalne warstwy mapy',
    })
    await user.click(toggle)

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('raw patch failure'),
    )
    expect(toggle).not.toBeChecked()
    expect(fixture.patches).toHaveLength(1)
  })

  it('shows loading and error/retry states, recovering on retry', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    let first = true
    server.use(
      http.get('/api/v1/admin/flags', async () => {
        if (first) {
          first = false
          await pending
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw initial failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ flags: makeFlags() })
      }),
    )
    renderFlags()

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    release()

    expect(
      await screen.findByText(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('raw initial failure'),
    ).not.toBeInTheDocument()

    await userEvent.setup().click(
      screen.getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByRole('checkbox', { name: 'Tryb konserwacji' }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('checkbox')).toHaveLength(3)
  })

  it('shows an empty state when the flags list is empty', async () => {
    flagsFixture({}, { empty: true })
    renderFlags()

    expect(
      await screen.findByText('Brak flag systemu'),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('checkbox'),
    ).not.toBeInTheDocument()
  })

  it('invalidates and refreshes the public config cache after a PATCH', async () => {
    const fixture = flagsFixture()
    renderWithProviders(
      <ConfigProvider>
        <ConfigProbe />
        <FlagsPage />
      </ConfigProvider>,
      { route: '/admin/flags' },
    )

    await waitFor(() => {
      expect(screen.getByTestId('config-probe')).toHaveTextContent(
        'maintenance=false;experimental=false',
      )
    })

    await userEvent
      .setup()
      .click(
        await screen.findByRole('checkbox', {
          name: 'Eksperymentalne warstwy mapy',
        }),
      )

    await waitFor(() => {
      expect(screen.getByTestId('config-probe')).toHaveTextContent(
        'maintenance=false;experimental=true',
      )
    })
    expect(fixture.config().features.experimental_map_layers).toBe(true)
    expect(toast.success).toHaveBeenCalled()
  })
})

describe('FlagsPage query integration', () => {
  it('uses the admin flags query key', () => {
    expect(FLAGS_QUERY_KEY).toEqual(['admin', 'flags'])
  })
})
