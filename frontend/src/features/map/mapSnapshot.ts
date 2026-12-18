import type { Map as MapLibreMap } from 'maplibre-gl'

import { scaleBarForZoom } from '@/lib/geo'

export interface MapSnapshotOptions {
  /** Active-layer attribution strings from `activeMapAttributions`. */
  attributions: string[]
  title?: string
  /** Optional clock override for deterministic tests. */
  now?: Date
}

const FALLBACK_ATTRIBUTION = '© autorzy OpenStreetMap (ODbL)'
const SNAPSHOT_BAR_BACKGROUND = 'rgba(15, 23, 42, 0.78)'
const SNAPSHOT_TEXT_COLOR = 'rgba(248, 250, 252, 1)'
const RENDER_FALLBACK_MS = 500

function pad2(value: number): string {
  return String(value).padStart(2, '0')
}

/** Local-time snapshot filename, e.g. `rf-map-20261214-1205.png`. */
export function mapSnapshotFilename(date: Date = new Date()): string {
  const year = date.getFullYear()
  const month = pad2(date.getMonth() + 1)
  const day = pad2(date.getDate())
  const hours = pad2(date.getHours())
  const minutes = pad2(date.getMinutes())

  return `rf-map-${year}${month}${day}-${hours}${minutes}.png`
}

/** ISO-8601 local timestamp with UTC offset, e.g. 2026-12-14T12:05:09+01:00. */
export function formatSnapshotTimestamp(date: Date = new Date()): string {
  const offsetMinutes = -date.getTimezoneOffset()
  const sign = offsetMinutes >= 0 ? '+' : '-'
  const absolute = Math.abs(offsetMinutes)
  const offsetHours = pad2(Math.floor(absolute / 60))
  const offsetMinutesPart = pad2(absolute % 60)

  return (
    `${date.getFullYear()}-${pad2(date.getMonth() + 1)}-${pad2(date.getDate())}` +
    `T${pad2(date.getHours())}:${pad2(date.getMinutes())}:${pad2(date.getSeconds())}` +
    `${sign}${offsetHours}:${offsetMinutesPart}`
  )
}

interface RenderableMap {
  once?: (type: string, listener: () => void) => unknown
  triggerRepaint?: () => void
  getCanvas: () => HTMLCanvasElement
  getCenter?: () => { lat: number; lng: number }
  getZoom?: () => number
  getPixelRatio?: () => number
}

function waitForRenderedFrame(map: RenderableMap): Promise<void> {
  if (typeof map.once !== 'function') {
    return Promise.resolve()
  }

  return new Promise((resolve) => {
    let settled = false
    let timer: ReturnType<typeof setTimeout> | null = null

    const finish = () => {
      if (settled) {
        return
      }
      settled = true
      if (timer !== null) {
        clearTimeout(timer)
      }
      resolve()
    }

    timer = setTimeout(finish, RENDER_FALLBACK_MS)
    try {
      map.once?.('render', finish)
      map.triggerRepaint?.()
    } catch {
      finish()
    }
  })
}

function wrapText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
): string[] {
  const words = text.split(/\s+/).filter(Boolean)
  if (words.length === 0) {
    return []
  }

  const lines: string[] = []
  let current = ''

  for (const word of words) {
    const candidate = current ? `${current} ${word}` : word
    if (current === '' || ctx.measureText(candidate).width <= maxWidth) {
      current = candidate
    } else {
      lines.push(current)
      current = word
    }
  }

  if (current) {
    lines.push(current)
  }

  return lines
}

function truncateText(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
): string {
  if (ctx.measureText(text).width <= maxWidth) {
    return text
  }

  let trimmed = text
  while (trimmed.length > 1 && ctx.measureText(`${trimmed}…`).width > maxWidth) {
    trimmed = trimmed.slice(0, -1)
  }

  return `${trimmed}…`
}

/**
 * Capture the rendered MapLibre canvas as a PNG blob with a semi-transparent
 * footer (attributions, local timestamp, scale bar and north arrow) plus an
 * optional title. The map is created with `preserveDrawingBuffer: true` so the
 * WebGL canvas stays readable between frames.
 */
export async function captureMapSnapshot(
  map: MapLibreMap,
  options: MapSnapshotOptions,
): Promise<Blob> {
  const renderable = map as unknown as RenderableMap
  await waitForRenderedFrame(renderable)

  const sourceCanvas = renderable.getCanvas()
  if (!sourceCanvas) {
    throw new Error('Map canvas is unavailable.')
  }

  const width = Math.round(
    Number(sourceCanvas.width) ||
      Number((sourceCanvas as unknown as { clientWidth?: number }).clientWidth) ||
      0,
  )
  const height = Math.round(
    Number(sourceCanvas.height) ||
      Number((sourceCanvas as unknown as { clientHeight?: number }).clientHeight) ||
      0,
  )
  if (width <= 0 || height <= 0) {
    throw new Error('Map canvas has no drawable size.')
  }

  const center = renderable.getCenter?.() ?? { lat: 0, lng: 0 }
  const lat = Number.isFinite(center?.lat) ? center.lat : 0
  const zoom = renderable.getZoom?.()
  const safeZoom = typeof zoom === 'number' && Number.isFinite(zoom) ? zoom : 0
  const rawRatio = renderable.getPixelRatio?.()
  const pixelRatio =
    typeof rawRatio === 'number' && Number.isFinite(rawRatio) && rawRatio > 0
      ? rawRatio
      : 1

  const output = document.createElement('canvas')
  output.width = width
  output.height = height
  const ctx = output.getContext('2d')
  if (!ctx) {
    output.width = 0
    output.height = 0
    throw new Error('2D canvas is unavailable.')
  }

  try {
    const date = options.now ?? new Date()
    const padding = 12 * pixelRatio
    const attributionFont = 11 * pixelRatio
    const metaFont = 11 * pixelRatio
    const lineHeight = 15 * pixelRatio

    ctx.drawImage(sourceCanvas, 0, 0, width, height)

    const northColumnWidth = 32 * pixelRatio
    const maxAttributionWidth = Math.max(
      40,
      width - padding * 2 - northColumnWidth,
    )
    ctx.font = `${attributionFont}px system-ui, sans-serif`
    const attributionText =
      options.attributions
        .map((entry) => entry.trim())
        .filter(Boolean)
        .join(' · ') || FALLBACK_ATTRIBUTION
    const attributionLines = wrapText(
      ctx,
      attributionText,
      maxAttributionWidth,
    ).slice(0, 4)

    const metaHeight = 36 * pixelRatio
    const barHeight =
      padding +
      attributionLines.length * lineHeight +
      metaHeight +
      padding
    const barTop = height - barHeight

    ctx.fillStyle = SNAPSHOT_BAR_BACKGROUND
    ctx.fillRect(0, barTop, width, barHeight)

    ctx.font = `${attributionFont}px system-ui, sans-serif`
    ctx.fillStyle = SNAPSHOT_TEXT_COLOR
    ctx.textAlign = 'left'
    ctx.textBaseline = 'alphabetic'
    attributionLines.forEach((line, index) => {
      ctx.fillText(
        line,
        padding,
        barTop + padding + lineHeight * (index + 1) - 3 * pixelRatio,
      )
    })

    const metaY = barTop + padding + attributionLines.length * lineHeight + 4 * pixelRatio

    ctx.font = `${metaFont}px system-ui, sans-serif`
    ctx.fillStyle = SNAPSHOT_TEXT_COLOR
    ctx.textAlign = 'left'
    ctx.textBaseline = 'middle'
    ctx.fillText(
      formatSnapshotTimestamp(date),
      padding,
      metaY + 15 * pixelRatio,
    )

    const cssWidth = width / pixelRatio
    const scale = scaleBarForZoom(
      lat,
      safeZoom,
      Math.max(48, Math.min(130, cssWidth * 0.22)),
    )
    if (scale.pixels > 0) {
      const scaleWidth = Math.max(scale.pixels * pixelRatio, 24)
      const scaleRight = width - padding - northColumnWidth
      const scaleLeft = Math.max(padding, scaleRight - scaleWidth)
      const scaleY = metaY + 28 * pixelRatio
      const tick = 4 * pixelRatio

      ctx.strokeStyle = SNAPSHOT_TEXT_COLOR
      ctx.fillStyle = SNAPSHOT_TEXT_COLOR
      ctx.lineWidth = Math.max(1, pixelRatio)
      ctx.beginPath()
      ctx.moveTo(scaleLeft, scaleY - tick)
      ctx.lineTo(scaleLeft, scaleY + tick)
      ctx.moveTo(scaleLeft, scaleY)
      ctx.lineTo(scaleRight, scaleY)
      ctx.moveTo(scaleRight, scaleY - tick)
      ctx.lineTo(scaleRight, scaleY + tick)
      ctx.stroke()

      ctx.font = `${metaFont}px system-ui, sans-serif`
      ctx.textAlign = 'center'
      ctx.textBaseline = 'alphabetic'
      ctx.fillText(
        scale.label,
        (scaleLeft + scaleRight) / 2,
        metaY + 14 * pixelRatio,
      )
    }

    // Simple north arrow on the right side of the bar.
    const northX = width - padding - 10 * pixelRatio
    const northTop = metaY + 2 * pixelRatio
    ctx.fillStyle = SNAPSHOT_TEXT_COLOR
    ctx.strokeStyle = SNAPSHOT_TEXT_COLOR
    ctx.font = `bold ${metaFont}px system-ui, sans-serif`
    ctx.textAlign = 'center'
    ctx.textBaseline = 'alphabetic'
    ctx.fillText('N', northX, northTop + 10 * pixelRatio)
    ctx.beginPath()
    ctx.moveTo(northX, northTop + 14 * pixelRatio)
    ctx.lineTo(northX, northTop + 34 * pixelRatio)
    ctx.moveTo(northX, northTop + 14 * pixelRatio)
    ctx.lineTo(northX - 5 * pixelRatio, northTop + 22 * pixelRatio)
    ctx.moveTo(northX, northTop + 14 * pixelRatio)
    ctx.lineTo(northX + 5 * pixelRatio, northTop + 22 * pixelRatio)
    ctx.stroke()

    if (options.title?.trim()) {
      const title = options.title.trim()
      const titleFont = 13 * pixelRatio
      ctx.font = `bold ${titleFont}px system-ui, sans-serif`
      const titleText = truncateText(
        ctx,
        title,
        Math.max(40, width - padding * 4),
      )
      const titleWidth = ctx.measureText(titleText).width
      const titleHeight = 28 * pixelRatio
      ctx.fillStyle = SNAPSHOT_BAR_BACKGROUND
      ctx.fillRect(
        padding,
        padding,
        Math.min(width - padding * 2, titleWidth + padding * 2),
        titleHeight,
      )
      ctx.fillStyle = SNAPSHOT_TEXT_COLOR
      ctx.textAlign = 'left'
      ctx.textBaseline = 'middle'
      ctx.fillText(
        titleText,
        padding * 2,
        padding + titleHeight / 2,
      )
    }

    const blob = await new Promise<Blob | null>((resolve) => {
      output.toBlob(resolve, 'image/png')
    })
    if (!blob) {
      throw new Error('Nie udało się wygenerować obrazu PNG.')
    }

    return blob
  } finally {
    output.width = 0
    output.height = 0
  }
}
