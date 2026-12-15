import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useState } from 'react'
import { Route, Routes, useLocation } from 'react-router-dom'

import { LayerManager } from '@/features/map/LayerManager'
import { defaultMapLayersWith } from '@/features/map/mapSearch'
import { createDefaultMapFilters } from '@/features/map/mapUiState'
import { server } from '@/test/msw'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { getRenderedMapUi, renderWithProviders } from '@/test/render'
import { getChartPalette } from '@/theme/chartPalette'
import { ThemeToggle } from '@/theme/ThemeToggle'
import type {
  PropagationSeriesResponse,
  PropagationSummary,
} from '@/types/api'

import App from '@/App'
import { PropagationPage } from './PropagationPage'
import {
  DRAP_HAF_COLOR,
  DRAP_HAF_LEGEND_LABEL,
  DRAP_LEGEND,
  buildDrapGridUrl,
  drapColorForHaf,
  drapPopupHtml,
} from './drapLayer'
import { useDrapGrid } from './usePropagation'
import { formatPfu, kpColour, xrayClassFromFlux } from './format'
import { Sparkline } from './Sparkline'

const AS_OF = '2026-12-04T09:20:00Z'
const ALERT_AT = '2026-12-04T08:45:00Z'

const mapViewProps = vi.hoisted(() => ({
  current: null as Record<string, unknown> | null,
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: () => void }>,
    ) {
      // eslint-disable-next-line react-hooks/immutability
      mapViewProps.current = props
      React.useImperativeHandle(ref, () => ({ flyTo: () => {} }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

function LocationSearchProbe() {
  const location = useLocation()

  return <span data-testid="location-search">{location.search}</span>
}

const summaryRequests: URL[] = []
const seriesRequests: URL[] = []
const gridRequests: URL[] = []

function makeSummary(): PropagationSummary {
  return {
    source_key: 'NOAA_SWPC',
    generated_at: '2026-12-04T09:40:00Z',
    geomagnetic: {
      source_key: 'NOAA_SWPC',
      as_of: AS_OF,
      stale: false,
      kp_estimated: 5.33,
      kp_estimated_at: '2026-12-04T09:20:00Z',
      kp_3h: 4.67,
      kp_3h_valid_at: '2026-12-04T06:00:00Z',
    },
    scales: {
      source_key: 'NOAA_SWPC',
      as_of: '2026-12-04T09:30:00Z',
      stale: false,
      valid_on: '2026-12-04',
      lead_day: 0,
      r_scale: 0,
      r_text: 'none',
      s_scale: 0,
      s_text: 'none',
      g_scale: 0,
      g_text: 'none',
    },
    solar_wind: {
      source_key: 'NOAA_SWPC',
      as_of: AS_OF,
      stale: false,
      speed_kms: 558,
      density_pcm3: 6.4,
      bt_nt: 10,
      bz_nt: -5.2,
    },
    xray: {
      source_key: 'NOAA_SWPC',
      as_of: AS_OF,
      stale: false,
      class: 'B7.6',
      flux_wm2: 6e-7,
    },
    proton: {
      source_key: 'NOAA_SWPC',
      as_of: AS_OF,
      stale: false,
      ge10mev_pfu: 0.228,
    },
    drap: {
      source_key: 'NOAA_SWPC',
      as_of: '2026-12-04T09:31:00Z',
      stale: false,
      poland_haf_max_mhz: 1.1,
      poland_haf_mean_mhz: 0.925,
    },
    f107: {
      source_key: 'NOAA_SWPC',
      as_of: '2026-12-03T20:00:00Z',
      stale: false,
      sfu: 127,
    },
    alerts: {
      source_key: 'NOAA_SWPC',
      as_of: ALERT_AT,
      stale: false,
      alerts: [
        {
          id: 1,
          product_id: 'ALTTP2',
          issue_datetime: ALERT_AT,
          message_code: 'ALT',
          serial_number: '123',
          message: 'Test alert watch',
          fetched_at: '2026-12-04T08:46:00Z',
        },
      ],
    },
  }
}

const DEFAULT_SERIES: Record<
  string,
  { values: number[]; component?: string }
> = {
  kp_3h: { values: [2.3, 3.1, 4.0, 4.67] },
  solar_wind_speed: { values: [430, 470, 520, 558] },
  solar_wind_density: { values: [4.1, 5.0, 5.8, 6.4] },
  imf_bt: { values: [8, 9, 11, 10] },
  imf_bz_gsm: { values: [2, -1, -4, -5.2] },
  xray_flux: { component: '0.1-0.8nm', values: [2e-7, 4e-7, 6e-7] },
  proton_flux: { component: '>=10 MeV', values: [0.1, 0.15, 0.228] },
  f107: { component: '2800MHz', values: [120, 124, 127] },
  solar_cycle_ssn_smoothed: { component: 'monthly', values: [80, 90, 100] },
}

function makeSeries(
  product: string,
  values: number[],
  options: { component?: string; hours?: number; stale?: boolean } = {},
): PropagationSeriesResponse {
  const start = Date.parse('2026-12-04T05:00:00Z')
  const items = values.map((value, index) => ({
    id: index + 1,
    product,
    component: options.component ?? '',
    valid_at: new Date(start + index * 60 * 60 * 1000).toISOString(),
    value,
    unit: 'unitless',
    quality: 'observed',
    issued_at: null,
    fetched_at: '2026-12-04T09:30:00Z',
  }))

  return {
    source_key: 'NOAA_SWPC',
    generated_at: '2026-12-04T09:35:00Z',
    product,
    component: options.component ?? null,
    hours: options.hours ?? 24,
    limit: 5000,
    returned: items.length,
    truncated: false,
    as_of: items.at(-1)?.valid_at ?? null,
    stale: options.stale ?? false,
    items,
  }
}

type SeriesFactory = (
  product: string,
  hours: number,
) => PropagationSeriesResponse

const defaultSeriesFactory: SeriesFactory = (product, hours) => {
  const definition = DEFAULT_SERIES[product]
  return definition
    ? makeSeries(product, definition.values, {
        component: definition.component,
        hours,
      })
    : makeSeries(product, [], { hours })
}

function installHandlers(
  summary: PropagationSummary,
  seriesFactory: SeriesFactory = defaultSeriesFactory,
  options: {
    failSummary?: () => boolean
    failSeries?: (product: string) => boolean
  } = {},
) {
  server.use(
    http.get('/api/v1/propagation/summary', ({ request }) => {
      summaryRequests.push(new URL(request.url))
      if (options.failSummary?.()) {
        return HttpResponse.json(
          { error: { code: 'internal', message: 'summary failed' } },
          { status: 500 },
        )
      }
      return HttpResponse.json(summary)
    }),
    http.get('/api/v1/propagation/observations', ({ request }) => {
      const url = new URL(request.url)
      seriesRequests.push(url)
      const product = url.searchParams.get('product') ?? ''
      const hours = Number(url.searchParams.get('hours') ?? 24)
      if (options.failSeries?.(product)) {
        return HttpResponse.json(
          { error: { code: 'internal', message: `${product} failed` } },
          { status: 500 },
        )
      }
      return HttpResponse.json(seriesFactory(product, hours))
    }),
  )
}

beforeEach(() => {
  summaryRequests.length = 0
  seriesRequests.length = 0
  gridRequests.length = 0
  mapViewProps.current = null
  window.localStorage.clear()
  document.documentElement.className = ''
})

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function DrapGridProbe() {
  const [enabled, setEnabled] = useState(false)
  const query = useDrapGrid(enabled)

  return (
    <div>
      <button type="button" onClick={() => setEnabled(true)}>
        Włącz D-RAP
      </button>
      <span data-testid="drap-probe-status">
        {query.data ? `count:${query.data.count}` : 'pending'}
      </span>
    </div>
  )
}

describe('Propagation page', () => {
  it('renders complete HF cards, charts, alerts and the NOAA attribution', async () => {
    installHandlers(makeSummary())
    renderWithProviders(<PropagationPage />)

    expect(await screen.findByTestId('propagation-page')).toBeInTheDocument()

    const hero = await screen.findByTestId('hf-conditions-hero')
    expect(hero).toHaveTextContent('Spokojne warunki HF')
    expect(hero).toHaveTextContent('Kp 4,7')
    expect(hero).toHaveTextContent('B7.6')
    expect(hero).toHaveTextContent('0,23 pfu')
    expect(hero).toHaveTextContent('1,1 MHz')

    const geomagnetic = screen.getByTestId('geomagnetic-card')
    expect(geomagnetic).toHaveTextContent('Kp 3h (oficjalny)')
    expect(geomagnetic).toHaveTextContent('Kp 1m (szacowany)')
    expect(geomagnetic).toHaveTextContent('4,7')
    expect(geomagnetic).toHaveTextContent('5,3')
    expect(geomagnetic).toHaveTextContent('Stan na: 04.12.2026 09:30 UTC')
    expect(within(geomagnetic).queryByTestId('stale-badge')).toBeNull()

    expect(screen.getByTestId('solar-wind-card')).toHaveTextContent('558 km/s')
    expect(screen.getByTestId('solar-wind-card')).toHaveTextContent(
      'Bz południowy',
    )
    expect(screen.getByTestId('xray-card')).toHaveTextContent('B7.6')
    expect(screen.getByTestId('xray-card')).toHaveTextContent('R0')
    expect(screen.getByTestId('proton-card')).toHaveTextContent('0,23 pfu')
    expect(screen.getByTestId('proton-card')).toHaveTextContent('S0')

    const drap = screen.getByTestId('drap-card')
    expect(drap).toHaveTextContent('1,1 MHz')
    expect(drap).toHaveTextContent('0,9 MHz')
    expect(drap).toHaveTextContent('HAF for 1 dB absorption (MHz)')

    expect(screen.getByTestId('solar-cycle-card')).toHaveTextContent('127 sfu')
    expect(screen.getByTestId('alerts-card')).toHaveTextContent('ALTTP2')
    expect(screen.getByTestId('alerts-card')).toHaveTextContent(
      'Test alert watch',
    )

    expect(
      screen.getByTestId('propagation-attribution'),
    ).toHaveTextContent(
      'Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.',
    )

    await waitFor(() => {
      expect(screen.getByTestId('kp-sparkline')).toBeInTheDocument()
      expect(
        screen.getByTestId('kp-sparkline').querySelector('polyline'),
      ).not.toBeNull()
    })

    const kpRequest = seriesRequests.find(
      (url) => url.searchParams.get('product') === 'kp_3h',
    )
    expect(kpRequest?.searchParams.get('hours')).toBe('72')
    const windRequest = seriesRequests.find(
      (url) => url.searchParams.get('product') === 'solar_wind_speed',
    )
    expect(windRequest?.searchParams.get('hours')).toBe('24')
    const xrayRequest = seriesRequests.find(
      (url) => url.searchParams.get('product') === 'xray_flux',
    )
    expect(xrayRequest?.searchParams.get('hours')).toBe('24')
    expect(summaryRequests).toHaveLength(1)
  })

  it('shows as_of and a stale badge on only the stale card', async () => {
    const summary = makeSummary()
    summary.xray = {
      ...summary.xray,
      stale: true,
      as_of: '2026-12-04T07:00:00Z',
    }
    installHandlers(summary)
    renderWithProviders(<PropagationPage />)

    await screen.findByTestId('xray-card')
    const xray = screen.getByTestId('xray-card')

    expect(within(xray).getByTestId('stale-badge')).toHaveTextContent(
      'Nieaktualne',
    )
    expect(xray).toHaveTextContent('Stan na: 04.12.2026 09:30 UTC')
    expect(
      within(screen.getByTestId('proton-card')).queryByTestId('stale-badge'),
    ).toBeNull()
  })

  it('marks a card stale when a displayed scale snapshot is stale', async () => {
    const summary = makeSummary()
    summary.scales = {
      ...summary.scales,
      stale: true,
      as_of: '2026-12-04T09:35:00Z',
    }
    installHandlers(summary)
    renderWithProviders(<PropagationPage />)

    await screen.findByTestId('xray-card')
    const xray = screen.getByTestId('xray-card')

    expect(within(xray).getByTestId('stale-badge')).toHaveTextContent(
      'Nieaktualne',
    )
    expect(xray).toHaveTextContent('Stan na: 04.12.2026 09:35 UTC')
  })

  it('marks the solar-cycle card stale when the SSN series is stale', async () => {
    installHandlers(makeSummary(), (product, hours) => {
      const definition = DEFAULT_SERIES[product]
      if (!definition) {
        return makeSeries(product, [], { hours })
      }

      return makeSeries(product, definition.values, {
        component: definition.component,
        hours,
        stale: product === 'solar_cycle_ssn_smoothed',
      })
    })
    renderWithProviders(<PropagationPage />)

    await screen.findByTestId('solar-cycle-card')
    const solarCycle = screen.getByTestId('solar-cycle-card')

    expect(within(solarCycle).getByTestId('stale-badge')).toHaveTextContent(
      'Nieaktualne',
    )
  })

  it('renders placeholders instead of crashing when products are missing', async () => {
    const summary = makeSummary()
    summary.scales = {
      ...summary.scales,
      as_of: null,
      stale: true,
      valid_on: null,
      lead_day: null,
      r_scale: null,
      r_text: null,
      s_scale: null,
      s_text: null,
      g_scale: null,
      g_text: null,
    }
    summary.geomagnetic = {
      ...summary.geomagnetic,
      as_of: null,
      stale: true,
      kp_estimated: null,
      kp_estimated_at: null,
      kp_3h: null,
      kp_3h_valid_at: null,
    }
    summary.solar_wind = {
      ...summary.solar_wind,
      as_of: null,
      stale: true,
      speed_kms: null,
      density_pcm3: null,
      bt_nt: null,
      bz_nt: null,
    }
    summary.xray = {
      ...summary.xray,
      as_of: null,
      stale: true,
      class: null,
      flux_wm2: null,
    }
    summary.proton = {
      ...summary.proton,
      as_of: null,
      stale: true,
      ge10mev_pfu: null,
    }
    summary.drap = {
      ...summary.drap,
      as_of: null,
      stale: true,
      poland_haf_max_mhz: null,
      poland_haf_mean_mhz: null,
    }
    summary.f107 = {
      ...summary.f107,
      as_of: null,
      stale: true,
      sfu: null,
    }
    summary.alerts = {
      ...summary.alerts,
      as_of: null,
      stale: true,
      alerts: [],
    }
    installHandlers(summary, (product, hours) =>
      makeSeries(product, [], { hours }),
    )

    renderWithProviders(<PropagationPage />)

    expect(await screen.findByTestId('propagation-page')).toBeInTheDocument()
    await screen.findByTestId('xray-card')

    expect(screen.getByTestId('geomagnetic-card')).toHaveTextContent(
      'Brak danych',
    )
    expect(screen.getByTestId('hf-conditions-hero')).toHaveTextContent(
      'Brak danych do oceny warunków HF.',
    )
    expect(screen.getByTestId('solar-wind-card')).toHaveTextContent(
      'Brak danych',
    )
    expect(screen.getByTestId('xray-card')).toHaveTextContent('Brak danych')
    expect(screen.getByTestId('proton-card')).toHaveTextContent('Brak danych')
    expect(screen.getByTestId('drap-card')).toHaveTextContent('Brak danych')
    expect(screen.getByTestId('solar-cycle-card')).toHaveTextContent(
      'Brak danych',
    )
    expect(screen.getByTestId('alerts-card')).toHaveTextContent(
      'Brak alertów.',
    )
    expect(screen.getByTestId('propagation-attribution')).toBeInTheDocument()
  })

  it('navigates to the map with an explicit default-plus-D-RAP layer set', async () => {
    installHandlers(makeSummary())
    const user = userEvent.setup()

    renderWithProviders(
      <Routes>
        <Route path="/propagation" element={<PropagationPage />} />
        <Route
          path="/map"
          element={
            <>
              <div data-testid="map-route" />
              <LocationSearchProbe />
            </>
          }
        />
      </Routes>,
      { route: '/propagation' },
    )

    await screen.findByTestId('drap-card')

    await user.click(
      within(screen.getByTestId('drap-card')).getByRole('button', {
        name: 'Pokaż na mapie warstwę D-RAP',
      }),
    )

    expect(await screen.findByTestId('map-route')).toBeInTheDocument()
    const params = new URLSearchParams(
      screen.getByTestId('location-search').textContent ?? '',
    )
    expect(params.get('layers')).toBe(
      defaultMapLayersWith('drap-haf').join(','),
    )
    expect(params.has('as_of')).toBe(false)
  })

  it('keeps D-RAP enabled after the real MapPage applies the navigation URL', async () => {
    installHandlers(makeSummary())
    server.use(
      http.get('/api/v1/propagation/drap/grid', () =>
        HttpResponse.json({
          type: 'FeatureCollection',
          source_key: 'NOAA_SWPC',
          generated_at: '2026-12-04T09:40:00Z',
          as_of: '2026-12-04T09:31:00Z',
          stale: false,
          bbox: [14.1, 49, 24.2, 54.9],
          step: 1,
          count: 0,
          features: [],
        }),
      ),
    )
    const user = userEvent.setup()

    const { router } = renderWithProviders(<App />, {
      route: '/propagation',
    })

    await screen.findByTestId('drap-card')
    await user.click(
      within(screen.getByTestId('drap-card')).getByRole('button', {
        name: 'Pokaż na mapie warstwę D-RAP',
      }),
    )

    expect(await screen.findByTestId('map-view')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapViewProps.current).toMatchObject({
        asOf: null,
        filters: expect.objectContaining({
          showDrapHaf: true,
          showStations: true,
          showLinks: true,
          showAprs: false,
        }),
      })
    })
    const search = router?.state.location.search ?? ''
    expect(search).toContain('drap-haf')
    expect(search).not.toContain('as_of')
  })

  it('is reachable through the /propagation route', async () => {
    installHandlers(makeSummary())
    renderWithProviders(<App />, { route: '/propagation' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Propagacja' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('heading', { level: 2, name: 'Propagacja' }),
    ).not.toBeInTheDocument()
  })

  it('uses h2 card headings under the page h1 and h3 for the D-RAP legend', async () => {
    installHandlers(makeSummary())
    renderWithProviders(<PropagationPage />)

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Propagacja' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', {
        level: 2,
        name: 'Warunki HF teraz',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Pole geomagnetyczne' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', { level: 2, name: 'Wiatr słoneczny' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Absorpcja D-RAP nad Polską',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: DRAP_HAF_LEGEND_LABEL,
      }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expectHeadingHierarchy()
  })

  it('shows an inline error and retries only the failed series query', async () => {
    let failKp = true
    installHandlers(makeSummary(), defaultSeriesFactory, {
      failSeries: (product) => product === 'kp_3h' && failKp,
    })
    const user = userEvent.setup()

    renderWithProviders(<PropagationPage />)

    const geomagnetic = await screen.findByTestId('geomagnetic-card')
    const alert = await within(geomagnetic).findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('kp_3h failed')
    expect(
      within(geomagnetic).queryByText('Brak danych do wykresu.'),
    ).not.toBeInTheDocument()

    const solarWind = screen.getByTestId('solar-wind-card')
    await waitFor(() => {
      expect(within(solarWind).getAllByRole('img').length).toBeGreaterThan(0)
    })
    expect(screen.getByTestId('xray-sparkline')).toBeInTheDocument()
    expect(screen.getByTestId('proton-sparkline')).toBeInTheDocument()

    const speedRequestsBefore = seriesRequests.filter(
      (url) => url.searchParams.get('product') === 'solar_wind_speed',
    ).length
    const kpRequestsBefore = seriesRequests.filter(
      (url) => url.searchParams.get('product') === 'kp_3h',
    ).length

    failKp = false
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    await waitFor(() => {
      const chart = within(geomagnetic).getByTestId('kp-sparkline')
      expect(chart.querySelector('polyline')).not.toBeNull()
    })
    expect(
      seriesRequests.filter(
        (url) => url.searchParams.get('product') === 'kp_3h',
      ).length,
    ).toBe(kpRequestsBefore + 1)
    expect(
      seriesRequests.filter(
        (url) => url.searchParams.get('product') === 'solar_wind_speed',
      ).length,
    ).toBe(speedRequestsBefore)
  })

  it('shows the summary error with retry and hides raw error text', async () => {
    let failSummary = true
    installHandlers(makeSummary(), defaultSeriesFactory, {
      failSummary: () => failSummary,
    })
    const user = userEvent.setup()

    renderWithProviders(<PropagationPage />)

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('summary failed')
    expect(screen.queryByTestId('hf-conditions-hero')).not.toBeInTheDocument()
    expect(screen.queryByTestId('kp-sparkline')).not.toBeInTheDocument()

    failSummary = false
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(await screen.findByTestId('hf-conditions-hero')).toBeInTheDocument()
    expect(
      await screen.findByTestId('geomagnetic-card'),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('kp-sparkline')).toBeInTheDocument()
    })
  })

  it('repaints gauges and sparklines when the theme changes', async () => {
    installHandlers(makeSummary())
    const user = userEvent.setup()

    renderWithProviders(
      <>
        <PropagationPage />
        <ThemeToggle />
      </>,
    )

    const geomagnetic = await screen.findByTestId('geomagnetic-card')
    const sparkline = await within(geomagnetic).findByTestId('kp-sparkline')
    const line = sparkline.querySelector('polyline')
    expect(line).not.toBeNull()
    const lightSeriesStroke = line?.getAttribute('stroke')
    const gauge = screen.getByTestId('kp-gauge')
    const gaugePaths = gauge.querySelectorAll('path')
    const lightGaugeValueStroke = gaugePaths[1]?.getAttribute('stroke')
    const lightGaugeTrackStroke = gaugePaths[0]?.getAttribute('stroke')

    await user.click(
      screen.getByRole('button', { name: 'Przełącz na ciemny motyw' }),
    )

    expect(
      await screen.findByRole('button', { name: 'Przełącz na jasny motyw' }),
    ).toBeInTheDocument()
    expect(line?.getAttribute('stroke')).not.toBe(lightSeriesStroke)
    expect(gaugePaths[1]?.getAttribute('stroke')).not.toBe(
      lightGaugeValueStroke,
    )
    expect(gaugePaths[0]?.getAttribute('stroke')).not.toBe(
      lightGaugeTrackStroke,
    )
  })

  it('uses container-aware card layout and a wrapping Kp gauge', async () => {
    installHandlers(makeSummary())
    renderWithProviders(<PropagationPage />)

    const page = await screen.findByTestId('propagation-page')
    expect(page).toHaveClass('@container')
    const cardGrid = (await screen.findByTestId('geomagnetic-card'))
      .parentElement
    expect(cardGrid).toHaveClass('@5xl:grid-cols-2')
    expect(cardGrid?.className).not.toMatch(/(^|\s)lg:grid-cols-2(\s|$)/)
    const gauge = screen.getByTestId('kp-gauge')
    expect(gauge).toHaveClass('max-w-36', '@md:w-36')
    expect(gauge).not.toHaveClass('w-36')
  })
})

describe('Propagation formatting', () => {
  it('keeps small proton fluxes and official X-ray class notation', () => {
    expect(formatPfu(0.004)).toBe('0,004')
    expect(formatPfu(0.228)).toBe('0,23')
    expect(xrayClassFromFlux(6e-7)).toBe('B6.0')
    expect(xrayClassFromFlux(9.99e-6)).toBe('M1.0')
  })

  it('stretches the sparkline to the card width with a fixed height', () => {
    render(
      <Sparkline
        values={[1, 2, 3]}
        label="Testowy wykres"
        height={40}
      />,
    )

    const chart = screen.getByRole('img', { name: 'Testowy wykres' })
    expect(chart).toHaveAttribute('width', '100%')
    expect(chart).toHaveAttribute('height', '40')
    expect(chart).toHaveClass('w-full')
  })

  it('keeps the sparkline static under reduced motion and preserves its accessible label', () => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn((query: string) => ({
        matches: query === '(prefers-reduced-motion: reduce)',
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(() => false),
      })),
    )

    render(
      <Sparkline values={[1, 2, 3]} label="Testowy wykres" height={40} />,
    )

    const chart = screen.getByRole('img', { name: 'Testowy wykres' })
    const line = chart.querySelector('polyline')
    expect(line).not.toBeNull()
    expect(line?.getAttribute('style') ?? '').not.toMatch(/animation/i)
  })

  it('takes Kp band colours from the active chart palette', () => {
    const light = getChartPalette('light')
    const dark = getChartPalette('dark')

    expect(kpColour(3, light)).toBe(light.kp.quiet)
    expect(kpColour(4.5, light)).toBe(light.kp.unsettled)
    expect(kpColour(5.5, light)).toBe(light.kp.active)
    expect(kpColour(6.5, light)).toBe(light.kp.storm)
    expect(kpColour(7, light)).toBe(light.kp.severe)
    expect(kpColour(null, light)).toBe(light.kp.missing)
    expect(kpColour(4.5, light)).not.toBe(kpColour(4.5, dark))
  })
})

describe('Propagation source hygiene', () => {
  it('keeps hardcoded hex colours out of analytics and propagation sources', () => {
    const directory = dirname(fileURLToPath(import.meta.url))
    const files = [
      'PropagationPage.tsx',
      'PropagationCards.tsx',
      'PropagationCard.tsx',
      'Sparkline.tsx',
      'format.ts',
      '../analytics/AnalyticsPage.tsx',
    ]

    for (const file of files) {
      const source = readFileSync(resolve(directory, file), 'utf8')
      expect(source, file).not.toMatch(/#[0-9a-f]{3,8}\b/i)
    }
  })
})

describe('D-RAP map layer', () => {
  it('keeps the toggle off by default and turns it on', async () => {
    const user = userEvent.setup()
    renderWithProviders(<LayerManager open onOpenChange={() => {}} />)

    const toggle = screen.getByRole('checkbox', { name: 'D-RAP HAF' })
    expect(toggle).not.toBeChecked()
    expect(createDefaultMapFilters().showDrapHaf).toBe(false)

    await user.click(toggle)

    expect(toggle).toBeChecked()
    expect(getRenderedMapUi().filters.showDrapHaf).toBe(true)
  })

  it('builds the Poland grid URL with step 1', () => {
    expect(buildDrapGridUrl()).toBe(
      '/api/v1/propagation/drap/grid?bbox=14.1,49,24.2,54.9&step=1',
    )
    expect(buildDrapGridUrl('14,49,24,55', 2)).toBe(
      '/api/v1/propagation/drap/grid?bbox=14,49,24,55&step=2',
    )
  })

  it('fetches the grid only after the layer is enabled', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/v1/propagation/drap/grid', ({ request }) => {
        gridRequests.push(new URL(request.url))
        return HttpResponse.json({
          type: 'FeatureCollection',
          source_key: 'NOAA_SWPC',
          generated_at: '2026-12-04T09:40:00Z',
          as_of: '2026-12-04T09:31:00Z',
          stale: false,
          bbox: [14.1, 49, 24.2, 54.9],
          step: 1,
          count: 1,
          features: [
            {
              type: 'Feature',
              geometry: {
                type: 'Polygon',
                coordinates: [
                  [
                    [20.9, 51.9],
                    [21.1, 51.9],
                    [21.1, 52.1],
                    [20.9, 52.1],
                    [20.9, 51.9],
                  ],
                ],
              },
              properties: {
                haf_mhz: 7.2,
                lat: 52,
                lon: 21,
                valid_at: '2026-12-04T09:31:00Z',
              },
            },
          ],
        })
      }),
    )

    renderWithProviders(<DrapGridProbe />)
    expect(gridRequests).toHaveLength(0)

    await user.click(screen.getByRole('button', { name: 'Włącz D-RAP' }))

    await waitFor(() => {
      expect(screen.getByTestId('drap-probe-status')).toHaveTextContent(
        'count:1',
      )
    })

    const request = gridRequests[0]
    expect(request.pathname).toBe('/api/v1/propagation/drap/grid')
    expect(request.searchParams.get('bbox')).toBe('14.1,49,24.2,54.9')
    expect(request.searchParams.get('step')).toBe('1')
  })

  it.each([
    [0, 'rgba(0,0,0,0)'],
    [2.9, 'rgba(0,0,0,0)'],
    [3, '#facc15'],
    [4.9, '#facc15'],
    [5, '#fb923c'],
    [6.9, '#fb923c'],
    [7, '#ef4444'],
    [9.9, '#ef4444'],
    [10, '#d946ef'],
    [14.9, '#d946ef'],
    [15, '#7e22ce'],
    [30, '#7e22ce'],
  ])('maps %s MHz HAF to %s', (haf, colour) => {
    expect(drapColorForHaf(haf)).toBe(colour)
  })

  it('defines the MapLibre colour expression and the legend', () => {
    expect(DRAP_HAF_COLOR).toEqual([
      'step',
      ['get', 'haf_mhz'],
      'rgba(0,0,0,0)',
      3,
      '#facc15',
      5,
      '#fb923c',
      7,
      '#ef4444',
      10,
      '#d946ef',
      15,
      '#7e22ce',
    ])
    expect(DRAP_LEGEND.map((entry) => entry.label)).toEqual([
      '0–3',
      '3–5',
      '5–7',
      '7–10',
      '10–15',
      '15+',
    ])
  })

  it('builds a tooltip with HAF, coordinates and valid time', () => {
    const html = drapPopupHtml({
      haf_mhz: 7.2,
      lat: 52,
      lon: 21,
      valid_at: '2026-12-04T09:31:00Z',
    })

    expect(html).toContain('7,2 MHz')
    expect(html).toContain('52,0°N')
    expect(html).toContain('21,0°E')
    expect(html).toContain('04.12.2026 09:31 UTC')
  })
})
