import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { screen, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { renderWithProviders } from '@/test/render'
import type { NetworkTrendSeries } from '@/types/api'

import { TrendChart } from './TrendChart'

function makeSeries(
  overrides: Partial<NetworkTrendSeries> = {},
): NetworkTrendSeries {
  return {
    metric: 'declared_ixp_speed_mbps',
    entity_type: 'IXP',
    entity_key: '10',
    unit: 'Mbps',
    points: [
      { period_date: '2026-10-01', value: 120000 },
      { period_date: '2026-11-01', value: 130000 },
      { period_date: '2026-12-01', value: 140000 },
    ],
    ...overrides,
  }
}

describe('TrendChart', () => {
  it('renders a pure SVG line chart with readable axes, title, aria summary and details table', () => {
    renderWithProviders(
      <TrendChart
        series={makeSeries()}
        from="2026-09-15"
        to="2026-12-14"
      />,
    )

    const chart = screen.getByRole('img', {
      name: 'Deklarowana prędkość IXP (Gb/s) — IXP 10: 3 punkty, zakres 15.09.2026–14.12.2026, najnowsza wartość 140 Gb/s',
    })
    expect(chart.tagName.toLowerCase()).toBe('svg')
    expect(chart).toHaveAttribute('viewBox', '0 0 720 300')
    expect(chart.querySelector('title')?.textContent).toContain(
      'Deklarowana prędkość IXP (Gb/s)',
    )
    expect(chart.querySelector('title')?.textContent).toContain('IXP 10')
    expect(chart.querySelector('title')?.textContent).toContain('140 Gb/s')

    // Series line with one accessible marker per point.
    const line = chart.querySelector('polyline[data-series="trend"]')
    expect(line).not.toBeNull()
    expect(line?.getAttribute('points')?.split(' ')).toHaveLength(3)
    const markers = chart.querySelectorAll('circle[data-series="trend-point"]')
    expect(markers).toHaveLength(3)

    // Axis ticks and Polish date labels.
    expect(within(chart).getByText('Gb/s')).toBeInTheDocument()
    expect(within(chart).getByText('Data')).toBeInTheDocument()
    expect(within(chart).getByText('01.10.2026')).toBeInTheDocument()
    expect(within(chart).getByText('01.11.2026')).toBeInTheDocument()
    expect(within(chart).getByText('01.12.2026')).toBeInTheDocument()
    expect(within(chart).getByText('140')).toBeInTheDocument()
    expect(within(chart).getByText('70')).toBeInTheDocument()

    // Figure caption and accessible tabular data disclosure.
    expect(
      screen.getByText(/Deklarowana prędkość IXP \(Gb\/s\) · IXP 10/),
    ).toBeInTheDocument()
    const details = document.querySelector('details')
    expect(details).not.toBeNull()
    expect(details?.hasAttribute('open')).toBe(false)
    expect(within(details!).getByText('Dane tabelaryczne')).toBeInTheDocument()
    const table = within(details!).getByRole('table', {
      name: /Dane tabelaryczne — Deklarowana prędkość IXP \(Gb\/s\)/,
    })
    expect(
      within(table)
        .getAllByRole('columnheader')
        .map((header) => header.textContent),
    ).toEqual(['Data', 'Wartość', 'Jednostka'])
    const rows = within(table).getAllByTestId('trend-chart-row')
    expect(rows).toHaveLength(3)
    expect(within(rows[0]!).getByText('01.10.2026')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('120 Gb/s')).toBeInTheDocument()
    expect(within(rows[0]!).getByText('Gb/s')).toBeInTheDocument()
    expect(within(rows[2]!).getByText('01.12.2026')).toBeInTheDocument()
    expect(within(rows[2]!).getByText('140 Gb/s')).toBeInTheDocument()
  })

  it('renders only a marker for a single point without fabricating a flat line', () => {
    renderWithProviders(
      <TrendChart
        series={makeSeries({
          metric: 'routes_active',
          entity_type: 'SOURCE',
          entity_key: 'ROUTEVIEWS',
          unit: 'count',
          points: [{ period_date: '2026-12-01', value: 128 }],
        })}
      />,
    )

    const chart = screen.getByRole('img', {
      name: /Aktywne trasy \(liczba\) — Źródło ROUTEVIEWS: 1 punkt, zakres 01\.12\.2026–01\.12\.2026, najnowsza wartość 128/,
    })
    expect(
      chart.querySelector('polyline[data-series="trend"]'),
    ).toBeNull()
    expect(chart.querySelectorAll('circle[data-series="trend-point"]')).toHaveLength(
      1,
    )
    expect(within(chart).getByText('liczba')).toBeInTheDocument()
    const table = screen.getByRole('table')
    expect(within(table).getAllByTestId('trend-chart-row')).toHaveLength(1)
    expect(within(table).getByText('128')).toBeInTheDocument()
    expect(within(table).getByText('liczba')).toBeInTheDocument()
  })

  it('renders an EmptyState instead of a chart when there are no points', () => {
    renderWithProviders(
      <TrendChart
        series={makeSeries({
          points: [],
        })}
      />,
    )

    expect(screen.getByTestId('trend-chart-empty')).toBeInTheDocument()
    expect(screen.getByText('Brak danych trendu')).toBeInTheDocument()
    expect(
      screen.getByText('Brak punktów w wybranym okresie.'),
    ).toBeInTheDocument()
    expect(screen.queryByRole('img')).not.toBeInTheDocument()
    expect(document.querySelector('details')).toBeNull()
    expect(
      screen.queryByRole('table', { name: /Dane tabelaryczne/ }),
    ).not.toBeInTheDocument()
  })

  it('treats non-finite points as empty data and formats other units safely', () => {
    const { rerender } = renderWithProviders(
      <TrendChart
        series={makeSeries({
          metric: 'coverage_5g_pct',
          entity_type: 'COVERAGE',
          entity_key: 'PL',
          unit: 'percent_median_units',
          points: [{ period_date: '2026-12-01', value: Number.NaN }],
        })}
      />,
    )
    expect(screen.getByTestId('trend-chart-empty')).toBeInTheDocument()

    rerender(
      <TrendChart
        series={makeSeries({
          metric: 'coverage_5g_pct',
          entity_type: 'COVERAGE',
          entity_key: 'PL',
          unit: 'percent_median_units',
          points: [
            { period_date: '2026-11-01', value: 72 },
            { period_date: '2026-12-01', value: 75.5 },
          ],
        })}
      />,
    )
    const chart = screen.getByRole('img', { name: /Pokrycie 5G \(%\)/ })
    expect(within(chart).getByText('%')).toBeInTheDocument()
    const table = screen.getByRole('table')
    const rows = within(table).getAllByTestId('trend-chart-row')
    expect(within(rows[1]!).getByText('75,5%')).toBeInTheDocument()
    expect(within(table).getAllByText('%')).toHaveLength(2)
  })

  it('spaces points by actual period_date distance and anchors edge ticks inside the viewBox', () => {
    renderWithProviders(
      <TrendChart
        series={makeSeries({
          metric: 'routes_active',
          entity_type: 'SOURCE',
          entity_key: 'ROUTEVIEWS',
          unit: 'count',
          points: [
            { period_date: '2026-10-01', value: 10 },
            { period_date: '2026-10-03', value: 20 },
            { period_date: '2026-10-11', value: 30 },
          ],
        })}
      />,
    )

    const chart = screen.getByRole('img', {
      name: /Aktywne trasy \(liczba\) — Źródło ROUTEVIEWS/,
    })
    const circles = [
      ...chart.querySelectorAll('circle[data-series="trend-point"]'),
    ]
    expect(circles).toHaveLength(3)
    const xs = circles.map((circle) => Number(circle.getAttribute('cx')))
    // 2 days of 10 elapsed days => 20% of the plot width, not 50%.
    expect(xs[0]).toBeCloseTo(64, 1)
    expect(xs[2]).toBeCloseTo(700, 1)
    expect((xs[1]! - xs[0]!) / (xs[2]! - xs[0]!)).toBeCloseTo(0.2, 2)
    expect(xs[1]).toBeCloseTo(64 + 0.2 * 636, 1)

    const firstTick = within(chart).getByText('01.10.2026')
    const lastTick = within(chart).getByText('11.10.2026')
    expect(firstTick).toHaveAttribute('text-anchor', 'start')
    expect(lastTick).toHaveAttribute('text-anchor', 'end')
    expect(Number(firstTick.getAttribute('x'))).toBeCloseTo(64, 1)
    expect(Number(lastTick.getAttribute('x'))).toBeCloseTo(700, 1)
  })

  it('uses pure SVG without any chart library or new dependency', () => {
    const source = readFileSync(
      resolve(process.cwd(), 'src/features/network/TrendChart.tsx'),
      'utf8',
    )
    expect(source).toContain('<svg')
    expect(source).toContain('role="img"')
    expect(source).not.toMatch(
      /from\s+['"](?:recharts|chart\.js|react-chartjs-2|d3|victory|plotly|@nivo|echarts|apexcharts)/i,
    )
    expect(source).not.toMatch(/require\(['"](?:recharts|chart\.js|d3|victory|echarts)/i)

    const packageJson = JSON.parse(
      readFileSync(resolve(process.cwd(), 'package.json'), 'utf8'),
    ) as { dependencies?: Record<string, string>; devDependencies?: Record<string, string> }
    const allDeps = {
      ...(packageJson.dependencies ?? {}),
      ...(packageJson.devDependencies ?? {}),
    }
    for (const forbidden of [
      'recharts',
      'chart.js',
      'react-chartjs-2',
      'd3',
      'victory',
      'plotly.js',
      'echarts',
      'apexcharts',
    ]) {
      expect(allDeps[forbidden], forbidden).toBeUndefined()
    }
  })
})
