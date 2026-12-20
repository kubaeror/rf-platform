import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import {
  APPROXIMATE_ROUTE_WARNING,
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
} from '@/features/network/network'
import { ThemeProvider } from '@/theme/ThemeProvider'

import { hasActiveLegends, MapLegends } from './MapLegends'
import { createDefaultMapFilters } from './mapUiState'
import {
  NETWORK_DATA_INCOMPLETE_NOTE,
} from './networkLayers'

import {
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_APPROXIMATION_NOTE,
} from './routeLayers'

function renderLegends(
  filters = createDefaultMapFilters(),
  asOf: string | null = null,
) {
  return render(
    <ThemeProvider>
      <MapLegends filters={filters} asOf={asOf} />
    </ThemeProvider>,
  )
}

describe('MapLegends', () => {
  it('shows the Maidenhead legend in historical mode while hiding data-dependent legends', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showMaidenheadGrid: true,
      showBroadcastSites: true,
    }

    expect(hasActiveLegends(filters, '2026-09-30')).toBe(true)
    renderLegends(filters, '2026-09-30')

    const gridLegend = screen.getByTestId('maidenhead-map-legend')
    expect(gridLegend).toHaveTextContent('Siatka Maidenhead')
    expect(gridLegend).toHaveTextContent('trybie historycznym')
    expect(screen.queryByTestId('dab-map-legend')).not.toBeInTheDocument()
    expect(screen.getByTestId('map-bottom-legends')).toBeInTheDocument()
  })

  it('renders no historical legends when only current-only layers are active', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showBroadcastSites: true,
      showBtsSites: true,
    }

    expect(hasActiveLegends(filters, '2026-09-30')).toBe(false)
    renderLegends(filters, '2026-09-30')
    expect(screen.queryByTestId('map-bottom-legends')).not.toBeInTheDocument()
  })

  it('shows the grid legend alongside current legends in live mode', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showMaidenheadGrid: true,
      showBroadcastSites: true,
    }

    expect(hasActiveLegends(filters, null)).toBe(true)
    renderLegends(filters, null)
    expect(screen.getByTestId('maidenhead-map-legend')).toBeInTheDocument()
    expect(screen.getByTestId('dab-map-legend')).toBeInTheDocument()
  })

  it('shows the network colour/size legend only for active current layers', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showNetworkCities: true,
      showNetworkCityBoundaries: false,
      showNetworkFacilities: true,
      showNetworkIxps: false,
    }

    expect(hasActiveLegends(filters, null)).toBe(true)
    expect(hasActiveLegends(filters, '2026-09-30')).toBe(false)

    const { rerender } = renderLegends(filters, null)
    const legend = screen.getByTestId('network-map-legend')
    expect(legend.tagName).toBe('DETAILS')
    expect(legend).toHaveTextContent('Miasta — sieć')
    expect(legend).toHaveTextContent('Centra danych i obiekty')
    expect(legend).toHaveTextContent('populacj')
    expect(legend).toHaveTextContent('dane źródłowe mogą być niepełne')
    expect(screen.getByTestId('network-cities-legend')).toBeInTheDocument()
    expect(screen.getByTestId('network-facilities-legend')).toBeInTheDocument()
    expect(screen.queryByTestId('network-city-boundaries-legend')).not.toBeInTheDocument()
    expect(screen.queryByTestId('network-ixps-legend')).not.toBeInTheDocument()

    rerender(
      <ThemeProvider>
        <MapLegends filters={filters} asOf="2026-09-30" />
      </ThemeProvider>,
    )
    expect(screen.queryByTestId('network-map-legend')).not.toBeInTheDocument()
  })

  it('shows boundary and IXP legends with attribution when those layers are active', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showNetworkCityBoundaries: true,
      showNetworkIxps: true,
    }
    renderLegends(filters, null)

    const legend = screen.getByTestId('network-map-legend')
    expect(legend).toHaveTextContent('Granice miast / obszary miejskie')
    expect(legend).toHaveTextContent('Punkty wymiany (IXP)')
    expect(legend).toHaveTextContent('typu granicy')
    expect(legend).toHaveTextContent('Granica administracyjna')
    expect(legend).toHaveTextContent('Obszar miejski')
    expect(legend).toHaveTextContent('Obszar metropolitalny')
    expect(legend).toHaveTextContent('Gmina')
    const legendText = legend.textContent ?? ''
    for (const rawCode of [
      'ADMIN',
      'URBAN_AREA',
      'METRO',
      'MUNICIPALITY',
    ]) {
      expect(legendText).not.toContain(rawCode)
    }
    expect(legend).toHaveTextContent('Deklarowana pojemność portów IXP')
    expect(legend).toHaveTextContent(NETWORK_DATA_INCOMPLETE_NOTE)
    expect(legend).toHaveTextContent('GeoNames')
    expect(legend).toHaveTextContent('PeeringDB')
  })

  it('shows Polish route, cable and landing legends only while active and current', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showFiberRoutes: true,
      showSubmarineCables: false,
      showSubmarineLandings: true,
    }

    expect(hasActiveLegends(filters, null)).toBe(true)
    expect(hasActiveLegends(filters, '2026-09-30')).toBe(false)

    const { rerender } = renderLegends(filters, null)
    const legend = screen.getByTestId('network-routes-map-legend')
    expect(legend.tagName).toBe('DETAILS')
    expect(legend).toHaveTextContent(
      'Światłowody lądowe i punkty lądowania kabli',
    )
    expect(legend).not.toHaveTextContent('Światłowody i kable podmorskie')
    const fiber = screen.getByTestId('fiber-routes-legend')
    expect(fiber).toHaveTextContent('Światłowody lądowe')
    expect(fiber).toHaveTextContent('Linia ciągła')
    expect(fiber).toHaveTextContent('Linia przerywana')
    expect(fiber).toHaveTextContent('przybliżenie miasto–miasto')
    expect(fiber).not.toHaveTextContent(ROUTE_APPROXIMATION_NOTE)

    const landings = screen.getByTestId('submarine-landings-legend')
    expect(landings).toHaveTextContent('Punkty lądowania kabli')
    expect(landings).toHaveTextContent('Punkt lądowania kabla')
    expect(landings).toHaveTextContent('Dokładna publiczna')
    expect(landings).toHaveTextContent('Przybliżona')
    expect(landings).toHaveTextContent('Miasto')
    expect(landings).toHaveTextContent('Nieznana')
    expect(landings).toHaveTextContent('Punkt zewnętrzny — poza Europą')
    expect(landings).not.toHaveTextContent('EXACT_PUBLIC')
    expect(landings).not.toHaveTextContent('APPROXIMATE')

    expect(screen.queryByTestId('submarine-cables-legend')).not.toBeInTheDocument()
    const legendText = legend.textContent ?? ''
    expect(legend).toHaveTextContent('OpenStreetMap')
    expect(legend).toHaveTextContent('EMODnet')
    expect(legend).toHaveTextContent('Wikidata')
    expect(legend).toHaveTextContent(OPEN_FIBRE_DATA_ATTRIBUTION_NOTE)
    expect(legend).toHaveTextContent(ROUTE_APPROXIMATION_NOTE)
    expect(legendText.split(OPEN_FIBRE_DATA_ATTRIBUTION_NOTE)).toHaveLength(2)
    expect(legendText.split(ROUTE_APPROXIMATION_NOTE)).toHaveLength(2)

    rerender(
      <ThemeProvider>
        <MapLegends filters={filters} asOf="2026-09-30" />
      </ThemeProvider>,
    )
    expect(
      screen.queryByTestId('network-routes-map-legend'),
    ).not.toBeInTheDocument()
  })

  it('shows the submarine cable legend with dashed approximations when active', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showSubmarineCables: true,
    }
    renderLegends(filters, null)

    const legend = screen.getByTestId('network-routes-map-legend')
    expect(legend).toHaveTextContent('Kable podmorskie')
    expect(legend).toHaveTextContent(APPROXIMATE_ROUTE_WARNING)
    const cable = screen.getByTestId('submarine-cables-legend')
    expect(cable).toHaveTextContent('Linia przerywana')
    expect(cable).not.toHaveTextContent(APPROXIMATE_ROUTE_WARNING)
  })

  it('shows only landing-point legend copy and the landing title when only landings are active', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showSubmarineLandings: true,
    }
    renderLegends(filters, null)

    const legend = screen.getByTestId('network-routes-map-legend')
    expect(legend).toHaveTextContent('Punkty lądowania kabli')
    expect(legend).not.toHaveTextContent('Światłowody lądowe')
    expect(legend).not.toHaveTextContent('Kable podmorskie')
    expect(legend).not.toHaveTextContent(ROUTE_APPROXIMATION_NOTE)
    expect(screen.queryByTestId('fiber-routes-legend')).not.toBeInTheDocument()
  })
})


describe('MapLegends enriched network layers', () => {
  it('shows performance, coverage, ASN, outage and path legends only while active and current', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showNetworkPerformance: true,
      showNetworkCoverage: true,
      showNetworkAsnPresence: true,
      showNetworkOutageEvents: true,
      showPathHighlight: true,
    }
    expect(hasActiveLegends(filters, null)).toBe(true)
    expect(hasActiveLegends(filters, '2026-09-30')).toBe(false)

    const { rerender } = render(
      <ThemeProvider>
        <MapLegends filters={filters} asOf={null} coverageMetric="ftth" />
      </ThemeProvider>,
    )
    const performance = screen.getByTestId('network-performance-legend')
    expect(performance).toHaveTextContent('Wydajność i pojemność IXP')
    expect(performance).toHaveTextContent('Gb/s')
    expect(performance).toHaveTextContent('Mbps')
    expect(performance).toHaveTextContent('Deklarowana pojemność portów IXP')
    expect(performance).toHaveTextContent(
      'Zmierzona przepustowość i opóźnienie',
    )
    const coverage = screen.getByTestId('network-coverage-legend')
    expect(coverage).toHaveTextContent('Pokrycie krajowe')
    expect(coverage).toHaveTextContent('FTTH')
    expect(coverage).toHaveTextContent('%')
    const asn = screen.getByTestId('network-asn-presence-legend')
    expect(asn).toHaveTextContent('Obecność logiczna ASN — nie fizyczna trasa')
    expect(asn).toHaveTextContent(/BGP/)
    const outages = screen.getByTestId('network-outage-events-legend')
    expect(outages).toHaveTextContent('Awarie/ruch')
    expect(outages).toHaveTextContent(CLOUDFLARE_RADAR_SAMPLE_NOTE)
    const path = screen.getByTestId('path-highlight-legend')
    expect(path).toHaveTextContent('Podświetlenie ścieżki')
    expect(path).toHaveTextContent('Ścieżka analityczna — nie plan trasy')
    expect(path).toHaveTextContent(PATH_APPROXIMATE_WARNING)
    expect(path).toHaveTextContent(PATH_COMPLETE_CAPACITY_NOTE)

    rerender(
      <ThemeProvider>
        <MapLegends filters={filters} asOf="2026-09-30" coverageMetric="ftth" />
      </ThemeProvider>,
    )
    expect(
      screen.queryByTestId('network-performance-legend'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('path-highlight-legend'),
    ).not.toBeInTheDocument()
  })

  it('defaults the coverage legend to the gigabit metric', () => {
    const filters = {
      ...createDefaultMapFilters(),
      showNetworkCoverage: true,
    }
    renderLegends(filters, null)
    expect(screen.getByTestId('network-coverage-legend')).toHaveTextContent(
      'Gigabit',
    )
  })
})
