import { act, screen, waitFor } from '@testing-library/react'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp } from '@/test/render'
import type { UserPreferences } from '@/types/api'

interface MockMapProps {
  asOf?: string | null
  filters?: Record<string, boolean | string[]>
  viewRequest?: { lat: number; lon: number; zoom: number; seq: number } | null
}

const mapProps = vi.hoisted(() => ({
  current: null as MockMapProps | null,
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: MockMapProps,
      ref: ForwardedRef<{ flyTo: () => void }>,
    ) {
      mapProps.current = props
      React.useImperativeHandle(ref, () => ({ flyTo: () => {} }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

const DEFAULTS: UserPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: '2026-12-14T12:00:00Z',
}

function preferencesWith(
  default_map_query: string | null,
): UserPreferences {
  return { ...DEFAULTS, default_map_query }
}

function mockPreferences(query: string | null, delayMs = 0) {
  let calls = 0
  server.use(
    http.get('/api/v1/me/preferences', async () => {
      calls += 1
      if (delayMs > 0) {
        await new Promise((resolve) => setTimeout(resolve, delayMs))
      }
      return HttpResponse.json(preferencesWith(query))
    }),
  )
  return () => calls
}

beforeEach(() => {
  mapProps.current = null
})

describe('MapPage default map query', () => {
  it('redirects an empty /map URL to the default query with replace without blocking the map render', async () => {
    const getCalls = mockPreferences(
      'lat=52.2&lon=21&z=10&layers=stations',
      30,
    )

    const { router } = renderApp({ route: '/map' })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/map')
      expect(router.state.location.search).toBe(
        '?lat=52.2&lon=21&z=10&layers=stations',
      )
      expect(router.state.historyAction).toBe('REPLACE')
    })

    await waitFor(() => {
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 52.2,
        lon: 21,
        zoom: 10,
      })
      expect(mapProps.current?.filters).toMatchObject({
        showStations: true,
        showBtsSites: false,
        showLinks: false,
      })
    })
    expect(getCalls()).toBe(1)
  })

  it('leaves explicit deep links untouched, applies the default on in-app /map navigation, and restores history without looping', async () => {
    mockPreferences('lat=52.2&lon=21&z=10&layers=stations')

    const { router } = renderApp({
      route: '/map?station=station-1&panel=stations',
    })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?panel=stations&station=station-1',
      )
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
    expect(router.state.location.search).toBe(
      '?panel=stations&station=station-1',
    )

    await act(async () => {
      await router.navigate('/map')
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?lat=52.2&lon=21&z=10&layers=stations',
      )
      expect(router.state.historyAction).toBe('REPLACE')
      expect(mapProps.current?.viewRequest).toMatchObject({
        lat: 52.2,
        lon: 21,
        zoom: 10,
      })
      expect(mapProps.current?.filters).toMatchObject({
        showStations: true,
        showBtsSites: false,
        showLinks: false,
      })
    })

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?panel=stations&station=station-1',
      )
    })

    await act(async () => {
      await router.navigate(1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?lat=52.2&lon=21&z=10&layers=stations',
      )
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
    expect(router.state.location.search).toBe(
      '?lat=52.2&lon=21&z=10&layers=stations',
    )
  })

  it('does not navigate when the preference is unset', async () => {
    const getCalls = mockPreferences(null)

    const { router } = renderApp({ route: '/map' })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(getCalls()).toBe(1)
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })
    expect(router.state.location.search).toBe('')
  })

  it('applies the default only once even when the bridge canonicalizes the query back to /map', async () => {
    mockPreferences('as_of=not-a-date')

    const { router } = renderApp({ route: '/map' })

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 80))
    })
    const stableKey = router.state.location.key
    expect(router.state.location.search).toBe('')
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 80))
    })
    expect(router.state.location.search).toBe('')
    expect(router.state.location.key).toBe(stableKey)
  })

  it('does not reapply the default when the user clears the map URL after it was applied', async () => {
    mockPreferences('lat=52.2&lon=21&z=10&layers=stations')

    const { router } = renderApp({ route: '/map' })
    expect(await screen.findByTestId('map-page')).toBeInTheDocument()

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?lat=52.2&lon=21&z=10&layers=stations',
      )
    })

    await act(async () => {
      await router.navigate('/map')
    })
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 60))
    })
    expect(router.state.location.search).toBe('')

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?lat=52.2&lon=21&z=10&layers=stations',
      )
    })
  })
})
