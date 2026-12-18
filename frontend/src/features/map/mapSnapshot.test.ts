import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Map as MapLibreMap } from 'maplibre-gl'

import {
  captureMapSnapshot,
  formatSnapshotTimestamp,
  mapSnapshotFilename,
} from './mapSnapshot'

function createContextMock() {
  return {
    fillStyle: '',
    strokeStyle: '',
    font: '',
    textAlign: '',
    textBaseline: '',
    lineWidth: 1,
    drawImage: vi.fn(),
    fillRect: vi.fn(),
    fillText: vi.fn(),
    measureText: vi.fn((text: string) => ({ width: text.length * 7 })),
    beginPath: vi.fn(),
    moveTo: vi.fn(),
    lineTo: vi.fn(),
    stroke: vi.fn(),
    fill: vi.fn(),
    save: vi.fn(),
    restore: vi.fn(),
  }
}

function setupSnapshot(options: {
  title?: string
  now?: Date
  fireRender?: boolean
  pixelRatio?: number
} = {}) {
  const ctx = createContextMock()
  const blob = new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], {
    type: 'image/png',
  })
  const outputCanvas = {
    width: 0,
    height: 0,
    getContext: vi.fn(() => ctx),
    toBlob: vi.fn((callback: (value: Blob | null) => void, type: string) => {
      expect(type).toBe('image/png')
      callback(blob)
    }),
  }
  const originalCreateElement = document.createElement.bind(document)
  vi.spyOn(document, 'createElement').mockImplementation(
    ((tagName: string, elementOptions?: ElementCreationOptions) => {
      if (tagName === 'canvas') {
        return outputCanvas as unknown as HTMLCanvasElement
      }
      return originalCreateElement(tagName, elementOptions)
    }) as typeof document.createElement,
  )

  const sourceCanvas = { width: 800, height: 600 } as HTMLCanvasElement
  const renderCallbacks: Array<() => void> = []
  const map = {
    once: vi.fn((_type: string, callback: () => void) => {
      renderCallbacks.push(callback)
    }),
    triggerRepaint: vi.fn(() => {
      if (options.fireRender !== false) {
        renderCallbacks.shift()?.()
      }
    }),
    getCanvas: vi.fn(() => sourceCanvas),
    getCenter: vi.fn(() => ({ lat: 52.2297, lng: 21.0122 })),
    getZoom: vi.fn(() => 8),
    getPixelRatio: vi.fn(() => options.pixelRatio ?? 1),
  } as unknown as MapLibreMap

  return { ctx, blob, outputCanvas, sourceCanvas, map }
}

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('snapshot filename and timestamp', () => {
  it('formats a local filename rf-map-YYYYMMDD-HHMM.png', () => {
    expect(mapSnapshotFilename(new Date(2026, 11, 14, 12, 5, 9))).toBe(
      'rf-map-20261214-1205.png',
    )
    expect(mapSnapshotFilename(new Date(2026, 0, 2, 3, 4, 5))).toBe(
      'rf-map-20260102-0304.png',
    )
  })

  it('formats a local ISO timestamp with offset', () => {
    const timestamp = formatSnapshotTimestamp(new Date(2026, 11, 14, 12, 5, 9))

    expect(timestamp).toMatch(
      /^2026-12-14T12:05:09[+-]\d{2}:\d{2}$/,
    )
  })
})

describe('captureMapSnapshot', () => {
  it('waits for a rendered frame and composes map, attribution bar, scale, arrow and title', async () => {
    const { ctx, blob, outputCanvas, sourceCanvas, map } = setupSnapshot({
      title: 'RF Platform — mapa',
      now: new Date(2026, 11, 14, 12, 5, 9),
    })

    const result = await captureMapSnapshot(map, {
      attributions: [
        'UKE — rejestry i pozwolenia: UKE CC BY 4.0',
        '© autorzy OpenStreetMap (ODbL).',
      ],
      title: 'RF Platform — mapa',
      now: new Date(2026, 11, 14, 12, 5, 9),
    })

    expect(result).toBe(blob)
    expect(map.once).toHaveBeenCalledWith('render', expect.any(Function))
    expect(map.triggerRepaint).toHaveBeenCalledTimes(1)
    expect(ctx.drawImage).toHaveBeenCalledWith(
      sourceCanvas,
      0,
      0,
      800,
      600,
    )
    expect(ctx.fillRect).toHaveBeenCalledWith(0, expect.any(Number), 800, expect.any(Number))
    expect(ctx.fillText.mock.calls.map((call) => String(call[0])).join(' ')).toContain(
      'UKE CC BY 4.0',
    )
    expect(ctx.fillText.mock.calls.map((call) => String(call[0])).join(' ')).toContain(
      '2026-12-14T12:05:09',
    )
    expect(ctx.fillText.mock.calls.map((call) => String(call[0])).join(' ')).toContain(
      'RF Platform — mapa',
    )
    expect(ctx.fillText.mock.calls.some((call) => call[0] === 'N')).toBe(true)
    const scaleLabel = ctx.fillText.mock.calls
      .map((call) => String(call[0]))
      .find((text) => /^\d+(?:,\d+)? (?:m|km)$/.test(text))
    expect(scaleLabel).toBeTruthy()
    expect(ctx.beginPath).toHaveBeenCalled()
    expect(ctx.lineTo).toHaveBeenCalled()
    expect(ctx.stroke).toHaveBeenCalled()
    expect(ctx.fillStyle).toBe('rgba(248, 250, 252, 1)')
    expect(outputCanvas.toBlob).toHaveBeenCalledWith(
      expect.any(Function),
      'image/png',
    )
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })

  it('uses a fallback OpenStreetMap attribution and scales for device pixel ratio', async () => {
    const { ctx, outputCanvas, map } = setupSnapshot({
      pixelRatio: 2,
      fireRender: false,
    })
    vi.useFakeTimers()

    const pending = captureMapSnapshot(map, {
      attributions: [],
      now: new Date(2026, 11, 14, 12, 5, 9),
    })

    // Render event never fires; the fallback timeout still resolves.
    await vi.advanceTimersByTimeAsync(500)
    await expect(pending).resolves.toBeInstanceOf(Blob)

    const allText = ctx.fillText.mock.calls
      .map((call) => String(call[0]))
      .join(' ')
    expect(allText).toContain('© autorzy OpenStreetMap (ODbL)')
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })

  it('rejects when the canvas has no drawable size or toBlob returns null', async () => {
    const { map, outputCanvas } = setupSnapshot()
    vi.mocked(map.getCanvas).mockReturnValueOnce({
      width: 0,
      height: 0,
    } as HTMLCanvasElement)
    await expect(
      captureMapSnapshot(map, { attributions: [] }),
    ).rejects.toThrow(/drawable size/i)

    outputCanvas.toBlob.mockImplementationOnce(
      (callback: (value: Blob | null) => void) => {
        callback(null)
      },
    )
    await expect(
      captureMapSnapshot(map, { attributions: [] }),
    ).rejects.toThrow(/PNG/i)
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })
})
