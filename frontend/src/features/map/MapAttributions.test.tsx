import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { beforeEach, describe, expect, it } from 'vitest'

import {
  ATLAS_ATTRIBUTION,
  ATLAS_TERMS_URL,
} from '@/features/atlas/atlas'
import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  DAB_SOURCE_LINK_LABEL,
  DAB_SOURCE_URL,
} from '@/features/broadcast/dab'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
} from '@/features/bts/bts'
import {
  CELESTRAK_ATTRIBUTION,
  CELESTRAK_URL,
} from '@/features/satellites/satellitePositions'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
} from '@/test/render'
import { ConfigTestProvider } from '@/test/config'

import { MapAttributionsButton } from './MapAttributions'
import { MapShellControls } from './MapShellControls'

beforeEach(() => {
  resetRenderedMapUi()
})

describe('MapAttributionsButton', () => {
  it('opens a compact active-layer attribution panel independent of LayerManager', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    const button = screen.getByRole('button', { name: 'Atrybucje' })
    expect(button).toHaveAttribute('aria-expanded', 'false')
    expect(button).toHaveAttribute('aria-controls', 'map-attributions-panel')
    expect(button.className).toContain('pointer-coarse:min-h-11')
    expect(screen.queryByTestId('map-attributions-panel')).not.toBeInTheDocument()

    await user.click(button)

    expect(button).toHaveAttribute('aria-expanded', 'true')
    const panel = screen.getByTestId('map-attributions-panel')
    expect(
      screen.getByRole('region', { name: 'Atrybucje aktywnych warstw' }),
    ).toBe(panel)
    expect(panel.className).toContain('overflow-y-auto')
    expect(panel.className).toContain('max-w-full')
    expect(panel.className).toMatch(/max-h-\[min\(/)
    expect(panel.className).not.toMatch(/\b(?:fixed|inset-0)\b/)
    expect(screen.queryByRole('dialog', { name: 'Menedżer warstw' })).not.toBeInTheDocument()
    expect(panel).toHaveTextContent(BTS_UKE_ATTRIBUTION)
    expect(panel).toHaveTextContent(BTS_UKE_LICENSE)
    expect(
      within(within(panel).getByTestId('map-attribution-uke-registry')).getByRole(
        'link',
        { name: 'UKE' },
      ),
    ).toHaveAttribute('href', 'https://www.uke.gov.pl/')
  })

  it('gives every attribution link coarse touch targets and wrapping-safe classes', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    act(() => {
      getRenderedMapUi().setFilters({
        showBtsSites: true,
        showBroadcastSites: true,
        showSatellitePositions: true,
        showAtlasProbes: true,
      })
    })
    await waitFor(() => {
      expect(panel).toHaveTextContent(DAB_ATTRIBUTION)
    })

    const links = within(panel).getAllByRole('link')
    expect(links.length).toBeGreaterThan(0)
    for (const link of links) {
      expect(link).toHaveClass(
        'pointer-coarse:inline-flex',
        'pointer-coarse:min-h-11',
        'pointer-coarse:min-w-11',
        'pointer-coarse:items-center',
        'max-w-full',
        'break-all',
      )
    }

    expect(
      within(panel).getByRole('link', { name: DAB_SOURCE_LINK_LABEL }),
    ).toHaveClass('break-all')

    const entries = Array.from(
      panel.querySelectorAll<HTMLElement>(
        '[data-testid^="map-attribution-"]',
      ),
    )
    expect(entries.length).toBeGreaterThan(0)
    for (const entry of entries) {
      expect(entry).toHaveClass('min-w-0')
      const text = entry.querySelector('p')
      expect(text).toHaveClass('break-words', '[overflow-wrap:anywhere]')
    }
  })

  it('follows active layers, legal links and historical visibility', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    act(() => {
      getRenderedMapUi().setFilters({
        showBroadcastSites: true,
        showSatellitePositions: true,
        showAtlasProbes: true,
      })
    })

    await waitFor(() => {
      expect(panel).toHaveTextContent(DAB_ATTRIBUTION)
    })
    expect(panel).toHaveTextContent(DAB_LICENSE)
    const dabLink = within(panel).getByRole('link', {
      name: DAB_SOURCE_LINK_LABEL,
    })
    expect(dabLink).toHaveAttribute('href', DAB_SOURCE_URL)
    expect(dabLink).toHaveAttribute('target', '_blank')
    expect(dabLink).toHaveAttribute('rel', 'noopener noreferrer')

    expect(panel).toHaveTextContent(CELESTRAK_ATTRIBUTION)
    expect(
      within(panel).getByRole('link', { name: 'CelesTrak' }),
    ).toHaveAttribute('href', CELESTRAK_URL)

    expect(panel).toHaveTextContent(ATLAS_ATTRIBUTION)
    expect(
      within(panel).getByRole('link', { name: 'Warunki RIPE Atlas' }),
    ).toHaveAttribute('href', ATLAS_TERMS_URL)

    act(() => {
      getRenderedMapUi().setFilters({
        showBroadcastSites: false,
        showSatellitePositions: false,
        showAtlasProbes: false,
      })
    })
    await waitFor(() => {
      expect(panel).not.toHaveTextContent(DAB_ATTRIBUTION)
    })
    expect(panel).not.toHaveTextContent(CELESTRAK_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(ATLAS_ATTRIBUTION)

    act(() => {
      getRenderedMapUi().setFilters({ showBroadcastSites: true })
    })
    await waitFor(() => {
      expect(panel).toHaveTextContent(DAB_ATTRIBUTION)
    })
    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    expect(panel).not.toHaveTextContent(DAB_ATTRIBUTION)
    expect(panel).toHaveTextContent(BTS_UKE_ATTRIBUTION)
  })

  it('hides the current-only BTS attribution in historical mode', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    act(() => {
      getRenderedMapUi().setFilters({ showBtsSites: true })
    })
    await waitFor(() => {
      expect(within(panel).getByTestId('map-attribution-bts')).toBeInTheDocument()
    })

    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(
        within(panel).queryByTestId('map-attribution-bts'),
      ).not.toBeInTheDocument()
    })
    expect(
      within(panel).getByTestId('map-attribution-uke-registry'),
    ).toBeInTheDocument()
  })

  it('always includes the OpenFreeMap/OpenStreetMap basemap attribution historically with showOsm off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />, {
      mapUi: {
        asOf: '2026-09-30',
        filters: { showStations: true, showOsm: false },
      },
    })

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    const basemap = within(panel).getByTestId('map-attribution-basemap')
    expect(basemap).toHaveTextContent(
      '© autorzy OpenStreetMap (ODbL) · OpenFreeMap',
    )
    expect(basemap).toHaveTextContent('ODbL')
    expect(
      within(basemap).getByRole('link', {
        name: 'OpenStreetMap — prawa autorskie',
      }),
    ).toHaveAttribute('href', 'https://www.openstreetmap.org/copyright')
    expect(
      within(basemap).getByRole('link', {
        name: 'OpenFreeMap — regulamin',
      }),
    ).toHaveAttribute('href', 'https://openfreemap.org/tos/')
    expect(
      within(panel).queryByTestId('map-attribution-osm'),
    ).not.toBeInTheDocument()
    expect(
      within(panel).getByTestId('map-attribution-uke-registry'),
    ).toHaveTextContent(BTS_UKE_ATTRIBUTION)
  })

  it('hides attributions for experimental layers when experimental_map_layers is off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />, {
      mapUi: {
        filters: {
          showStations: false,
          showLinks: false,
          showNetworkSites: false,
          showBtsClusters: true,
          showBtsHeatmap: true,
          showMaidenheadGrid: true,
        },
      },
    })

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    expect(
      within(panel).getByTestId('map-attribution-basemap'),
    ).toBeInTheDocument()
    expect(
      within(panel).queryByTestId('map-attribution-bts'),
    ).not.toBeInTheDocument()
  })

  it('shows BTS attribution for clusters and heatmap and hides it historically', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <ConfigTestProvider experimentalMapLayers>
        <MapAttributionsButton />
      </ConfigTestProvider>,
    )

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    act(() => {
      getRenderedMapUi().setFilters({ showBtsClusters: true })
    })
    await waitFor(() => {
      expect(within(panel).getByTestId('map-attribution-bts')).toHaveTextContent(
        BTS_OPENCELLID_ATTRIBUTION,
      )
    })

    act(() => {
      getRenderedMapUi().setFilters({
        showBtsClusters: false,
        showBtsHeatmap: true,
      })
    })
    await waitFor(() => {
      expect(within(panel).getByTestId('map-attribution-bts')).toBeInTheDocument()
    })

    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(
        within(panel).queryByTestId('map-attribution-bts'),
      ).not.toBeInTheDocument()
    })
    expect(
      within(panel).getByTestId('map-attribution-basemap'),
    ).toBeInTheDocument()
  })

  it('includes both BTS source attributions when only BTS is active', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    act(() => {
      getRenderedMapUi().setFilters({
        showStations: false,
        showLinks: false,
        showNetworkSites: false,
        showBtsSites: true,
      })
    })
    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    expect(
      within(panel).queryByTestId('map-attribution-uke-registry'),
    ).not.toBeInTheDocument()
    const btsEntry = within(panel).getByTestId('map-attribution-bts')
    expect(btsEntry).toHaveTextContent(BTS_UKE_ATTRIBUTION)
    expect(btsEntry).toHaveTextContent(BTS_OPENCELLID_ATTRIBUTION)
    expect(btsEntry).toHaveTextContent(BTS_UKE_LICENSE)
  })

  it('closes on Escape and restores focus to the trigger', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    const button = screen.getByRole('button', { name: 'Atrybucje' })
    await user.click(button)
    expect(screen.getByTestId('map-attributions-panel')).toBeInTheDocument()

    await user.keyboard('{Escape}')

    expect(screen.queryByTestId('map-attributions-panel')).not.toBeInTheDocument()
    expect(button).toHaveFocus()
  })

  it('defers Escape to an open modal Sheet', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    const button = screen.getByRole('button', { name: 'Atrybucje' })
    await user.click(button)
    expect(screen.getByTestId('map-attributions-panel')).toBeInTheDocument()

    const sheet = document.createElement('div')
    sheet.dataset.slot = 'sheet-content'
    sheet.dataset.state = 'open'
    document.body.appendChild(sheet)
    try {
      await user.keyboard('{Escape}')
      expect(screen.getByTestId('map-attributions-panel')).toBeInTheDocument()
      expect(button).toHaveAttribute('aria-expanded', 'true')
    } finally {
      sheet.remove()
    }

    await user.keyboard('{Escape}')
    expect(screen.queryByTestId('map-attributions-panel')).not.toBeInTheDocument()
    expect(button).toHaveFocus()
  })

  it('is rendered persistently in MapShellControls without opening the layer drawer', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapShellControls />)

    const controls = screen.getByTestId('map-top-left-controls')
    const button = within(controls).getByRole('button', { name: 'Atrybucje' })
    await user.click(button)

    expect(within(controls).getByTestId('map-attributions-panel')).toBeVisible()
    expect(screen.queryByTestId('layer-manager')).not.toBeInTheDocument()
  })
})
