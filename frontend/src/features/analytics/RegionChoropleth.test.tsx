import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { LIGHT_CHART_PALETTE } from '@/theme/chartPalette'
import type {
  RegionChoroplethFeature,
  RegionChoroplethResponse,
} from '@/types/api'

import { RegionChoropleth } from './RegionChoropleth'

const regionRequests: URL[] = []

beforeEach(() => {
  regionRequests.length = 0
})

function makeFeature(
  overrides: Partial<RegionChoroplethFeature> = {},
): RegionChoroplethFeature {
  return {
    teryt_code: '02',
    name: 'dolnośląskie',
    stations: 2,
    geolocated: 1,
    channels: 1,
    geometry: {
      type: 'Polygon',
      coordinates: [
        [
          [14, 50],
          [16, 50],
          [16, 52],
          [14, 52],
          [14, 50],
        ],
      ],
    },
    ...overrides,
  }
}

function makeResponse(
  features: RegionChoroplethFeature[] = [
    makeFeature(),
    makeFeature({
      teryt_code: '14',
      name: 'mazowieckie',
      stations: 7,
      geolocated: 5,
      channels: 6,
      geometry: {
        type: 'MultiPolygon',
        coordinates: [
          [
            [
              [19, 51],
              [22, 51],
              [22, 54],
              [19, 54],
              [19, 51],
            ],
            [
              [20, 52],
              [21, 52],
              [21, 53],
              [20, 53],
              [20, 52],
            ],
          ],
        ],
      },
    }),
  ],
  level: 1 | 2 = 1,
): RegionChoroplethResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    level,
    features,
  }
}

function regionsHandler(build: () => RegionChoroplethResponse = makeResponse) {
  return http.get('/api/v1/analytics/coverage/regions', ({ request }) => {
    regionRequests.push(new URL(request.url))
    return HttpResponse.json(build())
  })
}

describe('RegionChoropleth', () => {
  it('renders the inline SVG choropleth, legend, and accessible region list with filters', async () => {
    server.use(regionsHandler())

    renderWithProviders(
      <RegionChoropleth
        filters={{ band: 'VHF', region: '14', operator: 'Operator A', source: 'RRL' }}
        selectedRegion="14"
        onSelectRegion={vi.fn()}
      />,
    )

    const map = await screen.findByRole('img', {
      name: /Mapa pokrycia województw/,
    })
    expect(map).toHaveAttribute('viewBox', '0 0 640 560')
    expect(map).toHaveClass('w-full', 'h-auto')
    expect(map.tagName.toLowerCase()).toBe('svg')

    expect(regionRequests).toHaveLength(1)
    expect(regionRequests[0]?.searchParams.get('band')).toBe('VHF')
    expect(regionRequests[0]?.searchParams.get('region')).toBe('14')
    expect(regionRequests[0]?.searchParams.get('operator')).toBe('Operator A')
    expect(regionRequests[0]?.searchParams.get('source')).toBe('RRL')

    const path02 = screen.getByTestId('choropleth-region-02')
    const path14 = screen.getByTestId('choropleth-region-14')
    expect(path02).toHaveAttribute('fill-rule', 'evenodd')
    expect(path14).toHaveAttribute('fill-rule', 'evenodd')
    expect(path02).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[2],
    )
    expect(path14).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[4],
    )
    expect(path14).toHaveAttribute('data-selected', 'true')
    expect(path02).toHaveAttribute('data-selected', 'false')
    expect(within(path02).getByText(/dolnośląskie/)).toBeInTheDocument()
    expect(within(path14).getByText(/mazowieckie/)).toBeInTheDocument()

    const legend = screen.getByTestId('choropleth-legend')
    expect(legend).toHaveAttribute('role', 'group')
    expect(legend).toHaveAttribute('aria-label', 'Legenda choropletu')
    expect(
      legend.querySelectorAll('[data-choropleth-class]'),
    ).toHaveLength(5)
    expect(within(legend).getByText('0')).toBeInTheDocument()
    expect(within(legend).getByText('75–100% maks.')).toBeInTheDocument()

    const list = screen.getByTestId('choropleth-region-list')
    const button02 = within(list).getByRole('button', {
      name: /dolnośląskie/,
    })
    const button14 = within(list).getByRole('button', {
      name: /mazowieckie/,
    })
    expect(button14).toHaveAttribute('aria-pressed', 'true')
    expect(button02).toHaveAttribute('aria-pressed', 'false')
    expect(button02).toHaveTextContent('2')
    expect(button14).toHaveTextContent('7')

    expect(
      screen.getByRole('button', { name: 'Wyczyść wybór regionu' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('radiogroup', { name: 'Metryka choropletu' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Stacje' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      screen.getByRole('radio', { name: 'Kanały' }),
    ).toHaveAttribute('aria-checked', 'false')
  })

  it('switches the metric between Stacje and Kanały and recolors without refetching', async () => {
    const user = userEvent.setup()
    server.use(regionsHandler())

    renderWithProviders(<RegionChoropleth onSelectRegion={vi.fn()} />)

    await screen.findByRole('img', { name: /Mapa pokrycia województw/ })
    const path02 = screen.getByTestId('choropleth-region-02')
    const path14 = screen.getByTestId('choropleth-region-14')
    expect(path02).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[2],
    )
    expect(path14).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[4],
    )
    expect(regionRequests).toHaveLength(1)

    await user.click(screen.getByRole('radio', { name: 'Kanały' }))

    expect(screen.getByRole('radio', { name: 'Kanały' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
    expect(path02).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[1],
    )
    expect(path14).toHaveAttribute(
      'fill',
      LIGHT_CHART_PALETTE.choropleth[4],
    )
    expect(
      screen.getByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toHaveAccessibleName(/Kanały/)
    const list = screen.getByTestId('choropleth-region-list')
    expect(
      within(list).getByRole('button', { name: /dolnośląskie/ }),
    ).toHaveTextContent('1')
    expect(
      within(list).getByRole('button', { name: /mazowieckie/ }),
    ).toHaveTextContent('6')
    expect(regionRequests).toHaveLength(1)
  })

  it('selects regions from both the SVG paths and keyboard-accessible list buttons and clears selection', async () => {
    const user = userEvent.setup()
    const onSelectRegion = vi.fn()
    server.use(regionsHandler())

    const { rerender } = renderWithProviders(
      <RegionChoropleth
        selectedRegion="14"
        onSelectRegion={onSelectRegion}
      />,
    )

    await screen.findByRole('img', { name: /Mapa pokrycia województw/ })
    fireEvent.click(screen.getByTestId('choropleth-region-02'))
    expect(onSelectRegion).toHaveBeenCalledWith('02')

    onSelectRegion.mockClear()
    const list = screen.getByTestId('choropleth-region-list')
    const button14 = within(list).getByRole('button', {
      name: /mazowieckie/,
    })
    await user.click(button14)
    expect(onSelectRegion).toHaveBeenCalledWith('14')

    onSelectRegion.mockClear()
    const button02 = within(list).getByRole('button', {
      name: /dolnośląskie/,
    })
    button02.focus()
    expect(button02).toHaveFocus()
    await user.keyboard('{Enter}')
    expect(onSelectRegion).toHaveBeenCalledWith('02')

    onSelectRegion.mockClear()
    await user.click(
      screen.getByRole('button', { name: 'Wyczyść wybór regionu' }),
    )
    expect(onSelectRegion).toHaveBeenCalledWith(undefined)

    rerender(<RegionChoropleth onSelectRegion={onSelectRegion} />)
    expect(
      screen.queryByRole('button', { name: 'Wyczyść wybór regionu' }),
    ).not.toBeInTheDocument()
  })

  it('shows the empty boundaries message when there are no features', async () => {
    server.use(regionsHandler(() => makeResponse([])))

    renderWithProviders(<RegionChoropleth onSelectRegion={vi.fn()} />)

    expect(
      await screen.findByText(
        'Brak granic administracyjnych w bazie — pokazano tabelę regionów',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('region-choropleth-svg'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('choropleth-region-list'),
    ).not.toBeInTheDocument()
  })

  it('shows loading and an error with retry that recovers', async () => {
    let attempts = 0
    server.use(
      http.get('/api/v1/analytics/coverage/regions', () => {
        attempts += 1
        if (attempts === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'failed' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeResponse())
      }),
    )

    const user = userEvent.setup()
    renderWithProviders(<RegionChoropleth onSelectRegion={vi.fn()} />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('failed')

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeInTheDocument()
    expect(attempts).toBe(2)
  })

  it('shows a loading status while the regions request is pending', async () => {
    server.use(
      http.get(
        '/api/v1/analytics/coverage/regions',
        () => new Promise<Response>(() => {}),
      ),
    )

    renderWithProviders(<RegionChoropleth onSelectRegion={vi.fn()} />)

    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
  })

  it('keeps a region in the accessible list when its geometry is invalid', async () => {
    server.use(
      regionsHandler(() =>
        makeResponse([
          makeFeature({ geometry: { type: 'Polygon', coordinates: [] } }),
        ]),
      ),
    )

    renderWithProviders(<RegionChoropleth onSelectRegion={vi.fn()} />)

    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('choropleth-region-02'),
    ).not.toBeInTheDocument()
    const list = screen.getByTestId('choropleth-region-list')
    expect(
      within(list).getByRole('button', { name: /dolnośląskie/ }),
    ).toBeInTheDocument()
  })

  it('switches to county level, fetches level=2 with filters, and selects a 4-digit code', async () => {
    const user = userEvent.setup()
    const onSelectRegion = vi.fn()
    const onLevelChange = vi.fn()
    const countyFeature = makeFeature({
      teryt_code: '1465',
      name: 'Warszawa',
      stations: 4,
      geolocated: 4,
      channels: 8,
    })
    server.use(
      http.get('/api/v1/analytics/coverage/regions', ({ request }) => {
        const url = new URL(request.url)
        regionRequests.push(url)
        return HttpResponse.json(
          url.searchParams.get('level') === '2'
            ? makeResponse([countyFeature], 2)
            : makeResponse(),
        )
      }),
    )

    renderWithProviders(
      <RegionChoropleth
        filters={{ band: 'VHF', region: '1465' }}
        selectedRegion="1465"
        onSelectRegion={onSelectRegion}
        onLevelChange={onLevelChange}
      />,
    )

    await screen.findByRole('img', { name: /Mapa pokrycia województw/ })
    expect(
      screen.getByRole('radiogroup', { name: 'Poziom choropletu' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Województwa' }),
    ).toHaveAttribute('aria-checked', 'true')

    await user.click(screen.getByRole('radio', { name: 'Powiaty' }))

    await waitFor(() => {
      expect(
        regionRequests.some(
          (url) =>
            url.searchParams.get('level') === '2' &&
            url.searchParams.get('band') === 'VHF' &&
            url.searchParams.get('region') === '1465',
        ),
      ).toBe(true)
    })
    expect(onLevelChange).toHaveBeenCalledWith(2)
    expect(
      screen.getByRole('radio', { name: 'Powiaty' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      await screen.findByRole('img', { name: /Mapa pokrycia powiatów/ }),
    ).toBeVisible()
    const path = screen.getByTestId('choropleth-region-1465')
    expect(path).toHaveAttribute('fill-rule', 'evenodd')
    expect(within(path).getByText(/Warszawa/)).toBeInTheDocument()

    const list = screen.getByTestId('choropleth-region-list')
    expect(list).toHaveAttribute('aria-label', 'Powiaty na mapie')
    const button = within(list).getByRole('button', { name: /Warszawa/ })
    expect(button).toHaveAttribute('aria-pressed', 'true')
    expect(button).toHaveTextContent('4')

    onSelectRegion.mockClear()
    await user.click(button)
    expect(onSelectRegion).toHaveBeenCalledWith('1465')
    fireEvent.click(path)
    expect(onSelectRegion).toHaveBeenCalledWith('1465')

    await user.click(screen.getByRole('radio', { name: 'Województwa' }))
    expect(onLevelChange).toHaveBeenLastCalledWith(1)
  })

  it('supports a controlled level=2 request and reports county boundaries fallback', async () => {
    server.use(
      http.get('/api/v1/analytics/coverage/regions', ({ request }) => {
        const url = new URL(request.url)
        regionRequests.push(url)
        return HttpResponse.json(makeResponse([], 2))
      }),
    )

    renderWithProviders(
      <RegionChoropleth level={2} onSelectRegion={vi.fn()} />,
    )

    expect(
      await screen.findByText(
        'Brak granic powiatów w bazie — pokazano tabelę regionów',
      ),
    ).toBeInTheDocument()
    expect(regionRequests).toHaveLength(1)
    expect(regionRequests[0]?.searchParams.get('level')).toBe('2')
    expect(
      screen.queryByTestId('region-choropleth-svg'),
    ).not.toBeInTheDocument()
  })

  it('renders a full county set accessibly without recomputing on metric switches', async () => {
    const user = userEvent.setup()
    const counties = Array.from({ length: 380 }, (_, index) => {
      const code = String(1000 + index).padStart(4, '0')
      const lon = 14 + (index % 20) * 0.1
      const lat = 49 + Math.floor(index / 20) * 0.1
      return makeFeature({
        teryt_code: code,
        name: `powiat-${index + 1}`,
        stations: index,
        geolocated: Math.floor(index / 2),
        channels: index * 2,
        geometry: {
          type: 'Polygon',
          coordinates: [
            [
              [lon, lat],
              [lon + 0.05, lat],
              [lon + 0.05, lat + 0.05],
              [lon, lat + 0.05],
              [lon, lat],
            ],
          ],
        },
      })
    })
    server.use(
      http.get('/api/v1/analytics/coverage/regions', () =>
        HttpResponse.json(makeResponse(counties, 2)),
      ),
    )

    renderWithProviders(
      <RegionChoropleth level={2} onSelectRegion={vi.fn()} />,
    )

    await screen.findByRole('img', { name: /Mapa pokrycia powiatów/ })
    expect(
      screen.getAllByTestId(/^choropleth-region-\d{4}$/),
    ).toHaveLength(380)
    const list = screen.getByTestId('choropleth-region-list')
    expect(within(list).getAllByRole('button')).toHaveLength(380)
    expect(list).toHaveClass('overflow-y-auto')

    await user.click(screen.getByRole('radio', { name: 'Kanały' }))
    expect(
      screen.getByRole('img', { name: /Mapa pokrycia powiatów — Kanały/ }),
    ).toBeVisible()
  })
})
