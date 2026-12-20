import { afterEach, describe, expect, it, vi } from 'vitest'

import type { Map as MapLibreMap } from 'maplibre-gl'

import {
  mapExportFilename,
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
  bearing?: number
  width?: number
  height?: number
} = {}) {
  const ctx = createContextMock()
  const blob = new Blob([new Uint8Array([0x89, 0x50, 0x4e, 0x47])], {
    type: 'image/png',
  })
  const outputCanvas = {
    width: 0,
    height: 0,
    renderedHeight: 0,
    getContext: vi.fn(() => ctx),
    toBlob: vi.fn((callback: (value: Blob | null) => void, type: string) => {
      expect(type).toBe('image/png')
      outputCanvas.renderedHeight = outputCanvas.height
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

  const sourceCanvas = {
    width: options.width ?? 800,
    height: options.height ?? 600,
  } as HTMLCanvasElement
  const renderCallbacks: Array<() => void> = []
  const map = {
    once: vi.fn((_type: string, callback: () => void) => {
      renderCallbacks.push(callback)
    }),
    off: vi.fn(),
    triggerRepaint: vi.fn(() => {
      if (options.fireRender !== false) {
        renderCallbacks.shift()?.()
      }
    }),
    getCanvas: vi.fn(() => sourceCanvas),
    getCenter: vi.fn(() => ({ lat: 52.2297, lng: 21.0122 })),
    getZoom: vi.fn(() => 8),
    getPixelRatio: vi.fn(() => options.pixelRatio ?? 1),
    getBearing: vi.fn(() => options.bearing ?? 0),
  } as unknown as MapLibreMap

  return { ctx, blob, outputCanvas, sourceCanvas, map, renderCallbacks }
}

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('snapshot filename and timestamp', () => {
  it('formats the concise export filename rf-map-YYYYMMDD.png', () => {
    expect(mapExportFilename(new Date(2026, 11, 14, 12, 5))).toBe(
      'rf-map-20261214.png',
    )
    expect(mapExportFilename(new Date(2026, 0, 2, 3, 4))).toBe(
      'rf-map-20260102.png',
    )
  })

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
    expect(map.off).toHaveBeenCalledWith('render', expect.any(Function))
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

  it('uses a fallback OpenStreetMap attribution and scales for device pixel ratio, detaching the render listener on timeout', async () => {
    const { ctx, outputCanvas, map, renderCallbacks } = setupSnapshot({
      pixelRatio: 2,
      fireRender: false,
    })
    vi.useFakeTimers()

    const pending = captureMapSnapshot(map, {
      attributions: [],
      now: new Date(2026, 11, 14, 12, 5, 9),
    })

    // Render event never fires; the fallback timeout still resolves and cleans up.
    await vi.advanceTimersByTimeAsync(500)
    await expect(pending).resolves.toBeInstanceOf(Blob)

    expect(map.off).toHaveBeenCalledWith('render', renderCallbacks[0])
    const allText = ctx.fillText.mock.calls
      .map((call) => String(call[0]))
      .join(' ')
    expect(allText).toContain('© autorzy OpenStreetMap (ODbL)')
    expect(allText).toContain('OpenFreeMap')
    expect(ctx.fillText.mock.calls[0]?.[1]).toBe(24)
    expect(outputCanvas.renderedHeight).toBe(600)
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })

  it('wraps every long attribution without truncation and grows the PNG when the footer is tall', async () => {
    const entries = Array.from(
      { length: 8 },
      (_, index) => `ENTRY_${index}_` + 'X'.repeat(120),
    )
    const { ctx, outputCanvas, map } = setupSnapshot({
      width: 320,
      height: 400,
    })

    await captureMapSnapshot(map, {
      attributions: entries,
      now: new Date(2026, 11, 14, 12, 5, 9),
    })

    const allText = ctx.fillText.mock.calls
      .map((call) => String(call[0]))
      .join('')
    for (const entry of entries) {
      expect(allText).toContain(entry)
    }
    expect(ctx.fillText.mock.calls.length).toBeGreaterThan(4)

    const barCall = ctx.fillRect.mock.calls.find(
      (call) => call[0] === 0 && call[2] === 320,
    ) as [number, number, number, number] | undefined
    expect(barCall).toBeDefined()
    const barTop = barCall![1]
    const barHeight = barCall![3]
    expect(barHeight).toBeGreaterThan(4 * 15)
    expect(barTop + barHeight).toBeLessThanOrEqual(outputCanvas.renderedHeight)
    expect(outputCanvas.renderedHeight).toBeGreaterThan(400)
    for (const call of ctx.fillText.mock.calls) {
      const y = Number(call[2])
      expect(y).toBeGreaterThanOrEqual(barTop)
      expect(y).toBeLessThanOrEqual(outputCanvas.renderedHeight)
    }
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })

  it('keeps every attribution on a narrow device-pixel-ratio-2 canvas', async () => {
    const entries = Array.from(
      { length: 6 },
      (_, index) => `DPR2_${index}_` + 'Y'.repeat(90),
    )
    const { ctx, outputCanvas, map } = setupSnapshot({
      width: 280,
      height: 360,
      pixelRatio: 2,
    })

    await captureMapSnapshot(map, {
      attributions: entries,
    })

    const allText = ctx.fillText.mock.calls
      .map((call) => String(call[0]))
      .join('')
    for (const entry of entries) {
      expect(allText).toContain(entry)
    }
    expect(ctx.fillText.mock.calls[0]?.[1]).toBe(24)
    expect(outputCanvas.renderedHeight).toBeGreaterThan(360)
    expect(outputCanvas.width).toBe(0)
    expect(outputCanvas.height).toBe(0)
  })

  it('keeps the north arrow upright at bearing 0 and rotates it for a non-zero bearing', async () => {
    const upright = setupSnapshot({ bearing: 0 })
    await captureMapSnapshot(upright.map, {
      attributions: ['A'],
    })
    const uprightN = upright.ctx.fillText.mock.calls.find(
      (call) => call[0] === 'N',
    )
    expect(uprightN?.[1]).toBeCloseTo(772, 5)
    expect(uprightN?.[2]).toBeCloseTo(555, 5)

    const rotated = setupSnapshot({ bearing: 90 })
    await captureMapSnapshot(rotated.map, {
      attributions: ['A'],
    })
    const rotatedN = rotated.ctx.fillText.mock.calls.find(
      (call) => call[0] === 'N',
    )
    expect(rotatedN?.[1]).toBeCloseTo(755, 5)
    expect(rotatedN?.[2]).toBeCloseTo(572, 5)

    const linePoints = rotated.ctx.lineTo.mock.calls as Array<
      [number, number]
    >
    const movePoints = rotated.ctx.moveTo.mock.calls as Array<
      [number, number]
    >
    expect(
      linePoints.some(
        ([x, y]) => Math.abs(x - 761) < 1e-5 && Math.abs(y - 572) < 1e-5,
      ),
    ).toBe(true)
    expect(
      movePoints.some(
        ([x, y]) => Math.abs(x - 783) < 1e-5 && Math.abs(y - 572) < 1e-5,
      ),
    ).toBe(true)
  })

  it.each([140, 150, 165, 180, 195, 210, 220])(
    'keeps the north label fully inside the canvas at bearing %i',
    async (bearing) => {
      const { ctx, outputCanvas, map } = setupSnapshot({ bearing })

      await captureMapSnapshot(map, { attributions: ['A'] })

      const nCall = ctx.fillText.mock.calls.find((call) => call[0] === 'N')
      expect(nCall).toBeDefined()
      const x = Number(nCall?.[1])
      const y = Number(nCall?.[2])
      const halfWidth = 3.5
      const halfHeight = 5.5
      expect(x - halfWidth).toBeGreaterThanOrEqual(0)
      expect(x + halfWidth).toBeLessThanOrEqual(800)
      expect(y - halfHeight).toBeGreaterThanOrEqual(0)
      expect(y + halfHeight).toBeLessThanOrEqual(outputCanvas.renderedHeight)
    },
  )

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
