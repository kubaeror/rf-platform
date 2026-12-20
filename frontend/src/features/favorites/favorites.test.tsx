import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { BtsDetailDrawer } from '@/features/bts/BtsDetailDrawer'
import { LiveDetailPopover } from '@/features/live/LiveDetailPopover'
import { AsnDetailPanel } from '@/features/network/AsnDetailPanel'
import { CityDetailPanel } from '@/features/network/CityDetailPanel'
import { FacilityDetailPanel } from '@/features/network/FacilityDetailPanel'
import { IxpsList } from '@/features/network/IxpsList'
import { LandingsList } from '@/features/network/LandingsList'
import { RouteDetailPanel } from '@/features/network/RouteDetailPanel'
import {
  makeAsnDetail,
  makeCityConnectivity,
  makeCityDetail,
  makeFacilityDetail,
  makeIxp,
  makeLanding,
  makePage,
  makeRouteDetail,
} from '@/features/network/testFixtures'
import { StationDetailPanel } from '@/features/stations/StationDetailPanel'
import { renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type {
  BtsSiteDetail,
  FavoriteEntityType,
  FavoriteItem,
  LiveRepeaterDetail,
  StationDetail,
} from '@/types/api'

import { FavoriteToggleButton } from './FavoriteToggleButton'
import {
  favoriteHref,
  favoriteSubtitle,
  useFavorites,
  useRemoveFavorite,
} from './useFavorites'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  vi.restoreAllMocks()
})

function makeFavorite(overrides: Partial<FavoriteItem> = {}): FavoriteItem {
  return {
    entity_type: 'STATION',
    entity_key: 'station-1',
    label: 'Warszawa RRL',
    subtitle: 'Warszawa',
    available: true,
    created_at: '2026-12-14T10:00:00Z',
    ...overrides,
  }
}

function favoritesHandler(items: () => FavoriteItem[]) {
  return http.get('/api/v1/me/favorites', () =>
    HttpResponse.json({ items: items() }),
  )
}

describe('FavoriteToggleButton', () => {
  it('toggles aria-pressed immediately and disables while the mutation is pending', async () => {
    const user = userEvent.setup()
    let items: FavoriteItem[] = []
    let releasePut!: () => void
    const putPending = new Promise<void>((resolve) => {
      releasePut = resolve
    })
    let putPath = ''
    let deletePath = ''

    server.use(
      favoritesHandler(() => items),
      http.put(
        '/api/v1/me/favorites/:entityType/:entityKey',
        async ({ request, params }) => {
          putPath = `${new URL(request.url).pathname}|${String(params.entityType)}|${String(params.entityKey)}`
          await putPending
          items = [makeFavorite()]
          return HttpResponse.json(items[0], { status: 201 })
        },
      ),
      http.delete(
        '/api/v1/me/favorites/:entityType/:entityKey',
        ({ request, params }) => {
          deletePath = `${new URL(request.url).pathname}|${String(params.entityType)}|${String(params.entityKey)}`
          items = []
          return new HttpResponse(null, { status: 204 })
        },
      ),
    )

    renderWithProviders(
      <FavoriteToggleButton
        entityType="STATION"
        entityKey="station-1"
        label="Warszawa RRL"
      />,
    )

    const addButton = await screen.findByRole('button', {
      name: 'Dodaj do ulubionych',
    })
    expect(addButton).toHaveAttribute('aria-pressed', 'false')
    expect(addButton).not.toBeDisabled()

    await user.click(addButton)

    const removeButton = screen.getByRole('button', {
      name: 'Usuń z ulubionych',
    })
    expect(removeButton).toHaveAttribute('aria-pressed', 'true')
    expect(removeButton).toBeDisabled()
    expect(removeButton).toHaveAttribute('aria-busy', 'true')
    expect(putPath).toBe(
      '/api/v1/me/favorites/STATION/station-1|STATION|station-1',
    )

    releasePut()
    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: 'Usuń z ulubionych' }),
      ).toBeEnabled()
    })
    expect(toast.success).toHaveBeenCalledWith('Dodano do ulubionych.')

    await user.click(
      screen.getByRole('button', { name: 'Usuń z ulubionych' }),
    )
    const afterRemove = screen.getByRole('button', {
      name: 'Dodaj do ulubionych',
    })
    expect(afterRemove).toHaveAttribute('aria-pressed', 'false')
    expect(afterRemove).toBeDisabled()
    expect(deletePath).toBe(
      '/api/v1/me/favorites/STATION/station-1|STATION|station-1',
    )

    await waitFor(() => {
      expect(
        screen.getByRole('button', { name: 'Dodaj do ulubionych' }),
      ).toBeEnabled()
    })
    expect(toast.success).toHaveBeenCalledWith('Usunięto z ulubionych.')
  })

  it('rolls back the optimistic press and shows a toast on error', async () => {
    const user = userEvent.setup()
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      favoritesHandler(() => []),
      http.put('/api/v1/me/favorites/:entityType/:entityKey', async () => {
        await pending
        return HttpResponse.json(
          { error: { code: 'favorite_limit_reached', message: 'limit' } },
          { status: 409 },
        )
      }),
    )

    renderWithProviders(
      <FavoriteToggleButton entityType="STATION" entityKey="station-1" />,
    )

    const button = await screen.findByRole('button', {
      name: 'Dodaj do ulubionych',
    })
    await user.click(button)
    expect(
      screen.getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')

    release()
    expect(
      await screen.findByRole('button', { name: 'Dodaj do ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'false')
    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Osiągnięto limit 200 ulubionych.',
      )
    })
  })

  it('removes an optimistic favorite from the hook cache before refetch', async () => {
    const items = [makeFavorite()]
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      favoritesHandler(() => items),
      http.delete(
        '/api/v1/me/favorites/:entityType/:entityKey',
        async () => {
          await pending
          return new HttpResponse(null, { status: 204 })
        },
      ),
    )

    let mutate: ReturnType<typeof useRemoveFavorite>['mutateAsync'] | null =
      null

    function HooksProbe() {
      const favorites = useFavorites()
      const remove = useRemoveFavorite()
      mutate = remove.mutateAsync
      return (
        <div data-testid="hook-items">
          {(favorites.data?.items ?? []).map((item) => item.entity_key).join(',')}
        </div>
      )
    }

    renderWithProviders(<HooksProbe />)
    await waitFor(() => {
      expect(screen.getByTestId('hook-items')).toHaveTextContent('station-1')
    })

    const removal = mutate!({
      entityType: 'STATION',
      entityKey: 'station-1',
    })
    await waitFor(() => {
      expect(screen.getByTestId('hook-items')).toHaveTextContent('')
    })
    release()
    await removal
  })
})

describe('favoriteHref', () => {
  it('builds links for each available entity type and no link when unavailable', () => {
    expect(favoriteHref(makeFavorite())).toBe(
      '/map?station=station-1&layers=stations',
    )
    expect(
      favoriteHref(
        makeFavorite({
          entity_type: 'BTS_SITE',
          entity_key: 'uke:1111111111111111',
        }),
      ),
    ).toBe('/bts?site=uke%3A1111111111111111')
    expect(
      favoriteHref(
        makeFavorite({
          entity_type: 'REPEATER',
          entity_key: 'repeater-1',
        }),
      ),
    ).toBe('/map?live=repeater%3Arepeater-1')
    expect(
      favoriteHref(
        makeFavorite({
          entity_key: 'missing',
          available: false,
        }),
      ),
    ).toBeNull()
  })

  it('builds links for every network favorite entity type', () => {
    const cases: Array<[FavoriteEntityType, string, string, string]> = [
      ['NETWORK_CITY', '1', 'PL', '/network?tab=cities&city=1'],
      ['NETWORK_ROUTE', '31', 'SUBMARINE_CABLE', '/network?tab=routes&route=31'],
      ['NETWORK_IXP', '200', 'Testowo', '/network?tab=ixps'],
      ['NETWORK_ASN', '1', 'AS64500', '/network?tab=routing&asn=64500'],
      ['NETWORK_LANDING', '41', 'Testowo', '/network?tab=landings'],
      [
        'NETWORK_FACILITY',
        '100',
        'Testowo',
        '/network?tab=facilities&facility=100',
      ],
    ]
    for (const [entityType, entityKey, subtitle, href] of cases) {
      expect(
        favoriteHref(
          makeFavorite({
            entity_type: entityType,
            entity_key: entityKey,
            label: 'Sieć',
            subtitle,
          }),
        ),
      ).toBe(href)
    }
  })

  it('localizes network route subtitles without leaking raw route_type enums', () => {
    expect(
      favoriteSubtitle(
        makeFavorite({
          entity_type: 'NETWORK_ROUTE',
          subtitle: 'SUBMARINE_CABLE',
        }),
      ),
    ).toBe('Kabel podmorski')
    expect(
      favoriteSubtitle(
        makeFavorite({
          entity_type: 'NETWORK_ROUTE',
          subtitle: 'TERRESTRIAL_FIBER',
        }),
      ),
    ).toBe('Światłowód lądowy')

    for (const subtitle of ['BOGUS', 'Submarine_Cable ', '  ']) {
      const rendered = favoriteSubtitle(
        makeFavorite({ entity_type: 'NETWORK_ROUTE', subtitle }),
      )
      expect(rendered).not.toBe('BOGUS')
      expect(rendered).not.toBe(subtitle)
    }
    expect(
      favoriteSubtitle(
        makeFavorite({ entity_type: 'NETWORK_ROUTE', subtitle: 'BOGUS' }),
      ),
    ).toBe('Nieznana wartość')
    expect(
      favoriteSubtitle(
        makeFavorite({ entity_type: 'NETWORK_ROUTE', subtitle: null }),
      ),
    ).toBeNull()

    expect(
      favoriteSubtitle(
        makeFavorite({ entity_type: 'NETWORK_CITY', subtitle: 'PL' }),
      ),
    ).toBe('PL')
    expect(
      favoriteSubtitle(
        makeFavorite({ entity_type: 'STATION', subtitle: 'Warszawa' }),
      ),
    ).toBe('Warszawa')
    expect(
      favoriteSubtitle(
        makeFavorite({ entity_type: 'STATION', subtitle: null }),
      ),
    ).toBeNull()
  })

  it('opens NETWORK_ASN favorites at the ASN number, falling back to the routing tab without one', () => {
    expect(
      favoriteHref(
        makeFavorite({
          entity_type: 'NETWORK_ASN',
          entity_key: '1',
          subtitle: 'as64501',
        }),
      ),
    ).toBe('/network?tab=routing&asn=64501')
    for (const subtitle of [null, '', 'Warszawa', 'AS', 'AS0', 'AS99999999999']) {
      expect(
        favoriteHref(
          makeFavorite({
            entity_type: 'NETWORK_ASN',
            entity_key: '1',
            subtitle,
          }),
        ),
      ).toBe('/network?tab=routing')
    }
  })
})

describe('favorite toggles in detail surfaces', () => {
  const STATION_DETAIL: StationDetail = {
    id: 'station-1',
    station_name: 'Warszawa RRL',
    callsign: 'SP5ABC',
    station_kind: 'FB',
    network_type: 'RRL',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    location_precision: 'EXACT',
    valid_to: null,
    data_quality: 'HIGH',
    permit_number: 'PRM-1',
    permit_status: 'ACTIVE',
    operator_name: 'Operator',
    teryt_code: '146501',
    coverage_radius_km: 10,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: '2026-01-01',
    last_seen_snapshot: '2026-12-14',
    channels: [],
    sources: [],
  }

  const BTS_KEY = 'uke:1111111111111111'
  const BTS_DETAIL: BtsSiteDetail = {
    site: {
      site_key: BTS_KEY,
      operator_key: 'orange',
      operator_name: 'Orange',
      match_state: 'MATCHED',
      confidence: 99,
      network_types: ['LTE'],
      has_uke: true,
      has_opencellid: false,
      cell_count: 0,
      permit_count: 1,
      status: 'ACTIVE',
      location: { lat: 52.2, lon: 21 },
      location_precision: 'UKE_PERMIT',
      location_name: 'Warszawa',
      last_seen_at: '2026-12-14T10:00:00Z',
      licenses: [],
    },
    uke: [],
    opencellid: [],
    cell_count: 0,
    cells_truncated: false,
  }

  const REPEATER_DETAIL: LiveRepeaterDetail = {
    id: 'repeater-1',
    source_type: 'BRANDMEISTER',
    source_id: '260101',
    callsign: 'SP5E2E',
    name: 'Warszawa',
    repeater_kind: 'REPEATER',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    freq_tx_hz: 439_000_000,
    freq_rx_hz: 431_000_000,
    color_code: 1,
    ctcss_tenths_hz: null,
    mode: 'DMR',
    status: 'ONLINE',
    last_seen_at: '2026-12-14T10:00:00Z',
    updated_at: '2026-12-14T10:00:00Z',
    description: null,
    website: null,
    first_seen_at: '2026-01-01T00:00:00Z',
    last_changed_at: null,
  }

  it('integrates into StationDetailPanel and opens a favorite from the station', async () => {
    const user = userEvent.setup()
    let items: FavoriteItem[] = []
    let putPath = ''

    server.use(
      favoritesHandler(() => items),
      http.get('/api/v1/stations/:id', () => HttpResponse.json(STATION_DETAIL)),
      http.get('/api/v1/stations/:id/history', () =>
        HttpResponse.json({ items: [], total: 0, limit: 50, offset: 0 }),
      ),
      http.put(
        '/api/v1/me/favorites/:entityType/:entityKey',
        ({ request, params }) => {
          putPath = `${new URL(request.url).pathname}|${String(params.entityType)}|${String(params.entityKey)}`
          items = [
            makeFavorite({
              entity_type: 'STATION',
              entity_key: String(params.entityKey),
            }),
          ]
          return HttpResponse.json(items[0], { status: 201 })
        },
      ),
    )

    renderWithProviders(
      <StationDetailPanel stationId="station-1" asOf={null} onFlyTo={() => {}} />,
      { mapUi: { selectedStationId: 'station-1' } },
    )

    expect(
      await screen.findByRole('heading', { name: 'Warszawa RRL' }),
    ).toBeInTheDocument()
    const toggle = screen.getByRole('button', { name: 'Dodaj do ulubionych' })
    await user.click(toggle)

    expect(
      screen.getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')
    await waitFor(() => {
      expect(putPath).toBe(
        '/api/v1/me/favorites/STATION/station-1|STATION|station-1',
      )
    })
  })

  it('integrates into BtsDetailDrawer', async () => {
    const user = userEvent.setup()
    let putPath = ''
    server.use(
      favoritesHandler(() => []),
      http.put(
        '/api/v1/me/favorites/:entityType/:entityKey',
        ({ request, params }) => {
          putPath = `${new URL(request.url).pathname}|${String(params.entityType)}|${decodeURIComponent(String(params.entityKey))}`
          return HttpResponse.json(
            makeFavorite({
              entity_type: 'BTS_SITE',
              entity_key: String(params.entityKey),
              label: 'Orange',
            }),
            { status: 201 },
          )
        },
      ),
    )

    renderWithProviders(
      <BtsDetailDrawer
        siteKey={BTS_KEY}
        detail={BTS_DETAIL}
        isPending={false}
        isError={false}
        error={null}
        onRetry={() => {}}
        onClose={() => {}}
      />,
    )

    const drawer = await screen.findByTestId('bts-detail-drawer')
    const toggle = await within(drawer).findByRole('button', {
      name: 'Dodaj do ulubionych',
    })
    await user.click(toggle)
    expect(
      within(drawer).getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')
    await waitFor(() => {
      expect(putPath).toBe(
        `/api/v1/me/favorites/BTS_SITE/${encodeURIComponent(BTS_KEY)}|BTS_SITE|${BTS_KEY}`,
      )
    })
  })

  it.each([
    {
      name: 'CityDetailPanel',
      entityType: 'NETWORK_CITY' as const,
      entityKey: '1',
      route: '/network?city=1',
      handlers: [
        http.get('/api/infra/v1/network/cities/:id', () =>
          HttpResponse.json(makeCityDetail()),
        ),
        http.get('/api/infra/v1/network/cities/:id/connectivity', () =>
          HttpResponse.json(makeCityConnectivity()),
        ),
      ],
      render: () => <CityDetailPanel cityId={1} />,
    },
    {
      name: 'RouteDetailPanel',
      entityType: 'NETWORK_ROUTE' as const,
      entityKey: '31',
      route: '/network?tab=routes&route=31',
      handlers: [
        http.get('/api/infra/v1/network/routes/:id', () =>
          HttpResponse.json(makeRouteDetail()),
        ),
      ],
      render: () => <RouteDetailPanel routeId={31} />,
    },
    {
      name: 'FacilityDetailPanel',
      entityType: 'NETWORK_FACILITY' as const,
      entityKey: '100',
      route: '/network?tab=facilities&facility=100',
      handlers: [
        http.get('/api/infra/v1/network/facilities/:id', () =>
          HttpResponse.json(makeFacilityDetail()),
        ),
      ],
      render: () => <FacilityDetailPanel facilityId={100} />,
    },
    {
      name: 'AsnDetailPanel',
      entityType: 'NETWORK_ASN' as const,
      entityKey: '1',
      route: '/network?tab=routing&asn=64500',
      handlers: [
        http.get('/api/infra/v1/network/asns/:asn', () =>
          HttpResponse.json(makeAsnDetail()),
        ),
      ],
      render: () => <AsnDetailPanel asn={64500} />,
    },
    {
      name: 'IxpsList',
      entityType: 'NETWORK_IXP' as const,
      entityKey: '200',
      route: '/network?tab=ixps',
      toggleSuffix: 'TEST-IX-A',
      handlers: [
        http.get('/api/infra/v1/network/ixps', () =>
          HttpResponse.json(makePage([makeIxp()])),
        ),
      ],
      render: () => <IxpsList />,
    },
    {
      name: 'LandingsList',
      entityType: 'NETWORK_LANDING' as const,
      entityKey: '41',
      route: '/network?tab=landings',
      toggleSuffix: 'Test Landing A',
      handlers: [
        http.get('/api/infra/v1/network/landings', () =>
          HttpResponse.json(makePage([makeLanding()])),
        ),
      ],
      render: () => <LandingsList />,
    },
  ])(
    'integrates a network favorite toggle into $name',
    async ({ entityType, entityKey, route, toggleSuffix, handlers, render }) => {
      const user = userEvent.setup()
      let putPath = ''
      let items: FavoriteItem[] = []
      server.use(
        ...handlers,
        favoritesHandler(() => items),
        http.put(
          '/api/v1/me/favorites/:entityType/:entityKey',
          ({ request, params }) => {
            putPath = `${new URL(request.url).pathname}|${String(params.entityType)}|${String(params.entityKey)}`
            const created = makeFavorite({
              entity_type: entityType,
              entity_key: entityKey,
              label: 'Test',
            })
            items = [created]
            return HttpResponse.json(created, { status: 201 })
          },
        ),
      )

      renderWithProviders(render(), { route })

      const addName = toggleSuffix
        ? `Dodaj do ulubionych: ${toggleSuffix}`
        : 'Dodaj do ulubionych'
      const removeName = toggleSuffix
        ? `Usuń z ulubionych: ${toggleSuffix}`
        : 'Usuń z ulubionych'
      const toggle = await screen.findByRole('button', {
        name: addName,
      })
      await user.click(toggle)
      expect(
        await screen.findByRole('button', { name: removeName }),
      ).toHaveAttribute('aria-pressed', 'true')
      if (toggleSuffix) {
        expect(
          screen.queryByRole('button', { name: 'Dodaj do ulubionych' }),
        ).not.toBeInTheDocument()
      }
      await waitFor(() => {
        expect(putPath).toBe(
          `/api/v1/me/favorites/${entityType}/${entityKey}|${entityType}|${entityKey}`,
        )
      })
    },
  )

  it('integrates into the repeater popover footer', async () => {
    const user = userEvent.setup()
    let putPath = ''
    server.use(
      favoritesHandler(() => []),
      http.get('/api/v1/live/repeaters/:id', () =>
        HttpResponse.json(REPEATER_DETAIL),
      ),
      http.put(
        '/api/v1/me/favorites/:entityType/:entityKey',
        ({ request, params }) => {
          putPath = `${new URL(request.url).pathname}|${String(params.entityType)}|${String(params.entityKey)}`
          return HttpResponse.json(
            makeFavorite({
              entity_type: 'REPEATER',
              entity_key: String(params.entityKey),
              label: 'SP5E2E',
            }),
            { status: 201 },
          )
        },
      ),
    )

    renderWithProviders(
      <LiveDetailPopover
        selection={{ kind: 'repeater', id: 'repeater-1' }}
        onClose={() => {}}
      />,
    )

    const footer = await screen.findByTestId('live-detail-footer')
    const toggle = await within(footer).findByRole('button', {
      name: 'Dodaj do ulubionych',
    })
    await user.click(toggle)
    expect(
      within(footer).getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')
    await waitFor(() => {
      expect(putPath).toBe(
        '/api/v1/me/favorites/REPEATER/repeater-1|REPEATER|repeater-1',
      )
    })
  })
})
