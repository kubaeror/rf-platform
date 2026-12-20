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

import { MapExportControl } from './MapExportControl'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

function renderControl(
  initialState?: MapUiInitialState,
  options: { experimentalMapLayers?: boolean } = {},
) {
  const content = (
    <MapUiProvider initialState={initialState}>
      <MapExportControl />
    </MapUiProvider>
  )
  return render(
    options.experimentalMapLayers ? (
      <ConfigTestProvider experimentalMapLayers>{content}</ConfigTestProvider>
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
  createObjectURL = vi.fn(() => 'blob:map-export')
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

describe('MapExportControl', () => {
  it('exports the canvas as rf-map-YYYYMMDD.png with active attributions and a visible disclaimer notice', async () => {
    const user = userEvent.setup()
    const blob = new Blob(['png'], { type: 'image/png' })
    const captureSnapshot = vi.fn<(options: MapSnapshotOptions) => Promise<Blob>>(
      async () => blob,
    )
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

    renderControl({
      asOf: null,
      filters: {
        ...{
          showStations: false,
          showLinks: false,
          showNetworkSites: false,
          showOsm: false,
        },
        showNetworkOutageEvents: true,
      },
    })

    const notice = screen.getByTestId('map-export-notice')
    expect(notice).toHaveTextContent(/atrybucj/i)
    expect(notice).toHaveTextContent(/legenda nie jest częścią/i)
    expect(notice).toHaveTextContent('OpenStreetMap')
    expect(notice).toHaveTextContent('Cloudflare Radar')

    const button = screen.getByRole('button', { name: 'Eksport mapy (PNG)' })
    expect(button).toHaveAttribute('title', 'Eksport mapy (PNG)')
    expect(button.className).toContain('pointer-coarse:min-h-11')

    await user.click(button)

    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })
    const options = captureSnapshot.mock.calls[0]?.[0]
    expect(options?.title).toBe('RF Platform')
    expect(options?.attributions.join(' ')).toContain('OpenStreetMap')
    expect(options?.attributions.join(' ')).toContain('Cloudflare Radar')
    expect(options?.attributions.join(' ')).not.toContain('TeleGeography')
    expect(options?.attributions.join(' ')).not.toContain('ITU')

    expect(anchors[0]?.download).toMatch(/^rf-map-\d{8}\.png$/)
    expect(createObjectURL).toHaveBeenCalledWith(blob)
    expect(clickSpy).toHaveBeenCalled()
    expect(toast.success).toHaveBeenCalledTimes(1)
    const toastText = String(vi.mocked(toast.success).mock.calls[0]?.[0] ?? '')
    expect(toastText).toContain('Zapisano mapę jako PNG')
    expect(toastText).toMatch(/atrybucj/i)
    expect(toastText).toMatch(/legend/i)
    expect(button).toBeEnabled()
  })

  it('shows busy state and disables duplicate clicks while capturing', async () => {
    const user = userEvent.setup()
    let resolveCapture!: (value: Blob) => void
    const captureSnapshot = vi.fn(
      () =>
        new Promise<Blob>((resolve) => {
          resolveCapture = resolve
        }),
    )
    registerMapHandle({ captureSnapshot })

    renderControl()
    const button = screen.getByRole('button', { name: 'Eksport mapy (PNG)' })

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

  it('shows a Polish error toast when the map export fails', async () => {
    const user = userEvent.setup()
    registerMapHandle({
      captureSnapshot: vi.fn(async () => {
        throw new Error('no map')
      }),
    })

    renderControl()
    await user.click(screen.getByRole('button', { name: 'Eksport mapy (PNG)' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się zapisać mapy jako PNG. Spróbuj ponownie.',
      )
    })
    expect(toast.success).not.toHaveBeenCalled()
  })

  it('never includes experimental layer attributions when the flag is off', async () => {
    const user = userEvent.setup()
    const captureSnapshot = vi.fn<
      (options: MapSnapshotOptions) => Promise<Blob>
    >(async () => new Blob(['png']))
    registerMapHandle({ captureSnapshot })

    renderControl(
      {
        asOf: null,
        filters: {
          showStations: false,
          showLinks: false,
          showNetworkSites: false,
          showOsm: false,
          showBtsClusters: true,
        },
      },
      { experimentalMapLayers: false },
    )
    await user.click(screen.getByRole('button', { name: 'Eksport mapy (PNG)' }))
    await waitFor(() => {
      expect(captureSnapshot).toHaveBeenCalledTimes(1)
    })
    const text = captureSnapshot.mock.calls[0]?.[0]?.attributions.join(' ')
    expect(text).toContain('OpenFreeMap')
    expect(text).not.toContain('OpenCelliD')
  })
})
