import { render, screen } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { ThemeProvider } from '@/theme/ThemeProvider'

import { hasActiveLegends, MapLegends } from './MapLegends'
import { createDefaultMapFilters } from './mapUiState'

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
})
