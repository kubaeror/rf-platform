import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeEach, describe, expect, it } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { LIGHT_CHART_PALETTE } from '@/theme/chartPalette'
import type {
  CoverageTrendPoint,
  CoverageTrendsResponse,
} from '@/types/api'

import { CoverageTrendChart } from './CoverageTrendChart'

const trendRequests: URL[] = []

beforeEach(() => {
  trendRequests.length = 0
})

function makeTrend(overrides: Partial<CoverageTrendPoint> = {}): CoverageTrendPoint {
  return {
    month: '2026-12',
    snapshot_date: '2026-12-14',
    stations: 12,
    geolocated: 9,
    channels: 20,
    ...overrides,
  }
}

function makeTrends(
  points: CoverageTrendPoint[] = [
    makeTrend({ month: '2026-10', snapshot_date: '2026-10-14', stations: 6, geolocated: 4, channels: 8 }),
    makeTrend({ month: '2026-11', snapshot_date: '2026-11-14', stations: 9, geolocated: 7, channels: 15 }),
    makeTrend(),
  ],
  overrides: Partial<CoverageTrendsResponse> = {},
): CoverageTrendsResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    points,
    ...overrides,
  }
}

function trendsHandler(build: () => CoverageTrendsResponse = makeTrends) {
  return http.get('/api/v1/analytics/coverage/trends', ({ request }) => {
    trendRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

describe('CoverageTrendChart', () => {
  it('requests the default 12 months, renders the SVG chart, legend, axes and table', async () => {
    server.use(trendsHandler())

    renderWithProviders(<CoverageTrendChart />)

    const chart = await screen.findByRole('img', {
      name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
    })
    expect(trendRequests).toHaveLength(1)
    expect(trendRequests[0]?.searchParams.get('months')).toBe('12')

    const legend = screen.getByRole('group', { name: 'Legenda wykresu' })
    expect(within(legend).getByText('Stacje')).toBeInTheDocument()
    expect(within(legend).getByText('Kanały')).toBeInTheDocument()

    expect(chart).toHaveAttribute('viewBox', '0 0 720 300')
    expect(chart).toHaveClass('w-full')
    expect(within(chart).getByText('Liczba')).toBeInTheDocument()
    expect(within(chart).getByText('Miesiąc')).toBeInTheDocument()
    expect(within(chart).getByText('2026-10')).toBeInTheDocument()
    expect(within(chart).getByText('2026-12')).toBeInTheDocument()

    const stationsLine = chart.querySelector('polyline[data-series="stations"]')
    const channelsLine = chart.querySelector('polyline[data-series="channels"]')
    expect(stationsLine?.getAttribute('stroke')).toBe(
      LIGHT_CHART_PALETTE.series.primary,
    )
    expect(channelsLine?.getAttribute('stroke')).toBe(
      LIGHT_CHART_PALETTE.series.density,
    )
    expect(chart.querySelectorAll('circle[data-series="stations-point"]')).toHaveLength(3)
    expect(chart.querySelectorAll('circle[data-series="channels-point"]')).toHaveLength(3)

    const table = screen.getByTestId('analytics-trends-table')
    const november = within(table).getByTestId('analytics-trend-row-2026-11')
    expect(november).toHaveTextContent('2026-11')
    expect(november).toHaveTextContent('2026-11-14')
    expect(november).toHaveTextContent('9')
    expect(november).toHaveTextContent('15')
    expect(within(table).getByTestId('analytics-trend-row-2026-12')).toHaveTextContent(
      '12',
    )
  })

  it('switches the requested range between 6, 12, and 24 months', async () => {
    const user = userEvent.setup()
    server.use(trendsHandler())

    renderWithProviders(<CoverageTrendChart />)

    await screen.findByRole('img', {
      name: /Trendy pokrycia — stacje i kanały \(12 miesięcy\)/,
    })

    await user.click(screen.getByRole('radio', { name: '24 miesiące' }))
    await waitFor(() => {
      expect(
        trendRequests.some(
          (url) => url.searchParams.get('months') === '24',
        ),
      ).toBe(true)
    })
    expect(
      await screen.findByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (24 miesiące)',
      }),
    ).toBeInTheDocument()
    expect(screen.getByRole('radio', { name: '24 miesiące' })).toHaveAttribute(
      'aria-checked',
      'true',
    )

    await user.click(screen.getByRole('radio', { name: '6 miesięcy' }))
    await waitFor(() => {
      expect(
        trendRequests.some(
          (url) => url.searchParams.get('months') === '6',
        ),
      ).toBe(true)
    })
    expect(
      await screen.findByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (6 miesięcy)',
      }),
    ).toBeInTheDocument()
  })

  it('shows a proper empty state when there are no trend points', async () => {
    server.use(trendsHandler(() => makeTrends([])))

    renderWithProviders(<CoverageTrendChart />)

    expect(await screen.findByText('Brak danych trendu')).toBeInTheDocument()
    expect(
      screen.queryByRole('img', { name: /Trendy pokrycia/ }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('analytics-trends-table')).not.toBeInTheDocument()
  })

  it('keeps cached chart data with an inline retry error after a failed background refresh', async () => {
    const user = userEvent.setup()
    let twelveMonthCalls = 0
    server.use(
      http.get('/api/v1/analytics/coverage/trends', ({ request }) => {
        const url = new URL(request.url)
        trendRequests.push(url)
        if (url.searchParams.get('months') === '24') {
          return HttpResponse.json(makeTrends())
        }
        twelveMonthCalls += 1
        if (twelveMonthCalls === 2) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw refresh failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeTrends())
      }),
    )

    renderWithProviders(<CoverageTrendChart />)

    await screen.findByRole('img', {
      name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
    })

    await user.click(screen.getByRole('radio', { name: '24 miesiące' }))
    await screen.findByRole('img', {
      name: 'Trendy pokrycia — stacje i kanały (24 miesiące)',
    })

    await user.click(screen.getByRole('radio', { name: '12 miesięcy' }))

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Nie udało się odświeżyć trendów pokrycia. Pokazuję ostatnie znane dane.',
    )
    expect(alert).not.toHaveTextContent('raw refresh failure')
    expect(
      screen.getByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
      }),
    ).toBeInTheDocument()
    expect(screen.getByTestId('analytics-trends-table')).toBeInTheDocument()

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() => {
      expect(screen.queryByRole('alert')).not.toBeInTheDocument()
    })
    expect(twelveMonthCalls).toBe(3)
    expect(
      screen.getByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
      }),
    ).toBeInTheDocument()
  })

  it('shows an error state and retries the request', async () => {
    const user = userEvent.setup()
    let attempts = 0
    server.use(
      http.get('/api/v1/analytics/coverage/trends', ({ request }) => {
        trendRequests.push(new URL(request.url))
        attempts += 1
        if (attempts === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'failed' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeTrends())
      }),
    )

    renderWithProviders(<CoverageTrendChart />)

    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('failed')
    const retry = screen.getByRole('button', { name: 'Spróbuj ponownie' })
    await user.click(retry)

    expect(
      await screen.findByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
      }),
    ).toBeInTheDocument()
    expect(trendRequests).toHaveLength(2)
  })
})
