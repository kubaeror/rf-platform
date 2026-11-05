import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { differenceInCalendarDays, parseISO } from 'date-fns'
import { http, HttpResponse } from 'msw'
import { useEffect } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from '@/App'
import { TopBar } from '@/features/shell/TopBar'
import { useUiStore } from '@/stores/ui'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { MIN_AS_OF, dateToAsOf, normalizeAsOf } from './date'
import { TimeTravelControl } from './TimeTravelControl'
import { useAsOfUrl } from './useAsOfUrl'
import { parseLiveParam, useDeepLink } from './useDeepLink'

vi.mock('@/features/shell/UserMenu', () => ({
  UserMenu: () => <span data-testid="user-menu-mock" />,
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView() {
      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

function offsetOf(asOf: string): number {
  return differenceInCalendarDays(parseISO(asOf), parseISO(MIN_AS_OF))
}

function resetStore(): void {
  useUiStore.setState(useUiStore.getInitialState(), true)
}

function AsOfProbe() {
  const [asOf, setAsOf] = useAsOfUrl()

  return (
    <div>
      <span data-testid="hook-as-of">{asOf ?? 'live'}</span>
      <button type="button" onClick={() => setAsOf('2026-10-15')}>
        set-date
      </button>
    </div>
  )
}

function DeepLinkProbe() {
  useDeepLink()

  return <div data-testid="deep-link-probe" />
}

/**
 * Mimics what MapView does with a view request: report it once, then consume
 * it so a later duplicate URL application cannot replay the same camera.
 */
function MapViewRequestConsumer({
  onRequest,
}: {
  onRequest: (seq: number) => void
}) {
  const request = useUiStore((state) => state.mapViewRequest)
  const clearMapViewRequest = useUiStore((state) => state.clearMapViewRequest)

  useEffect(() => {
    if (!request) {
      return
    }

    onRequest(request.seq)
    clearMapViewRequest(request.seq)
  }, [clearMapViewRequest, onRequest, request])

  return null
}

beforeEach(() => {
  resetStore()
  window.history.replaceState(null, '', '/')
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('date helpers', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(TODAY)
  })

  it('formats dates and clamps them to the supported range', () => {
    expect(dateToAsOf(new Date(2026, 2, 15))).toBe('2026-03-15')
    expect(dateToAsOf(new Date(2025, 11, 1))).toBe(MIN_AS_OF)
    expect(dateToAsOf(new Date(2027, 0, 2))).toBe('2026-10-28')
  })

  it('normalizes as_of values and rejects invalid input', () => {
    expect(normalizeAsOf('2026-09-30')).toBe('2026-09-30')
    expect(normalizeAsOf(null)).toBeNull()
    expect(normalizeAsOf('garbage')).toBeNull()
    expect(normalizeAsOf('2025-12-01')).toBe(MIN_AS_OF)
    expect(normalizeAsOf('2027-01-01')).toBe('2026-10-28')
  })
})

describe('TimeTravelControl', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(TODAY)
  })

  it('runs the slider from MIN_AS_OF to today and debounces changes by 150ms', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf={null} onChange={onChange} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    expect(slider).toHaveAttribute('min', '0')
    expect(slider).toHaveAttribute('max', String(offsetOf('2026-10-28')))
    expect(slider).toHaveAttribute('data-min-as-of', MIN_AS_OF)
    expect(slider).toHaveAttribute('data-max-as-of', '2026-10-28')
    expect(screen.getByTestId('time-badge')).toHaveTextContent('Live')

    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-03-15')) },
    })

    expect(onChange).not.toHaveBeenCalled()
    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')

    act(() => {
      vi.advanceTimersByTime(149)
    })
    expect(onChange).not.toHaveBeenCalled()

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('2026-03-15')
  })

  it('only emits the last value when the slider moves repeatedly', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })

    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-04-01')) },
    })
    act(() => {
      vi.advanceTimersByTime(100)
    })
    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-05-01')) },
    })
    act(() => {
      vi.advanceTimersByTime(150)
    })

    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('2026-05-01')
  })

  it('returns to live immediately', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')

    fireEvent.click(screen.getByRole('button', { name: 'Live' }))

    expect(onChange).toHaveBeenCalledWith(null)
  })

  it('plays forward one month per interval and stops on pause', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-04-15')

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-05-15')

    fireEvent.click(screen.getByRole('button', { name: 'Zatrzymaj' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('stops playing when it reaches today', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-09-28" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-10-28')

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toBeInTheDocument()
  })
})

describe('useAsOfUrl', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'] })
    vi.setSystemTime(TODAY)
    window.history.replaceState(null, '', '/map?as_of=2026-09-30')
  })

  it('reads ?as_of= into the store and writes store changes with replaceState', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })
    expect(screen.getByTestId('hook-as-of')).toHaveTextContent('2026-09-30')

    const pushSpy = vi.spyOn(window.history, 'pushState')
    const replaceSpy = vi.spyOn(window.history, 'replaceState')

    fireEvent.click(screen.getByRole('button', { name: 'set-date' }))

    expect(useUiStore.getState().asOf).toBe('2026-10-15')
    expect(window.location.pathname).toBe('/map')
    expect(new URLSearchParams(window.location.search).get('as_of')).toBe(
      '2026-10-15',
    )
    expect(pushSpy).not.toHaveBeenCalled()
    expect(replaceSpy).toHaveBeenCalled()
  })

  it('applies URL changes to the store on popstate', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })

    act(() => {
      window.history.replaceState(null, '', '/map?as_of=2026-08-01')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-08-01')
    })
    expect(window.location.search).toBe('?as_of=2026-08-01')
  })

  it('removes as_of when returning to live', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })

    act(() => {
      useUiStore.getState().setAsOf(null)
    })

    await waitFor(() => {
      expect(window.location.search).toBe('')
    })
  })

  it('drops an invalid as_of and stays live', async () => {
    window.history.replaceState(null, '', '/map?as_of=garbage')

    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBeNull()
      expect(window.location.search).toBe('')
    })
    expect(screen.getByTestId('hook-as-of')).toHaveTextContent('live')
  })

  it('clamps an as_of before MIN_AS_OF', async () => {
    window.history.replaceState(null, '', '/map?as_of=2025-12-01')

    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe(MIN_AS_OF)
      expect(window.location.search).toBe(`?as_of=${MIN_AS_OF}`)
    })
  })

  it('clamps an as_of in the future to today', async () => {
    window.history.replaceState(null, '', '/map?as_of=2027-01-01')

    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-10-28')
      expect(window.location.search).toBe('?as_of=2026-10-28')
    })
  })

  it('still writes after a popstate to the current live URL', async () => {
    window.history.replaceState(null, '', '/map')

    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBeNull()
    })

    act(() => {
      window.history.replaceState(null, '', '/map')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    fireEvent.click(screen.getByRole('button', { name: 'set-date' }))

    await waitFor(() => {
      expect(window.location.search).toBe('?as_of=2026-10-15')
    })
  })

  it('still writes after a popstate to the same as_of', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })

    act(() => {
      window.history.replaceState(null, '', '/map?as_of=2026-09-30')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    fireEvent.click(screen.getByRole('button', { name: 'set-date' }))

    await waitFor(() => {
      expect(window.location.search).toBe('?as_of=2026-10-15')
    })
  })
})

describe('useDeepLink station param', () => {
  beforeEach(() => {
    resetStore()
    window.history.replaceState(null, '', '/')
    server.use(
      http.get('/api/v1/stations/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'station not found' } },
          { status: 404 },
        ),
      ),
    )
  })

  it('selects a station from ?station= and opens the stations tab', async () => {
    useUiStore.setState({ panel: 'los' })
    window.history.replaceState(null, '', '/map?station=station-1')

    renderWithProviders(<App />, { route: '/map?station=station-1' })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
      expect(useUiStore.getState().panel).toBe('stations')
    })
    expect(new URLSearchParams(window.location.search).get('station')).toBe(
      'station-1',
    )
  })

  it('removes ?station= when the selection clears without pushing history', async () => {
    window.history.replaceState(null, '', '/map?station=station-1')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?station=station-1',
    })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
    })

    const pushSpy = vi.spyOn(window.history, 'pushState')
    const replaceSpy = vi.spyOn(window.history, 'replaceState')

    act(() => {
      useUiStore.getState().setSelectedStationId(null)
    })

    await waitFor(() => {
      expect(
        new URLSearchParams(window.location.search).has('station'),
      ).toBe(false)
    })
    expect(pushSpy).not.toHaveBeenCalled()
    expect(replaceSpy).toHaveBeenCalled()
  })

  it('applies a station deep link on popstate', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })

    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()
    expect(useUiStore.getState().selectedStationId).toBeNull()

    act(() => {
      window.history.replaceState(null, '', '/map?station=station-2')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-2')
    })
  })

  it('opens the mobile panel for a station deep link', async () => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn((query: string) => ({
        matches: false,
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(() => false),
      })),
    )
    window.history.replaceState(null, '', '/map?station=station-1')

    renderWithProviders(<App />, { route: '/map?station=station-1' })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })
  })

  it('trims a padded station id and writes the clean value back', async () => {
    window.history.replaceState(null, '', '/map?station=%20station-1%20')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?station=%20station-1%20',
    })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
    })
    expect(new URLSearchParams(window.location.search).get('station')).toBe(
      'station-1',
    )
  })

  it('adds ?station= from a clean /map URL', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    act(() => {
      useUiStore.getState().setSelectedStationId('station-1')
    })

    await waitFor(() => {
      expect(new URLSearchParams(window.location.search).get('station')).toBe(
        'station-1',
      )
    })
  })

  it('adds ?live= from a clean /map URL', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    act(() => {
      useUiStore
        .getState()
        .setLiveSelection({ kind: 'repeater', id: 'repeater-1' })
    })

    await waitFor(() => {
      expect(
        new URLSearchParams(window.location.search).get('live'),
      ).toBe('repeater:repeater-1')
    })
  })

  it('clears the station selection and ?station= when a live item is selected', async () => {
    window.history.replaceState(null, '', '/map?station=station-1')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?station=station-1',
    })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
    })

    act(() => {
      useUiStore
        .getState()
        .setLiveSelection({ kind: 'repeater', id: 'repeater-1' })
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('live')).toBe('repeater:repeater-1')
      expect(params.has('station')).toBe(false)
    })
    expect(useUiStore.getState().selectedStationId).toBeNull()
  })

  it('clears the live selection and ?live= when a station is selected', async () => {
    window.history.replaceState(null, '', '/map?live=repeater:repeater-1')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?live=repeater:repeater-1',
    })

    await waitFor(() => {
      expect(useUiStore.getState().liveSelection).toEqual({
        kind: 'repeater',
        id: 'repeater-1',
      })
    })

    act(() => {
      useUiStore.getState().setSelectedStationId('station-1')
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('station')).toBe('station-1')
      expect(params.has('live')).toBe(false)
    })
    expect(useUiStore.getState().liveSelection).toBeNull()
  })
})

describe('useDeepLink live param', () => {
  beforeEach(() => {
    resetStore()
    window.history.replaceState(null, '', '/')
  })

  it('opens the live panel for a valid ?live= deep link', async () => {
    useUiStore.setState({ panel: 'stations', panelOpen: false })
    window.history.replaceState(null, '', '/map?live=repeater:repeater-1')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?live=repeater:repeater-1',
    })

    await waitFor(() => {
      expect(useUiStore.getState().liveSelection).toEqual({
        kind: 'repeater',
        id: 'repeater-1',
      })
      expect(useUiStore.getState().panel).toBe('live')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })
  })

  it('applies a live deep link on popstate', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    act(() => {
      window.history.replaceState(null, '', '/map?live=repeater:repeater-1')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      expect(useUiStore.getState().liveSelection).toEqual({
        kind: 'repeater',
        id: 'repeater-1',
      })
      expect(useUiStore.getState().panel).toBe('live')
      expect(useUiStore.getState().panelOpen).toBe(true)
    })
  })

  it('trims values and rejects live IDs containing a colon', () => {
    expect(parseLiveParam(' repeater:repeater-1 ')).toEqual({
      kind: 'repeater',
      id: 'repeater-1',
    })
    expect(parseLiveParam('repeater:a:b')).toBeNull()
    expect(parseLiveParam('sonde:S123:extra')).toBeNull()
    expect(parseLiveParam('websdr:web:1')).toBeNull()
    expect(parseLiveParam('   ')).toBeNull()
  })

  it('ignores a live ID with an extra colon and removes the param', async () => {
    window.history.replaceState(null, '', '/map?live=repeater:a:b')

    renderWithProviders(<DeepLinkProbe />, {
      route: '/map?live=repeater:a:b',
    })

    await waitFor(() => {
      expect(
        new URLSearchParams(window.location.search).has('live'),
      ).toBe(false)
    })
    expect(useUiStore.getState().liveSelection).toBeNull()
    expect(useUiStore.getState().panel).toBe('stations')
  })

  it('cancels a pending deep-link fly when a station is selected', () => {
    useUiStore.setState({
      liveSelection: { kind: 'repeater', id: 'repeater-1' },
      deepLinkLiveFocus: { kind: 'repeater', id: 'repeater-1' },
    })

    act(() => {
      useUiStore.getState().setSelectedStationId('station-1')
    })

    expect(useUiStore.getState().liveSelection).toBeNull()
    expect(useUiStore.getState().deepLinkLiveFocus).toBeNull()
  })
})

describe('useDeepLink panel and map view params', () => {
  beforeEach(() => {
    resetStore()
    window.history.replaceState(null, '', '/')
  })

  it('does_not_add_map_params_on_a_clean_mount', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    const params = new URLSearchParams(window.location.search)
    expect(params.has('panel')).toBe(false)
    expect(params.has('lat')).toBe(false)
    expect(params.has('lon')).toBe(false)
    expect(params.has('z')).toBe(false)
  })

  it('restores_panel_and_map_view_from_url', async () => {
    const search = '?panel=scanner&lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${search}`)

    renderWithProviders(<DeepLinkProbe />, { route: `/map${search}` })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.panel).toBe('scanner')
      expect(state.panelOpen).toBe(true)
      expect(state.mapView).toMatchObject({ lat: 50.1, lon: 19.9, zoom: 9 })
      expect(state.mapViewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
      expect(state.mapViewFromUrl).toBe(true)
    })
    expect(window.location.search).toBe(search)

    const initialSeq = useUiStore.getState().mapViewRequest?.seq ?? 0

    act(() => {
      window.history.replaceState(
        null,
        '',
        '/map?panel=live&lat=51.4&lon=20.7&z=7',
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.panel).toBe('live')
      expect(state.mapView).toMatchObject({
        lat: 51.4,
        lon: 20.7,
        zoom: 7,
      })
      expect(state.mapViewRequest).toMatchObject({
        lat: 51.4,
        lon: 20.7,
        zoom: 7,
      })
      expect(state.mapViewRequest?.seq).toBe(initialSeq + 1)
    })

    const popstateSeq = initialSeq + 1

    // A duplicate popstate for the same view must not issue another jump.
    act(() => {
      window.history.replaceState(
        null,
        '',
        '/map?panel=live&lat=51.4&lon=20.7&z=7',
      )
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.mapViewRequest?.seq).toBe(popstateSeq)
    })
  })

  it('dedupes_duplicate_url_applications_after_consumption', async () => {
    const initialSearch = '?lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${initialSearch}`)

    const onRequest = vi.fn()
    renderWithProviders(
      <>
        <DeepLinkProbe />
        <MapViewRequestConsumer onRequest={onRequest} />
      </>,
      { route: `/map${initialSearch}` },
    )

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(1)
    })
    const initialSeq = Number(onRequest.mock.calls.at(0)?.at(0))
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    // A genuine URL change applies once and is consumed by the consumer.
    act(() => {
      window.history.replaceState(null, '', '/map?lat=51.4&lon=20.7&z=7')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(2)
    })
    const changedSeq = Number(onRequest.mock.calls.at(1)?.at(0))
    expect(changedSeq).toBe(initialSeq + 1)
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    // The same URL/search must not issue another request after consumption.
    // This is the native popstate path; MemoryRouter does not replay the
    // router's location effect, but both callers share `applySearch`.
    act(() => {
      window.dispatchEvent(new PopStateEvent('popstate'))
    })
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    act(() => {
      window.dispatchEvent(new PopStateEvent('popstate'))
    })
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    expect(onRequest).toHaveBeenCalledTimes(2)
  })

  it('dedupes_the_router_and_native_popstate_paths_for_one_change', async () => {
    const initialSearch = '?lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${initialSearch}`)
    const onRequest = vi.fn()

    function CrossPathProbe() {
      const navigate = useNavigate()

      const changeThroughBothPaths = (search: string) => {
        window.history.replaceState(null, '', `/map${search}`)
        window.dispatchEvent(new PopStateEvent('popstate'))
        navigate(`/map${search}`)
      }

      return (
        <>
          <DeepLinkProbe />
          <MapViewRequestConsumer onRequest={onRequest} />
          <button
            type="button"
            onClick={() =>
              changeThroughBothPaths('?lat=51.4&lon=20.7&z=7')
            }
          >
            change-one
          </button>
          <button
            type="button"
            onClick={() =>
              changeThroughBothPaths('?lat=49.5&lon=18.2&z=6')
            }
          >
            change-two
          </button>
        </>
      )
    }

    renderWithProviders(<CrossPathProbe />, {
      route: `/map${initialSearch}`,
    })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(1)
    })
    const initialSeq = Number(onRequest.mock.calls.at(0)?.at(0))
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    // The same changed URL reaches the shared boundary twice: once through the
    // native popstate listener and once through the router location effect.
    act(() => {
      fireEvent.click(screen.getByRole('button', { name: 'change-one' }))
    })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(2)
    })
    expect(Number(onRequest.mock.calls.at(1)?.at(0))).toBe(initialSeq + 1)
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    // A genuinely different URL must apply again.
    act(() => {
      fireEvent.click(screen.getByRole('button', { name: 'change-two' }))
    })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(3)
    })
    expect(Number(onRequest.mock.calls.at(2)?.at(0))).toBe(initialSeq + 2)
  })

  it('reapplies_the_same_search_after_leaving_and_reentering_map', async () => {
    const search = '?lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${search}`)
    const onRequest = vi.fn()

    function ReentryProbe() {
      const location = useLocation()
      const navigate = useNavigate()

      return (
        <>
          <DeepLinkProbe />
          <MapViewRequestConsumer onRequest={onRequest} />
          <span data-testid="route">{location.pathname}</span>
          <button type="button" onClick={() => navigate('/watchdogs')}>
            leave-map
          </button>
          <button type="button" onClick={() => navigate(`/map${search}`)}>
            reenter-map
          </button>
        </>
      )
    }

    renderWithProviders(<ReentryProbe />, { route: `/map${search}` })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(1)
    })
    const firstSeq = Number(onRequest.mock.calls.at(0)?.at(0))
    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })

    fireEvent.click(screen.getByRole('button', { name: 'leave-map' }))
    await waitFor(() => {
      expect(screen.getByTestId('route').textContent).toBe('/watchdogs')
    })

    fireEvent.click(screen.getByRole('button', { name: 'reenter-map' }))
    await waitFor(() => {
      expect(screen.getByTestId('route').textContent).toBe('/map')
    })

    await waitFor(() => {
      expect(onRequest).toHaveBeenCalledTimes(2)
    })
    const secondSeq = Number(onRequest.mock.calls.at(1)?.at(0))
    expect(secondSeq).toBe(firstSeq + 1)
  })

  it('writes_panel_and_map_view_on_change', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    act(() => {
      useUiStore.getState().setPanel('scanner')
      useUiStore
        .getState()
        .setMapView({ lat: 50.5, lon: 20.1, zoom: 8, bbox: '14,49,24,55' })
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('panel')).toBe('scanner')
      expect(params.get('lat')).toBe('50.5')
      expect(params.get('lon')).toBe('20.1')
      expect(params.get('z')).toBe('8')
    })

    act(() => {
      useUiStore.getState().setPanel('los')
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('panel')).toBe('los')
      expect(params.get('lat')).toBe('50.5')
      expect(params.get('lon')).toBe('20.1')
      expect(params.get('z')).toBe('8')
    })
  })

  it('invalid_map_params_are_removed_and_not_applied', async () => {
    const invalidSearches = [
      '?panel=bogus&lat=NaN&lon=19.9&z=9',
      '?lat=91&lon=19.9&z=9',
      '?lat=50.1&lon=181&z=9',
      '?lat=50.1&lon=19.9&z=19',
      '?lat=50.1&lon=19.9',
    ]

    for (const search of invalidSearches) {
      resetStore()
      window.history.replaceState(null, '', `/map${search}`)

      const view = renderWithProviders(<DeepLinkProbe />, {
        route: `/map${search}`,
      })

      expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()
      await waitFor(() => {
        const state = useUiStore.getState()
        expect(state.panel).toBe('stations')
        expect(state.mapView).toEqual({
          lat: 52.0,
          lon: 19.0,
          zoom: 5,
          bbox: '',
        })
        expect(state.mapViewFromUrl).toBe(false)
        expect(state.mapViewRequest).toBeNull()
      })
      expect(window.location.search).toBe('')

      view.unmount()
    }
  })

  it('resets_the_camera_when_a_popstate_url_has_no_map_view', async () => {
    const search = '?lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${search}`)

    renderWithProviders(<DeepLinkProbe />, { route: `/map${search}` })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.mapViewFromUrl).toBe(true)
      expect(state.mapView).toMatchObject({ lat: 50.1, lon: 19.9, zoom: 9 })
    })

    act(() => {
      window.history.replaceState(null, '', '/map')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.mapView).toMatchObject({ lat: 52.0, lon: 19.0, zoom: 5 })
      expect(state.mapViewFromUrl).toBe(false)
      expect(state.mapViewRequest).toMatchObject({
        lat: 52.0,
        lon: 19.0,
        zoom: 5,
      })
    })
    expect(window.location.search).toBe('')
  })

  it('does_not_re_render_the_shell_for_map_view_updates', async () => {
    window.history.replaceState(null, '', '/map')
    const onRender = vi.fn()

    function RenderCountProbe() {
      useDeepLink()

      useEffect(() => {
        onRender()
      })

      return <div data-testid="render-count-probe" />
    }

    renderWithProviders(<RenderCountProbe />, { route: '/map' })
    expect(await screen.findByTestId('render-count-probe')).toBeInTheDocument()

    await waitFor(() => {
      expect(useUiStore.getState().mapViewRequest).toBeNull()
    })
    const rendersBeforePan = onRender.mock.calls.length

    for (let index = 0; index < 3; index += 1) {
      act(() => {
        useUiStore.getState().setMapView({
          lat: 50 + index,
          lon: 19 + index,
          zoom: 8,
          bbox: '14,49,24,55',
        })
      })
    }

    expect(onRender).toHaveBeenCalledTimes(rendersBeforePan)
  })

  it('applies_url_state_again_after_a_reset_without_stale_writes', async () => {
    const search = '?panel=los&lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${search}`)

    renderWithProviders(<DeepLinkProbe />, { route: `/map${search}` })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.panel).toBe('los')
      expect(state.mapView).toMatchObject({ lat: 50.1, lon: 19.9, zoom: 9 })
    })

    act(() => {
      useUiStore.getState().resetUiState()
    })

    await waitFor(() => {
      expect(useUiStore.getState().panel).toBe('stations')
    })

    // The default panel and the empty-bbox default camera must not overwrite
    // the URL before the next application.
    expect(window.location.search).toBe(search)

    act(() => {
      window.history.replaceState(null, '', `/map${search}`)
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      const state = useUiStore.getState()
      expect(state.panel).toBe('los')
      expect(state.mapView).toMatchObject({ lat: 50.1, lon: 19.9, zoom: 9 })
      expect(state.mapViewRequest).toMatchObject({
        lat: 50.1,
        lon: 19.9,
        zoom: 9,
      })
      expect(state.mapViewFromUrl).toBe(true)
    })
  })

  it('lets_a_selection_override_and_remove_a_conflicting_panel_param', async () => {
    const cases = [
      {
        selection: 'station=station-1',
        panel: 'stations',
        matches: () =>
          expect(useUiStore.getState().selectedStationId).toBe('station-1'),
      },
      {
        selection: 'live=repeater:repeater-1',
        panel: 'live',
        matches: () =>
          expect(useUiStore.getState().liveSelection).toEqual({
            kind: 'repeater',
            id: 'repeater-1',
          }),
      },
    ] as const

    for (const testCase of cases) {
      resetStore()
      const search = `?${testCase.selection}&panel=los`
      window.history.replaceState(null, '', `/map${search}`)

      const view = renderWithProviders(<DeepLinkProbe />, {
        route: `/map${search}`,
      })

      await waitFor(() => {
        expect(useUiStore.getState().panel).toBe(testCase.panel)
        testCase.matches()
      })

      expect(new URLSearchParams(window.location.search).has('panel')).toBe(
        false,
      )

      view.unmount()
    }
  })

  it('clears_map_view_from_url_when_the_url_has_no_map_view', async () => {
    useUiStore.setState({ mapViewFromUrl: true })
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })

    await waitFor(() => {
      expect(useUiStore.getState().mapViewFromUrl).toBe(false)
    })
  })

  it('does_not_write_map_params_until_a_real_bbox_arrives', async () => {
    window.history.replaceState(null, '', '/map')

    renderWithProviders(<DeepLinkProbe />, { route: '/map' })
    expect(await screen.findByTestId('deep-link-probe')).toBeInTheDocument()

    act(() => {
      useUiStore
        .getState()
        .setMapView({ lat: 50.5, lon: 20.1, zoom: 8, bbox: '' })
    })

    await waitFor(() => {
      expect(useUiStore.getState().mapView.zoom).toBe(8)
    })

    let params = new URLSearchParams(window.location.search)
    expect(params.has('lat')).toBe(false)
    expect(params.has('lon')).toBe(false)
    expect(params.has('z')).toBe(false)

    act(() => {
      useUiStore
        .getState()
        .setMapView({ lat: 50.5, lon: 20.1, zoom: 8, bbox: '14,49,24,55' })
    })

    await waitFor(() => {
      params = new URLSearchParams(window.location.search)
      expect(params.get('lat')).toBe('50.5')
      expect(params.get('lon')).toBe('20.1')
      expect(params.get('z')).toBe('8')
    })
  })

  it('as_of_station_and_live_survive_map_view_writes', async () => {
    const stationSearch =
      '?as_of=2026-09-30&station=station-1&lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${stationSearch}`)

    const stationView = renderWithProviders(<DeepLinkProbe />, {
      route: `/map${stationSearch}`,
    })

    await waitFor(() => {
      expect(useUiStore.getState().selectedStationId).toBe('station-1')
    })

    act(() => {
      useUiStore.getState().setPanel('los')
      useUiStore
        .getState()
        .setMapView({ lat: 51.2, lon: 20.3, zoom: 7, bbox: '14,49,24,55' })
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('as_of')).toBe('2026-09-30')
      expect(params.get('station')).toBe('station-1')
      expect(params.get('lat')).toBe('51.2')
      expect(params.get('lon')).toBe('20.3')
      expect(params.get('z')).toBe('7')
    })

    stationView.unmount()

    resetStore()
    const liveSearch = '?live=repeater:repeater-1&lat=50.1&lon=19.9&z=9'
    window.history.replaceState(null, '', `/map${liveSearch}`)

    renderWithProviders(<DeepLinkProbe />, { route: `/map${liveSearch}` })

    await waitFor(() => {
      expect(useUiStore.getState().liveSelection).toEqual({
        kind: 'repeater',
        id: 'repeater-1',
      })
    })

    act(() => {
      useUiStore
        .getState()
        .setMapView({ lat: 49.5, lon: 18.2, zoom: 6, bbox: '14,49,24,55' })
    })

    await waitFor(() => {
      const params = new URLSearchParams(window.location.search)
      expect(params.get('live')).toBe('repeater:repeater-1')
      expect(params.get('lat')).toBe('49.5')
      expect(params.get('lon')).toBe('18.2')
      expect(params.get('z')).toBe('6')
    })
  })
})

describe('TopBar time travel', () => {
  beforeEach(() => {
    vi.useRealTimers()
  })

  it('mounts the control and reads the current asOf from the store', () => {
    render(<TopBar isDesktop onOpenPanel={vi.fn()} />)

    expect(screen.getByRole('slider', { name: 'Data historyczna' })).toBeVisible()

    act(() => {
      useUiStore.getState().setAsOf('2026-05-10')
    })

    expect(screen.getByTestId('time-badge')).toHaveTextContent('10.05.2026')
  })

  it('keeps the slider reachable with a 44px thumb on tablet', () => {
    render(<TopBar isDesktop={false} onOpenPanel={vi.fn()} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })

    expect(slider).not.toBeDisabled()
    expect(slider).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:[&::-webkit-slider-thumb]:size-11',
    )
    expect(screen.getByRole('button', { name: 'Live' })).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:min-w-11',
    )
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:min-w-11',
    )
  })
})
