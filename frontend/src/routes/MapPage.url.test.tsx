import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { formatAsOfLabel } from '@/features/time/date'
import { server } from '@/test/msw'
import { renderApp } from '@/test/render'

interface MockMapProps {
  asOf?: string | null
  filters?: Record<string, boolean | string[]>
  coverageMetric?: string
  pathHighlight?: {
    status?: string
    selectedPath?: unknown
    pathIndex?: number
    pathsCount?: number
    maxHops?: number
    fromCityId?: number | null
    toCityId?: number | null
  } | null
  initialView?: { lat: number; lon: number; zoom: number }
  viewRequest?: { lat: number; lon: number; zoom: number; seq: number } | null
  tool?: string
  onSelectStation?: (id: string) => void
  onViewChange?: (view: {
    lat: number
    lon: number
    zoom: number
    bbox: string
  }) => void
}

const mapProps = vi.hoisted(() => ({
  current: null as MockMapProps | null,
  flyTo: vi.fn(),
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: MockMapProps,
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

    expect(mapProps.current?.asOf).toBeNull()
    expect(mapProps.current?.filters).toMatchObject({
      showStations: true,
      showLinks: true,
      showAprs: false,
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
  })

  it('applies URL layers on mount and writes layer toggles with replace', async () => {
    const { router } = renderApp({ route: '/map?layers=stations,bts' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      expect(mapProps.current?.filters).toMatchObject({
        showStations: true,
        showBtsSites: true,
        showLinks: false,
      })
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
    await waitFor(() => {
      expect(mapProps.current?.filters?.showAprs).toBe(true)
    })
    expect(screen.getByTestId('active-layer-count')).toHaveTextContent('3')
  })

  it('pushes selection/panel changes and replaces camera/time/layers, with back/forward restoring state', async () => {
    const { router } = renderApp({
      route: '/map?panel=stations&lat=50.1&lon=19.9&z=9',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    await waitFor(() => {
      expect(mapProps.current?.initialView).toEqual({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })

    // Selection change pushes a new history entry.
    act(() => {
      mapProps.current?.onSelectStation?.('station-1')
    })
    await waitForSearch(
      router,
      '?panel=stations&station=station-1&lat=50.1&lon=19.9&z=9',
    )

    // Camera, time travel and layer changes all replace the current entry.
    act(() => {
      mapProps.current?.onViewChange?.({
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

    fireEvent.change(screen.getByLabelText('Wybierz datę'), {
      target: { value: '2026-09-30' },
    })
    await waitFor(() => {
      expect(mapParams(router).get('as_of')).toBe('2026-09-30')
    })

    fireEvent.click(
      screen.getByRole('button', {
        name: /Warstwy \(aktywne:/,
        hidden: true,
      }),
    )
    const manager = await screen.findByRole('dialog', {
      name: 'Menedżer warstw',
      hidden: true,
    })
    fireEvent.click(
      within(manager).getByRole('checkbox', {
        name: 'APRS',
        hidden: true,
      }),
    )
    fireEvent.click(
      within(manager).getByRole('button', {
        name: 'Zamknij',
        hidden: true,
      }),
    )
    await waitFor(() => {
      expect(mapParams(router).get('layers')).toContain('aprs')
    })
    await waitFor(() => {
      expect(mapProps.current?.filters?.showAprs).toBe(true)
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
      expect(mapProps.current?.asOf).toBeNull()
      expect(mapProps.current?.filters?.showAprs).toBe(false)
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
        'aria-selected',
        'true',
      )
    })
    expect(
      screen.queryByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).not.toBeInTheDocument()

    await act(async () => {
      await router.navigate(1)
    })

    await waitForSearch(router, finalSearch)
    await waitFor(() => {
      expect(mapProps.current?.asOf).toBe('2026-09-30')
      expect(mapProps.current?.filters?.showAprs).toBe(true)
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 51.2,
        lon: 20.3,
        zoom: 7,
      })
    })
    expect(
      await screen.findByRole('heading', { name: 'Stacja nie znaleziona' }),
    ).toBeInTheDocument()
  })

  it('applies BTS deep-link layers from the URL without resetting other selected layers', async () => {
    const { router } = renderApp({
      route:
        '/map?bts=uke%3A1111111111111111&layers=bts,cell-sites',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      expect(mapProps.current?.filters).toMatchObject({
        showBtsSites: true,
        showCellSites: true,
        showStations: false,
      })
    })
    expect(mapParams(router).get('layers')).toBe('bts,cell-sites')
  })

  it('opens AnalysisPanel on the matching tab from map tool buttons and keeps tool arming', async () => {
    const { router } = renderApp({ route: '/map' })
    const user = userEvent.setup()

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Skan obszaru' }))

    expect(mapProps.current?.tool).toBe('scan')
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
    expect(mapProps.current?.tool).toBe('scan')

    await user.click(screen.getByRole('button', { name: 'Linia LOS' }))

    expect(mapProps.current?.tool).toBe('los')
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
    expect(mapProps.current?.tool).toBe('los')

    // Clicking the active tool still toggles arming off (and exposes its tab).
    await user.click(screen.getByRole('button', { name: 'Linia LOS' }))
    expect(mapProps.current?.tool).toBe('none')
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'LOS' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
    await waitFor(() => {
      expect(mapParams(router).get('panel')).toBe('los')
    })
  })

  it('round-trips panel tab/close state with an active selection through URL history and reload', async () => {
    const first = renderApp({ route: '/map?station=station-1' })
    const user = userEvent.setup()
    const { router } = first

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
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
    expect(screen.getByRole('tab', { name: 'LOS' })).toHaveAttribute(
      'aria-selected',
      'true',
    )

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('?station=station-1')
    })
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
        'aria-selected',
        'true',
      )
    })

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
    })

    await act(async () => {
      await router.navigate(1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(closedSearch)
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    // Simulate a reload at the closed URL with a fresh provider.
    first.unmount()
    renderApp({ route: `/map${closedSearch}` })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('map-page')).toBeInTheDocument()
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
    expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
      'aria-selected',
      'true',
    )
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
      expect(mapProps.current?.asOf).toBe('2026-03-15')
      expect(mapParams(router).get('as_of')).toBe('2026-03-15')
    })
    expect(screen.getByTestId('map-date-chip')).toHaveTextContent('15.03.2026')

    fireEvent.click(screen.getByRole('button', { name: 'Następny dzień' }))

    await waitFor(() => {
      expect(mapProps.current?.asOf).toBe('2026-03-16')
      expect(mapParams(router).get('as_of')).toBe('2026-03-16')
    })
  })

  it('plays as_of with replace, preserves other params and pauses on external navigation', async () => {
    const start = '2026-01-01'
    const next = '2026-01-08'
    const external = '2026-02-01'
    const { router } = renderApp({
      route: `/map?as_of=${start}&layers=stations,aprs`,
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.asOf).toBe(start)
    })

    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] })
    try {
      fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

      await act(async () => {
        await vi.advanceTimersByTimeAsync(799)
      })
      expect(mapProps.current?.asOf).toBe(start)
      expect(mapParams(router).get('as_of')).toBe(start)

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1)
      })
      expect(mapProps.current?.asOf).toBe(next)
      expect(mapParams(router).get('as_of')).toBe(next)
      expect(router.state.historyAction).toBe('REPLACE')
      expect(Array.from(mapParams(router).keys()).sort()).toEqual([
        'as_of',
        'layers',
      ])
      expect(mapParams(router).get('layers')).toBe('stations,aprs')
      expect(screen.getByTestId('map-date-chip')).toHaveTextContent(
        formatAsOfLabel(next),
      )

      // A deep link (push) or back/forward entry changes as_of externally:
      // playback must pause instead of overwriting the navigation.
      await act(async () => {
        await router.navigate(`/map?as_of=${external}&layers=stations,aprs`)
      })
      expect(mapProps.current?.asOf).toBe(external)
      expect(mapParams(router).get('as_of')).toBe(external)
      expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
        'aria-pressed',
        'false',
      )

      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_600)
      })
      expect(mapParams(router).get('as_of')).toBe(external)
      expect(mapProps.current?.asOf).toBe(external)

      await act(async () => {
        await router.navigate(-1)
      })
      expect(mapProps.current?.asOf).toBe(next)
      expect(mapParams(router).get('as_of')).toBe(next)
      await act(async () => {
        await vi.advanceTimersByTimeAsync(1_600)
      })
      expect(mapParams(router).get('as_of')).toBe(next)
      expect(mapProps.current?.asOf).toBe(next)

      await act(async () => {
        await router.navigate(1)
      })
      expect(mapProps.current?.asOf).toBe(external)
      expect(mapParams(router).get('as_of')).toBe(external)
      expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
        'aria-pressed',
        'false',
      )
    } finally {
      vi.useRealTimers()
    }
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
      expect(mapProps.current?.filters).toMatchObject({
        showStations: true,
        showAirports: true,
        showLinks: false,
      })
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
    renderApp({ route: `/map${finalSearch}` })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.filters).toMatchObject({
        showStations: true,
        showAirports: true,
        showAprs: true,
        showLinks: false,
      })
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
      expect(mapProps.current?.asOf).toBeNull()
      expect(mapProps.current?.filters?.showBtsSites).toBe(true)
    })
    expect(await screen.findByTestId('bts-map-popover')).toBeInTheDocument()
    await waitForSearch(router, '?bts=site-1')
  })

  it('updates the URL when the map returns to a previously suppressed camera', async () => {
    const { router } = renderApp({ route: '/map' })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    const olderCamera = {
      lat: 52.2,
      lon: 21.0,
      zoom: 7,
      bbox: '14,49,24,55',
    }

    act(() => {
      mapProps.current?.onViewChange?.(olderCamera)
    })
    await waitFor(() => {
      expect(mapParams(router).get('lat')).toBe('52.2')
      expect(mapParams(router).get('lon')).toBe('21')
      expect(mapParams(router).get('z')).toBe('7')
    })

    // External navigation to a different camera: the old camera is suppressed
    // so a stale echo cannot rewrite the URL.
    await act(async () => {
      await router.navigate('/map?lat=50.1&lon=19.9&z=9')
    })
    await waitFor(() => {
      expect(mapParams(router).get('lat')).toBe('50.1')
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })

    act(() => {
      mapProps.current?.onViewChange?.(olderCamera)
    })
    await waitFor(() => {
      expect(mapParams(router).get('lat')).toBe('50.1')
    })

    // Returning to the previously suppressed camera later is a genuine move
    // and must update the URL again.
    act(() => {
      mapProps.current?.onViewChange?.(olderCamera)
    })
    await waitFor(() => {
      expect(mapParams(router).get('lat')).toBe('52.2')
      expect(mapParams(router).get('lon')).toBe('21')
      expect(mapParams(router).get('z')).toBe('7')
    })
  })

  it('does not suppress the default camera after an initial deep link', async () => {
    const { router } = renderApp({
      route: '/map?lat=50.1&lon=19.9&z=9',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.initialView).toEqual({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })

    act(() => {
      mapProps.current?.onViewChange?.({
        lat: 52,
        lon: 19,
        zoom: 5,
        bbox: '14,49,24,55',
      })
    })

    await waitFor(() => {
      const params = mapParams(router)
      expect(params.get('lat')).toBe('52')
      expect(params.get('lon')).toBe('19')
      expect(params.get('z')).toBe('5')
    })
  })

  it('does not keep stale pending targets after coalesced unchanged-search navigations', async () => {
    const { router } = renderApp({ route: '/map' })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    // Two pan reports in one batch: the first queues a camera URL, the second
    // returns to the current URL so the resolved search is unchanged.
    act(() => {
      mapProps.current?.onViewChange?.({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
        bbox: '14,49,24,55',
      })
      mapProps.current?.onViewChange?.({
        lat: 52,
        lon: 19,
        zoom: 5,
        bbox: '14,49,24,55',
      })
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe('?lat=52&lon=19&z=5')
    })

    // A later external navigation to the first camera's URL must still be
    // applied rather than matching a stale pending marker.
    await act(async () => {
      await router.navigate('/map?lat=50.1&lon=19.9&z=9')
    })
    await waitForSearch(router, '?lat=50.1&lon=19.9&z=9')
    await waitFor(() => {
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
    })
  })

  it('keeps the URL and state consistent after a navigation with unchanged search', async () => {
    const { router } = renderApp({ route: '/map?panel=stations' })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    expect(await screen.findByRole('dialog')).toBeInTheDocument()

    // Pushing the same location still produces a new location key; the page
    // must consume that navigation instead of leaving a stale pending marker.
    await act(async () => {
      await router.navigate('/map?panel=stations')
    })
    await waitFor(() => {
      expect(screen.getByRole('dialog')).toBeInTheDocument()
    })
    expect(router.state.location.search).toBe('?panel=stations')

    act(() => {
      mapProps.current?.onSelectStation?.('station-1')
    })
    await waitForSearch(router, '?panel=stations&station=station-1')

    await act(async () => {
      await router.navigate(-1)
    })
    await waitForSearch(router, '?panel=stations')
    await waitFor(() => {
      expect(screen.getByRole('tab', { name: 'Stacje' })).toHaveAttribute(
        'aria-selected',
        'true',
      )
    })
  })
})


describe('MapPage Wave 7 network URL params', () => {
  function graphResponse() {
    return {
      generated_at: '2026-12-14T12:00:00Z',
      gated: false,
      from_city_id: 1,
      to_city_id: 2,
      max_hops: 4,
      logical_notice:
        'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.',
      paths: [
        {
          hops: 1,
          total_length_km: 123.4,
          bottleneck_capacity_gbps: 1.2,
          has_approximate_segment: false,
          complete_capacity: true,
          source_keys: ['GEONAMES', 'OSM'],
          segments: [
            {
              segment_id: 501,
              route_id: 31,
              route_name: 'TEST-CABLE-1',
              route_type: 'SUBMARINE_CABLE',
              from_city_id: 1,
              from_landing_id: null,
              from_name: 'Testowo',
              to_city_id: 2,
              to_landing_id: null,
              to_name: 'Testburg',
              from_country_code: 'PL',
              to_country_code: 'DE',
              length_km: 123.4,
              capacity_gbps: 1.2,
              fiber_pairs: 48,
              is_approximate: false,
              geometry_kind: 'SOURCE_GEOMETRY',
              geometry: {
                type: 'LineString',
                coordinates: [
                  [21.0122, 52.2297],
                  [13.405, 52.52],
                ],
              },
            },
          ],
        },
        {
          hops: 2,
          total_length_km: null,
          bottleneck_capacity_gbps: null,
          has_approximate_segment: true,
          complete_capacity: false,
          source_keys: ['EMODNET_HA', 'OSM'],
          segments: [
            {
              segment_id: 503,
              route_id: 32,
              route_name: 'TEST-EMODNET-1',
              route_type: 'SUBMARINE_CABLE',
              from_city_id: 1,
              from_landing_id: null,
              from_name: 'Testowo',
              to_city_id: 2,
              to_landing_id: null,
              to_name: 'Testburg',
              from_country_code: 'PL',
              to_country_code: 'DE',
              length_km: null,
              capacity_gbps: null,
              fiber_pairs: null,
              is_approximate: true,
              geometry_kind: 'STRAIGHT_APPROX',
              geometry: {
                type: 'LineString',
                coordinates: [
                  [21.0122, 52.2297],
                  [13.405, 52.52],
                ],
              },
            },
          ],
        },
      ],
    }
  }

  it('consumes the Task 21 pathMinHops link, canonicalizes to pathMaxHops and fetches paths with max_hops', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/paths', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(graphResponse())
      }),
    )
    const { router } = renderApp({
      route:
        '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=1',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      expect(mapProps.current?.filters).toMatchObject({
        showPathHighlight: true,
      })
    })
    await waitForSearch(
      router,
      '?layers=path-highlight&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=1',
    )
    await waitFor(() => {
      expect(requests.length).toBeGreaterThan(0)
    })
    const request = requests[0]!
    expect(request.searchParams.get('from_city_id')).toBe('1')
    expect(request.searchParams.get('to_city_id')).toBe('2')
    expect(request.searchParams.get('max_hops')).toBe('4')
    expect(request.searchParams.get('limit')).toBe('10')
    expect(request.searchParams.get('offset')).toBe('0')

    await waitFor(() => {
      expect(mapProps.current?.pathHighlight).toMatchObject({
        status: 'ready',
        pathIndex: 1,
        pathsCount: 2,
        maxHops: 4,
        fromCityId: 1,
        toCityId: 2,
        selectedPath: { hops: 2, complete_capacity: false },
      })
    })
  })

  it('passes coverageMetric to MapView and validates/drops invalid values canonically', async () => {
    const { router } = renderApp({
      route: '/map?layers=network-coverage&coverageMetric=ftth',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.coverageMetric).toBe('ftth')
    })
    expect(router.state.location.search).toBe(
      '?layers=network-coverage&coverageMetric=ftth',
    )

    const invalid = renderApp({
      route: '/map?layers=network-coverage&coverageMetric=GIGABIT',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitForSearch(invalid.router, '?layers=network-coverage')
    expect(mapProps.current?.coverageMetric).toBe('gigabit')
  })

  it('renders an error path-highlight state and toast without blocking the map', async () => {
    server.use(
      http.get('/api/infra/v1/network/graph/paths', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'not found' } },
          { status: 404 },
        ),
      ),
    )
    renderApp({
      route:
        '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=0',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.pathHighlight).toMatchObject({
        status: 'error',
        selectedPath: null,
      })
    })
    expect(screen.getByTestId('map-view')).toBeInTheDocument()
  })

  it('marks invalid path params as invalid and does not request paths', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/infra/v1/network/graph/paths', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json(graphResponse())
      }),
    )
    renderApp({
      route:
        '/map?layers=path-highlight&pathFrom=1&pathTo=1&pathMaxHops=4&pathIndex=0',
    })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapProps.current?.pathHighlight).toMatchObject({
        status: 'invalid',
        selectedPath: null,
      })
    })
    expect(requests).toHaveLength(0)
  })
})
