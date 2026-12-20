import {
  act,
  fireEvent,
  render as rtlRender,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState, type ReactNode } from 'react'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import type { MapUiInitialState } from '@/features/map/MapUiProvider'
import {
  getRenderedMapUi,
  MapUiTestProvider,
  resetRenderedMapUi,
} from '@/test/render'
import { ConfigTestProvider } from '@/test/config'

import { MapFeatureDetails } from './MapFeatureDetails'
import { MapFeatureList } from './MapFeatureList'
import { MapFeaturePanel } from './MapFeaturePanel'
import { LAYER_IDS } from './mapLayers'
import {
  registerMapHandle,
  subscribeViewport,
  type MapHandle,
  type MapFeatureSummary,
} from './mapHandle'

const STATION: MapFeatureSummary = {
  id: 'st-1',
  layerId: LAYER_IDS.stationCircles,
  title: 'Stacja A',
  subtitle: 'Aktywna',
  properties: {
    id: 'st-1',
    station_name: 'Stacja A',
    callsign: 'SP1ABC',
    status: 'ACTIVE',
  },
  lngLat: [21.0, 52.0],
}

const BTS: MapFeatureSummary = {
  id: 'bts-1',
  layerId: LAYER_IDS.btsSiteCircles,
  title: 'BTS-1',
  properties: {
    site_key: 'bts-1',
    operator_key: 'OP',
    status: 'ACTIVE',
  },
  lngLat: [19.0, 50.0],
}

function mockHandle(features: MapFeatureSummary[] = [STATION, BTS]) {
  const viewportListeners = new Set<() => void>()
  const queryVisibleFeatures = vi.fn(() => features)
  const flyTo = vi.fn()
  const handle: Partial<MapHandle> = {
    queryVisibleFeatures,
    flyTo,
    subscribeViewport(listener) {
      viewportListeners.add(listener)
      return () => viewportListeners.delete(listener)
    },
  }

  return { handle, queryVisibleFeatures, flyTo, viewportListeners }
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

let mapUiInitial: MapUiInitialState | undefined

function Wrapper({ children }: { children: ReactNode }) {
  return (
    <MapUiTestProvider initialState={mapUiInitial}>
      {children}
    </MapUiTestProvider>
  )
}

function render(
  ui: Parameters<typeof rtlRender>[0],
  options?: Parameters<typeof rtlRender>[1],
) {
  return rtlRender(ui, { wrapper: Wrapper, ...options })
}

beforeEach(() => {
  resetRenderedMapUi()
  mapUiInitial = undefined
})

afterEach(() => {
  registerMapHandle(null)
})

describe('MapFeatureList', () => {
  it('renders visible features filtered by layer key with a live count', async () => {
    const { handle } = mockHandle()
    registerMapHandle(handle)
    const onSelect = vi.fn()

    render(<MapFeatureList layerId="stations" onSelect={onSelect} />)

    const count = await screen.findByTestId('map-feature-count')
    expect(count).toHaveAttribute('aria-live', 'polite')
    expect(count).toHaveTextContent('Widoczne obiekty: 1')
    const row = screen.getByRole('button', { name: /Stacja A/ })
    expect(row).toHaveTextContent('Aktywna')
    expect(screen.queryByRole('button', { name: /BTS-1/ })).not.toBeInTheDocument()
  })

  it('activates rows with the keyboard and flies to the selected feature', async () => {
    const user = userEvent.setup()
    const { handle, flyTo } = mockHandle()
    registerMapHandle(handle)
    const onSelect = vi.fn()

    render(<MapFeatureList layerId={LAYER_IDS.stationCircles} onSelect={onSelect} />)

    const row = await screen.findByRole('button', { name: /Stacja A/ })
    expect(row).toHaveAttribute('tabindex', '0')

    row.focus()
    await user.keyboard('{Enter}')

    expect(onSelect).toHaveBeenCalledTimes(1)
    expect(onSelect).toHaveBeenCalledWith(STATION)
    expect(flyTo).toHaveBeenCalledWith({ lat: 52.0, lon: 21.0 }, 12)

    onSelect.mockClear()
    flyTo.mockClear()
    fireEvent.keyDown(row, { key: ' ' })

    expect(onSelect).toHaveBeenCalledTimes(1)
    expect(flyTo).toHaveBeenCalledWith({ lat: 52.0, lon: 21.0 }, 12)
  })

  it('refreshes features when the map viewport settles', async () => {
    const initial = mockHandle([STATION])
    registerMapHandle(initial.handle)

    render(<MapFeatureList layerId="stations" onSelect={() => {}} />)
    expect(
      await screen.findByRole('button', { name: /Stacja A/ }),
    ).toBeInTheDocument()

    const next = mockHandle([
      STATION,
      {
        ...STATION,
        id: 'st-2',
        title: 'Stacja B',
        properties: { ...STATION.properties, id: 'st-2', station_name: 'Stacja B' },
      },
    ])
    registerMapHandle(next.handle)

    await act(async () => {
      next.viewportListeners.forEach((listener) => listener())
    })

    expect(await screen.findByText('Stacja B')).toBeInTheDocument()
    expect(screen.getByTestId('map-feature-count')).toHaveTextContent(
      'Widoczne obiekty: 2',
    )
  })

  it('subscribes through the module wrapper before a handle is registered', async () => {
    const listener = vi.fn()
    const unsubscribe = subscribeViewport(listener)
    const { handle, viewportListeners } = mockHandle()
    registerMapHandle(handle)

    expect(viewportListeners.size).toBe(1)
    expect(listener).toHaveBeenCalledTimes(1)
    viewportListeners.forEach((notify) => notify())
    expect(listener).toHaveBeenCalledTimes(2)

    unsubscribe()
    expect(viewportListeners.size).toBe(0)
  })

  it('shows an empty state when there are no visible features', async () => {
    const { handle } = mockHandle([])
    registerMapHandle(handle)

    render(<MapFeatureList layerId="stations" onSelect={() => {}} />)

    expect(await screen.findByText('Brak widocznych obiektów')).toBeInTheDocument()
    expect(screen.getByTestId('map-feature-count')).toHaveTextContent(
      'Widoczne obiekty: 0',
    )
  })
})

describe('MapFeatureDetails', () => {
  it('renders translated rows for a known layer', () => {
    render(<MapFeatureDetails feature={STATION} />)

    const details = screen.getByTestId('map-feature-details')
    expect(details).toHaveTextContent('Stacja A')
    expect(details).toHaveTextContent('Nazwa')
    expect(details).toHaveTextContent('SP1ABC')
    expect(details).toHaveTextContent('Status')
    expect(details).toHaveTextContent('Aktywna')
  })

  it('shows external context links for a feature with coordinates and hides them when invalid', () => {
    const { rerender } = render(<MapFeatureDetails feature={STATION} />)

    const section = screen.getByTestId('context-links')
    expect(
      within(section).getByRole('heading', {
        level: 4,
        name: 'Linki zewnętrzne',
      }),
    ).toBeInTheDocument()
    const gpsjam = within(section).getByRole('link', {
      name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
    })
    expect(gpsjam).toHaveAttribute(
      'href',
      'https://gpsjam.org/?lat=52.00000&lon=21.00000&z=10',
    )
    expect(gpsjam).toHaveAttribute('target', '_blank')
    expect(gpsjam).toHaveAttribute('rel', 'noopener noreferrer')
    expect(within(section).getByRole('link', { name: /OpenStreetMap/ }))
      .toHaveAttribute('href', expect.stringMatching(/^https:\/\//))

    rerender(
      <MapFeatureDetails
        feature={{ ...STATION, lngLat: [Number.NaN, Number.NaN] }}
      />,
    )
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
  })

  it('humanizes raw fallback keys and keeps the raw key as secondary code', () => {
    render(
      <MapFeatureDetails
        feature={{
          id: 'raw-1',
          layerId: 'unknown-layer',
          title: 'Obiekt',
          properties: { custom_key: 'wartość' },
          lngLat: [19, 52],
        }}
      />,
    )

    const details = screen.getByTestId('map-feature-details')
    expect(within(details).getByText('Custom key')).toBeInTheDocument()
    expect(within(details).getByText('custom_key').tagName).toBe('CODE')
    expect(details).toHaveTextContent('wartość')
  })

  it('renders translated rows for a specialized layer without raw fallback keys or booleans', () => {
    render(
      <MapFeatureDetails
        feature={{
          id: 'uke:1',
          layerId: LAYER_IDS.btsSiteCircles,
          title: 'uke:1',
          properties: {
            site_key: 'uke:1',
            operator_key: 'orange',
            match_state: 'MATCHED',
            confidence: 99,
            network_types: 'LTE,NR',
            status: 'ACTIVE',
            has_uke: true,
            has_opencellid: false,
          },
          lngLat: [21, 52],
        }}
      />,
    )

    const details = screen.getByTestId('map-feature-details')
    expect(details).toHaveTextContent('Operator')
    expect(details).toHaveTextContent('Orange')
    expect(details).toHaveTextContent('LTE, 5G NR')
    expect(details).toHaveTextContent('Tak')
    expect(details).toHaveTextContent('Nie')
    expect(details).not.toHaveTextContent(/\btrue\b/)
    expect(details).not.toHaveTextContent(/\bfalse\b/)
    expect(within(details).queryByText('site_key')).not.toBeInTheDocument()
  })

  it('keeps an unknown MSFD BBHT raw descriptor as secondary code', () => {
    render(
      <MapFeatureDetails
        feature={{
          id: 'habitat-1',
          layerId: LAYER_IDS.seabedHabitatFill,
          title: 'Siedlisko denne',
          properties: { msfd_bbht: 'Unmapped <descriptor>' },
          lngLat: [19, 55],
        }}
      />,
    )

    const details = screen.getByTestId('map-feature-details')
    expect(
      within(details).getByText('Nieznany opis siedliska'),
    ).toBeInTheDocument()
    const raw = within(details).getByText('Unmapped <descriptor>')
    expect(raw.tagName).toBe('CODE')
    expect(raw).toHaveClass('select-all')
  })

  it('renders nothing without a feature', () => {
    render(<MapFeatureDetails feature={null} />)
    expect(screen.queryByTestId('map-feature-details')).not.toBeInTheDocument()
  })
})

describe('MapFeaturePanel', () => {
  it('opens details by row activation, flies to the feature and closes details', async () => {
    const user = userEvent.setup()
    const { handle, flyTo } = mockHandle()
    registerMapHandle(handle)
    const onOpenChange = vi.fn()

    render(<MapFeaturePanel open onOpenChange={onOpenChange} />)

    const dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    expect(
      within(dialog).getByRole('combobox', { name: 'Warstwa' }),
    ).toBeInTheDocument()

    const row = within(dialog).getByRole('button', { name: /Stacja A/ })
    await user.click(row)

    expect(flyTo).toHaveBeenCalledWith({ lat: 52.0, lon: 21.0 }, 12)
    expect(within(dialog).getByTestId('map-feature-details')).toHaveTextContent(
      'SP1ABC',
    )

    await user.click(
      within(dialog).getByRole('button', { name: 'Zamknij szczegóły' }),
    )
    expect(
      within(dialog).queryByTestId('map-feature-details'),
    ).not.toBeInTheDocument()
  })

  it('filters the feature list by active layer category', async () => {
    const user = userEvent.setup()
    mapUiInitial = { filters: { showBtsSites: true } }
    const { handle } = mockHandle()
    registerMapHandle(handle)

    render(<MapFeaturePanel open onOpenChange={() => {}} />)

    const dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    const select = within(dialog).getByRole('combobox', { name: 'Warstwa' })

    expect(select.tagName).toBe('BUTTON')
    expect(dialog.querySelector('select')).toBeNull()

    await user.click(select)

    expect(
      await screen.findByRole('option', {
        name: 'Wszystkie aktywne warstwy',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('group', { name: 'Stacje i łączność' }),
    ).toBeInTheDocument()

    await user.click(await screen.findByRole('option', { name: 'BTS (połączone)' }))

    expect(
      within(dialog).queryByRole('button', { name: /Stacja A/ }),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).getByRole('button', { name: /BTS-1/ }),
    ).toBeInTheDocument()
    expect(select).toHaveTextContent('BTS (połączone)')
  })

  it('calls onOpenChange(false) on the panel close button', async () => {
    const user = userEvent.setup()
    const { handle } = mockHandle()
    registerMapHandle(handle)
    const onOpenChange = vi.fn()

    render(<MapFeaturePanel open onOpenChange={onOpenChange} />)

    await user.click(
      await within(
        await screen.findByRole('dialog', { name: 'Obiekty mapy' }),
      ).getByRole('button', { name: 'Zamknij' }),
    )

    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it('resets the layer filter when closed and reopened', async () => {
    const user = userEvent.setup()
    mapUiInitial = { filters: { showBtsSites: true } }
    const { handle } = mockHandle()
    registerMapHandle(handle)

    function PanelHarness() {
      const [open, setOpen] = useState(true)
      return (
        <>
          <button type="button" onClick={() => setOpen(true)}>
            Otwórz panel
          </button>
          <MapFeaturePanel open={open} onOpenChange={setOpen} />
        </>
      )
    }

    render(<PanelHarness />)

    const dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    const select = within(dialog).getByRole('combobox', { name: 'Warstwa' })
    await user.click(select)
    await user.click(
      await screen.findByRole('option', { name: 'BTS (połączone)' }),
    )
    expect(select).toHaveTextContent('BTS (połączone)')

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Otwórz panel' }))
    const reopened = await screen.findByRole('dialog', {
      name: 'Obiekty mapy',
    })
    expect(
      within(reopened).getByRole('combobox', { name: 'Warstwa' }),
    ).toHaveTextContent('Wszystkie aktywne warstwy')
  })

  it('resets the layer filter when the selected layer becomes inactive', async () => {
    const user = userEvent.setup()
    mapUiInitial = { filters: { showBtsSites: true } }
    const { handle } = mockHandle()
    registerMapHandle(handle)

    render(<MapFeaturePanel open onOpenChange={() => {}} />)

    const dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    const select = within(dialog).getByRole('combobox', { name: 'Warstwa' })
    await user.click(select)
    await user.click(
      await screen.findByRole('option', { name: 'BTS (połączone)' }),
    )
    expect(select).toHaveTextContent('BTS (połączone)')

    act(() => {
      getRenderedMapUi().setFilters({ showBtsSites: false })
    })
    await waitFor(() => {
      expect(select).toHaveTextContent('Wszystkie aktywne warstwy')
    })

    act(() => {
      getRenderedMapUi().setFilters({ showBtsSites: true })
    })
    expect(select).toHaveTextContent('Wszystkie aktywne warstwy')
  })

  it('closes on Escape', async () => {
    const user = userEvent.setup()
    const { handle } = mockHandle()
    registerMapHandle(handle)
    const onOpenChange = vi.fn()

    render(<MapFeaturePanel open onOpenChange={onOpenChange} />)
    await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    await user.keyboard('{Escape}')

    expect(onOpenChange).toHaveBeenCalledWith(false)
  })

  it('hides experimental layers from the active layer list when the flag is off and shows them when enabled', async () => {
    const user = userEvent.setup()
    const { handle } = mockHandle()
    registerMapHandle(handle)
    const experimentalFilters = {
      showBtsClusters: true,
      showMaidenheadGrid: true,
    }

    mapUiInitial = { filters: experimentalFilters }
    const first = render(<MapFeaturePanel open onOpenChange={() => {}} />)
    let dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Warstwa' }),
    )
    expect(
      screen.queryByRole('option', { name: 'BTS — klastry (zoom < 10)' }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('option', { name: 'Siatka Maidenhead' }),
    ).not.toBeInTheDocument()
    first.unmount()

    rtlRender(
      <ConfigTestProvider experimentalMapLayers>
        <MapUiTestProvider initialState={{ filters: experimentalFilters }}>
          <MapFeaturePanel open onOpenChange={() => {}} />
        </MapUiTestProvider>
      </ConfigTestProvider>,
    )
    dialog = await screen.findByRole('dialog', { name: 'Obiekty mapy' })
    await user.click(
      within(dialog).getByRole('combobox', { name: 'Warstwa' }),
    )
    expect(
      await screen.findByRole('option', {
        name: 'BTS — klastry (zoom < 10)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('option', { name: 'Siatka Maidenhead' }),
    ).toBeInTheDocument()
  })
})
