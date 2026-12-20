import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { LIGHT_CHART_PALETTE } from '@/theme/chartPalette'
import type { ChannelSummary } from '@/types/api'

import {
  ChannelSpectrum,
  SPECTRUM_TICK_FONT_SIZE,
  SPECTRUM_VIEWBOX_WIDTH,
  computeSpectrumAxisTicks,
} from './ChannelSpectrum'

function makeChannel(
  overrides: Partial<ChannelSummary> = {},
): ChannelSummary {
  return {
    channel_key: 'chan-a',
    freq_tx_hz: 145_500_000,
    freq_rx_hz: 145_500_000,
    bandwidth_hz: 12_500,
    emission_code: '16K0F3E',
    modulation: 'FM',
    is_digital: false,
    erp_dbw: 10,
    erp_watts: 10,
    eirp_dbm: 20,
    antenna_height_agl: 30,
    azimuth_deg: 0,
    elevation_deg: 0,
    antenna_gain_db: 3,
    polarization: 'V',
    channel_role: 'TX',
    status: 'ACTIVE',
    valid_from: '2026-01-01',
    valid_to: null,
    ...overrides,
  }
}

describe('ChannelSpectrum', () => {
  it('renders an accessible frequency plot with bars, axis ticks and legend', () => {
    const { container } = render(
      <ChannelSpectrum
        channels={[
          makeChannel({
            channel_key: 'chan-a',
            freq_tx_hz: 145_500_000,
            status: 'ACTIVE',
          }),
          makeChannel({
            channel_key: 'chan-b',
            freq_tx_hz: 448_687_500,
            status: 'EXPIRED',
          }),
        ]}
      />,
    )

    const plot = screen.getByRole('img', { name: /Widmo kanałów/ })
    expect(plot).toHaveAttribute(
      'aria-label',
      'Widmo kanałów: liczba kanałów 2, zakres 145,500 MHz – 448,6875 MHz',
    )

    const ticks = Array.from(plot.querySelectorAll('text'))
    expect(ticks).toHaveLength(4)
    const viewBoxWidth = Number(plot.getAttribute('viewBox')?.split(' ')[2])
    for (const tick of ticks) {
      expect(tick.textContent).toMatch(/MHz|GHz/)
      // At the narrowest 360px sheet the chart is ~336px wide; labels must
      // still render at roughly 11-12 CSS px instead of ~6px.
      const fontSize = Number(tick.getAttribute('font-size'))
      const renderedPx = (fontSize * 336) / viewBoxWidth
      expect(renderedPx).toBeGreaterThanOrEqual(11)
      expect(renderedPx).toBeLessThanOrEqual(13)
    }

    const bars = Array.from(
      plot.querySelectorAll('[data-testid="spectrum-bar"]'),
    ) as SVGRectElement[]
    expect(bars).toHaveLength(2)
    expect(bars[0]).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.kp.quiet,
    )
    expect(bars[1]).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.kp.unsettled,
    )

    expect(screen.getByText('Aktywny')).toBeInTheDocument()
    expect(screen.getByText('Wygasły')).toBeInTheDocument()
    expect(container.innerHTML).not.toContain('NaN')
  })

  it('renders an empty state for stations without channels', () => {
    render(<ChannelSpectrum channels={[]} />)

    expect(screen.getByText('Brak kanałów.')).toBeInTheDocument()
    expect(
      screen.queryByRole('img', { name: /Widmo kanałów/ }),
    ).not.toBeInTheDocument()
  })

  it('keeps a finite padded domain for a single channel', () => {
    render(
      <ChannelSpectrum
        channels={[makeChannel({ freq_tx_hz: 145_500_000 })]}
      />,
    )

    const plot = screen.getByRole('img', { name: /Widmo kanałów/ })
    expect(plot).toHaveAttribute(
      'aria-label',
      'Widmo kanałów: liczba kanałów 1, zakres 145,500 MHz – 145,500 MHz',
    )
    expect(
      plot.querySelectorAll('[data-testid="spectrum-bar"]'),
    ).toHaveLength(1)
    expect(plot.innerHTML).not.toContain('NaN')
    expect(plot.querySelectorAll('text')).toHaveLength(4)
  })

  it('keeps fixture axis ticks concise and collision-free at narrow widths', () => {
    const { container } = render(
      <ChannelSpectrum
        channels={[
          makeChannel({
            channel_key: 'chan-a',
            freq_tx_hz: 130_340_625,
            status: 'ACTIVE',
          }),
          makeChannel({
            channel_key: 'chan-b',
            freq_tx_hz: 241_509_375,
            status: 'ACTIVE',
          }),
          makeChannel({
            channel_key: 'chan-c',
            freq_tx_hz: 352_678_125,
            status: 'ACTIVE',
          }),
          makeChannel({
            channel_key: 'chan-d',
            freq_tx_hz: 463_846_875,
            status: 'ACTIVE',
          }),
        ]}
      />,
    )

    const plot = screen.getByRole('img', { name: /Widmo kanałów/ })
    const viewBoxWidth = Number(plot.getAttribute('viewBox')?.split(' ')[2])
    expect(viewBoxWidth).toBe(SPECTRUM_VIEWBOX_WIDTH)

    const ticks = Array.from(plot.querySelectorAll('text'))
    expect(ticks).toHaveLength(4)

    const boxes = ticks.map((tick) => {
      const label = tick.textContent ?? ''
      // Old layout emitted up to 6 decimals ("113,6653125 MHz", 15 chars).
      expect(label).toMatch(/^\d+(?:,\d)? (?:MHz|GHz)$/)
      expect(label.length).toBeLessThanOrEqual(9)

      const fontSize = Number(tick.getAttribute('font-size'))
      expect(fontSize).toBe(SPECTRUM_TICK_FONT_SIZE)
      // Conservative average glyph width (0.62em) independent of browser
      // font metrics; catches collisions even before layout in jsdom.
      const width = label.length * fontSize * 0.62
      const x = Number(tick.getAttribute('x'))
      const anchor = tick.getAttribute('text-anchor')
      const left =
        anchor === 'start'
          ? x
          : anchor === 'end'
            ? x - width
            : x - width / 2

      return { left, right: left + width }
    })

    for (const box of boxes) {
      expect(box.left).toBeGreaterThanOrEqual(0)
      expect(box.right).toBeLessThanOrEqual(viewBoxWidth)
    }
    for (let index = 1; index < boxes.length; index += 1) {
      expect(boxes[index].left).toBeGreaterThanOrEqual(
        boxes[index - 1].right,
      )
    }

    const pureTicks = computeSpectrumAxisTicks(100_000_000, 500_000_000)
    expect(pureTicks).toHaveLength(4)
    expect(pureTicks.map((tick) => tick.anchor)).toEqual([
      'start',
      'middle',
      'middle',
      'end',
    ])
    expect(pureTicks.map((tick) => tick.label)).toEqual([
      '100 MHz',
      '233,3 MHz',
      '366,7 MHz',
      '500 MHz',
    ])
    expect(container.innerHTML).not.toContain('NaN')
  })

  it('uses GHz axis labels for microwave channels', () => {
    render(
      <ChannelSpectrum
        channels={[
          makeChannel({
            freq_tx_hz: 2_400_000_000,
            status: 'ACTIVE',
          }),
          makeChannel({
            channel_key: 'chan-b',
            freq_tx_hz: 2_450_000_000,
            status: 'CONFIRMED_DEAD',
          }),
        ]}
      />,
    )

    const plot = screen.getByRole('img', { name: /Widmo kanałów/ })
    expect(plot).toHaveAttribute(
      'aria-label',
      'Widmo kanałów: liczba kanałów 2, zakres 2,4 GHz – 2,45 GHz',
    )
    const ticks = Array.from(plot.querySelectorAll('text')).map(
      (tick) => tick.textContent ?? '',
    )
    expect(ticks.some((tick) => tick.endsWith('GHz'))).toBe(true)
    expect(ticks.every((tick) => /GHz$/.test(tick))).toBe(true)
    expect(screen.getByText('Potwierdzona likwidacja')).toBeInTheDocument()
  })
})
