import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  clearOfflineCache,
  getOfflineCacheStats,
  setOfflineCacheBackendForTests,
  writeCachedResponse,
} from '@/lib/offlineCache'
import {
  createMemoryOfflineCacheBackend,
  type MemoryOfflineCacheBackend,
} from '@/test/memoryOfflineCacheBackend'

import {
  CacheSettingsDialog,
  OFFLINE_MAP_NOTE,
} from './CacheSettingsDialog'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const POLICY_DESCRIPTION =
  'Cache zawiera wyłącznie wybrane dane referencyjne: stacje, BTS, dane otwarte, live, propagację, pokrycie. Nie zapisuje konta, watchdogów, alertów, danych admina ani sesji.'

let backend: MemoryOfflineCacheBackend

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  backend = createMemoryOfflineCacheBackend()
  setOfflineCacheBackendForTests(backend)
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:cache-export'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
})

afterEach(() => {
  setOfflineCacheBackendForTests(null)
  vi.restoreAllMocks()
})

function renderDialog(onOpenChange = vi.fn()) {
  render(<CacheSettingsDialog open onOpenChange={onOpenChange} />)
  return onOpenChange
}

async function seedEntries(count = 2) {
  for (let index = 0; index < count; index += 1) {
    await writeCachedResponse(
      `entry-${index}`,
      { path: '/api/v1/stations' },
      { items: [`station-${index}`] },
    )
  }
}

describe('CacheSettingsDialog', () => {
  it('explains that offline map tiles are unavailable without offering map-pack controls', async () => {
    renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    const note = await within(dialog).findByTestId('offline-map-note')
    expect(
      within(note).getByRole('heading', { level: 3, name: 'Mapa offline' }),
    ).toBeInTheDocument()
    expect(note).toHaveTextContent(
      'Mapa offline niedostępna — regulamin OpenFreeMap wymaga m.in. unikalnego User-Agent aplikacji, którego przeglądarka nie pozwala ustawić; kafelki mapy nie są zapisywane offline.',
    )
    expect(OFFLINE_MAP_NOTE).toContain('unikalnego User-Agent')
    expect(
      within(note).queryAllByRole('button'),
    ).toHaveLength(0)
    expect(
      within(note).queryAllByRole('checkbox'),
    ).toHaveLength(0)
    expect(
      within(note).queryAllByRole('textbox'),
    ).toHaveLength(0)
    expect(note.querySelector('select, input, textarea')).toBeNull()
    expect(dialog).not.toHaveTextContent(/Pobierz mapę offline|Mapa offline.*Pobierz/i)
  })

  it('shows the allowlist policy, entry/byte stats, and close button', async () => {
    await seedEntries(2)
    const onOpenChange = renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(within(dialog).getByText(POLICY_DESCRIPTION)).toBeInTheDocument()

    const stats = await within(dialog).findByTestId('cache-stats')
    expect(stats).toHaveTextContent('Liczba wpisów: 2')
    expect(stats).toHaveTextContent(/Rozmiar: \d/)
    expect(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    ).toBeEnabled()
    expect(
      within(dialog).getByRole('button', { name: 'Eksportuj cache do JSON' }),
    ).toBeEnabled()

    const user = userEvent.setup()
    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it('shows a loading state while stats are being read', async () => {
    let release!: (value: Awaited<ReturnType<typeof getOfflineCacheStats>>) => void
    const pending = new Promise<Awaited<ReturnType<typeof getOfflineCacheStats>>>(
      (resolve) => {
        release = resolve
      },
    )
    setOfflineCacheBackendForTests({
      get: vi.fn(async () => null),
      put: vi.fn(async () => undefined),
      delete: vi.fn(async () => undefined),
      clear: vi.fn(async () => undefined),
      entries: vi.fn(async () => {
        await pending
        return []
      }),
    })

    renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(within(dialog).getByRole('status')).toHaveTextContent(
      /Wczytywanie danych lokalnych/,
    )

    release({ supported: true, entries: 0, bytes: 0 })
    expect(await within(dialog).findByTestId('cache-stats')).toHaveTextContent(
      'Liczba wpisów: 0',
    )
  })

  it('shows the unsupported message and disables actions when IndexedDB is unavailable', async () => {
    setOfflineCacheBackendForTests(null)

    renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(
      await within(dialog).findByText(
        'Ta przeglądarka nie obsługuje lokalnego cache',
      ),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    ).toBeDisabled()
    expect(
      within(dialog).getByRole('button', { name: 'Eksportuj cache do JSON' }),
    ).toBeDisabled()
  })

  it('requires confirmation before clearing offline data and refreshes stats', async () => {
    await seedEntries(2)
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')

    await user.click(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    )

    const confirm = await screen.findByRole('alertdialog', {
      name: 'Wyczyść dane offline',
    })
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 2 })

    await user.click(within(confirm).getByRole('button', { name: 'Wyczyść' }))

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith('Wyczyszczono dane offline')
    })
    await waitFor(async () => {
      expect(await getOfflineCacheStats()).toMatchObject({ entries: 0 })
    })
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    expect(within(dialog).getByTestId('cache-stats')).toHaveTextContent(
      'Liczba wpisów: 0',
    )
    expect(
      within(dialog).getByRole('button', { name: 'Eksportuj cache do JSON' }),
    ).toBeDisabled()
  })

  it('does not clear when the confirmation is cancelled', async () => {
    await seedEntries(1)
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    await user.click(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    )
    const confirm = await screen.findByRole('alertdialog', {
      name: 'Wyczyść dane offline',
    })
    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))

    expect(await getOfflineCacheStats()).toMatchObject({ entries: 1 })
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('exports the cache as a dated JSON blob download', async () => {
    await seedEntries(1)
    const anchors: HTMLAnchorElement[] = []
    const originalCreateElement = document.createElement.bind(document)
    vi.spyOn(document, 'createElement').mockImplementation(
      ((tagName: string, options?: ElementCreationOptions) => {
        const element = originalCreateElement(tagName, options)
        if (tagName === 'a') {
          anchors.push(element as HTMLAnchorElement)
        }
        return element
      }) as typeof document.createElement,
    )
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    await user.click(
      within(dialog).getByRole('button', { name: 'Eksportuj cache do JSON' }),
    )

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Wyeksportowano cache do JSON',
      )
    })
    expect(URL.createObjectURL).toHaveBeenCalledTimes(1)
    const blob = vi.mocked(URL.createObjectURL).mock.calls[0]?.[0] as Blob
    expect(blob).toBeInstanceOf(Blob)
    const payload = JSON.parse(await blob.text()) as {
      exportedAt: string
      entries: Array<{ key: string; path: string; cachedAt: string; data: unknown }>
    }
    expect(new Date(payload.exportedAt).toISOString()).toBe(payload.exportedAt)
    expect(payload.entries).toEqual([
      {
        key: 'entry-0',
        path: '/api/v1/stations',
        cachedAt: expect.stringMatching(/^\d{4}-\d{2}-\d{2}T/),
        data: { items: ['station-0'] },
      },
    ])
    expect(anchors[0]?.download).toMatch(/^rf-cache-\d{8}\.json$/)
    await waitFor(() => {
      expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:cache-export')
    })
  })

  it('refreshes stats when reopened with newly cached entries while kept mounted', async () => {
    const onOpenChange = vi.fn()
    const { rerender } = render(
      <CacheSettingsDialog open onOpenChange={onOpenChange} />,
    )

    const firstDialog = await screen.findByRole('dialog', {
      name: 'Dane lokalne',
    })
    await within(firstDialog).findByTestId('cache-stats')
    expect(within(firstDialog).getByTestId('cache-stats')).toHaveTextContent(
      'Liczba wpisów: 0',
    )
    expect(
      within(firstDialog).getByRole('button', {
        name: 'Eksportuj cache do JSON',
      }),
    ).toBeDisabled()

    rerender(<CacheSettingsDialog open={false} onOpenChange={onOpenChange} />)
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    await seedEntries(1)
    rerender(<CacheSettingsDialog open onOpenChange={onOpenChange} />)

    const reopened = await screen.findByRole('dialog', {
      name: 'Dane lokalne',
    })
    await waitFor(() => {
      expect(within(reopened).getByTestId('cache-stats')).toHaveTextContent(
        'Liczba wpisów: 1',
      )
    })
    expect(
      within(reopened).getByRole('button', {
        name: 'Eksportuj cache do JSON',
      }),
    ).toBeEnabled()
  })

  it('disables export when the cache is empty', async () => {
    renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    expect(
      within(dialog).getByRole('button', { name: 'Eksportuj cache do JSON' }),
    ).toBeDisabled()
  })

  it('shows an error state and recovers when retry is clicked', async () => {
    // Bypass the cache's own error swallowing by rejecting the stats export.
    const offlineCache = await import('@/lib/offlineCache')
    vi.spyOn(offlineCache, 'getOfflineCacheStats').mockRejectedValueOnce(
      new Error('stats failure'),
    )

    renderDialog()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    expect(await within(dialog).findByRole('alert')).toHaveTextContent(
      'Nie udało się odczytać danych lokalnego cache.',
    )
    const user = userEvent.setup()
    await user.click(
      within(dialog).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    await waitFor(() => {
      expect(within(dialog).queryByRole('alert')).not.toBeInTheDocument()
    })
    expect(within(dialog).getByTestId('cache-stats')).toHaveTextContent(
      'Liczba wpisów: 0',
    )
  })

  it('shows an error toast and keeps the confirmation when clearing fails', async () => {
    await seedEntries(1)
    const offlineCache = await import('@/lib/offlineCache')
    vi.spyOn(offlineCache, 'clearOfflineCache').mockRejectedValueOnce(
      new Error('clear failure'),
    )
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    await user.click(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    )
    const confirm = await screen.findByRole('alertdialog', {
      name: 'Wyczyść dane offline',
    })
    await user.click(within(confirm).getByRole('button', { name: 'Wyczyść' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się wyczyścić danych offline. Spróbuj ponownie.',
      )
    })
    expect(toast.success).not.toHaveBeenCalled()
    expect(
      screen.getByRole('alertdialog', { name: 'Wyczyść dane offline' }),
    ).toBeInTheDocument()
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 1 })
  })

  it('surfaces a real backend clear failure without closing the confirmation', async () => {
    await seedEntries(1)
    vi.spyOn(backend, 'clear').mockRejectedValueOnce(
      new Error('idb clear failed'),
    )
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    await user.click(
      within(dialog).getByRole('button', { name: 'Wyczyść dane offline' }),
    )
    const confirm = await screen.findByRole('alertdialog', {
      name: 'Wyczyść dane offline',
    })
    await user.click(within(confirm).getByRole('button', { name: 'Wyczyść' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się wyczyścić danych offline. Spróbuj ponownie.',
      )
    })
    expect(toast.success).not.toHaveBeenCalled()
    expect(
      screen.getByRole('alertdialog', { name: 'Wyczyść dane offline' }),
    ).toBeInTheDocument()
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 1 })
  })

  it('shows an error toast and skips the download when exporting fails', async () => {
    await seedEntries(1)
    const offlineCache = await import('@/lib/offlineCache')
    vi.spyOn(offlineCache, 'exportCachedData').mockRejectedValueOnce(
      new Error('export failure'),
    )
    renderDialog()
    const user = userEvent.setup()

    const dialog = await screen.findByRole('dialog', { name: 'Dane lokalne' })
    await within(dialog).findByTestId('cache-stats')
    const exportButton = within(dialog).getByRole('button', {
      name: 'Eksportuj cache do JSON',
    })
    await user.click(exportButton)

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się wyeksportować lokalnego cache. Spróbuj ponownie.',
      )
    })
    expect(URL.createObjectURL).not.toHaveBeenCalled()
    expect(toast.success).not.toHaveBeenCalled()
    expect(exportButton).toBeEnabled()
  })

  it('clears the backend even when calling clearOfflineCache directly', async () => {
    await seedEntries(1)
    await clearOfflineCache()
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 0 })
  })
})
