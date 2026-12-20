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

import { activeMapAttributions, MapAttributionsButton } from './MapAttributions'
import { createDefaultMapFilters } from './mapUiState'
import {
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_EMODNET_ATTRIBUTION,
  ROUTE_EMODNET_TERMS_URL,
  ROUTE_OSM_ATTRIBUTION,
  ROUTE_OSM_URL,
  ROUTE_WIKIDATA_ATTRIBUTION,
  ROUTE_WIKIDATA_LICENSE_URL,
} from './routeLayers'
import { MapShellControls } from './MapShellControls'
import {
  NETWORK_GEOGRAPHIC_SOURCE_LINKS,
  NETWORK_GHSL_ATTRIBUTION,
  NETWORK_GISCO_ATTRIBUTION,
  NETWORK_GISCO_NONCOMMERCIAL_NOTE,
  NETWORK_GEONAMES_ATTRIBUTION,
  NETWORK_OSM_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_NOTE,
  NETWORK_PEERINGDB_AUP_URL,
  NETWORK_PEERINGDB_ATTRIBUTION,
  NETWORK_WIKIDATA_ATTRIBUTION,
} from './networkLayers'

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

describe('network layer attributions', () => {
  it('adds GeoNames, GHSL UCDB, OSM and GISCO entries for city and boundary layers', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    act(() => {
      getRenderedMapUi().setFilters({
        showNetworkCities: true,
        showNetworkCityBoundaries: true,
      })
    })

    await waitFor(() => {
      expect(panel).toHaveTextContent(NETWORK_GEONAMES_ATTRIBUTION)
    })
    expect(panel).toHaveTextContent(NETWORK_GHSL_ATTRIBUTION)
    expect(panel).toHaveTextContent(NETWORK_OSM_ATTRIBUTION)
    expect(panel).toHaveTextContent(NETWORK_GISCO_ATTRIBUTION)
    expect(panel).toHaveTextContent(NETWORK_GISCO_NONCOMMERCIAL_NOTE)
    expect(panel).toHaveTextContent('CC BY 4.0')
    expect(panel).toHaveTextContent('ODbL')

    const geonames = within(panel).getByTestId('map-attribution-network-geonames')
    expect(
      within(geonames).getByRole('link', { name: 'GeoNames' }),
    ).toHaveAttribute('href', NETWORK_GEOGRAPHIC_SOURCE_LINKS.geonames)
    const ghsl = within(panel).getByTestId('map-attribution-network-ghsl')
    expect(
      within(ghsl).getByRole('link', { name: /GHSL/ }),
    ).toHaveAttribute('href', NETWORK_GEOGRAPHIC_SOURCE_LINKS.ghsl)
    const gisco = within(panel).getByTestId('map-attribution-network-gisco')
    const giscoLink = within(gisco).getByRole('link', { name: /Eurostat/ })
    expect(giscoLink).toHaveAttribute(
      'href',
      NETWORK_GEOGRAPHIC_SOURCE_LINKS.gisco,
    )
    expect(giscoLink).toHaveAttribute('target', '_blank')
    expect(giscoLink).toHaveAttribute('rel', 'noopener noreferrer')

    const osm = within(panel).getByTestId('map-attribution-network-osm')
    expect(
      within(osm).getByRole('link', { name: /OpenStreetMap/ }),
    ).toHaveAttribute('href', NETWORK_GEOGRAPHIC_SOURCE_LINKS.osm)
  })

  it('adds PeeringDB AUP, OSM and Wikidata entries for facility and IXP layers', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    act(() => {
      getRenderedMapUi().setFilters({
        showNetworkFacilities: true,
        showNetworkIxps: true,
      })
    })

    await waitFor(() => {
      expect(panel).toHaveTextContent(NETWORK_PEERINGDB_ATTRIBUTION)
    })
    expect(panel).toHaveTextContent(NETWORK_PEERINGDB_AUP_NOTE)
    expect(panel).toHaveTextContent(NETWORK_OSM_ATTRIBUTION)
    expect(panel).toHaveTextContent(NETWORK_WIKIDATA_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(NETWORK_GEONAMES_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(NETWORK_GISCO_ATTRIBUTION)

    const peeringdb = within(panel).getByTestId(
      'map-attribution-network-peeringdb',
    )
    const aup = within(peeringdb).getByRole('link', { name: /AUP/ })
    expect(aup).toHaveAttribute('href', NETWORK_PEERINGDB_AUP_URL)
    expect(aup).toHaveAttribute('target', '_blank')
    expect(aup).toHaveAttribute('rel', 'noopener noreferrer')
    expect(within(panel).getByTestId('map-attribution-network-wikidata')).toHaveTextContent(
      'CC0',
    )
  })

  it('hides network attributions in historical mode', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />, {
      mapUi: {
        filters: {
          showNetworkCities: true,
          showNetworkFacilities: true,
        },
      },
    })

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    expect(panel).toHaveTextContent(NETWORK_GEONAMES_ATTRIBUTION)
    expect(panel).toHaveTextContent(NETWORK_PEERINGDB_ATTRIBUTION)

    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(panel).not.toHaveTextContent(NETWORK_GEONAMES_ATTRIBUTION)
    })
    expect(panel).not.toHaveTextContent(NETWORK_GISCO_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(NETWORK_PEERINGDB_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(NETWORK_WIKIDATA_ATTRIBUTION)
    expect(within(panel).getByTestId('map-attribution-basemap')).toBeInTheDocument()
  })
})

describe('route and landing layer attributions', () => {
  it('adds OSM, EMODnet, Wikidata and pending OPEN_FIBRE_DATA entries for active route layers', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    act(() => {
      getRenderedMapUi().setFilters({
        showFiberRoutes: true,
        showSubmarineCables: true,
        showSubmarineLandings: true,
      })
    })

    await waitFor(() => {
      expect(panel).toHaveTextContent(ROUTE_OSM_ATTRIBUTION)
    })
    expect(panel).toHaveTextContent(ROUTE_EMODNET_ATTRIBUTION)
    expect(panel).toHaveTextContent('CC BY 4.0')
    expect(panel).toHaveTextContent(ROUTE_WIKIDATA_ATTRIBUTION)
    expect(panel).toHaveTextContent('CC0')
    expect(panel).toHaveTextContent(OPEN_FIBRE_DATA_ATTRIBUTION_NOTE)

    const osm = within(panel).getByTestId('map-attribution-network-routes-osm')
    expect(
      within(osm).getByRole('link', { name: /OpenStreetMap/ }),
    ).toHaveAttribute('href', ROUTE_OSM_URL)
    const emodnet = within(panel).getByTestId(
      'map-attribution-network-routes-emodnet',
    )
    expect(emodnet).toHaveTextContent('originator')
    const emodnetLink = within(emodnet).getByRole('link', { name: /EMODnet/ })
    expect(emodnetLink).toHaveAttribute('href', ROUTE_EMODNET_TERMS_URL)
    expect(emodnetLink).toHaveAttribute('target', '_blank')
    expect(emodnetLink).toHaveAttribute('rel', 'noopener noreferrer')
    const wikidata = within(panel).getByTestId(
      'map-attribution-network-routes-wikidata',
    )
    expect(
      within(wikidata).getByRole('link', { name: /Wikidata/ }),
    ).toHaveAttribute('href', ROUTE_WIKIDATA_LICENSE_URL)

    const text = panel.textContent ?? ''
    for (const forbidden of [
      'TeleGeography',
      'Infrapedia',
      'Submarine Networks',
      'ITU',
      'IX-F',
    ]) {
      expect(text).not.toContain(forbidden)
    }
  })

  it('gates route source attributions by active layer and lists submarine cables in OSM copy', () => {
    const fiberOnly = activeMapAttributions(
      { ...createDefaultMapFilters(), showFiberRoutes: true },
      null,
    )
    const fiberIds = fiberOnly.map((entry) => entry.id)
    expect(fiberIds).toContain('network-routes-osm')
    expect(fiberIds).toContain('network-routes-wikidata')
    expect(fiberIds).toContain('network-routes-open-fibre-data')
    expect(fiberIds).not.toContain('network-routes-emodnet')
    expect(fiberIds).not.toContain('network-routes-helcom')
    expect(
      fiberOnly.find((entry) => entry.id === 'network-routes-open-fibre-data')
        ?.title,
    ).toBe('Open Fibre Data Standard')
    const fiberOsm =
      fiberOnly.find((entry) => entry.id === 'network-routes-osm')?.text ?? ''
    expect(fiberOsm).toContain(ROUTE_OSM_ATTRIBUTION)
    expect(fiberOsm).toContain('trasy światłowodowe')
    expect(fiberOsm).not.toContain('kable podmorskie')
    expect(fiberOsm).not.toContain('punkty lądowania')

    const cablesOnly = activeMapAttributions(
      { ...createDefaultMapFilters(), showSubmarineCables: true },
      null,
    )
    const cableIds = cablesOnly.map((entry) => entry.id)
    expect(cableIds).toContain('network-routes-osm')
    expect(cableIds).toContain('network-routes-emodnet')
    expect(cableIds).toContain('network-routes-wikidata')
    expect(cableIds).toContain('network-routes-helcom')
    expect(cableIds).not.toContain('network-routes-open-fibre-data')
    const cableOsm =
      cablesOnly.find((entry) => entry.id === 'network-routes-osm')?.text ?? ''
    expect(cableOsm).toContain('kable podmorskie')
    expect(cableOsm).not.toContain('trasy światłowodowe')
    expect(cableOsm).not.toContain('punkty lądowania')
    expect(
      cablesOnly.find((entry) => entry.id === 'network-routes-helcom')?.text,
    ).toContain('kable podmorskie')

    const landingsOnly = activeMapAttributions(
      { ...createDefaultMapFilters(), showSubmarineLandings: true },
      null,
    )
    const landingIds = landingsOnly.map((entry) => entry.id)
    expect(landingIds).toContain('network-routes-osm')
    expect(landingIds).toContain('network-routes-wikidata')
    expect(landingIds).not.toContain('network-routes-emodnet')
    expect(landingIds).not.toContain('network-routes-open-fibre-data')
    expect(landingIds).not.toContain('network-routes-helcom')
    const landingOsm =
      landingsOnly.find((entry) => entry.id === 'network-routes-osm')?.text ??
      ''
    expect(landingOsm).toContain('punkty lądowania')
    expect(landingOsm).not.toContain('kable podmorskie')
    expect(landingOsm).not.toContain('trasy światłowodowe')

    const allActive = activeMapAttributions(
      {
        ...createDefaultMapFilters(),
        showFiberRoutes: true,
        showSubmarineCables: true,
        showSubmarineLandings: true,
      },
      null,
    )
    expect(
      allActive.find((entry) => entry.id === 'network-routes-osm')?.text,
    ).toContain('trasy światłowodowe, kable podmorskie i punkty lądowania')
  })

  it('hides route attributions in historical mode and when route layers are off', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />)

    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    expect(panel).not.toHaveTextContent(ROUTE_OSM_ATTRIBUTION)

    act(() => {
      getRenderedMapUi().setFilters({ showFiberRoutes: true })
    })
    await waitFor(() => {
      expect(panel).toHaveTextContent(ROUTE_OSM_ATTRIBUTION)
    })

    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(panel).not.toHaveTextContent(ROUTE_OSM_ATTRIBUTION)
    })
    expect(panel).not.toHaveTextContent(ROUTE_EMODNET_ATTRIBUTION)
    expect(panel).not.toHaveTextContent(
      OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
    )
    expect(
      within(panel).getByTestId('map-attribution-basemap'),
    ).toBeInTheDocument()
  })
})


describe('Wave 7 enriched network layer attributions', () => {
  it('adds only active enriched-layer sources with licences, links and no restricted sources', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapAttributionsButton />, {
      mapUi: { asOf: null, filters: {} },
    })
    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')

    // Inactive layers keep their sources out of the panel.
    expect(panel).not.toHaveTextContent('Cloudflare Radar')
    expect(panel).not.toHaveTextContent('ARCEP')

    act(() => {
      getRenderedMapUi().setFilters({
        showNetworkPerformance: true,
        showNetworkCoverage: true,
        showNetworkAsnPresence: true,
        showNetworkOutageEvents: true,
        showPathHighlight: true,
        showNetworkFacilities: true,
        showFiberRoutes: true,
        showSubmarineCables: true,
        showSubmarineLandings: true,
      })
    })

    await waitFor(() => {
      expect(panel).toHaveTextContent('Cloudflare Radar')
    })
    const text = panel.textContent ?? ''
    for (const expected of [
      'RouteViews',
      'CC BY 4.0',
      'Cloudflare Radar',
      'CC BY-NC 4.0',
      'OONI',
      'CC BY-NC-SA 4.0',
      'PCH IXP Directory',
      'CC BY-NC-SA 3.0',
      'ARCEP',
      'Licence Ouverte',
      'Ofcom',
      'OGL v3',
      'RTR Breitbandatlas',
      'CC BY 3.0 AT',
      'ANACOM',
      'HELCOM HOLAS 3',
      'WRI Aqueduct',
      'Global Power Plant Database',
      'Global Solar Atlas',
      'Global Wind Atlas',
      'OpenStreetMap',
      'EMODnet',
      'Wikidata',
      'PeeringDB',
      'AUP',
    ]) {
      expect(text, expected).toContain(expected)
    }
    for (const forbidden of [
      'TeleGeography',
      'Infrapedia',
      'Submarine Networks',
      'ITU',
      'IX-F',
    ]) {
      expect(text, forbidden).not.toContain(forbidden)
    }
    for (const link of within(panel).getAllByRole('link')) {
      expect(link.getAttribute('href') ?? '').toMatch(/^https:\/\//)
    }

    act(() => {
      getRenderedMapUi().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(panel).not.toHaveTextContent('Cloudflare Radar')
    })
    expect(panel).not.toHaveTextContent('ARCEP')
    expect(panel).not.toHaveTextContent('RouteViews')
  })
})


describe('Wave 7 Task 25 review attribution regressions', () => {
  it('includes PCH IXP Directory in performance-only attribution text and links', async () => {
    const user = userEvent.setup()
    const entries = activeMapAttributions(
      { ...createDefaultMapFilters(), showNetworkPerformance: true },
      null,
    )
    const performance = entries.find((entry) => entry.id === 'network-performance')
    expect(performance).toBeDefined()
    expect(performance?.text).toContain('PCH IXP Directory')
    expect(performance?.links?.map((link) => link.href)).toContain(
      'https://www.pch.net/ixp/data',
    )

    renderWithProviders(<MapAttributionsButton />, {
      mapUi: { asOf: null, filters: { showNetworkPerformance: true } },
    })
    await user.click(screen.getByRole('button', { name: 'Atrybucje' }))
    const panel = screen.getByTestId('map-attributions-panel')
    await waitFor(() => {
      expect(panel).toHaveTextContent('PCH IXP Directory')
    })
    expect(
      within(panel).getByRole('link', { name: 'PCH IXP Directory' }),
    ).toHaveAttribute('href', 'https://www.pch.net/ixp/data')
    expect(panel.textContent ?? '').not.toContain('ITU')
  })

  it('does not duplicate coverage attribution source text', () => {
    const entries = activeMapAttributions(
      { ...createDefaultMapFilters(), showNetworkCoverage: true },
      null,
    )
    const coverage = entries.find((entry) => entry.id === 'network-coverage')
    expect(coverage).toBeDefined()
    const text = coverage!.text
    expect(text).toContain('ARCEP')
    expect(text).toContain('Ofcom')
    expect(text).toContain('RTR Breitbandatlas')
    expect(text).toContain('ANACOM')
    expect(text).toContain('Licence Ouverte')
    expect(text).toContain('OGL v3')
    expect(text).toContain('CC BY 3.0 AT')
    expect(text).toContain('CC BY 4.0')
    expect(text.match(/ARCEP/g)).toHaveLength(1)
    expect(text.match(/Ofcom/g)).toHaveLength(1)
    expect(text.match(/RTR Breitbandatlas/g)).toHaveLength(1)
    expect(text.match(/ANACOM — GEO\.ANACOM/g)).toHaveLength(1)
  })
})
