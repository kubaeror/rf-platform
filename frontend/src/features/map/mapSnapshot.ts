import type { Map as MapLibreMap } from 'maplibre-gl'

import { scaleBarForZoom } from '@/lib/geo'

export interface MapSnapshotOptions {
  /** Attribution strings from `activeMapAttributions` (basemap always first). */
  attributions: string[]
  title?: string
  /** Optional clock override for deterministic tests. */
  now?: Date
}

const FALLBACK_ATTRIBUTION =
  '© autorzy OpenStreetMap (ODbL) · OpenFreeMap'
const SNAPSHOT_BAR_BACKGROUND = 'rgba(15, 23, 42, 0.78)'
const SNAPSHOT_TEXT_COLOR = 'rgba(248, 250, 252, 1)'
const RENDER_FALLBACK_MS = 500
const NORTH_COLUMN_WIDTH = 40
const MIN_FOOTER_MAP_FRACTION = 0.5

function pad2(value: number): string {
  return String(value).padStart(2, '0')
}

function clamp(value: number, min: number, max: number): number {
  return Math.min(Math.max(value, min), max)
}

/** Concise local-date PNG export filename, e.g. `rf-map-20261214.png`. */
export function mapExportFilename(date: Date = new Date()): string {
  const year = date.getFullYear()
  const month = pad2(date.getMonth() + 1)
  const day = pad2(date.getDate())

  return `rf-map-${year}${month}${day}.png`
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
  off?: (type: string, listener: () => void) => unknown
  triggerRepaint?: () => void
  getCanvas: () => HTMLCanvasElement
  getCenter?: () => { lat: number; lng: number }
  getZoom?: () => number
  getPixelRatio?: () => number
  getBearing?: () => number
}

function waitForRenderedFrame(map: RenderableMap): Promise<void> {
  if (typeof map.once !== 'function') {
    return Promise.resolve()
  }

  return new Promise((resolve) => {
    let settled = false
    let timer: ReturnType<typeof setTimeout> | null = null
    let subscription: { unsubscribe?: () => void } | undefined

    const finish = () => {
      if (settled) {
        return
      }
      settled = true
      if (timer !== null) {
        clearTimeout(timer)
        timer = null
      }
      try {
        map.off?.('render', finish)
      } catch {
        // Cleanup is best-effort.
      }
      try {
        const unsubscribe = subscription?.unsubscribe
        if (typeof unsubscribe === 'function') {
          unsubscribe.call(subscription)
        }
      } catch {
        // Cleanup is best-effort.
      }
      resolve()
    }

    timer = setTimeout(finish, RENDER_FALLBACK_MS)
    try {
      subscription = map.once?.('render', finish) as
        | { unsubscribe?: () => void }
        | undefined
      map.triggerRepaint?.()
    } catch {
      finish()
    }
  })
}

function breakLongWord(
  ctx: CanvasRenderingContext2D,
  word: string,
  maxWidth: number,
): string[] {
  const chunks: string[] = []
  let chunk = ''

  for (const character of word) {
    const candidate = chunk + character
    if (
      chunk !== '' &&
      ctx.measureText(candidate).width > maxWidth
    ) {
      chunks.push(chunk)
      chunk = character
    } else {
      chunk = candidate
    }
  }

  if (chunk) {
    chunks.push(chunk)
  }

  return chunks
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
    if (ctx.measureText(word).width > maxWidth) {
      if (current) {
        lines.push(current)
        current = ''
      }

      const chunks = breakLongWord(ctx, word, maxWidth)
      if (chunks.length > 0) {
        lines.push(...chunks.slice(0, -1))
        current = chunks[chunks.length - 1]!
      }
      continue
    }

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
 * footer (all active attributions, local timestamp, scale bar and bearing-aware
 * north arrow) plus an optional title. The map is created with
 * `preserveDrawingBuffer: true` so the WebGL canvas stays readable between
 * frames. Every attribution line is kept: if the footer becomes taller than
 * half the source canvas, the PNG is extended downward instead of truncating
 * legal text.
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
  const rawBearing = renderable.getBearing?.()
  const bearing =
    typeof rawBearing === 'number' && Number.isFinite(rawBearing)
      ? ((rawBearing % 360) + 360) % 360
      : 0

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
    const northColumnWidth = NORTH_COLUMN_WIDTH * pixelRatio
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
    )

    // Extra vertical room keeps the rotated north label inside the footer at
    // bearings around 180 degrees while preserving the scale/time rows.
    const metaHeight = 44 * pixelRatio
    const barHeight =
      padding +
      attributionLines.length * lineHeight +
      metaHeight +
      padding
    // Keep the map readable: extend the PNG below the map if the full legal
    // footer would cover more than half of the source canvas.
    const expandCanvas = barHeight > height * MIN_FOOTER_MAP_FRACTION
    const outputHeight = expandCanvas ? height + barHeight : height
    if (outputHeight !== height) {
      output.height = outputHeight
    }

    ctx.drawImage(sourceCanvas, 0, 0, width, height)

    const barTop = outputHeight - barHeight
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

    const metaY =
      barTop + padding + attributionLines.length * lineHeight + 4 * pixelRatio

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

    // North arrow rotated to match MapLibre's map bearing (0 = north up).
    const northX = width - padding - 16 * pixelRatio
    const northCenterY = metaY + 24 * pixelRatio
    const bearingRadians = (bearing * Math.PI) / 180
    const northDx = -Math.sin(bearingRadians)
    const northDy = -Math.cos(bearingRadians)
    const perpDx = -northDy
    const perpDy = northDx
    const arrowHalfLength = 11 * pixelRatio
    const tipX = northX + northDx * arrowHalfLength
    const tipY = northCenterY + northDy * arrowHalfLength
    const tailX = northX - northDx * arrowHalfLength
    const tailY = northCenterY - northDy * arrowHalfLength
    const headBaseX = tipX - northDx * 8 * pixelRatio
    const headBaseY = tipY - northDy * 8 * pixelRatio
    const headHalfWidth = 5 * pixelRatio

    ctx.fillStyle = SNAPSHOT_TEXT_COLOR
    ctx.strokeStyle = SNAPSHOT_TEXT_COLOR
    ctx.font = `bold ${metaFont}px system-ui, sans-serif`
    ctx.textAlign = 'center'
    ctx.textBaseline = 'middle'
    // Clamp the rotated N label to the drawable canvas so it never clips at
    // bearings where the label points toward an edge (~150–210° and ~270°).
    const northLabel = 'N'
    const northLabelHalfWidth = ctx.measureText(northLabel).width / 2
    const northLabelHalfHeight = metaFont * 0.5
    const northLabelInset = 2 * pixelRatio
    const northLabelX = clamp(
      northX + northDx * 17 * pixelRatio,
      northLabelInset + northLabelHalfWidth,
      width - northLabelInset - northLabelHalfWidth,
    )
    const northLabelY = clamp(
      northCenterY + northDy * 17 * pixelRatio,
      barTop + northLabelInset + northLabelHalfHeight,
      outputHeight - northLabelInset - northLabelHalfHeight,
    )
    ctx.fillText(northLabel, northLabelX, northLabelY)
    ctx.beginPath()
    ctx.moveTo(tailX, tailY)
    ctx.lineTo(tipX, tipY)
    ctx.moveTo(tipX, tipY)
    ctx.lineTo(
      headBaseX + perpDx * headHalfWidth,
      headBaseY + perpDy * headHalfWidth,
    )
    ctx.moveTo(tipX, tipY)
    ctx.lineTo(
      headBaseX - perpDx * headHalfWidth,
      headBaseY - perpDy * headHalfWidth,
    )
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
