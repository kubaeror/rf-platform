import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type { FavoriteItem } from '@/types/api'

import { FavoritesPage } from './FavoritesPage'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

beforeEach(() => {
  vi.clearAllMocks()
})

afterEach(() => {
  document.title = 'RF Platform'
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

describe('FavoritesPage', () => {
  it('groups favorites into Stacje, BTS and Przemienniki with correct links', async () => {
    const items = [
      makeFavorite(),
      makeFavorite({
        entity_type: 'BTS_SITE',
        entity_key: 'uke:1111111111111111',
        label: 'Orange BTS',
        subtitle: 'orange',
      }),
      makeFavorite({
        entity_type: 'REPEATER',
        entity_key: 'repeater-1',
        label: 'SP5E2E',
        subtitle: 'Warszawa',
      }),
      makeFavorite({
        entity_type: 'STATION',
        entity_key: 'station-old',
        label: null,
        subtitle: null,
        available: false,
      }),
    ]
    server.use(favoritesHandler(() => items))

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Ulubione' }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(
      await screen.findByRole('link', { name: 'Warszawa RRL' }),
    ).toBeInTheDocument()

    for (const heading of ['Stacje', 'BTS', 'Przemienniki']) {
      expect(
        screen.getByRole('heading', { level: 2, name: heading }),
      ).toBeInTheDocument()
    }

    expect(
      screen.getByRole('link', { name: 'Warszawa RRL' }),
    ).toHaveAttribute('href', '/map?station=station-1&layers=stations')
    expect(
      screen.getByRole('link', { name: 'Orange BTS' }),
    ).toHaveAttribute('href', '/bts?site=uke%3A1111111111111111')
    expect(
      screen.getByRole('link', { name: 'SP5E2E' }),
    ).toHaveAttribute('href', '/map?live=repeater%3Arepeater-1')

    expect(screen.getAllByText('Warszawa').length).toBeGreaterThanOrEqual(2)
    expect(screen.getByText('orange')).toBeInTheDocument()

    const unavailableRow = screen
      .getAllByTestId('favorite-row')
      .find((row) => within(row).queryByText('Niedostępne'))
    expect(unavailableRow).toBeDefined()
    expect(
      within(unavailableRow as HTMLElement).getByText('station-old'),
    ).toBeInTheDocument()
    expect(
      within(unavailableRow as HTMLElement).queryByRole('link'),
    ).not.toBeInTheDocument()
    expect(
      within(unavailableRow as HTMLElement).getByText('Niedostępne'),
    ).toBeInTheDocument()
    expect(
      within(unavailableRow as HTMLElement).getByRole('button', {
        name: 'Usuń z ulubionych: station-old',
      }),
    ).toBeEnabled()

    expect(screen.queryByText('STATION')).not.toBeInTheDocument()
    expect(screen.queryByText('BTS_SITE')).not.toBeInTheDocument()
    expect(screen.queryByText('REPEATER')).not.toBeInTheDocument()
  })

  it('groups network favorites with links to the network tabs and detail panels', async () => {
    const items = [
      makeFavorite({
        entity_type: 'NETWORK_CITY',
        entity_key: '1',
        label: 'Testowo',
        subtitle: 'PL',
      }),
      makeFavorite({
        entity_type: 'NETWORK_ROUTE',
        entity_key: '31',
        label: 'TEST-CABLE-1',
        subtitle: 'SUBMARINE_CABLE',
      }),
      makeFavorite({
        entity_type: 'NETWORK_IXP',
        entity_key: '200',
        label: 'TEST-IX-A',
        subtitle: 'Testowo',
      }),
      makeFavorite({
        entity_type: 'NETWORK_ASN',
        entity_key: '1',
        label: 'Test AS',
        subtitle: 'AS64500',
      }),
      makeFavorite({
        entity_type: 'NETWORK_LANDING',
        entity_key: '41',
        label: 'Test Landing A',
        subtitle: 'Testowo',
      }),
      makeFavorite({
        entity_type: 'NETWORK_FACILITY',
        entity_key: '100',
        label: 'Test Data Center A',
        subtitle: 'Testowo',
      }),
    ]
    server.use(favoritesHandler(() => items))

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    for (const heading of [
      'Miasta',
      'Trasy',
      'IXP',
      'ASN',
      'Punkty lądowania',
      'Obiekty sieci',
    ]) {
      expect(
        await screen.findByRole('heading', { level: 2, name: heading }),
      ).toBeInTheDocument()
    }

    const links: Array<[string, string]> = [
      ['Testowo', '/network?tab=cities&city=1'],
      ['TEST-CABLE-1', '/network?tab=routes&route=31'],
      ['TEST-IX-A', '/network?tab=ixps'],
      ['Test AS', '/network?tab=routing&asn=64500'],
      ['Test Landing A', '/network?tab=landings'],
      ['Test Data Center A', '/network?tab=facilities&facility=100'],
    ]
    for (const [label, href] of links) {
      expect(screen.getByRole('link', { name: label })).toHaveAttribute(
        'href',
        href,
      )
    }
    expect(screen.queryByText('NETWORK_CITY')).not.toBeInTheDocument()
    expect(screen.getByText('Kabel podmorski')).toBeInTheDocument()
    expect(screen.queryByText('SUBMARINE_CABLE')).not.toBeInTheDocument()
  })

  it('removes a favorite with an optimistic update and refreshes the list', async () => {
    const user = userEvent.setup()
    let items = [
      makeFavorite(),
      makeFavorite({
        entity_key: 'station-2',
        label: 'Kraków RRL',
        subtitle: 'Kraków',
      }),
    ]
    let deletes = 0
    let deletedPath = ''
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      favoritesHandler(() => items),
      http.delete(
        '/api/v1/me/favorites/:entityType/:entityKey',
        async ({ request, params }) => {
          deletes += 1
          deletedPath = `${new URL(request.url).pathname}|${
            String(params.entityType)
          }|${String(params.entityKey)}`
          await pending
          items = items.filter((item) => item.entity_key !== 'station-1')
          return new HttpResponse(null, { status: 204 })
        },
      ),
    )

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    expect(await screen.findByText('Warszawa RRL')).toBeInTheDocument()
    await user.click(
      screen.getByRole('button', {
        name: 'Usuń z ulubionych: Warszawa RRL',
      }),
    )

    // Optimistic removal: the row disappears before the request settles.
    expect(screen.queryByText('Warszawa RRL')).not.toBeInTheDocument()
    expect(deletes).toBe(1)
    expect(deletedPath).toBe(
      '/api/v1/me/favorites/STATION/station-1|STATION|station-1',
    )

    release()
    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith('Usunięto z ulubionych.')
    })
    expect(screen.getByText('Kraków RRL')).toBeInTheDocument()
    expect(screen.queryByText('Warszawa RRL')).not.toBeInTheDocument()
  })

  it('restores a favorite and shows a toast when removal fails', async () => {
    const user = userEvent.setup()
    const items = [makeFavorite()]

    server.use(
      favoritesHandler(() => items),
      http.delete('/api/v1/me/favorites/:entityType/:entityKey', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'raw delete failure' } },
          { status: 500 },
        ),
      ),
    )

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    expect(await screen.findByText('Warszawa RRL')).toBeInTheDocument()
    await user.click(
      screen.getByRole('button', {
        name: 'Usuń z ulubionych: Warszawa RRL',
      }),
    )

    expect(await screen.findByText('Warszawa RRL')).toBeInTheDocument()
    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(screen.queryByText('raw delete failure')).not.toBeInTheDocument()
  })

  it('shows an empty state with a call to action to the map', async () => {
    server.use(favoritesHandler(() => []))

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    expect(await screen.findByText('Brak ulubionych')).toBeInTheDocument()
    expect(
      screen.getByText(
        /Dodaj stację, BTS lub przemiennik do ulubionych/,
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Przejdź do mapy' }),
    ).toHaveAttribute('href', '/map')
    expect(screen.queryByTestId('favorite-row')).not.toBeInTheDocument()
  })

  it('shows an error state exclusively and retries', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/me/favorites', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw favorites failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ items: [makeFavorite()] })
      }),
    )

    renderWithProviders(<FavoritesPage />, { route: '/favorites' })

    expect(
      await screen.findByText(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      ),
    ).toBeInTheDocument()
    expect(screen.queryByText('raw favorites failure')).not.toBeInTheDocument()
    expect(screen.queryByText('Brak ulubionych')).not.toBeInTheDocument()
    expect(screen.queryByTestId('favorite-row')).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByText('Warszawa RRL')).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('is routed at /favorites with title, breadcrumb, and nav entry', async () => {
    server.use(favoritesHandler(() => [makeFavorite()]))

    renderApp({ route: '/favorites' })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Ulubione' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(document.title).toBe('Ulubione — RF Platform')
    })

    const breadcrumb = screen.getByRole('navigation', {
      name: 'Ścieżka nawigacji',
    })
    expect(within(breadcrumb).getByText('Dane')).toBeInTheDocument()
    expect(within(breadcrumb).getByText('Ulubione')).toBeInTheDocument()

    const nav = await screen.findByRole('navigation', {
      name: 'Menu główne',
    })
    const link = within(nav).getByRole('link', { name: 'Ulubione' })
    expect(link).toHaveAttribute('href', '/favorites')
    expect(link).toHaveAttribute('aria-current', 'page')
  })
})
