import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { NetworkSourcesPanel } from './NetworkSourcesPanel'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
} from './network'
import {
  FUTURE_SOURCE,
  GISCO_SOURCE,
  PEERINGDB_SOURCE,
  makeNetworkSource,
} from './testFixtures'

function sourcesHandler(sources = [GISCO_SOURCE, PEERINGDB_SOURCE, FUTURE_SOURCE]) {
  return http.get('/api/infra/v1/network/sources', () =>
    HttpResponse.json({
      generated_at: '2026-12-01T03:00:00Z',
      sources,
    }),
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

describe('NetworkSourcesPanel', () => {
  it('renders active GISCO and PeeringDB sources with required attribution and links', async () => {
    server.use(sourcesHandler())

    renderWithProviders(<NetworkSourcesPanel />, { route: '/network?tab=sources' })

    expect(
      await screen.findByRole('heading', { name: 'Źródła danych' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Eurostat GISCO')).toBeInTheDocument()
    expect(
      screen.getAllByText(/© EuroGeographics for the administrative boundaries/).length,
    ).toBeGreaterThan(0)
    expect(
      screen.getByText('PeeringDB — AUP, użycie badawcze/niekomercyjne'),
    ).toBeInTheDocument()
    expect(screen.getByText(NETWORK_NONCOMMERCIAL_NOTE)).toBeInTheDocument()
    expect(screen.getByText(DECLARED_IXP_CAPACITY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(NETWORK_PENDING_NOTE)).toBeInTheDocument()

    const rows = screen.getAllByTestId('network-source-row')
    const giscoRow = rows.find((row) => row.getAttribute('data-source-key') === 'EUROSTAT_GISCO')
    expect(giscoRow).toBeDefined()
    expect(within(giscoRow!).getByText('Aktywne')).toBeInTheDocument()
    expect(within(giscoRow!).getByRole('link', { name: /Regulamin/ })).toHaveAttribute(
      'href',
      GISCO_SOURCE.terms_url,
    )

    const peeringRow = rows.find((row) => row.getAttribute('data-source-key') === 'PEERINGDB')
    expect(peeringRow).toBeDefined()
    expect(within(peeringRow!).getByText('Aktywne')).toBeInTheDocument()
    expect(within(peeringRow!).getByText('PeeringDB')).toBeInTheDocument()
  })

  it('never presents pending or disabled sources as active and shows consent info without reference', async () => {
    const disabledSource = makeNetworkSource({
      key: 'OLD_SOURCE',
      name: 'Old disabled source',
      enabled: false,
      license_status: 'approved',
      data_available: false,
      record_count: 0,
    })
    const noDataSource = makeNetworkSource({
      key: 'EMPTY_SOURCE',
      name: 'Empty active source',
      enabled: true,
      license_status: 'approved',
      data_available: false,
      record_count: 0,
    })
    const futureWithReference = {
      ...FUTURE_SOURCE,
      consent_reference: 'internal-consent-secret-123',
    }
    server.use(
      sourcesHandler([
        GISCO_SOURCE,
        PEERINGDB_SOURCE,
        disabledSource,
        noDataSource,
        futureWithReference,
      ]),
    )

    renderWithProviders(<NetworkSourcesPanel />, { route: '/network?tab=sources' })

    const rows = await screen.findAllByTestId('network-source-row')
    const futureRow = rows.find(
      (row) => row.getAttribute('data-source-key') === 'FUTURE_SOURCE',
    )
    expect(futureRow).toBeDefined()
    expect(within(futureRow!).getByText('Oczekuje na zgodę')).toBeInTheDocument()
    expect(within(futureRow!).getByText('Wymagana pisemna zgoda')).toBeInTheDocument()
    expect(within(futureRow!).getByText('Brak danych')).toBeInTheDocument()
    expect(within(futureRow!).queryByText('Aktywne')).not.toBeInTheDocument()

    const disabledRow = rows.find(
      (row) => row.getAttribute('data-source-key') === 'OLD_SOURCE',
    )
    expect(within(disabledRow!).getByText('Wyłączone')).toBeInTheDocument()
    expect(within(disabledRow!).queryByText('Aktywne')).not.toBeInTheDocument()

    const emptyRow = rows.find(
      (row) => row.getAttribute('data-source-key') === 'EMPTY_SOURCE',
    )
    expect(within(emptyRow!).getByText('Brak danych')).toBeInTheDocument()

    expect(screen.queryByText('internal-consent-secret-123')).not.toBeInTheDocument()
    expect(screen.queryByText(/consent_reference/)).not.toBeInTheDocument()
    expect(screen.getByText(NETWORK_PENDING_NOTE)).toBeInTheDocument()
  })

  it('omits unsafe terms_url links and shows fallback attribution for known keys', async () => {
    const unsafe = makeNetworkSource({
      key: 'EUROSTAT_GISCO',
      name: 'Eurostat GISCO',
      attribution: null,
      terms_url: 'javascript:alert(1)',
    })
    const peering = makeNetworkSource({
      key: 'PEERINGDB',
      name: 'PeeringDB',
      attribution: null,
      terms_url: 'data:text/html,boom',
    })
    server.use(sourcesHandler([unsafe, peering]))

    renderWithProviders(<NetworkSourcesPanel />, { route: '/network?tab=sources' })

    expect(await screen.findByText('Eurostat GISCO')).toBeInTheDocument()
    expect(
      screen.getAllByText(/© EuroGeographics for the administrative boundaries/).length,
    ).toBeGreaterThan(0)
    expect(
      screen.getByText('PeeringDB — AUP, użycie badawcze/niekomercyjne'),
    ).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: /Regulamin/ })).not.toBeInTheDocument()
    expect(
      document.querySelector('a[href^="javascript:"]'),
    ).toBeNull()
    expect(screen.queryByText(NETWORK_PENDING_NOTE)).not.toBeInTheDocument()
  })

  it('shows an error state and retries', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/sources', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json({
          generated_at: '2026-12-01T03:00:00Z',
          sources: [GISCO_SOURCE],
        })
      }),
    )

    renderWithProviders(<NetworkSourcesPanel />, { route: '/network?tab=sources' })

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Wystąpił błąd serwera')
    expect(alert).not.toHaveTextContent('boom')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    await waitFor(() =>
      expect(screen.getByText('Eurostat GISCO')).toBeInTheDocument(),
    )
  })
})
