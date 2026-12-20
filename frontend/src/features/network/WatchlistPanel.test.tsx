import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { CreateNetworkWatchlistRequest, NetworkWatchlistItem } from '@/types/api'

import { WatchlistPanel } from './WatchlistPanel'
import { makeWatchdogSummary, makeWatchlistItem } from './testFixtures'

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  comboboxName: string,
  optionName: string,
) {
  await user.click(screen.getByRole('combobox', { name: comboboxName }))
  await user.click(
    await screen.findByRole('option', { name: optionName }),
  )
}

function watchdogsHandler(watchdogs = [makeWatchdogSummary()]) {
  return http.get('/api/v1/watchdogs', () =>
    HttpResponse.json({
      items: watchdogs,
      total: watchdogs.length,
      limit: 50,
      offset: 0,
    }),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  document.cookie = 'rf_csrf=csrf-watchlist; path=/'
})

afterEach(() => {
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

describe('WatchlistPanel', () => {
  it('lists notification channels and active entries, then adds a canonical entry with CSRF', async () => {
    const user = userEvent.setup()
    const watchdogA = makeWatchdogSummary()
    const watchdogB = makeWatchdogSummary({
      id: 'watchdog-2',
      name: 'Watchdog Kraków',
      channel_type: 'TELEGRAM',
    })
    const initial = makeWatchlistItem()
    let items: NetworkWatchlistItem[] = [initial]
    const postedBodies: CreateNetworkWatchlistRequest[] = []
    const postHeaders: Array<string | null> = []

    server.use(
      watchdogsHandler([watchdogA, watchdogB]),
      http.get('/api/infra/v1/network/watchlist', () => HttpResponse.json(items)),
      http.post('/api/infra/v1/network/watchlist', async ({ request }) => {
        const body = (await request.json()) as CreateNetworkWatchlistRequest
        postedBodies.push(body)
        postHeaders.push(request.headers.get('x-csrf-token'))
        const created = makeWatchlistItem({
          id: 2,
          ...body,
          active: true,
          created_at: '2026-12-14T12:00:00Z',
          updated_at: '2026-12-14T12:00:00Z',
        })
        items = [...items, created]
        return HttpResponse.json(created, { status: 201 })
      }),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })

    expect(
      await screen.findByRole('heading', {
        level: 3,
        name: 'Watchlista powiadomień',
      }),
    ).toBeInTheDocument()
    expect(await screen.findByTestId('network-watchlist-count')).toHaveTextContent(
      'Aktywnych wpisów: 1 / 50',
    )
    const initialRow = await screen.findByTestId('network-watchlist-row')
    expect(initialRow).toHaveTextContent('Watchdog Warszawa (Discord)')
    expect(initialRow).toHaveTextContent('Kraj')
    expect(initialRow).toHaveTextContent('PL')
    expect(initialRow).toHaveTextContent('Dowolna zmiana')

    await user.click(
      screen.getByRole('combobox', { name: 'Kanał powiadomień' }),
    )
    expect(
      await screen.findByRole('option', {
        name: 'Watchdog Warszawa (Discord)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('option', { name: 'Watchdog Kraków (Telegram)' }),
    ).toBeInTheDocument()
    await user.keyboard('{Escape}')

    await selectOption(user, 'Typ encji watchlisty', 'Trasa')
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), '032')
    expect(screen.getByText(/Identyfikator trasy/)).toBeInTheDocument()
    await selectOption(user, 'Filtr zmian watchlisty', 'Zmiana trasy')

    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))

    expect(await screen.findByText('Dodano wpis do watchlisty.')).toBeInTheDocument()
    expect(postedBodies).toEqual([
      {
        watchdog_id: 'watchdog-1',
        entity_type: 'ROUTE',
        entity_key: '32',
        change_filter: 'ROUTE_CHANGED',
      },
    ])
    expect(postHeaders).toEqual(['csrf-watchlist'])
    await waitFor(() =>
      expect(screen.getAllByTestId('network-watchlist-row')).toHaveLength(2),
    )
    expect(screen.getByTestId('network-watchlist-count')).toHaveTextContent(
      'Aktywnych wpisów: 2 / 50',
    )
    const rows = screen.getAllByTestId('network-watchlist-row')
    expect(rows[1]).toHaveTextContent('Trasa')
    expect(rows[1]).toHaveTextContent('32')
    expect(rows[1]).toHaveTextContent('Zmiana trasy')
    expect(screen.getByLabelText('Klucz encji watchlisty')).toHaveValue('')

    const text = document.body.textContent ?? ''
    for (const raw of [
      'ROUTE_CHANGED',
      'COUNTRY',
      'DISCORD_WEBHOOK',
      'TELEGRAM',
      'watchdog-1',
    ]) {
      expect(text).not.toContain(raw)
    }
  })

  it('uses the selected channel and canonicalizes COUNTRY/SOURCE keys', async () => {
    const user = userEvent.setup()
    const watchdogA = makeWatchdogSummary()
    const watchdogB = makeWatchdogSummary({
      id: 'watchdog-2',
      name: 'Watchdog Kraków',
      channel_type: 'TELEGRAM',
    })
    const posted: CreateNetworkWatchlistRequest[] = []
    server.use(
      watchdogsHandler([watchdogA, watchdogB]),
      http.get('/api/infra/v1/network/watchlist', () =>
        HttpResponse.json([makeWatchlistItem()]),
      ),
      http.post('/api/infra/v1/network/watchlist', async ({ request }) => {
        const body = (await request.json()) as CreateNetworkWatchlistRequest
        posted.push(body)
        return HttpResponse.json(
          makeWatchlistItem({ id: 10, ...body }),
          { status: 201 },
        )
      }),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })
    await screen.findByTestId('network-watchlist-row')

    await selectOption(
      user,
      'Kanał powiadomień',
      'Watchdog Kraków (Telegram)',
    )
    await user.clear(screen.getByLabelText('Klucz encji watchlisty'))
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), 'fr')
    await selectOption(user, 'Filtr zmian watchlisty', 'Zmiana pokrycia')
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    await waitFor(() => expect(posted).toHaveLength(1))
    expect(posted[0]).toEqual({
      watchdog_id: 'watchdog-2',
      entity_type: 'COUNTRY',
      entity_key: 'FR',
      change_filter: 'COVERAGE_CHANGED',
    })

    await selectOption(user, 'Typ encji watchlisty', 'Źródło')
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), 'ooni')
    await selectOption(user, 'Filtr zmian watchlisty', 'Nieaktualne dane źródła')
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    await waitFor(() => expect(posted).toHaveLength(2))
    expect(posted[1]).toEqual({
      watchdog_id: 'watchdog-2',
      entity_type: 'SOURCE',
      entity_key: 'OONI',
      change_filter: 'FRESHNESS_STALE',
    })
  })

  it('shows the exact no-channel message, link and disabled controls when no watchdog exists', async () => {
    server.use(
      watchdogsHandler([]),
      http.get('/api/infra/v1/network/watchlist', () => HttpResponse.json([])),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })

    expect(
      await screen.findByText(
        'Brak kanału powiadomień — dodaj w Watchdogach',
      ),
    ).toBeInTheDocument()
    const link = screen.getByRole('link', { name: 'Przejdź do Watchdogów' })
    expect(link).toHaveAttribute('href', '/watchdogs')
    const submit = screen.getByRole('button', { name: 'Dodaj do watchlisty' })
    expect(submit).toBeDisabled()
    expect(await screen.findByText('Brak wpisów watchlisty')).toBeInTheDocument()
    expect(
      screen.getByText('Dodaj wpis, aby otrzymywać powiadomienia o zmianach wybranej encji.'),
    ).toBeInTheDocument()
  })

  it('validates canonical keys and blocks coverage alerts for non-COUNTRY entities', async () => {
    const user = userEvent.setup()
    const posted: CreateNetworkWatchlistRequest[] = []
    server.use(
      watchdogsHandler(),
      http.get('/api/infra/v1/network/watchlist', () => HttpResponse.json([])),
      http.post('/api/infra/v1/network/watchlist', async ({ request }) => {
        const body = (await request.json()) as CreateNetworkWatchlistRequest
        posted.push(body)
        return HttpResponse.json(makeWatchlistItem({ id: 20, ...body }), {
          status: 201,
        })
      }),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })
    await screen.findByText('Brak wpisów watchlisty')

    await selectOption(user, 'Typ encji watchlisty', 'Trasa')
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), 'abc')
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(
      await screen.findByRole('alert'),
    ).toHaveTextContent('Podaj poprawny klucz encji dla wybranego typu.')
    expect(posted).toHaveLength(0)

    await user.clear(screen.getByLabelText('Klucz encji watchlisty'))
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), '0')
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(posted).toHaveLength(0)

    await selectOption(user, 'Typ encji watchlisty', 'Miasto')
    await user.clear(screen.getByLabelText('Klucz encji watchlisty'))
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), '12')
    await selectOption(user, 'Filtr zmian watchlisty', 'Zmiana pokrycia')
    expect(
      await screen.findByText(
        'Alerty pokrycia są dostępne tylko dla kraju z kodem ISO2 — zmiana pokrycia nie obsługuje miasta.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Dodaj do watchlisty' }),
    ).toBeDisabled()
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(posted).toHaveLength(0)

    await selectOption(user, 'Typ encji watchlisty', 'Kraj')
    await user.clear(screen.getByLabelText('Klucz encji watchlisty'))
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), 'PL')
    expect(
      screen.queryByText(
        'Alerty pokrycia są dostępne tylko dla kraju z kodem ISO2 — zmiana pokrycia nie obsługuje miasta.',
      ),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Dodaj do watchlisty' }),
    ).toBeEnabled()
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    await waitFor(() => expect(posted).toHaveLength(1))
    expect(posted[0]).toMatchObject({
      entity_type: 'COUNTRY',
      entity_key: 'PL',
      change_filter: 'COVERAGE_CHANGED',
    })
  })

  it('deletes an active entry with CSRF and shows success and mapped errors', async () => {
    const user = userEvent.setup()
    const first = makeWatchlistItem()
    const second = makeWatchlistItem({
      id: 2,
      entity_type: 'ROUTE',
      entity_key: '32',
      change_filter: 'ROUTE_CHANGED',
    })
    let items = [first, second]
    const deleteHeaders: Array<string | null> = []
    let postMode: 'conflict' | 'bad' | 'missing' = 'conflict'

    server.use(
      watchdogsHandler(),
      http.get('/api/infra/v1/network/watchlist', () => HttpResponse.json(items)),
      http.delete('/api/infra/v1/network/watchlist/:id', ({ params, request }) => {
        deleteHeaders.push(request.headers.get('x-csrf-token'))
        items = items.filter((item) => String(item.id) !== String(params.id))
        return new HttpResponse(null, { status: 204 })
      }),
      http.post('/api/infra/v1/network/watchlist', () => {
        if (postMode === 'conflict') {
          return HttpResponse.json(
            { error: { code: 'conflict', message: 'conflict' } },
            { status: 409 },
          )
        }
        if (postMode === 'missing') {
          return HttpResponse.json(
            { error: { code: 'not_found', message: 'not found' } },
            { status: 404 },
          )
        }
        return HttpResponse.json(
          { error: { code: 'bad_request', message: 'bad request' } },
          { status: 400 },
        )
      }),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })
    const rows = await screen.findAllByTestId('network-watchlist-row')
    expect(rows).toHaveLength(2)

    const routeRow = rows.find((row) => row.textContent?.includes('32'))
    expect(routeRow).toBeDefined()
    await user.click(
      within(routeRow!).getByRole('button', {
        name: /Usuń wpis watchlisty: Trasa 32/,
      }),
    )
    expect(await screen.findByText('Usunięto wpis z watchlisty.')).toBeInTheDocument()
    expect(deleteHeaders).toEqual(['csrf-watchlist'])
    await waitFor(() =>
      expect(screen.getAllByTestId('network-watchlist-row')).toHaveLength(1),
    )

    // Add attempts map 409 / 404 / 400 to distinct Polish messages.
    await user.type(screen.getByLabelText('Klucz encji watchlisty'), 'PL')
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(
      await screen.findByText(
        'Nie udało się dodać wpisu — wpis już istnieje lub osiągnięto limit 50 aktywnych wpisów.',
      ),
    ).toBeInTheDocument()

    postMode = 'missing'
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(
      await screen.findByText(
        'Nie znaleziono wybranego kanału powiadomień lub wpisu watchlisty.',
      ),
    ).toBeInTheDocument()

    postMode = 'bad'
    await user.click(screen.getByRole('button', { name: 'Dodaj do watchlisty' }))
    expect(
      await screen.findByText(
        'Nieprawidłowe dane watchlisty. Sprawdź kanał, typ encji, identyfikator i filtr.',
      ),
    ).toBeInTheDocument()
    expect(screen.getByText('Aktywnych wpisów: 1 / 50')).toBeInTheDocument()
  })

  it('shows a loading error with retry and a 50-entry limit notice', async () => {
    let failFirst = true
    const many = Array.from({ length: 50 }, (_, index) =>
      makeWatchlistItem({
        id: index + 1,
        entity_type: 'ROUTE',
        entity_key: String(100 + index),
        change_filter: 'ANY',
      }),
    )
    server.use(
      watchdogsHandler(),
      http.get('/api/infra/v1/network/watchlist', () => {
        if (failFirst) {
          failFirst = false
          return HttpResponse.json(
            { error: { code: 'internal', message: 'server error' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(many)
      }),
    )

    renderWithProviders(<WatchlistPanel />, { route: '/' })
    expect(await screen.findByText(/Wystąpił błąd serwera/)).toBeInTheDocument()
    await userEvent
      .setup()
      .click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    await waitFor(() =>
      expect(screen.getByTestId('network-watchlist-count')).toHaveTextContent(
        'Aktywnych wpisów: 50 / 50',
      ),
    )
    expect(
      screen.getByText('Osiągnięto limit 50 aktywnych wpisów watchlisty.'),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Dodaj do watchlisty' })).toBeDisabled()
  })
})
