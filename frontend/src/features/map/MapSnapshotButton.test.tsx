import { act, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  MapUiProvider,
  type MapUiInitialState,
} from '@/features/map/MapUiProvider'
import { registerMapHandle } from '@/features/map/mapHandle'
import type { MapSnapshotOptions } from '@/features/map/mapSnapshot'
import { ConfigTestProvider } from '@/test/config'

import { MapSnapshotButton } from './MapSnapshotButton'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

function renderButton(
  initialState?: MapUiInitialState,
  options: { experimentalMapLayers?: boolean } = {},
) {
  const content = (
    <MapUiProvider initialState={initialState}>
      <MapSnapshotButton />
    </MapUiProvider>
  )
  return render(
    options.experimentalMapLayers ? (
      <ConfigTestProvider experimentalMapLayers>
        {content}
      </ConfigTestProvider>
    ) : (
      content
    ),
  )
}

let clickSpy: ReturnType<typeof vi.spyOn>
let createObjectURL: ReturnType<typeof vi.fn>
let revokeObjectURL: ReturnType<typeof vi.fn>

beforeEach(() => {
  registerMapHandle(null)
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  createObjectURL = vi.fn(() => 'blob:map-snapshot')
  revokeObjectURL = vi.fn()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: createObjectURL,
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: revokeObjectURL,
  })
  clickSpy = vi
    .spyOn(HTMLAnchorElement.prototype, 'click')
    .mockImplementation(() => {})
})

afterEach(() => {
  registerMapHandle(null)
  vi.restoreAllMocks()
})

describe('MapSnapshotButton', () => {
  it('captures the map with active attributions and downloads a PNG', async () => {
    const user = userEvent.setup()
    const blob = new Blob(['png'], { type: 'image/png' })
    const captureSnapshot = vi.fn<
      (options: MapSnapshotOptions) => Promise<Blob>
    >(async () => blob)
    registerMapHandle({ captureSnapshot })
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

    renderButton({
      asOf: null,
      filters: { showStations: true, showLinks: true, showNetworkSites: true },
    })

    const button = screen.getByRole('button', {
      name: 'Eksport mapy (PNG)',
    })
    expect(button.className).toContain('pointer-coarse:min-h-11')
    expect(button).toHaveAttribute('title', 'Eksport mapy (PNG)')

    await user.click(button)

    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })
    const options = captureSnapshot.mock.calls[0]?.[0]
    expect(options.title).toBe('RF Platform')
    expect(options.attributions.join(' ')).toContain('OpenStreetMap')
    expect(options.attributions.join(' ')).toContain('ODbL')

    expect(anchors[0]?.download).toMatch(/^rf-map-\d{8}\.png$/)
    expect(createObjectURL).toHaveBeenCalledWith(blob)
    expect(clickSpy).toHaveBeenCalled()
    expect(toast.success).toHaveBeenCalledTimes(1)
    expect(String(vi.mocked(toast.success).mock.calls[0]?.[0])).toContain(
      'Zapisano mapę jako PNG',
    )
    expect(button).toBeEnabled()
  })

  it('includes basemap attribution in historical mode with stations on and showOsm off', async () => {
    const user = userEvent.setup()
    const blob = new Blob(['png'], { type: 'image/png' })
    const captureSnapshot = vi.fn<
      (options: MapSnapshotOptions) => Promise<Blob>
    >(async () => blob)
    registerMapHandle({ captureSnapshot })

    renderButton({
      asOf: '2026-09-30',
      filters: {
        showStations: true,
        showOsm: false,
        showLinks: false,
        showNetworkSites: false,
      },
    })

    await user.click(
      screen.getByRole('button', { name: 'Eksport mapy (PNG)' }),
    )
    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })

    const options = captureSnapshot.mock.calls[0]?.[0]
    const text = options.attributions.join(' ')
    expect(text).toContain('© autorzy OpenStreetMap (ODbL)')
    expect(text).toContain('OpenFreeMap')
    expect(text).toContain('UKE')
    expect(options.attributions).not.toContainEqual(
      expect.stringMatching(/^OpenStreetMap \(ODbL\):/),
    )
  })

  it('omits experimental layer attributions from the PNG footer when the flag is off', async () => {
    const user = userEvent.setup()
    const blob = new Blob(['png'], { type: 'image/png' })
    const captureSnapshot = vi.fn<
      (options: MapSnapshotOptions) => Promise<Blob>
    >(async () => blob)
    registerMapHandle({ captureSnapshot })

    renderButton({
      asOf: null,
      filters: {
        showStations: false,
        showLinks: false,
        showNetworkSites: false,
        showOsm: false,
        showBtsClusters: true,
        showBtsHeatmap: true,
        showMaidenheadGrid: true,
      },
    })

    await user.click(
      screen.getByRole('button', { name: 'Eksport mapy (PNG)' }),
    )
    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })

    const text = captureSnapshot.mock.calls[0]?.[0].attributions.join(' ')
    expect(text).toContain('OpenFreeMap')
    expect(text).not.toContain('BTS (połączone)')
    expect(text).not.toContain('OpenCelliD')
  })

  it('includes experimental layer attributions when the flag is on', async () => {
    const user = userEvent.setup()
    const blob = new Blob(['png'], { type: 'image/png' })
    const captureSnapshot = vi.fn<
      (options: MapSnapshotOptions) => Promise<Blob>
    >(async () => blob)
    registerMapHandle({ captureSnapshot })

    renderButton(
      {
        asOf: null,
        filters: {
          showStations: false,
          showLinks: false,
          showNetworkSites: false,
          showBtsClusters: true,
        },
      },
      { experimentalMapLayers: true },
    )

    await user.click(
      screen.getByRole('button', { name: 'Eksport mapy (PNG)' }),
    )
    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })

    const text = captureSnapshot.mock.calls[0]?.[0].attributions.join(' ')
    expect(text).toContain('BTS (połączone)')
    expect(text).toContain('OpenCelliD')
  })

  it('shows busy state while capturing and disables duplicate clicks', async () => {
    const user = userEvent.setup()
    let resolveCapture!: (value: Blob) => void
    const captureSnapshot = vi.fn(
      () =>
        new Promise<Blob>((resolve) => {
          resolveCapture = resolve
        }),
    )
    registerMapHandle({ captureSnapshot })

    renderButton()
    const button = screen.getByRole('button', {
      name: 'Eksport mapy (PNG)',
    })

    await user.click(button)
    expect(button).toBeDisabled()
    expect(button).toHaveAttribute('aria-busy', 'true')
    await user.click(button)
    expect(captureSnapshot).toHaveBeenCalledTimes(1)

    await act(async () => {
      resolveCapture(new Blob(['png'], { type: 'image/png' }))
    })
    await waitFor(() => {
      expect(button).toBeEnabled()
      expect(button).toHaveAttribute('aria-busy', 'false')
    })
  })

  it('shows a Polish error toast when the map snapshot fails', async () => {
    const user = userEvent.setup()
    registerMapHandle({
      captureSnapshot: vi.fn(async () => {
        throw new Error('no map')
      }),
    })

    renderButton()
    await user.click(
      screen.getByRole('button', { name: 'Eksport mapy (PNG)' }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się zapisać mapy jako PNG. Spróbuj ponownie.',
      )
    })
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('rejects when no map handle is registered', async () => {
    const { captureSnapshot } = await import('./mapHandle')
    await expect(captureSnapshot({ attributions: [] })).rejects.toThrow(
      /nie jest gotowa/i,
    )
  })
})
