import { EmptyState } from '@/components/data/empty-state'
import {
  formatFrequencyAxisHz,
  formatFrequencyCompactHz,
} from '@/lib/format'
import { useChartPalette, type ChartPalette } from '@/theme/chartPalette'
import type { ChannelSummary } from '@/types/api'

export interface ChannelSpectrumProps {
  channels: ChannelSummary[]
}

type SpectrumStatus = 'ACTIVE' | 'EXPIRED' | 'CONFIRMED_DEAD' | 'OTHER'

const STATUS_ORDER: readonly SpectrumStatus[] = [
  'ACTIVE',
  'EXPIRED',
  'CONFIRMED_DEAD',
  'OTHER',
]

const VIEWBOX_WIDTH = 640
const VIEWBOX_HEIGHT = 160
const PLOT_LEFT = 20
const PLOT_RIGHT = 620
const PLOT_TOP = 14
const PLOT_BOTTOM = 104
const AXIS_Y = 110
const TICK_Y = 138
export const SPECTRUM_TICK_FONT_SIZE = 22
export const SPECTRUM_VIEWBOX_WIDTH = VIEWBOX_WIDTH
const TICK_COUNT = 4

export interface SpectrumAxisTick {
  ratio: number
  value: number
  x: number
  anchor: 'start' | 'middle' | 'end'
  label: string
}

/**
 * Deterministic axis tick layout shared with layout regression tests.
 * Labels are concise (max one decimal digit) so four ticks stay separated at
 * the narrowest sheet width without reducing the readable font size.
 */
export function computeSpectrumAxisTicks(
  domainMin: number,
  domainMax: number,
  tickCount = TICK_COUNT,
): SpectrumAxisTick[] {
  const span = domainMax - domainMin || 1
  const plotWidth = PLOT_RIGHT - PLOT_LEFT

  return Array.from({ length: tickCount }, (_, index) => {
    const ratio = tickCount === 1 ? 0 : index / (tickCount - 1)
    const value = domainMin + ratio * span
    const x = PLOT_LEFT + ratio * plotWidth
    const anchor =
      index === 0 ? 'start' : index === tickCount - 1 ? 'end' : 'middle'

    return {
      ratio,
      value,
      x,
      anchor,
      label: formatFrequencyAxisHz(value),
    }
  })
}

function statusCategory(status: string): SpectrumStatus {
  if (
    status === 'ACTIVE' ||
    status === 'EXPIRED' ||
    status === 'CONFIRMED_DEAD'
  ) {
    return status
  }

  return 'OTHER'
}

function statusColor(
  status: SpectrumStatus,
  palette: ChartPalette,
): string {
  switch (status) {
    case 'ACTIVE':
      return palette.kp.quiet
    case 'EXPIRED':
      return palette.kp.unsettled
    case 'CONFIRMED_DEAD':
      return palette.kp.severe
    default:
      return palette.kp.missing
  }
}

function statusLabel(status: SpectrumStatus): string {
  switch (status) {
    case 'ACTIVE':
      return 'Aktywny'
    case 'EXPIRED':
      return 'Wygasły'
    case 'CONFIRMED_DEAD':
      return 'Potwierdzona likwidacja'
    default:
      return 'Inny'
  }
}

function barWidthPx(
  channel: ChannelSummary,
  domainSpan: number,
  plotWidth: number,
): number {
  if (
    channel.bandwidth_hz === null ||
    !Number.isFinite(channel.bandwidth_hz) ||
    channel.bandwidth_hz <= 0
  ) {
    return 8
  }

  const scaled = (channel.bandwidth_hz / domainSpan) * plotWidth

  return Math.max(4, Math.min(24, scaled))
}

/**
 * Dependency-free horizontal channel spectrum on a shared frequency axis.
 * Each channel is a marker coloured by status using the theme chart palette;
 * the accessible name summarises the count and range, while the channel table
 * next to it remains the complete textual source.
 */
export function ChannelSpectrum({ channels }: ChannelSpectrumProps) {
  const palette = useChartPalette()
  const validChannels = channels.filter(
    (channel) =>
      Number.isFinite(channel.freq_tx_hz) && channel.freq_tx_hz > 0,
  )

  if (validChannels.length === 0) {
    return <EmptyState title="Brak kanałów." />
  }

  const frequencies = validChannels.map((channel) => channel.freq_tx_hz)
  const minFrequency = Math.min(...frequencies)
  const maxFrequency = Math.max(...frequencies)
  const effectiveSpan =
    maxFrequency - minFrequency ||
    Math.max(maxFrequency * 0.02, 1_000)
  const padding = effectiveSpan * 0.05
  const domainMin = Math.max(0, minFrequency - padding)
  const domainMax = maxFrequency + padding
  const domainSpan = domainMax - domainMin || 1
  const plotWidth = PLOT_RIGHT - PLOT_LEFT
  const plotHeight = PLOT_BOTTOM - PLOT_TOP

  const ticks = computeSpectrumAxisTicks(domainMin, domainMax)

  const statusesPresent = STATUS_ORDER.filter((status) =>
    validChannels.some(
      (channel) => statusCategory(channel.status) === status,
    ),
  )

  const ariaLabel = `Widmo kanałów: liczba kanałów ${validChannels.length}, zakres ${formatFrequencyCompactHz(
    minFrequency,
  )} – ${formatFrequencyCompactHz(maxFrequency)}`

  return (
    <div className="flex min-w-0 flex-col gap-2">
      <svg
        role="img"
        aria-label={ariaLabel}
        viewBox={`0 0 ${VIEWBOX_WIDTH} ${VIEWBOX_HEIGHT}`}
        preserveAspectRatio="xMidYMid meet"
        className="h-auto w-full min-w-0 max-w-full overflow-visible"
      >
        <line
          x1={PLOT_LEFT}
          y1={PLOT_TOP}
          x2={PLOT_LEFT}
          y2={PLOT_BOTTOM}
          stroke={palette.gaugeTrack}
          strokeWidth={1}
          aria-hidden="true"
        />
        <line
          x1={PLOT_LEFT}
          y1={PLOT_BOTTOM}
          x2={PLOT_RIGHT}
          y2={PLOT_BOTTOM}
          stroke={palette.gaugeTrack}
          strokeWidth={1}
          aria-hidden="true"
        />
        {validChannels.map((channel, index) => {
          const ratio =
            (channel.freq_tx_hz - domainMin) / domainSpan
          const centerX = PLOT_LEFT + ratio * plotWidth
          const width = barWidthPx(channel, domainSpan, plotWidth)
          const x = Math.max(
            PLOT_LEFT,
            Math.min(PLOT_RIGHT - width, centerX - width / 2),
          )
          const category = statusCategory(channel.status)

          return (
            <rect
              key={`${channel.channel_key}-${index}`}
              data-testid="spectrum-bar"
              data-status={channel.status}
              x={x}
              y={PLOT_TOP}
              width={width}
              height={plotHeight}
              rx={2}
              fill={statusColor(category, palette)}
            />
          )
        })}
        {ticks.map((tick, index) => {
          const x = tick.x

          return (
            <g key={index}>
              <line
                x1={x}
                y1={AXIS_Y}
                x2={x}
                y2={AXIS_Y + 4}
                stroke={palette.baseline}
                strokeWidth={1}
                aria-hidden="true"
              />
              <text
                x={x}
                y={TICK_Y}
                textAnchor={tick.anchor}
                fontSize={SPECTRUM_TICK_FONT_SIZE}
                fill={palette.baseline}
              >
                {tick.label}
              </text>
            </g>
          )
        })}
      </svg>

      <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
        {statusesPresent.map((status) => (
          <span
            key={status}
            className="inline-flex min-w-0 items-center gap-1.5"
          >
            <span
              aria-hidden="true"
              className="size-2.5 shrink-0 rounded-sm"
              style={{ backgroundColor: statusColor(status, palette) }}
            />
            <span className="break-words">{statusLabel(status)}</span>
          </span>
        ))}
      </div>
    </div>
  )
}
