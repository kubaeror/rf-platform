import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderApp } from '@/test/render'

const mapProps = vi.hoisted(() => ({
  current: null as Record<string, unknown> | null,
  flyTo: vi.fn(),
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: typeof mapProps.flyTo }>,
    ) {
      mapProps.current = props
      React.useImperativeHandle(ref, () => ({ flyTo: mapProps.flyTo }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

function mapParams(router: ReturnType<typeof renderApp>['router']) {
  return new URLSearchParams(router.state.location.search)
}

async function waitForSearch(
  router: ReturnType<typeof renderApp>['router'],
  expected: string,
) {
  await waitFor(() => {
    expect(router.state.location.search).toBe(expected)
  })
}

beforeEach(() => {
  mapProps.current = null
  mapProps.flyTo.mockClear()
  useUiStore.setState(useUiStore.getInitialState(), true)
  server.use(
    http.get('/api/v1/stations/:id', () =>
      HttpResponse.json(
        { error: { code: 'not_found', message: 'station not found' } },
        { status: 404 },
      ),
    ),
    http.get('/api/v1/bts/:siteKey', () =>
      HttpResponse.json(
        { error: { code: 'not_found', message: 'bts not found' } },
        { status: 404 },
      ),
    ),
  )
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('MapPage URL as source of truth', () => {
  it('maps a station deep link to the panel/detail state without rewriting the URL', async () => {
    const { router } = renderApp({
      route: '/map?station=station-1',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.selectedStationId).toBe('station-1')
      expect(state.panel).toBe('stations')
      expect(state.panelOpen).toBe(true)
    })

    const dialog = await screen.findByRole('dialog')
    expect(dialog).toBeInTheDocument()
    expect(
      screen.getByRole('tab', { name: 'Stacje' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(router.state.location.search).toBe('?station=station-1')
    expect(
      await screen.findByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).toBeInTheDocument()
  })

  it('drops invalid params and canonicalizes the remaining state', async () => {
    const { router } = renderApp({
      route:
        '/map?panel=bogus&lat=95&lon=19.9&z=9&as_of=garbage&layers=bogus&station=%20%20',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitForSearch(router, '')

    const state = useUiStore.getState()
    expect(state.asOf).toBeNull()
    expect(state.panel).toBe('stations')
    expect(state.panelOpen).toBe(false)
    expect(state.selectedStationId).toBeNull()
    expect(state.mapView).toMatchObject({ lat: 52, lon: 19, zoom: 5 })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('applies URL layers on mount and writes layer toggles with replace', async () => {
    const { router } = renderApp({ route: '/map?layers=stations,bts' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      const filters = useUiStore.getState().filters
      expect(filters.showStations).toBe(true)
      expect(filters.showBtsSites).toBe(true)
      expect(filters.showLinks).toBe(false)
    })
    expect(screen.getByTestId('active-layer-count')).toHaveTextContent('2')

    await user.click(
      screen.getByRole('button', { name: /Warstwy \(aktywne: 2\)/ }),
    )
    const manager = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(
      within(manager).getByRole('checkbox', { name: 'BTS (połączone)' }),
    ).toBeChecked()
    expect(
      within(manager).getByRole('checkbox', { name: 'Łącza' }),
    ).not.toBeChecked()

    await user.click(within(manager).getByRole('checkbox', { name: 'APRS' }))

    await waitFor(() => {
      expect(mapParams(router).get('layers')).toContain('aprs')
    })
    expect(useUiStore.getState().filters.showAprs).toBe(true)
    expect(screen.getByTestId('active-layer-count')).toHaveTextContent('3')
  })

  it('pushes selection/panel changes and replaces camera/time/layers, with back/forward restoring state', async () => {
    const { router } = renderApp({
      route: '/map?panel=stations&lat=50.1&lon=19.9&z=9',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(useUiStore.getState().panelOpen).toBe(true)
      expect(useUiStore.getState().mapView).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })

    // Selection change pushes a new history entry.
    act(() => {
      useUiStore.getState().setSelectedStationId('station-1')
    })
    await waitForSearch(
      router,
      '?panel=stations&station=station-1&lat=50.1&lon=19.9&z=9',
    )

    // Camera, time travel and layer changes all replace the current entry.
    act(() => {
      useUiStore.getState().setMapView({
        lat: 51.2,
        lon: 20.3,
        zoom: 7,
        bbox: '14,49,24,55',
      })
    })
    await waitFor(() => {
      const params = mapParams(router)
      expect(params.get('lat')).toBe('51.2')
      expect(params.get('lon')).toBe('20.3')
      expect(params.get('z')).toBe('7')
    })

    act(() => {
      useUiStore.getState().setAsOf('2026-09-30')
    })
    await waitFor(() => {
      expect(mapParams(router).get('as_of')).toBe('2026-09-30')
    })

    act(() => {
      useUiStore.getState().setFilters({ showAprs: true })
    })
    await waitFor(() => {
      expect(mapParams(router).get('layers')).toContain('aprs')
    })
    const finalSearch = router.state.location.search
    expect(mapParams(router).get('station')).toBe('station-1')

    await act(async () => {
      await router.navigate(-1)
    })

    await waitForSearch(
      router,
      '?panel=stations&lat=50.1&lon=19.9&z=9',
    )
    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.asOf).toBeNull()
      expect(state.selectedStationId).toBeNull()
      expect(state.panel).toBe('stations')
      expect(state.panelOpen).toBe(true)
      expect(state.filters.showAprs).toBe(false)
      expect(state.mapView).toMatchObject({ lat: 50.1, lon: 19.9, zoom: 9 })
    })

    await act(async () => {
      await router.navigate(1)
    })

    await waitForSearch(router, finalSearch)
    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.asOf).toBe('2026-09-30')
      expect(state.selectedStationId).toBe('station-1')
      expect(state.filters.showAprs).toBe(true)
      expect(state.mapView).toMatchObject({ lat: 51.2, lon: 20.3, zoom: 7 })
    })
  })

  it('applies BTS deep-link layers from the URL without resetting other selected layers', async () => {
    const { router } = renderApp({
      route:
        '/map?bts=uke%3A1111111111111111&layers=bts,cell-sites',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      const filters = useUiStore.getState().filters
      expect(filters.showBtsSites).toBe(true)
      expect(filters.showCellSites).toBe(true)
      expect(filters.showStations).toBe(false)
    })
    expect(mapParams(router).get('layers')).toBe('bts,cell-sites')
  })

  it('opens AnalysisPanel on the matching tab from map tool buttons and keeps tool arming', async () => {
    const { router } = renderApp({ route: '/map' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Skan obszaru' }))

    expect(useUiStore.getState().mapTool).toBe('scan')
    expect(useUiStore.getState().panelOpen).toBe(true)
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Skaner' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(screen.getByTestId('panel-content')).toHaveTextContent(
      'Skaner kanałów',
    )
    await waitFor(() => {
      expect(mapParams(router).get('panel')).toBe('scanner')
    })

    await user.click(screen.getByRole('button', { name: 'Zamknij panel' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(useUiStore.getState().mapTool).toBe('scan')

    await user.click(screen.getByRole('button', { name: 'Linia LOS' }))

    expect(useUiStore.getState().mapTool).toBe('los')
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'LOS' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    await waitFor(() => {
      expect(mapParams(router).get('panel')).toBe('los')
    })

    await user.click(screen.getByRole('button', { name: 'Zamknij panel' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(useUiStore.getState().mapTool).toBe('los')

    // Clicking the active tool still toggles arming off (and exposes its tab).
    await user.click(screen.getByRole('button', { name: 'Linia LOS' }))
    expect(useUiStore.getState().mapTool).toBe('none')
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(useUiStore.getState().panel).toBe('los')
    expect(useUiStore.getState().panelOpen).toBe(true)
  })

  it('round-trips panel tab/close state with an active selection through URL history and reload', async () => {
    const first = renderApp({ route: '/map?station=station-1' })
    const user = userEvent.setup()
    const { router } = first

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    expect(router.state.location.search).toBe('?station=station-1')

    await user.click(screen.getByRole('tab', { name: 'LOS' }))

    await waitFor(() => {
      const params = mapParams(router)
      expect(params.get('panel')).toBe('los')
      expect(params.get('station')).toBe('station-1')
    })
    expect(useUiStore.getState().panel).toBe('los')
    expect(useUiStore.getState().panelOpen).toBe(true)

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('?station=station-1')
      expect(useUiStore.getState().panel).toBe('stations')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })
    expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
      'aria-selected',
      'true',
    )

    await user.click(screen.getByRole('tab', { name: 'LOS' }))
    await waitFor(() => {
      expect(mapParams(router).get('panel')).toBe('los')
    })

    await user.click(screen.getByRole('button', { name: 'Zamknij panel' }))

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
      const params = mapParams(router)
      expect(params.has('panel')).toBe(false)
      expect(params.get('station')).toBe('station-1')
      expect(params.get('panel_closed')).toBe('1')
    })
    expect(useUiStore.getState().panelOpen).toBe(false)
    const closedSearch = router.state.location.search

    await act(async () => {
      await router.navigate(-1)
    })
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'LOS' })).toHaveAttribute(
        'aria-selected',
        'true',
      )
      expect(useUiStore.getState().panel).toBe('los')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })

    await act(async () => {
      await router.navigate(1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(closedSearch)
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
      expect(useUiStore.getState().panelOpen).toBe(false)
    })

    // Simulate a reload at the closed URL with a fresh store.
    first.unmount()
    useUiStore.setState(useUiStore.getInitialState(), true)
    renderApp({ route: `/map${closedSearch}` })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
      expect(useUiStore.getState().panelOpen).toBe(false)
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('opens the analysis panel from the search pill, pushes panel history and closes it again', async () => {
    const { router } = renderApp({ route: '/map' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()

    await user.click(
      await screen.findByRole('button', { name: 'Szukaj i filtruj' }),
    )

    const dialog = await screen.findByRole('dialog')
    expect(dialog).toBeInTheDocument()
    expect(mapParams(router).get('panel')).toBe('stations')
    expect(useUiStore.getState().panelOpen).toBe(true)
    await waitFor(() => {
      expect(
        screen.getByRole('searchbox', { name: 'Szukaj stacji' }),
      ).toHaveFocus()
    })

    await user.click(
      screen.getByRole('button', { name: 'Zamknij panel' }),
    )

    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitForSearch(router, '')

    await act(async () => {
      await router.navigate(-1)
    })
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(mapParams(router).get('panel')).toBe('stations')
    expect(useUiStore.getState().panelOpen).toBe(true)
  })

  it('updates as_of through router replace from the floating time travel controls', async () => {
    const { router } = renderApp({ route: '/map' })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    const dateInput = screen.getByLabelText('Wybierz datę')
    expect(screen.getByTestId('time-travel-control')).toBeVisible()
    expect(
      screen.getByRole('slider', { name: 'Data historyczna' }),
    ).toBeVisible()

    fireEvent.change(dateInput, { target: { value: '2026-03-15' } })

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-03-15')
      expect(mapParams(router).get('as_of')).toBe('2026-03-15')
    })
    expect(screen.getByTestId('map-date-chip')).toHaveTextContent('15.03.2026')

    fireEvent.click(screen.getByRole('button', { name: 'Następny dzień' }))

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-03-16')
      expect(mapParams(router).get('as_of')).toBe('2026-03-16')
    })
  })

  it('renders full-area map with floating controls and no persistent side panel', async () => {
    const { router } = renderApp({ route: '/map' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-shell')).toBeInTheDocument()
    expect(await screen.findByTestId('map-page')).toHaveClass(
      'h-full',
      'w-full',
    )
    expect(screen.queryByTestId('side-panel')).not.toBeInTheDocument()
    expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument()

    expect(screen.getByTestId('map-date-chip')).toHaveTextContent('Teraz')
    expect(screen.getByTestId('time-travel-control')).toHaveClass('max-w-full')
    expect(
      screen.getByRole('button', { name: 'Szukaj i filtruj' }),
    ).toBeVisible()
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(router.state.location.search).toBe('')

    const layers = screen.getByRole('button', {
      name: /Warstwy \(aktywne: 13\)/,
    })
    expect(layers).toHaveAttribute('aria-expanded', 'false')
    expect(layers).toHaveAttribute('aria-controls', 'map-layer-toggles')
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('checkbox', { name: 'Etykiety' }),
    ).not.toBeInTheDocument()

    await user.click(layers)
    expect(layers).toHaveAttribute('aria-expanded', 'true')
    const manager = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(
      within(manager).getByRole('checkbox', { name: 'Etykiety' }),
    ).toBeVisible()

    await user.click(
      within(manager).getByRole('button', { name: 'Zamknij' }),
    )
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Menedżer warstw' }),
      ).not.toBeInTheDocument()
    })
    expect(layers).toHaveAttribute('aria-expanded', 'false')
    expect(
      screen.queryByRole('checkbox', { name: 'Etykiety' }),
    ).not.toBeInTheDocument()
  })

  it('round-trips active layers through URL replacement and reload', async () => {
    const first = renderApp({ route: '/map?layers=stations,airports' })
    const user = userEvent.setup()
    const { router } = first

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      const filters = useUiStore.getState().filters
      expect(filters.showStations).toBe(true)
      expect(filters.showAirports).toBe(true)
      expect(filters.showLinks).toBe(false)
    })

    await user.click(
      screen.getByRole('button', { name: /Warstwy \(aktywne: 2\)/ }),
    )
    const manager = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    await user.click(within(manager).getByRole('checkbox', { name: 'APRS' }))

    await waitFor(() => {
      expect(mapParams(router).get('layers')).toBe('stations,aprs,airports')
    })
    const finalSearch = router.state.location.search

    first.unmount()
    useUiStore.setState(useUiStore.getInitialState(), true)
    renderApp({ route: `/map${finalSearch}` })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      const filters = useUiStore.getState().filters
      expect(filters.showStations).toBe(true)
      expect(filters.showAirports).toBe(true)
      expect(filters.showAprs).toBe(true)
      expect(filters.showLinks).toBe(false)
    })
    await user.click(
      screen.getByRole('button', { name: /Warstwy \(aktywne: 3\)/ }),
    )
    const reloadedManager = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
    })
    expect(
      within(reloadedManager).getByRole('checkbox', { name: 'APRS' }),
    ).toBeChecked()
    expect(
      within(reloadedManager).getByRole('checkbox', { name: 'Łącza' }),
    ).not.toBeChecked()
  })

  it('keeps BTS selection current-only and drops as_of from the URL', async () => {
    const { router } = renderApp({
      route: '/map?as_of=2026-09-30&bts=site-1',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.asOf).toBeNull()
      expect(state.selectedBtsSiteKey).toBe('site-1')
      expect(state.filters.showBtsSites).toBe(true)
    })
    await waitForSearch(router, '?bts=site-1')
  })
})
