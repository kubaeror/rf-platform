import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { ThemeProvider } from '@/theme/ThemeProvider'

import { hasActiveLegends, MapLegends } from './MapLegends'
import { createDefaultMapFilters } from './mapUiState'
import {
  NETWORK_DATA_INCOMPLETE_NOTE,
} from './networkLayers'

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
})
