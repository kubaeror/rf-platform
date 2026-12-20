import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { AsnDetailPanel } from './AsnDetailPanel'
import {
  ROUTING_ATTRIBUTION,
  ROUTING_LOGICAL_NOTICE,
  RPKI_STATUS_NOTE,
} from './network'
import {
  makeAsnDetail,
  makeAsnSummary,
  makePeeringEdge,
  makePrefix,
} from './testFixtures'

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="asn-location">{location.search}</output>
}

function detailHandler(response: unknown = makeAsnDetail()) {
  return http.get('/api/infra/v1/network/asns/:asn', () =>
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

describe('AsnDetailPanel', () => {
  it('renders ASN summary, prefixes, peering, IXP presence and attribution without raw fields', async () => {
    const rawDetail = {
      ...makeAsnDetail({
        asn: makeAsnSummary(),
        prefixes: [
          makePrefix(),
          makePrefix({ prefix: '2001:db8::/32', af: 6 }),
        ],
        edges: [
          makePeeringEdge(),
          makePeeringEdge({
            from_asn: 64501,
            from_name: 'Test Peer',
            to_asn: 64500,
            to_name: 'Test AS',
            relationship: 'PEER',
            collectors_count: 2,
          }),
        ],
        ixps: [
          {
            ix_name: 'TEST-IX-A',
            city_name: 'Testowo',
            country_code: 'PL',
            location_precision: 'CITY',
          },
        ],
      }),
      raw: 'secret-raw-detail',
      as_path: '64500 64501 secret-path',
      peer_ip: '198.51.100.77',
      next_hop: '198.51.100.78',
      email: 'person@example.test',
    }
    server.use(detailHandler(rawDetail))

    renderWithProviders(
      <>
        <AsnDetailPanel />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing&asn=64500&routing_country=PL&relationship=PEER' },
    )

    const dialog = await screen.findByRole('dialog')
    expect(
      await within(dialog).findByRole('heading', {
        name: 'AS64500 — Test AS',
      }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText(ROUTING_LOGICAL_NOTICE)).toBeInTheDocument()
    expect(within(dialog).getByText(ROUTING_ATTRIBUTION)).toBeInTheDocument()
    expect(within(dialog).getByText(RPKI_STATUS_NOTE)).toBeInTheDocument()

    expect(within(dialog).getAllByText('AS64500').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('Test AS').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('PL').length).toBeGreaterThan(0)
    expect(within(dialog).getByText('AS64500 Test Network')).toBeInTheDocument()
    expect(
      within(dialog).getByRole('heading', { level: 3, name: 'Prefiksy' }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('198.51.100.0/24')).toBeInTheDocument()
    expect(within(dialog).getByText('2001:db8::/32')).toBeInTheDocument()
    expect(within(dialog).getAllByText('Nieznany').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('IPv4').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('IPv6').length).toBeGreaterThan(0)

    expect(
      within(dialog).getByRole('heading', {
        level: 3,
        name: 'Połączenia peeringowe',
      }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('Upstream')).toBeInTheDocument()
    expect(within(dialog).getByText('Peer')).toBeInTheDocument()
    expect(within(dialog).getAllByText('Test Peer').length).toBeGreaterThan(0)

    expect(
      within(dialog).getByRole('heading', {
        level: 3,
        name: 'Obecność IXP',
      }),
    ).toBeInTheDocument()
    expect(within(dialog).getByText('TEST-IX-A')).toBeInTheDocument()
    expect(within(dialog).getByText('Testowo')).toBeInTheDocument()
    expect(within(dialog).getByText('Miasto')).toBeInTheDocument()

    const text = dialog.textContent ?? ''
    const pageText = document.body.textContent ?? ''
    expect(pageText).not.toContain('secret-raw-detail')
    expect(pageText).not.toContain('secret-path')
    expect(pageText).not.toContain('198.51.100.77')
    expect(pageText).not.toContain('198.51.100.78')
    expect(pageText).not.toContain('person@example.test')
    expect(text).not.toContain('UPSTREAM')
    expect(text).not.toContain('PEER')
    expect(text).not.toContain('CITY')
    expect(text).not.toContain('UNKNOWN')
    expect(
      within(dialog).getByRole('button', { name: 'Zamknij panel' }),
    ).toBeInTheDocument()
  })

  it('closes with the close button, Escape and clears only the asn parameter', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    server.use(detailHandler())
    renderWithProviders(
      <>
        <AsnDetailPanel onClose={onClose} />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing&routing_country=PL&prefix=198.51.100.0%2F24&asn=64500' },
    )
    await screen.findByRole('heading', { name: 'AS64500 — Test AS' })
    const dialog = screen.getByRole('dialog')
    expect(dialog.contains(document.activeElement)).toBe(true)
    await user.click(
      within(dialog).getByRole('button', { name: 'Zamknij panel' }),
    )
    expect(onClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('asn-location').textContent ?? '',
      )
      expect(params.get('asn')).toBeNull()
      expect(params.get('tab')).toBe('routing')
      expect(params.get('routing_country')).toBe('PL')
      expect(params.get('prefix')).toBe('198.51.100.0/24')
    })
  })

  it('closes on Escape and preserves filters', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    server.use(detailHandler())
    renderWithProviders(
      <>
        <AsnDetailPanel onClose={onClose} />
        <LocationProbe />
      </>,
      { route: '/network?tab=routing&relationship=PEER&asn=64500' },
    )
    await screen.findByRole('heading', { name: 'AS64500 — Test AS' })
    await user.keyboard('{Escape}')
    expect(onClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('asn-location').textContent ?? '',
      )
      expect(params.get('asn')).toBeNull()
      expect(params.get('relationship')).toBe('PEER')
      expect(params.get('tab')).toBe('routing')
    })
  })

  it('shows Polish empty states for missing lists and values', async () => {
    server.use(
      detailHandler(
        makeAsnDetail({
          asn: makeAsnSummary({
            country_code: null,
            operator_id: null,
            operator_name: null,
            ixp_count: 0,
            city_count: 0,
            observed_at: null,
          }),
          prefixes: [],
          edges: [],
          ixps: [],
        }),
      ),
    )
    renderWithProviders(<AsnDetailPanel asn={64500} />, {
      route: '/network?tab=routing&asn=64500',
    })
    const dialog = await screen.findByRole('dialog')
    expect(
      await within(dialog).findByText(
        'Brak prefiksów w wybranych źródłach.',
      ),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText('Brak krawędzi peeringowych w wybranych źródłach.'),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText('Brak obecności IXP w wybranych źródłach.'),
    ).toBeInTheDocument()
    expect(within(dialog).getAllByText('Brak danych').length).toBeGreaterThan(0)
  })

  it('shows Polish 404, empty no-op and error/retry states without leaking errors', async () => {
    const user = userEvent.setup()
    const { unmount } = renderWithProviders(<AsnDetailPanel />, {
      route: '/network?tab=routing',
    })
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    unmount()

    server.use(
      http.get('/api/infra/v1/network/asns/:asn', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'ASN row missing' } },
          { status: 404 },
        ),
      ),
    )
    const notFound = renderWithProviders(<AsnDetailPanel asn={999999} />, {
      route: '/network?tab=routing&asn=999999',
    })
    expect(
      await screen.findByText('Nie znaleziono ASN.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('ASN row missing')).not.toBeInTheDocument()
    notFound.unmount()

    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/asns/:asn', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw asn failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeAsnDetail())
      }),
    )
    renderWithProviders(<AsnDetailPanel asn={64500} />, {
      route: '/network?tab=routing&asn=64500',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw asn failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeInTheDocument()
  })
})
