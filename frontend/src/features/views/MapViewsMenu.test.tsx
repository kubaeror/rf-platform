import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { useLocation } from 'react-router-dom'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type { SavedMapView } from '@/types/api'

import { MapShellControls } from '@/features/map/MapShellControls'
import { MapViewsMenu } from './MapViewsMenu'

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

function LocationProbe() {
  const location = useLocation()

  return <div data-testid="location">{location.pathname + location.search}</div>
}

function makeView(overrides: Partial<SavedMapView> = {}): SavedMapView {
  return {
    id: 'view-1',
    name: 'Domowy',
    query: 'as_of=2026-09-30&panel=stations',
    created_at: '2026-12-14T10:00:00Z',
    updated_at: '2026-12-14T10:00:00Z',
    ...overrides,
  }
}

function viewsHandler(getItems: () => SavedMapView[], onRequest?: (url: URL) => void) {
  return http.get('/api/v1/me/map-views', ({ request }) => {
    onRequest?.(new URL(request.url))
    return HttpResponse.json({ items: getItems() })
  })
}

async function openMenu(user: ReturnType<typeof userEvent.setup>) {
  await user.click(screen.getByRole('button', { name: 'Widoki' }))
  return screen.findByRole('menu')
}

describe('MapViewsMenu', () => {
  it('shows the empty state, lists presets and applies one while preserving asOf', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <MapViewsMenu />
        <LocationProbe />
      </>,
      { route: '/map?station=station-1', mapUi: { asOf: '2026-09-30' } },
    )

    const menu = await openMenu(user)
    expect(
      await within(menu).findByText('Brak zapisanych widoków'),
    ).toBeInTheDocument()
    expect(
      within(menu).getByRole('menuitem', { name: 'Zapisz bieżący widok' }),
    ).toBeInTheDocument()
    expect(
      within(menu).getByText('Presety warstw'),
    ).toBeInTheDocument()
    for (const label of ['BTS', 'Live', 'Dane otwarte', 'Radioamatorskie']) {
      expect(
        within(menu).getByRole('menuitem', { name: label }),
      ).toBeInTheDocument()
    }

    await user.click(within(menu).getByRole('menuitem', { name: 'BTS' }))

    expect(screen.getByTestId('location')).toHaveTextContent(
      '/map?as_of=2026-09-30&layers=bts',
    )
    await waitFor(() => {
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    })
  })

  it('applies a saved view (and an empty query) and closes the menu', async () => {
    const user = userEvent.setup()
    const views = [
      makeView({
        query:
          'as_of=2026-09-30&panel=stations&station=station-1&lat=52.2&lon=21&z=10&layers=stations',
      }),
      makeView({ id: 'view-2', name: 'Pusty', query: '' }),
    ]
    server.use(viewsHandler(() => views))

    renderWithProviders(
      <>
        <MapViewsMenu />
        <LocationProbe />
      </>,
      { route: '/map' },
    )

    let menu = await openMenu(user)
    await user.click(await within(menu).findByRole('menuitem', { name: 'Domowy' }))

    expect(screen.getByTestId('location')).toHaveTextContent(
      '/map?as_of=2026-09-30&panel=stations&station=station-1&lat=52.2&lon=21&z=10&layers=stations',
    )
    await waitFor(() => {
      expect(screen.queryByRole('menu')).not.toBeInTheDocument()
    })

    menu = await openMenu(user)
    await user.click(await within(menu).findByRole('menuitem', { name: 'Pusty' }))
    expect(screen.getByTestId('location')).toHaveTextContent('/map')
  })

  it('saves the full current map search without site/unknown params or a leading ?', async () => {
    const user = userEvent.setup()
    let posted: Record<string, unknown> | null = null
    let views: SavedMapView[] = []

    server.use(
      viewsHandler(() => views),
      http.post('/api/v1/me/map-views', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        const created = makeView({
          id: 'view-new',
          name: String(posted.name),
          query: String(posted.query),
        })
        views = [created]
        return HttpResponse.json(created, { status: 201 })
      }),
    )

    renderWithProviders(
      <>
        <MapViewsMenu />
        <LocationProbe />
      </>,
      {
        route:
          '/map?as_of=2026-09-30&station=station-1&lat=52.2&lon=21&z=10&layers=stations&site=uke%3A0123456789abcdef&utm_source=test',
      },
    )

    let menu = await openMenu(user)
    await user.click(
      within(menu).getByRole('menuitem', { name: 'Zapisz bieżący widok' }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Zapisz bieżący widok',
    })
    const input = within(dialog).getByLabelText(/Nazwa/)
    await waitFor(() => expect(input).toHaveFocus())

    await user.click(within(dialog).getByRole('button', { name: 'Zapisz' }))
    expect(
      await within(dialog).findByText('Podaj nazwę widoku.'),
    ).toBeInTheDocument()
    expect(input).toHaveAttribute('aria-invalid', 'true')
    await waitFor(() => expect(input).toHaveFocus())
    expect(posted).toBeNull()

    await user.type(input, 'a'.repeat(81))
    await user.click(within(dialog).getByRole('button', { name: 'Zapisz' }))
    expect(
      await within(dialog).findByText(
        'Nazwa widoku może mieć najwyżej 80 znaków.',
      ),
    ).toBeInTheDocument()
    expect(posted).toBeNull()

    await user.clear(input)
    await user.type(input, '  Mój widok  ')
    await user.click(within(dialog).getByRole('button', { name: 'Zapisz' }))

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Mój widok',
        query:
          'as_of=2026-09-30&station=station-1&lat=52.2&lon=21&z=10&layers=stations',
      })
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(toast.success).toHaveBeenCalledWith('Zapisano widok.')

    menu = await openMenu(user)
    expect(
      await within(menu).findByRole('menuitem', { name: 'Mój widok' }),
    ).toBeInTheDocument()
  })

  it('shows a 409 name conflict as a field error and keeps the dialog open', async () => {
    const user = userEvent.setup()
    server.use(
      viewsHandler(() => []),
      http.post('/api/v1/me/map-views', () =>
        HttpResponse.json(
          {
            error: {
              code: 'map_view_name_taken',
              message: 'a map view with this name already exists',
            },
          },
          { status: 409 },
        ),
      ),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const menu = await openMenu(user)
    await user.click(
      within(menu).getByRole('menuitem', { name: 'Zapisz bieżący widok' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Zapisz bieżący widok',
    })
    const input = within(dialog).getByLabelText(/Nazwa/)
    await user.type(input, 'Domowy')
    await user.click(within(dialog).getByRole('button', { name: 'Zapisz' }))

    expect(
      await within(dialog).findByText('Widok o tej nazwie już istnieje.'),
    ).toBeInTheDocument()
    expect(input).toHaveAttribute('aria-invalid', 'true')
    expect(
      screen.queryByText('a map view with this name already exists'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('dialog', { name: 'Zapisz bieżący widok' }),
    ).toBeInTheDocument()
    expect(toast.error).toHaveBeenCalled()
  })

  it('renames a saved view through the rename dialog', async () => {
    const user = userEvent.setup()
    let patched: { id: string; body: Record<string, unknown> } | null = null
    let views = [makeView()]

    server.use(
      viewsHandler(() => views),
      http.patch('/api/v1/me/map-views/:id', async ({ request, params }) => {
        patched = {
          id: String(params.id),
          body: (await request.json()) as Record<string, unknown>,
        }
        views = [{ ...views[0], name: String(patched.body.name) }]
        return HttpResponse.json(views[0])
      }),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const menu = await openMenu(user)
    await user.click(
      await within(menu).findByRole('menuitem', {
        name: 'Zmień nazwę widoku Domowy',
      }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Zmień nazwę widoku',
    })
    const input = within(dialog).getByLabelText(/Nazwa/)
    expect(input).toHaveValue('Domowy')
    await user.clear(input)
    await user.type(input, 'Nowa nazwa')
    await user.click(within(dialog).getByRole('button', { name: 'Zapisz' }))

    await waitFor(() => {
      expect(patched).toEqual({
        id: 'view-1',
        body: { name: 'Nowa nazwa' },
      })
    })
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })

    const menuAgain = await openMenu(user)
    expect(
      await within(menuAgain).findByRole('menuitem', { name: 'Nowa nazwa' }),
    ).toBeInTheDocument()
  })

  it('confirms before deleting a saved view and refreshes the list', async () => {
    const user = userEvent.setup()
    let deletes = 0
    let deletedPath = ''
    let views = [makeView()]

    server.use(
      viewsHandler(() => views),
      http.delete('/api/v1/me/map-views/:id', ({ request, params }) => {
        deletes += 1
        deletedPath = new URL(request.url).pathname
        views = views.filter((view) => view.id !== String(params.id))
        return new HttpResponse(null, { status: 204 })
      }),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    let menu = await openMenu(user)
    await user.click(
      await within(menu).findByRole('menuitem', {
        name: 'Usuń widok Domowy',
      }),
    )

    let confirm = await screen.findByRole('alertdialog', {
      name: 'Usuń widok',
    })
    expect(
      within(confirm).getByText(
        'Czy na pewno usunąć widok Domowy? Tej operacji nie można cofnąć.',
      ),
    ).toBeInTheDocument()
    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    expect(deletes).toBe(0)

    menu = await openMenu(user)
    await user.click(
      await within(menu).findByRole('menuitem', {
        name: 'Usuń widok Domowy',
      }),
    )
    confirm = await screen.findByRole('alertdialog', { name: 'Usuń widok' })
    await user.click(
      within(confirm).getByRole('button', { name: 'Usuń widok' }),
    )

    await waitFor(() => {
      expect(deletes).toBe(1)
    })
    expect(deletedPath).toBe('/api/v1/me/map-views/view-1')
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })

    menu = await openMenu(user)
    expect(
      await within(menu).findByText('Brak zapisanych widoków'),
    ).toBeInTheDocument()
    expect(toast.success).toHaveBeenCalledWith('Usunięto widok.')
  })

  it('shows a loading state while the saved views request is pending', async () => {
    const user = userEvent.setup()
    let release!: () => void
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/me/map-views', async () => {
        await pending
        return HttpResponse.json({ items: [makeView()] })
      }),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const menu = await openMenu(user)
    expect(
      await within(menu).findByText('Ładowanie widoków…'),
    ).toBeInTheDocument()

    release()
    expect(
      await within(menu).findByRole('menuitem', { name: 'Domowy' }),
    ).toBeInTheDocument()
  })

  it('shows a loading state and retries after a list failure', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/me/map-views', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw backend failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({ items: [makeView()] })
      }),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const menu = await openMenu(user)
    expect(
      await within(menu).findByText(
        'Nie udało się pobrać zapisanych widoków.',
      ),
    ).toBeInTheDocument()
    expect(
      within(menu).queryByText('raw backend failure'),
    ).not.toBeInTheDocument()

    await user.click(
      within(menu).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await within(menu).findByRole('menuitem', { name: 'Domowy' }),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('sets the current map query (without site/unknown params) as the default view via PATCH', async () => {
    const user = userEvent.setup()
    let patched: unknown = null
    const updated = {
      toast_enabled: true,
      sound_enabled: false,
      default_map_query:
        'as_of=2026-09-30&station=station-1&lat=52.2&lon=21&z=10&layers=stations',
      frequency_unit: 'auto',
      distance_unit: 'km',
      updated_at: '2026-12-14T12:30:00Z',
    }
    server.use(
      viewsHandler(() => []),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        patched = await request.json()
        return HttpResponse.json(updated)
      }),
    )

    const { queryClient } = renderWithProviders(<MapViewsMenu />, {
      route:
        '/map?as_of=2026-09-30&station=station-1&lat=52.2&lon=21&z=10&layers=stations&site=uke%3A0123456789abcdef&utm_source=test',
    })

    const menu = await openMenu(user)
    await user.click(
      within(menu).getByRole('menuitem', {
        name: 'Ustaw jako domyślny widok mapy',
      }),
    )

    await waitFor(() => {
      expect(patched).toEqual({
        default_map_query:
          'as_of=2026-09-30&station=station-1&lat=52.2&lon=21&z=10&layers=stations',
      })
    })
    expect(queryClient.getQueryData(['me', 'preferences'])).toEqual(updated)
    expect(toast.success).toHaveBeenCalledWith(
      'Ustawiono domyślny widok mapy.',
    )
  })

  it('clears the default map view when the current map URL has no map query', async () => {
    const user = userEvent.setup()
    let patched: unknown = null
    const updated = {
      toast_enabled: true,
      sound_enabled: false,
      default_map_query: null,
      frequency_unit: 'auto',
      distance_unit: 'km',
      updated_at: '2026-12-14T12:30:00Z',
    }
    server.use(
      viewsHandler(() => []),
      http.patch('/api/v1/me/preferences', async ({ request }) => {
        patched = await request.json()
        return HttpResponse.json(updated)
      }),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map?site=cell%3A1' })

    const menu = await openMenu(user)
    await user.click(
      within(menu).getByRole('menuitem', {
        name: 'Ustaw jako domyślny widok mapy',
      }),
    )

    await waitFor(() => {
      expect(patched).toEqual({ default_map_query: null })
    })
    expect(toast.success).toHaveBeenCalledWith(
      'Wyczyszczono domyślny widok mapy.',
    )
  })

  it('shows a Polish error when setting the default map view fails', async () => {
    const user = userEvent.setup()
    server.use(
      viewsHandler(() => []),
      http.patch('/api/v1/me/preferences', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'raw default failure' } },
          { status: 500 },
        ),
      ),
    )

    renderWithProviders(<MapViewsMenu />, { route: '/map?lat=52.2' })

    const menu = await openMenu(user)
    await user.click(
      within(menu).getByRole('menuitem', {
        name: 'Ustaw jako domyślny widok mapy',
      }),
    )

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(screen.queryByText('raw default failure')).not.toBeInTheDocument()
  })

  it('restores focus to the Widoki trigger with aria-expanded false after the save dialog closes', async () => {
    const user = userEvent.setup()
    server.use(viewsHandler(() => []))
    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const trigger = screen.getByRole('button', { name: 'Widoki' })
    await user.click(trigger)
    expect(trigger).toHaveAttribute('aria-expanded', 'true')
    const menu = await screen.findByRole('menu')
    await user.click(
      within(menu).getByRole('menuitem', { name: 'Zapisz bieżący widok' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Zapisz bieżący widok',
    })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')

    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
  })

  it('restores trigger focus after the rename and delete dialogs close', async () => {
    const user = userEvent.setup()
    server.use(viewsHandler(() => [makeView()]))
    renderWithProviders(<MapViewsMenu />, { route: '/map' })

    const trigger = screen.getByRole('button', { name: 'Widoki' })
    let menu = await openMenu(user)
    await user.click(
      await within(menu).findByRole('menuitem', {
        name: 'Zmień nazwę widoku Domowy',
      }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Zmień nazwę widoku',
    })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
    await user.click(within(dialog).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')

    menu = await openMenu(user)
    await user.click(
      await within(menu).findByRole('menuitem', {
        name: 'Usuń widok Domowy',
      }),
    )
    const confirm = await screen.findByRole('alertdialog', {
      name: 'Usuń widok',
    })
    await user.click(within(confirm).getByRole('button', { name: 'Anuluj' }))
    await waitFor(() => {
      expect(screen.queryByRole('alertdialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
    expect(trigger).toHaveAttribute('aria-expanded', 'false')
  })

  it('renders in MapShellControls top-left next to Warstwy', () => {
    renderWithProviders(<MapShellControls />)

    const controls = screen.getByTestId('map-top-left-controls')
    expect(
      within(controls).getByRole('button', { name: /Warstwy \(aktywne:/ }),
    ).toBeInTheDocument()
    expect(
      within(controls).getByRole('button', { name: 'Widoki' }),
    ).toBeInTheDocument()
  })
})
