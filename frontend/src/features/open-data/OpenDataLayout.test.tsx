import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeAll, describe, expect, it } from 'vitest'

import { renderApp } from '@/test/render'
import { server } from '@/test/msw'
import type { Equipment, ExternalOperator } from '@/types/api'

const EXPECTED_ROUTES = [
  '/open-data/operators',
  '/open-data/equipment',
  '/open-data/numbering',
  '/open-data/satellites',
  '/open-data/lorawan',
  '/open-data/air-quality',
  '/open-data/dab',
  '/open-data/dvb',
  '/open-data/amateur',
  '/open-data/maritime',
  '/open-data/atlas',
  '/open-data/external',
]

const operator: ExternalOperator = {
  id: '11111111-1111-4111-8111-111111111111',
  source: 'UKE_TELECOM_OPERATORS',
  external_id: 'OP-1',
  name: 'Orange Polska',
  nip: '5261040828',
  legal_form: 'spółka akcyjna',
  region: 'mazowieckie',
  status: 'active',
  services: ['PSTN'],
  networks: ['PSTN'],
  website: null,
  entry_date: '2020-01-01',
  removal_date: null,
  license: 'CC0 1.0',
  attribution: 'Urząd Komunikacji Elektronicznej',
  confidence: 'HIGH',
  fetched_at: '2026-12-01T10:00:00Z',
}

const equipment: Equipment = {
  id: '22222222-2222-4222-8222-222222222222',
  source: 'UKE_UNLICENSED_EQUIPMENT',
  external_id: 'EQ-1',
  entity_name: 'ACME Radio',
  entity_address: 'ul. Testowa 1, Poznań',
  legal_form: 'spółka z o.o.',
  status: 'aktualny',
  decision_text: null,
  application_no: 'APP-1',
  entry_date: '2024-05-01',
  planned_use_start_date: null,
  station_count: 2,
  license: 'CC BY 4.0',
  attribution: 'Urząd Komunikacji Elektronicznej',
  confidence: 'HIGH',
  fetched_at: '2026-12-01T10:00:00Z',
}

const emptyPage = { items: [], total: 0, limit: 50, offset: 0 }
const operatorsPage = {
  items: [operator],
  total: 1,
  limit: 50,
  offset: 0,
}
const equipmentPage = {
  items: [equipment],
  total: 1,
  limit: 50,
  offset: 0,
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

function installDefaultHandlers() {
  server.use(
    http.get('/api/v1/external-operators', () =>
      HttpResponse.json(operatorsPage),
    ),
    http.get('/api/v1/equipment', () => HttpResponse.json(equipmentPage)),
    http.get('/api/v1/numbering-plans', () =>
      HttpResponse.json(emptyPage),
    ),
    http.get('/api/v1/satellites', () => HttpResponse.json(emptyPage)),
  )
}

describe('OpenDataLayout', () => {
  it('redirects /open-data to /open-data/operators and exposes all 12 section routes', async () => {
    installDefaultHandlers()
    const { router } = renderApp({ route: '/open-data' })

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Operatorzy' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/open-data/operators')
    })

    expect(
      screen.getByRole('heading', { level: 1, name: 'Dane otwarte' }),
    ).toBeInTheDocument()
    expect(screen.queryByRole('tablist')).not.toBeInTheDocument()

    const nav = screen.getByRole('navigation', {
      name: 'Sekcje danych otwartych',
    })
    const links = within(nav).getAllByRole('link')
    expect(links.map((link) => link.getAttribute('href'))).toEqual(
      EXPECTED_ROUTES,
    )
    expect(
      within(nav).getByRole('link', { name: 'Operatorzy' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(
      within(nav)
        .getAllByRole('link')
        .filter((link) => link.getAttribute('aria-current') === 'page'),
    ).toHaveLength(1)
    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
  })

  it('shows the Polish not-found view inside the layout for an unknown section', async () => {
    installDefaultHandlers()
    renderApp({ route: '/open-data/nie-istnieje' })

    const notFound = await screen.findByTestId('not-found')
    expect(notFound).toHaveTextContent('Nie znaleziono strony')
    expect(notFound).toHaveTextContent('Ten adres nie istnieje')
    expect(
      within(notFound).getByRole('heading', {
        level: 2,
        name: 'Nie znaleziono strony',
      }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(screen.getByTestId('open-data-page')).toBeInTheDocument()
    expect(
      screen.getByRole('navigation', { name: 'Sekcje danych otwartych' }),
    ).toBeInTheDocument()
  })

  it('does not mark the parent section active for a nested unknown path', async () => {
    installDefaultHandlers()
    renderApp({ route: '/open-data/operators/nie-ma' })

    const notFound = await screen.findByTestId('not-found')
    expect(notFound).toHaveTextContent('Nie znaleziono strony')
    expect(screen.getByTestId('open-data-page')).toBeInTheDocument()

    const nav = screen.getByRole('navigation', {
      name: 'Sekcje danych otwartych',
    })
    expect(
      within(nav).getByRole('link', { name: 'Operatorzy' }),
    ).not.toHaveAttribute('aria-current')
    expect(
      within(nav)
        .getAllByRole('link')
        .filter((link) => link.getAttribute('aria-current') === 'page'),
    ).toHaveLength(0)
  })

  it('navigates sections with the accessible mobile select and keeps active state', async () => {
    installDefaultHandlers()
    const user = userEvent.setup()
    const { router } = renderApp({ route: '/open-data/operators' })

    const select = await screen.findByRole('combobox', {
      name: 'Sekcja danych otwartych',
    })

    await user.click(select)
    await user.click(
      await screen.findByRole('option', { name: 'Urządzenia' }),
    )

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/open-data/equipment')
    })
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Urządzenia' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('ACME Radio')).toBeInTheDocument()

    const nav = screen.getByRole('navigation', {
      name: 'Sekcje danych otwartych',
    })
    expect(
      within(nav).getByRole('link', { name: 'Urządzenia' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(
      within(nav).getByRole('link', { name: 'Operatorzy' }),
    ).not.toHaveAttribute('aria-current')
  })
})
