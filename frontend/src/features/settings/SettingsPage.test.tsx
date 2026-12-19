import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { AlertStreamBridge } from '@/features/events/AlertStreamBridge'
import { resetAlertAudioForTests } from '@/features/events/useAlertStream'
import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { FakeEventSource } from '@/test/fakeEventSource'
import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  AlertStreamEvent,
  SavedMapView,
  UserPreferences,
} from '@/types/api'

import { SettingsPage } from './SettingsPage'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
    info: vi.fn(),
  },
}))

const DEFAULTS: UserPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: '2026-12-14T12:00:00Z',
}

function makePreferences(
  overrides: Partial<UserPreferences> = {},
): UserPreferences {
  return { ...DEFAULTS, ...overrides }
}

interface PreferencesFixture {
  patches: Array<Record<string, unknown>>
  handlers: ReturnType<typeof http.get>[]
  current: () => UserPreferences
}

function preferencesFixture(
  initial: Partial<UserPreferences> = {},
  options: { failFirstGet?: boolean; failPatch?: boolean } = {},
): PreferencesFixture {
  let state = makePreferences(initial)
  let gets = 0
  const patches: Array<Record<string, unknown>> = []

  const handlers = [
    http.get('/api/v1/me/preferences', () => {
      gets += 1
      if (options.failFirstGet && gets === 1) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw preferences failure' } },
          { status: 500 },
        )
      }
      return HttpResponse.json(state)
    }),
    http.patch('/api/v1/me/preferences', async ({ request }) => {
      const body = (await request.json()) as Record<string, unknown>
      if (options.failPatch) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw patch failure' } },
          { status: 500 },
        )
      }
      patches.push(body)
      state = {
        ...state,
        ...body,
        updated_at: '2026-12-14T12:30:00Z',
      } as UserPreferences
      return HttpResponse.json(state)
    }),
  ]

  return { patches, handlers, current: () => state }
}

function savedViewsHandler(views: SavedMapView[]) {
  return http.get('/api/v1/me/map-views', () =>
    HttpResponse.json({ items: views }),
  )
}

function makeView(overrides: Partial<SavedMapView> = {}): SavedMapView {
  return {
    id: 'view-1',
    name: 'Domowy',
    query: 'as_of=2026-09-30&layers=stations',
    created_at: '2026-12-14T10:00:00Z',
    updated_at: '2026-12-14T10:00:00Z',
    ...overrides,
  }
}

function renderSettings() {
  return renderWithProviders(
    <PreferencesProvider>
      <SettingsPage />
    </PreferencesProvider>,
    { route: '/settings' },
  )
}

function renderSettingsWithAlertStream() {
  return renderWithProviders(
    <>
      <AlertStreamBridge />
      <PreferencesProvider>
        <SettingsPage />
      </PreferencesProvider>
    </>,
    { route: '/settings' },
  )
}

function makeAlertEvent(
  overrides: Partial<AlertStreamEvent> = {},
): AlertStreamEvent {
  return {
    id: 'alert-1',
    watchdog_id: 'watchdog-1',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    status: 'PENDING',
    title: 'Nowa stacja: SP1ABC',
    created_at: '2026-12-18T01:02:03Z',
    ...overrides,
  }
}

function installMockAudioContext() {
  const created: MockAudioContext[] = []

  class MockAudioContext {
    state: 'suspended' | 'running' | 'closed'
    currentTime = 0.25
    destination = {}
    oscillator = {
      type: 'sine',
      frequency: { value: 0 },
      connect: vi.fn(),
      start: vi.fn(),
      stop: vi.fn(),
    }
    gainNode = {
      gain: {
        setValueAtTime: vi.fn(),
        exponentialRampToValueAtTime: vi.fn(),
      },
      connect: vi.fn(),
    }
    resume = vi.fn(() => {
      this.state = 'running'
      return Promise.resolve()
    })
    close = vi.fn(() => {
      this.state = 'closed'
      return Promise.resolve()
    })
    createOscillator = vi.fn(() => this.oscillator)
    createGain = vi.fn(() => this.gainNode)

    constructor() {
      this.state = 'suspended'
      created.push(this)
    }
  }

  vi.stubGlobal('AudioContext', MockAudioContext)
  return { created }
}

function captureDownloads(): HTMLAnchorElement[] {
  const anchors: HTMLAnchorElement[] = []
  const original = document.createElement.bind(document)
  vi.spyOn(document, 'createElement').mockImplementation(
    ((tagName: string, options?: ElementCreationOptions) => {
      const element = original(tagName, options)
      if (tagName === 'a') {
        anchors.push(element as HTMLAnchorElement)
      }
      return element
    }) as typeof document.createElement,
  )
  return anchors
}

async function waitForSettingsReady() {
  await waitFor(() => {
    expect(
      screen.getByRole('button', { name: 'Eksportuj ustawienia' }),
    ).toBeEnabled()
  })
}

async function chooseOption(
  user: ReturnType<typeof userEvent.setup>,
  label: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: label }))
  await user.click(await screen.findByRole('option', { name: option }))
  await waitFor(() => {
    expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
  })
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  resetAlertAudioForTests()
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:settings-export'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
})

afterEach(() => {
  resetAlertAudioForTests()
  document.title = 'RF Platform'
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  vi.unstubAllEnvs()
})

describe('SettingsPage', () => {
  it('renders as the lazy /settings route with title, five sections, links and heading hierarchy', async () => {
    preferencesFixture(undefined)
    const { router } = renderApp({ route: '/settings' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Ustawienia' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(document.title).toBe('Ustawienia — RF Platform')
    })
    expect(router.state.location.pathname).toBe('/settings')
    expectHeadingHierarchy()

    for (const heading of [
      'Mapa',
      'Jednostki i format',
      'Powiadomienia',
      'Dane lokalne',
      'Kopia ustawień',
    ]) {
      expect(
        screen.getByRole('heading', { level: 2, name: heading }),
      ).toBeInTheDocument()
    }

    expect(
      screen.getByRole('link', { name: 'Ustaw z bieżącego widoku' }),
    ).toHaveAttribute('href', '/map')
    expect(
      screen.getByRole('link', { name: /przejdź do powiadomień/i }),
    ).toHaveAttribute('href', '/notifications')
    expect(
      screen.getByRole('link', { name: /dane lokalne.*rodo/i }),
    ).toHaveAttribute('href', '/about?sekcja=rodo')
    expect(screen.getByText('Brak — otwiera mapę domyślną')).toBeInTheDocument()
  })

  it('describes the current default map view and clears it through PATCH', async () => {
    const fixture = preferencesFixture({
      default_map_query:
        'as_of=2026-09-30&layers=stations&lat=52.2&lon=21&z=10',
    })
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    await waitFor(() => {
      expect(screen.getByTestId('settings-default-map-query')).toHaveTextContent(
        'as_of=2026-09-30&layers=stations&lat=52.2&lon=21&z=10',
      )
    })
    expect(screen.getByTestId('settings-default-map-description')).toHaveTextContent(
      /30\.09\.2026/,
    )
    expect(screen.getByTestId('settings-default-map-description')).toHaveTextContent(
      /Warstwy: 1/,
    )

    const clear = screen.getByRole('button', { name: 'Wyczyść' })
    expect(clear).toBeEnabled()
    await user.click(clear)

    await waitFor(() => {
      expect(fixture.patches).toEqual([{ default_map_query: null }])
    })
    expect(
      await screen.findByText('Brak — otwiera mapę domyślną'),
    ).toBeInTheDocument()
    expect(clear).toBeDisabled()
    expect(toast.success).toHaveBeenCalledWith(
      'Wyczyszczono domyślny widok mapy.',
    )
  })

  it('sets a saved map view as default (null for an empty view) and reports errors', async () => {
    const fixture = preferencesFixture()
    server.use(
      ...fixture.handlers,
      savedViewsHandler([
        makeView(),
        makeView({ id: 'view-2', name: 'Pusty', query: '' }),
      ]),
    )
    const user = userEvent.setup()

    renderSettings()

    const setDefault = await screen.findByRole('button', {
      name: 'Ustaw jako domyślny widok: Domowy',
    })
    expect(
      screen.getByRole('button', {
        name: 'Ustaw jako domyślny widok: Pusty',
      }),
    ).toBeInTheDocument()
    await waitForSettingsReady()
    await user.click(setDefault)

    await waitFor(() => {
      expect(fixture.patches).toEqual([
        { default_map_query: 'as_of=2026-09-30&layers=stations' },
      ])
    })
    expect(
      screen.getByTestId('settings-default-map-query'),
    ).toHaveTextContent('as_of=2026-09-30&layers=stations')
    expect(toast.success).toHaveBeenCalledWith(
      'Ustawiono domyślny widok mapy.',
    )

    await user.click(
      screen.getByRole('button', {
        name: 'Ustaw jako domyślny widok: Pusty',
      }),
    )
    await waitFor(() => {
      expect(fixture.patches).toEqual([
        { default_map_query: 'as_of=2026-09-30&layers=stations' },
        { default_map_query: null },
      ])
    })
    expect(
      await screen.findByText('Brak — otwiera mapę domyślną'),
    ).toBeInTheDocument()
  })

  it('shows saved views loading/error states with retry', async () => {
    let calls = 0
    server.use(
      preferencesFixture().handlers[0]!,
      http.get('/api/v1/me/map-views', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw views failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ items: [makeView()] })
      }),
    )
    const user = userEvent.setup()

    renderSettings()

    expect(
      await screen.findByText('Nie udało się pobrać zapisanych widoków.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('raw views failure')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(
      await screen.findByRole('button', {
        name: 'Ustaw jako domyślny widok: Domowy',
      }),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('updates frequency and distance units through PATCH and updates the examples preview', async () => {
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    const preview = await screen.findByTestId('settings-units-preview')
    expect(preview).toHaveTextContent('145,850 MHz')
    expect(preview).toHaveTextContent('10,0 km')
    await waitForSettingsReady()

    await chooseOption(
      user,
      'Jednostka częstotliwości',
      'GHz',
    )
    await waitFor(() => {
      expect(fixture.patches).toEqual([{ frequency_unit: 'ghz' }])
      expect(preview).toHaveTextContent('2,4 GHz')
    })

    await chooseOption(user, 'Jednostka odległości', 'mi')
    await waitFor(() => {
      expect(fixture.patches).toEqual([
        { frequency_unit: 'ghz' },
        { distance_unit: 'mi' },
      ])
      expect(preview).toHaveTextContent('6,2 mi')
    })
  })

  it('toggles notification preferences via PATCH and links to /notifications', async () => {
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    const toastCheckbox = await screen.findByRole('checkbox', {
      name: 'Pokazuj powiadomienia toast',
    })
    const soundCheckbox = screen.getByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    expect(toastCheckbox).toBeChecked()
    expect(soundCheckbox).not.toBeChecked()
    await waitForSettingsReady()

    await user.click(soundCheckbox)
    await waitFor(() => {
      expect(soundCheckbox).toBeChecked()
      expect(fixture.patches).toEqual([{ sound_enabled: true }])
    })

    await user.click(toastCheckbox)
    await waitFor(() => {
      expect(toastCheckbox).not.toBeChecked()
      expect(fixture.patches).toEqual([
        { sound_enabled: true },
        { toast_enabled: false },
      ])
    })
    expect(
      screen.getByRole('link', { name: /przejdź do powiadomień/i }),
    ).toHaveAttribute('href', '/notifications')
  })

  it('arms audio synchronously when enabling sound and plays a tone for an SSE alert', async () => {
    FakeEventSource.reset()
    vi.stubGlobal('EventSource', FakeEventSource)
    vi.stubEnv('VITE_FIXTURE_MODE', '')
    const { created } = installMockAudioContext()
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettingsWithAlertStream()

    const soundCheckbox = await screen.findByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    expect(soundCheckbox).not.toBeChecked()
    await waitFor(() => {
      expect(FakeEventSource.instances).toHaveLength(1)
    })

    await user.click(soundCheckbox)

    await waitFor(() => {
      expect(soundCheckbox).toBeChecked()
      expect(fixture.patches).toEqual([{ sound_enabled: true }])
    })
    expect(created).toHaveLength(1)
    const context = created[0]
    expect(context.resume).toHaveBeenCalledTimes(1)
    expect(context.state).toBe('running')

    const source = FakeEventSource.instances[0]
    act(() => source.emitAlert(makeAlertEvent()))
    expect(context.createOscillator).toHaveBeenCalledTimes(1)
    expect(context.oscillator.start).toHaveBeenCalledTimes(1)
    expect(context.oscillator.stop).toHaveBeenCalledTimes(1)
  })

  it('shows Polish load and save errors with retry while keeping fallback defaults', async () => {
    const fixture = preferencesFixture(
      { frequency_unit: 'ghz' },
      { failFirstGet: true, failPatch: true },
    )
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    const error = await screen.findByTestId('settings-preferences-error')
    expect(error).toHaveTextContent(
      'Nie udało się pobrać preferencji. Pokazuję wartości domyślne.',
    )
    expect(error).not.toHaveTextContent('raw preferences failure')
    expect(
      screen.getByTestId('settings-units-preview'),
    ).toHaveTextContent('145,850 MHz')

    await user.click(within(error).getByRole('button', { name: 'Spróbuj ponownie' }))
    await waitFor(() => {
      expect(screen.queryByTestId('settings-preferences-error')).not.toBeInTheDocument()
      expect(screen.getByTestId('settings-units-preview')).toHaveTextContent(
        '0,146 GHz',
      )
    })
    await waitForSettingsReady()

    await user.click(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    )
    const saveError = await screen.findByTestId('settings-save-error')
    expect(saveError).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(saveError).not.toHaveTextContent('raw patch failure')
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).not.toBeChecked()
    expect(toast.error).toHaveBeenCalled()
  })

  it('opens the local data cache dialog and restores focus on close', async () => {
    server.use(...preferencesFixture().handlers)
    const user = userEvent.setup()

    renderSettings()

    const trigger = await screen.findByRole('button', {
      name: 'Otwórz dane lokalne',
    })
    await user.click(trigger)
    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(dialog).toBeInTheDocument()
    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
  })

  it('exports the five preference fields as rf-settings-YYYYMMDD.json', async () => {
    const fixture = preferencesFixture({
      toast_enabled: false,
      sound_enabled: true,
      default_map_query: 'lat=52.2&layers=stations',
      frequency_unit: 'ghz',
      distance_unit: 'mi',
    })
    server.use(...fixture.handlers)
    const anchors = captureDownloads()
    const user = userEvent.setup()

    renderSettings()

    await waitFor(() => {
      expect(screen.getByTestId('settings-units-preview')).toHaveTextContent(
        '2,4 GHz',
      )
    })

    await user.click(screen.getByRole('button', { name: 'Eksportuj ustawienia' }))

    expect(URL.createObjectURL).toHaveBeenCalledTimes(1)
    const blob = vi.mocked(URL.createObjectURL).mock.calls[0]?.[0]
    expect(blob).toBeInstanceOf(Blob)
    expect(JSON.parse(await (blob as Blob).text())).toEqual({
      version: 1,
      preferences: {
        toast_enabled: false,
        sound_enabled: true,
        default_map_query: 'lat=52.2&layers=stations',
        frequency_unit: 'ghz',
        distance_unit: 'mi',
      },
    })
    const exportAnchor = anchors.find((anchor) =>
      /^rf-settings-\d{8}\.json$/.test(anchor.download),
    )
    expect(exportAnchor).toBeDefined()
    expect(exportAnchor?.href).toBe('blob:settings-export')
    await waitFor(() => {
      expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:settings-export')
    })
    expect(toast.success).toHaveBeenCalledWith('Wyeksportowano ustawienia.')
  })

  it('imports a valid JSON file via PATCH and updates every setting with a success toast', async () => {
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    const imported = {
      version: 1,
      preferences: {
        toast_enabled: false,
        sound_enabled: true,
        default_map_query: 'as_of=2026-09-30&layers=stations',
        frequency_unit: 'ghz',
        distance_unit: 'mi',
      },
    }
    await waitForSettingsReady()
    const input = screen.getByLabelText('Plik ustawień JSON')
    await user.upload(
      input,
      new File([JSON.stringify(imported)], 'settings.json', {
        type: 'application/json',
      }),
    )

    await waitFor(() => {
      expect(fixture.patches).toEqual([imported.preferences])
    })
    expect(toast.success).toHaveBeenCalledWith('Zaimportowano ustawienia.')
    await waitFor(() => {
      expect(
        screen.getByRole('checkbox', { name: 'Pokazuj powiadomienia toast' }),
      ).not.toBeChecked()
      expect(
        screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
      ).toBeChecked()
      expect(screen.getByTestId('settings-units-preview')).toHaveTextContent(
        '2,4 GHz',
      )
      expect(screen.getByTestId('settings-units-preview')).toHaveTextContent(
        '6,2 mi',
      )
      expect(screen.getByTestId('settings-default-map-query')).toHaveTextContent(
        'as_of=2026-09-30&layers=stations',
      )
    })
    expect(screen.queryByTestId('settings-import-error')).not.toBeInTheDocument()
  })

  it('shows a Polish error and does not PATCH for malformed or unsafe import files', async () => {
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()
    await screen.findByRole('checkbox', { name: 'Dźwięk nowego alertu' })
    await waitFor(() => {
      expect(screen.getByLabelText('Plik ustawień JSON')).toBeEnabled()
    })
    const input = screen.getByLabelText('Plik ustawień JSON')

    const invalidContents = [
      '{',
      JSON.stringify({ version: 2, preferences: {} }),
      JSON.stringify({
        version: 1,
        preferences: {
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: '?lat=1',
          frequency_unit: 'auto',
          distance_unit: 'km',
        },
      }),
      JSON.stringify({
        version: 1,
        preferences: {
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'auto',
          distance_unit: 'km',
          user_id: 'secret-user',
        },
      }),
      JSON.stringify({
        version: 1,
        preferences: {
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'auto',
          distance_unit: 'km',
        },
        token: 'secret-token',
      }),
    ]

    for (const [index, content] of invalidContents.entries()) {
      await user.upload(
        input,
        new File([content], `invalid-${index}.json`, {
          type: 'application/json',
        }),
      )
      const error = await screen.findByTestId('settings-import-error')
      expect(error).toHaveTextContent('Nieprawidłowy plik ustawień')
      expect(error).not.toHaveTextContent('secret-token')
      expect(error).not.toHaveTextContent('secret-user')
      await waitFor(() => {
        expect(input).toHaveValue('')
      })
    }

    expect(fixture.patches).toEqual([])
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).not.toBeChecked()
  })

  it('rejects oversized import files without reading or patching', async () => {
    const fixture = preferencesFixture()
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()
    await waitForSettingsReady()
    const input = screen.getByLabelText('Plik ustawień JSON')
    const big = new File(['x'.repeat(70_000)], 'big.json', {
      type: 'application/json',
    })
    await user.upload(input, big)

    expect(await screen.findByTestId('settings-import-error')).toHaveTextContent(
      'Plik ustawień jest zbyt duży.',
    )
    expect(fixture.patches).toEqual([])
  })

  it('shows a Polish error and keeps controls usable when import PATCH fails', async () => {
    const fixture = preferencesFixture(undefined, { failPatch: true })
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()
    await waitForSettingsReady()

    const imported = {
      version: 1,
      preferences: {
        toast_enabled: false,
        sound_enabled: true,
        default_map_query: null,
        frequency_unit: 'ghz',
        distance_unit: 'mi',
      },
    }
    await user.upload(
      screen.getByLabelText('Plik ustawień JSON'),
      new File([JSON.stringify(imported)], 'settings.json', {
        type: 'application/json',
      }),
    )

    const error = await screen.findByTestId('settings-import-error')
    expect(error).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(error).not.toHaveTextContent('raw patch failure')
    expect(toast.success).not.toHaveBeenCalled()
    expect(toast.error).toHaveBeenCalled()
    expect(
      screen.getByRole('button', { name: 'Importuj ustawienia' }),
    ).toBeEnabled()
    expect(screen.getByLabelText('Plik ustawień JSON')).toHaveValue('')
  })

  it('disables controls, export and import while preferences load', async () => {
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/me/preferences', async () => {
        await pending
        return HttpResponse.json(DEFAULTS)
      }),
      savedViewsHandler([makeView()]),
    )
    const user = userEvent.setup()

    renderSettings()

    const exportButton = screen.getByRole('button', {
      name: 'Eksportuj ustawienia',
    })
    const importButton = screen.getByRole('button', {
      name: 'Importuj ustawienia',
    })
    await waitFor(() => {
      expect(exportButton).toBeDisabled()
      expect(importButton).toBeDisabled()
    })
    expect(screen.getByLabelText('Plik ustawień JSON')).toBeDisabled()
    expect(
      screen.getByRole('combobox', { name: 'Jednostka częstotliwości' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).toBeDisabled()
    await user.click(exportButton)
    expect(URL.createObjectURL).not.toHaveBeenCalled()
    expect(toast.success).not.toHaveBeenCalled()

    await act(async () => {
      release()
    })

    await waitFor(() => {
      expect(exportButton).toBeEnabled()
      expect(importButton).toBeEnabled()
    })
  })

  it('does not export fallback defaults when the preferences request fails', async () => {
    const fixture = preferencesFixture(
      { frequency_unit: 'ghz' },
      { failFirstGet: true },
    )
    server.use(...fixture.handlers)
    const user = userEvent.setup()

    renderSettings()

    expect(
      await screen.findByTestId('settings-preferences-error'),
    ).toBeInTheDocument()
    const exportButton = screen.getByRole('button', {
      name: 'Eksportuj ustawienia',
    })
    expect(exportButton).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Importuj ustawienia' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Wyczyść' }),
    ).toBeDisabled()

    await user.click(exportButton)
    expect(URL.createObjectURL).not.toHaveBeenCalled()
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('blocks overlapping preference PATCHes while the first update is pending', async () => {
    let release!: () => void
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })
    const patches: Array<Record<string, unknown>> = []
    server.use(
      http.get('/api/v1/me/preferences', () =>
        HttpResponse.json(DEFAULTS),
      ),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        const body = (await request.json()) as Record<string, unknown>
        patches.push(body)
        await gate
        return HttpResponse.json({
          ...DEFAULTS,
          ...body,
          updated_at: '2026-12-14T12:30:00Z',
        })
      }),
      savedViewsHandler([makeView()]),
    )
    const user = userEvent.setup()

    renderSettings()
    await waitForSettingsReady()

    await user.click(
      screen.getByRole('combobox', { name: 'Jednostka częstotliwości' }),
    )
    await user.click(await screen.findByRole('option', { name: 'GHz' }))

    expect(patches).toEqual([{ frequency_unit: 'ghz' }])
    expect(
      screen.getByRole('combobox', { name: 'Jednostka częstotliwości' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('combobox', { name: 'Jednostka odległości' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', {
        name: 'Ustaw jako domyślny widok: Domowy',
      }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Eksportuj ustawienia' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Importuj ustawienia' }),
    ).toBeDisabled()

    fireEvent.click(
      screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    )
    expect(patches).toHaveLength(1)

    await act(async () => {
      release()
    })
    await waitFor(() => {
      expect(
        screen.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
      ).toBeEnabled()
    })
    expect(patches).toHaveLength(1)
    expect(screen.getByTestId('settings-units-preview')).toHaveTextContent(
      '2,4 GHz',
    )
  })

  it('keeps a failed saved-views retry handled and shows the error state', async () => {
    let calls = 0
    server.use(
      preferencesFixture().handlers[0]!,
      http.get('/api/v1/me/map-views', () => {
        calls += 1
        return HttpResponse.json(
          { error: { code: 'internal', message: 'raw views failure' } },
          { status: 500 },
        )
      }),
    )
    const user = userEvent.setup()

    renderSettings()

    expect(
      await screen.findByText('Nie udało się pobrać zapisanych widoków.'),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    await waitFor(() => {
      expect(calls).toBe(2)
    })
    expect(
      screen.getByText('Nie udało się pobrać zapisanych widoków.'),
    ).toBeInTheDocument()
  })
})
