import { act, render as rtlRender, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import type { ReactNode } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import {
  getRenderedMapUi,
  MapUiTestProvider,
  resetRenderedMapUi,
} from '@/test/render'
import { ConfigTestProvider } from '@/test/config'
import { ThemeProvider } from '@/theme/ThemeProvider'

import { LayerManager } from './LayerManager'

function TestWrapper({ children }: { children: ReactNode }) {
  return (
    <ConfigTestProvider experimentalMapLayers>
      <ThemeProvider>
        <MapUiTestProvider>{children}</MapUiTestProvider>
      </ThemeProvider>
    </ConfigTestProvider>
  )
}

function DisabledExperimentalWrapper({ children }: { children: ReactNode }) {
  return (
    <ConfigTestProvider>
      <ThemeProvider>
        <MapUiTestProvider>{children}</MapUiTestProvider>
      </ThemeProvider>
    </ConfigTestProvider>
  )
}

function render(ui: Parameters<typeof rtlRender>[0]) {
  return rtlRender(ui, { wrapper: TestWrapper })
}

beforeEach(() => {
  resetRenderedMapUi()
})

describe('LayerManager', () => {
  it('stays closed by default and renders grouped, searchable layer toggles', async () => {
    const onOpenChange = vi.fn()
    const { rerender } = render(
      <LayerManager open={false} onOpenChange={onOpenChange} />,
    )

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument()

    rerender(<LayerManager open onOpenChange={onOpenChange} />)

    const dialog = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(dialog).toBeInTheDocument()
    expect(
      within(dialog).getByTestId('layer-manager-active-count'),
    ).toHaveTextContent('Aktywne: 13')
    expect(
      within(screen.getByRole('group', { name: 'Morze' })).getAllByRole(
        'checkbox',
      ),
    ).toHaveLength(6)
    expect(screen.getAllByRole('checkbox')).toHaveLength(48)
    expect(
      screen.getByRole('checkbox', { name: 'Etykiety' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Pozycje satelitów (SGP4)' }),
    ).not.toBeChecked()
    expect(
      screen.getByRole('checkbox', { name: 'Navaidy' }),
    ).toBeChecked()
    expect(
      screen.getByRole('checkbox', {
        name: 'BTS UKE (surowe / historyczne)',
      }),
    ).toHaveAttribute(
      'title',
      expect.stringContaining('CC BY 4.0'),
    )
  })

  it('filters categories by search, shows a no-results message and clears the query', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const search = await screen.findByRole('searchbox', {
      name: 'Szukaj warstw',
    })
    await user.type(search, 'sgp4')

    expect(
      screen.getByRole('checkbox', { name: 'Pozycje satelitów (SGP4)' }),
    ).toBeInTheDocument()
    expect(
      screen.queryByRole('checkbox', { name: 'Etykiety' }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('group', { name: 'Lotnictwo i kosmos' }),
    ).toBeInTheDocument()

    await user.clear(search)
    await user.type(search, 'nie-ma-takiej-warstwy')

    expect(
      screen.getByText(/Nie znaleziono warstw pasujących do/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść wyszukiwanie' }),
    )

    expect(screen.getAllByRole('checkbox')).toHaveLength(48)
  })

  it('updates provider filters and active counters when toggles change', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const aprs = await screen.findByRole('checkbox', { name: 'APRS' })
    expect(aprs).not.toBeChecked()

    await user.click(aprs)

    expect(getRenderedMapUi().filters.showAprs).toBe(true)
    expect(
      screen.getByTestId('layer-manager-active-count'),
    ).toHaveTextContent('Aktywne: 14')
    expect(
      within(screen.getByRole('group', { name: 'Stacje i łączność' })).getByText(
        '7/10',
      ),
    ).toBeInTheDocument()
  })

  it('keeps mesh children disabled until the parent layer is enabled', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const mesh = await screen.findByRole('checkbox', { name: 'Mesh' })
    const meshtastic = screen.getByRole('checkbox', { name: 'Meshtastic' })
    const meshcore = screen.getByRole('checkbox', { name: 'MeshCore' })

    expect(mesh).not.toBeChecked()
    expect(meshtastic).toBeDisabled()
    expect(meshcore).toBeDisabled()

    await user.click(mesh)

    expect(meshtastic).toBeEnabled()
    expect(meshcore).toBeEnabled()
  })

  it('renders active legends only while their layer is on and collapses them', async () => {
    render(<LayerManager open onOpenChange={() => {}} />)

    expect(screen.queryByTestId('dab-map-legend')).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('layer-manager-legends'),
    ).not.toBeInTheDocument()

    act(() => {
      getRenderedMapUi().setFilters({ showBroadcastSites: true })
    })

    const legend = await screen.findByTestId('dab-map-legend')
    expect(legend.tagName).toBe('DETAILS')
    expect(legend).toHaveAttribute('open')
    expect(legend.className).toContain('max-w-[calc(100vw-2rem)]')
    expect(legend.className).toContain('[overflow-wrap:anywhere]')
    expect(legend).toHaveTextContent('Radiofonia DAB+')
    expect(legend).toHaveTextContent('CC BY 4.0')

    const details = screen.getByTestId('layer-manager-legends')
    expect(details.querySelector('summary')).toBeInTheDocument()
  })

  it('collapses and expands layer categories', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const category = await screen.findByRole('button', {
      name: /^Morze/,
    })
    expect(category).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('checkbox', { name: 'Strefy morskie' }),
    ).toBeVisible()

    await user.click(category)

    expect(category).toHaveAttribute('aria-expanded', 'false')
    expect(
      screen.queryByRole('checkbox', { name: 'Strefy morskie' }),
    ).not.toBeInTheDocument()

    await user.click(category)

    expect(category).toHaveAttribute('aria-expanded', 'true')
    expect(
      screen.getByRole('checkbox', { name: 'Strefy morskie' }),
    ).toBeVisible()
  })

  it('toggles the default-off BTS cluster and heatmap layers and shows their legends', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const clusters = await screen.findByRole('checkbox', {
      name: 'BTS — klastry (zoom < 10)',
    })
    const heatmap = screen.getByRole('checkbox', {
      name: 'BTS — zagęszczenie (heatmapa)',
    })
    expect(clusters).not.toBeChecked()
    expect(heatmap).not.toBeChecked()
    expect(screen.queryByTestId('bts-clusters-map-legend')).not.toBeInTheDocument()
    expect(screen.queryByTestId('bts-heatmap-map-legend')).not.toBeInTheDocument()

    await user.click(clusters)
    await user.click(heatmap)

    expect(getRenderedMapUi().filters.showBtsClusters).toBe(true)
    expect(getRenderedMapUi().filters.showBtsHeatmap).toBe(true)
    expect(screen.getByTestId('layer-manager-active-count')).toHaveTextContent(
      'Aktywne: 15',
    )
    expect(screen.getByTestId('bts-clusters-map-legend')).toBeInTheDocument()
    expect(screen.getByTestId('bts-heatmap-map-legend')).toBeInTheDocument()
  })

  it('calls onOpenChange(false) from the close button', async () => {
    const user = userEvent.setup()
    const onOpenChange = vi.fn()
    render(<LayerManager open onOpenChange={onOpenChange} />)

    await user.click(
      await screen.findByRole('button', { name: 'Zamknij' }),
    )

    expect(onOpenChange).toHaveBeenCalledWith(false)
  })
})


describe('LayerManager Maidenhead grid toggle', () => {
  it('toggles the default-off Maidenhead grid in the display category', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const toggle = await screen.findByRole('checkbox', {
      name: 'Siatka Maidenhead',
    })
    expect(toggle).not.toBeChecked()
    expect(
      within(screen.getByRole('group', { name: 'Wyświetlanie' })).getByRole(
        'checkbox',
        { name: 'Siatka Maidenhead' },
      ),
    ).toBe(toggle)

    await user.click(toggle)

    expect(getRenderedMapUi().filters.showMaidenheadGrid).toBe(true)
    expect(toggle).toBeChecked()
    expect(
      screen.getByTestId('layer-manager-active-count'),
    ).toHaveTextContent('Aktywne: 14')
  })
})

describe('LayerManager network layers', () => {
  it('shows the four infrastructure toggles with attribution titles and default-off state', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const expected = [
      ['Miasta — sieć', 'showNetworkCities'],
      ['Granice miast / obszary miejskie', 'showNetworkCityBoundaries'],
      ['Centra danych i obiekty', 'showNetworkFacilities'],
      ['Punkty wymiany (IXP)', 'showNetworkIxps'],
    ] as const
    const infrastructure = screen.getByRole('group', {
      name: 'Infrastruktura i sieci',
    })

    for (const [label, filter] of expected) {
      const toggle = within(infrastructure).getByRole('checkbox', { name: label })
      expect(toggle).not.toBeChecked()
      expect(toggle.getAttribute('title')).toContain(
        'dane źródłowe mogą być niepełne',
      )
      expect(toggle.getAttribute('title')).toContain('PeeringDB')
      expect(toggle).not.toBeDisabled()
      expect(getRenderedMapUi().filters[filter]).toBe(false)
    }

    await user.click(
      within(infrastructure).getByRole('checkbox', { name: 'Miasta — sieć' }),
    )
    await user.click(
      within(infrastructure).getByRole('checkbox', {
        name: 'Centra danych i obiekty',
      }),
    )

    expect(getRenderedMapUi().filters.showNetworkCities).toBe(true)
    expect(getRenderedMapUi().filters.showNetworkFacilities).toBe(true)
    expect(getRenderedMapUi().filters.showNetworkCityBoundaries).toBe(false)
    expect(getRenderedMapUi().filters.showNetworkIxps).toBe(false)
    expect(screen.getByTestId('layer-manager-active-count')).toHaveTextContent(
      'Aktywne: 15',
    )
    expect(screen.getByTestId('network-map-legend')).toBeInTheDocument()
    expect(screen.getByTestId('network-cities-legend')).toBeInTheDocument()
    expect(screen.getByTestId('network-facilities-legend')).toBeInTheDocument()
    expect(screen.queryByTestId('network-ixps-legend')).not.toBeInTheDocument()
  })
})

describe('LayerManager route layers', () => {
  it('shows the three infrastructure toggles with attribution titles and default-off state', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)

    const expected = [
      ['Światłowody lądowe', 'showFiberRoutes'],
      ['Kable podmorskie', 'showSubmarineCables'],
      ['Punkty lądowania kabli', 'showSubmarineLandings'],
    ] as const
    const infrastructure = screen.getByRole('group', {
      name: 'Infrastruktura i sieci',
    })

    for (const [label, filter] of expected) {
      const toggle = within(infrastructure).getByRole('checkbox', {
        name: label,
      })
      expect(toggle).not.toBeChecked()
      expect(toggle).not.toBeDisabled()
      const title = toggle.getAttribute('title') ?? ''
      expect(title).toContain('OpenStreetMap')
      expect(title).toContain('ODbL')
      expect(title).toContain('EMODnet')
      expect(title).toContain('CC BY 4.0')
      expect(title).toContain('Wikidata')
      expect(title).toContain('CC0')
      expect(title).toContain('OPEN_FIBRE_DATA')
      expect(title).toContain('przerywan')
      expect(getRenderedMapUi().filters[filter]).toBe(false)
    }

    await user.click(
      within(infrastructure).getByRole('checkbox', {
        name: 'Światłowody lądowe',
      }),
    )
    await user.click(
      within(infrastructure).getByRole('checkbox', {
        name: 'Kable podmorskie',
      }),
    )
    await user.click(
      within(infrastructure).getByRole('checkbox', {
        name: 'Punkty lądowania kabli',
      }),
    )

    expect(getRenderedMapUi().filters.showFiberRoutes).toBe(true)
    expect(getRenderedMapUi().filters.showSubmarineCables).toBe(true)
    expect(getRenderedMapUi().filters.showSubmarineLandings).toBe(true)
    expect(screen.getByTestId('layer-manager-active-count')).toHaveTextContent(
      'Aktywne: 16',
    )
    expect(screen.getByTestId('network-routes-map-legend')).toBeInTheDocument()
    expect(screen.getByTestId('fiber-routes-legend')).toBeInTheDocument()
    expect(screen.getByTestId('submarine-cables-legend')).toBeInTheDocument()
    expect(screen.getByTestId('submarine-landings-legend')).toBeInTheDocument()
  })
})

describe('LayerManager experimental_map_layers flag', () => {
  it('hides the BTS cluster/heatmap and Maidenhead toggles by default', async () => {
    rtlRender(<LayerManager open onOpenChange={() => {}} />, {
      wrapper: DisabledExperimentalWrapper,
    })

    const dialog = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(dialog).toBeInTheDocument()
    for (const hidden of [
      'BTS — klastry (zoom < 10)',
      'BTS — zagęszczenie (heatmapa)',
      'Siatka Maidenhead',
    ]) {
      expect(
        screen.queryByRole('checkbox', { name: hidden }),
      ).not.toBeInTheDocument()
    }
    expect(screen.getAllByRole('checkbox')).toHaveLength(45)
  })

  it('filters experimental layers out of search, active counts, and legends', async () => {
    const user = userEvent.setup()
    rtlRender(<LayerManager open onOpenChange={() => {}} />, {
      wrapper: DisabledExperimentalWrapper,
    })

    const dialog = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(dialog).toBeInTheDocument()

    act(() => {
      getRenderedMapUi().setFilters({
        showBtsClusters: true,
        showBtsHeatmap: true,
        showMaidenheadGrid: true,
      })
    })
    expect(
      screen.getByTestId('layer-manager-active-count'),
    ).toHaveTextContent('Aktywne: 13')
    expect(
      screen.queryByTestId('bts-clusters-map-legend'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-heatmap-map-legend'),
    ).not.toBeInTheDocument()

    const search = screen.getByRole('searchbox', { name: 'Szukaj warstw' })
    await user.type(search, 'Maidenhead')
    expect(
      screen.getByText(/Nie znaleziono warstw pasujących do/),
    ).toBeInTheDocument()
  })
})


describe('LayerManager enriched network layers', () => {
  it('shows the five default-off Wave 7 toggles in infrastructure and updates active counts', async () => {
    const user = userEvent.setup()
    render(<LayerManager open onOpenChange={() => {}} />)
    const infrastructure = await screen.findByRole('group', {
      name: 'Infrastruktura i sieci',
    })
    const expected = [
      ['Wydajność i pojemność IXP', 'showNetworkPerformance', 'PeeringDB'],
      ['Pokrycie krajowe', 'showNetworkCoverage', 'ARCEP'],
      ['Obecność ASN (logiczna)', 'showNetworkAsnPresence', 'RouteViews'],
      ['Awarie/ruch', 'showNetworkOutageEvents', 'Cloudflare Radar'],
      ['Podświetlenie ścieżki', 'showPathHighlight', 'analityczna'],
    ] as const

    for (const [label, filter, titleWord] of expected) {
      const toggle = within(infrastructure).getByRole('checkbox', { name: label })
      expect(toggle).not.toBeChecked()
      expect(toggle).not.toBeDisabled()
      expect(toggle.getAttribute('title')).toContain(titleWord)
      expect(toggle.getAttribute('title')).toContain('Brak danych')
      expect(getRenderedMapUi().filters[filter]).toBe(false)
    }

    for (const [label] of expected) {
      await user.click(
        within(infrastructure).getByRole('checkbox', { name: label }),
      )
    }
    expect(getRenderedMapUi().filters.showNetworkPerformance).toBe(true)
    expect(getRenderedMapUi().filters.showNetworkCoverage).toBe(true)
    expect(getRenderedMapUi().filters.showNetworkAsnPresence).toBe(true)
    expect(getRenderedMapUi().filters.showNetworkOutageEvents).toBe(true)
    expect(getRenderedMapUi().filters.showPathHighlight).toBe(true)
    expect(screen.getByTestId('layer-manager-active-count')).toHaveTextContent(
      'Aktywne: 18',
    )
    for (const testId of [
      'network-performance-legend',
      'network-coverage-legend',
      'network-asn-presence-legend',
      'network-outage-events-legend',
      'path-highlight-legend',
    ]) {
      expect(screen.getByTestId(testId), testId).toBeInTheDocument()
    }
  })
})
