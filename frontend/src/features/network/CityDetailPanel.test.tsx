import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { CityDetailPanel } from './CityDetailPanel'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
} from './network'
import { makeCityDetail, makeCitySummary } from './testFixtures'

const RAW_DETAIL = {
  ...makeCityDetail(),
  raw: { contact_email: 'secret@example.test' },
  email: 'person@example.test',
  phone: '+48 555 123 456',
  notes: 'private notes',
  ipaddr4: '192.0.2.10',
  ipaddr6: '2001:db8::1',
}

function detailHandler(response: unknown = RAW_DETAIL) {
  return http.get('/api/infra/v1/network/cities/:id', () =>
    HttpResponse.json(response as Parameters<typeof HttpResponse.json>[0]),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('CityDetailPanel', () => {
  it('renders city data, boundaries, lists, sources and attribution', async () => {
    const onClose = vi.fn()
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={onClose} />,
      { route: '/network?city=1' },
    )

    expect(await screen.findByRole('heading', { name: 'Warszawa' })).toBeInTheDocument()
    expect(screen.getAllByText('PL').length).toBeGreaterThan(0)
    expect(screen.getByText(/1\s860\s281/)).toBeInTheDocument()
    expect(screen.getByText('Granica administracyjna')).toBeInTheDocument()
    expect(screen.getByText('Test Data Center A')).toBeInTheDocument()
    expect(screen.getByText('TEST-IX-A')).toBeInTheDocument()
    expect(screen.getByText('AS64500 Test Network')).toBeInTheDocument()
    expect(screen.getByText('140 Gb/s')).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_ATTRIBUTION)).toBeInTheDocument()
    expect(screen.getByText('GEONAMES')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Pokaż na mapie' })).toHaveAttribute(
      'href',
      '/map?lat=52.2297&lon=21.0122&z=10&layers=network-cities,network-facilities',
    )
    expect(screen.queryByText('secret@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('person@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('+48 555 123 456')).not.toBeInTheDocument()
    expect(screen.queryByText('private notes')).not.toBeInTheDocument()
    expect(screen.queryByText('192.0.2.10')).not.toBeInTheDocument()
    expect(screen.queryByText('2001:db8::1')).not.toBeInTheDocument()
    expect(screen.queryByText('contact_email')).not.toBeInTheDocument()
  })

  it('calls onClose from the sheet close control and supports adding to compare', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    const onAddCompare = vi.fn()
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel
        cityId={1}
        onClose={onClose}
        onAddCompare={onAddCompare}
      />,
      { route: '/network?city=1' },
    )

    const addButton = await screen.findByRole('button', {
      name: 'Dodaj do porównania',
    })
    await user.click(addButton)
    expect(onAddCompare).toHaveBeenCalledWith(1)

    await user.click(screen.getByRole('button', { name: 'Zamknij' }))
    expect(onClose).toHaveBeenCalledTimes(1)
  })

  it('disables adding to compare when three cities are already selected', async () => {
    server.use(detailHandler())

    renderWithProviders(
      <CityDetailPanel
        cityId={1}
        onClose={vi.fn()}
        onAddCompare={vi.fn()}
        compareDisabled
      />,
      { route: '/network?city=1' },
    )

    expect(
      await screen.findByRole('button', { name: 'Dodaj do porównania' }),
    ).toBeDisabled()
  })

  it('shows a Polish not-found message for a 404 without leaking the API error', async () => {
    server.use(
      http.get('/api/infra/v1/network/cities/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'city row missing' } },
          { status: 404 },
        ),
      ),
    )

    renderWithProviders(
      <CityDetailPanel cityId={999} onClose={vi.fn()} />,
      { route: '/network?city=999' },
    )

    expect(
      await screen.findByText('Nie znaleziono miasta.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('city row missing')).not.toBeInTheDocument()
  })

  it('shows loading and retries after an error', async () => {
    const user = userEvent.setup()
    let calls = 0
    const pending = new Promise<void>((resolve) => {
      setTimeout(resolve, 0)
    })
    server.use(
      http.get('/api/infra/v1/network/cities/:id', async () => {
        calls += 1
        if (calls === 1) {
          await pending
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeCityDetail({ city: makeCitySummary() }))
      }),
    )

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )

    expect(screen.getByRole('status', { name: 'Ładowanie…' })).toBeInTheDocument()
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Wystąpił błąd serwera')
    expect(alert).not.toHaveTextContent('boom')

    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() =>
      expect(screen.getByRole('heading', { name: 'Warszawa' })).toBeInTheDocument(),
    )
  })

  it('renders mobile-friendly content without raw null strings', async () => {
    server.use(
      detailHandler(
        makeCityDetail({
          city: makeCitySummary({ population: null, population_year: null }),
          boundaries: [],
          facilities: [],
          ixps: [],
          operators: [],
          sources: [],
        }),
      ),
    )

    renderWithProviders(
      <CityDetailPanel cityId={1} onClose={vi.fn()} />,
      { route: '/network?city=1' },
    )

    expect(await screen.findByRole('heading', { name: 'Warszawa' })).toBeInTheDocument()
    expect(screen.getByText('Brak granic w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak obiektów w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak IXP w danych.')).toBeInTheDocument()
    expect(screen.getByText('Brak operatorów w danych.')).toBeInTheDocument()
    expect(screen.queryByText(/null/)).not.toBeInTheDocument()
  })
})
