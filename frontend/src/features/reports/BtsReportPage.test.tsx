import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { CELLS_ATTRIBUTION, CELLS_LICENSE } from '@/features/cells/cells'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { server } from '@/test/msw'
import { renderApp } from '@/test/render'
import type {
  BtsCellMember,
  BtsSiteDetail,
  BtsSiteSummary,
  BtsUkeMember,
} from '@/types/api'

const ORANGE_KEY = 'uke:1111111111111111'
const FETCHED_AT = '2026-12-08T10:00:00Z'
const UKE_ATTRIBUTION = 'Urząd Komunikacji Elektronicznej'
const UKE_LICENSE = 'CC BY 4.0'

function ukeLicense() {
  return {
    source: 'UKE',
    license: UKE_LICENSE,
    attribution: UKE_ATTRIBUTION,
  }
}

function openCellIdLicense() {
  return {
    source: 'OPENCELLID',
    license: CELLS_LICENSE,
    attribution: CELLS_ATTRIBUTION,
  }
}

function makeSite(overrides: Partial<BtsSiteSummary> = {}): BtsSiteSummary {
  return {
    site_key: ORANGE_KEY,
    operator_key: 'orange',
    operator_name: 'Orange',
    match_state: 'MATCHED',
    confidence: 99,
    network_types: ['LTE', 'NR'],
    has_uke: true,
    has_opencellid: true,
    cell_count: 1,
    permit_count: 2,
    status: 'ACTIVE',
    location: { lat: 52.2, lon: 21.0 },
    location_precision: 'UKE_PERMIT',
    location_name: 'Warszawa',
    last_seen_at: FETCHED_AT,
    licenses: [ukeLicense(), openCellIdLicense()],
    ...overrides,
  }
}

function makeUke(overrides: Partial<BtsUkeMember> = {}): BtsUkeMember {
  return {
    network_site_id: '11111111-1111-4111-8111-111111111111',
    permit_number: 'PERMIT-ORANGE-LTE',
    site_ref: 'WAW-01',
    operator_name: 'Orange',
    network_type: 'LTE',
    band_min_hz: 1_710_000_000,
    band_max_hz: 1_880_000_000,
    center_hz: 1_795_000_000,
    status: 'ACTIVE',
    valid_from: '2025-01-01',
    valid_to: '2027-12-31',
    location: { lat: 52.2, lon: 21.0 },
    location_name: 'Warszawa',
    teryt_code: '146501',
    source_type: 'GSM',
    source_dataset: 'LTE1800.xlsx',
    source_url: 'https://example.test/lte1800.xlsx',
    source_license: UKE_LICENSE,
    retrieved_at: FETCHED_AT,
    ...overrides,
  }
}

function makeCell(overrides: Partial<BtsCellMember> = {}): BtsCellMember {
  return {
    cell_site_id: 42,
    external_id: 'BTS-LTE-ORANGE-3',
    radio: 'LTE',
    mcc: 260,
    mnc: 3,
    lac: 100,
    cid: 4103,
    pci_psc: 103,
    range_m: 500,
    samples: 50,
    first_seen_at: FETCHED_AT,
    updated_at: FETCHED_AT,
    fetched_at: FETCHED_AT,
    precision: 'estimated',
    location: { lat: 52.2003, lon: 21.0004 },
    license: CELLS_LICENSE,
    attribution: CELLS_ATTRIBUTION,
    ...overrides,
  }
}

function makeDetail(
  site: BtsSiteSummary = makeSite(),
  overrides: Partial<BtsSiteDetail> = {},
): BtsSiteDetail {
  return {
    site,
    uke: site.has_uke ? [makeUke()] : [],
    opencellid: site.has_opencellid ? [makeCell()] : [],
    cell_count: site.cell_count,
    cells_truncated: false,
    ...overrides,
  }
}

function btsDetailHandler(
  build: (url: URL, call: number) => BtsSiteDetail | Response,
  requests: URL[] = [],
) {
  let call = 0

  return http.get('/api/v1/bts/:siteKey', ({ request }) => {
    const url = new URL(request.url)
    requests.push(url)
    call += 1
    const result = build(url, call)
    return result instanceof Response ? result : HttpResponse.json(result)
  })
}

afterEach(() => {
  vi.unstubAllGlobals()
  document.title = 'RF Platform'
})

describe('BtsReportPage', () => {
  it('renders canonical site data, UKE members, OpenCelliD observations and exact attribution without raw fields', async () => {
    const requests: URL[] = []
    const baseDetail = makeDetail(makeSite(), {
      uke: [
        {
          ...makeUke(),
          raw: { secret: 'raw-uke-secret' },
        } as unknown as BtsUkeMember,
      ],
      opencellid: [
        {
          ...makeCell(),
          raw: { secret: 'raw-cell-secret' },
        } as unknown as BtsCellMember,
      ],
    })
    const detail = {
      ...baseDetail,
      raw: { secret: 'raw-detail-secret' },
      site: {
        ...baseDetail.site,
        raw: { secret: 'raw-site-secret' },
      },
    } as unknown as BtsSiteDetail

    server.use(btsDetailHandler(() => detail, requests))

    const { router } = renderApp({
      route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print`,
    })

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Raport BTS' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Orange' }),
    ).toBeInTheDocument()
    expect(router.state.location.pathname).toBe(
      `/bts/${encodeURIComponent(ORANGE_KEY)}/print`,
    )
    await waitFor(() => {
      expect(document.title).toBe('Raport BTS — RF Platform')
    })
    expect(screen.getByTestId('print-controls')).toBeInTheDocument()
    expect(screen.getByTestId('report-generated-at')).toBeInTheDocument()
    expect(screen.queryByTestId('app-shell')).not.toBeInTheDocument()
    expect(screen.queryByTestId('map-shell')).not.toBeInTheDocument()

    expect(requests).toHaveLength(1)
    expect(requests[0]?.pathname).toContain('/api/v1/bts/')
    expect(screen.getByText(ORANGE_KEY)).toBeInTheDocument()
    expect(screen.getByText('Połączone')).toBeInTheDocument()
    expect(screen.getByText('99%')).toBeInTheDocument()
    expect(screen.getAllByText('LTE').length).toBeGreaterThan(0)
    expect(screen.getByText('5G NR')).toBeInTheDocument()
    expect(screen.getByText('Warszawa')).toBeInTheDocument()
    expect(screen.getByText('52.2000, 21.0000')).toBeInTheDocument()

    expect(screen.getByText('PERMIT-ORANGE-LTE')).toBeInTheDocument()
    expect(
      screen.getByText('Oznaczenie w pozwoleniu: WAW-01'),
    ).toBeInTheDocument()
    expect(screen.getAllByText('Orange').length).toBeGreaterThan(0)
    expect(screen.getAllByText(/MHz/).length).toBeGreaterThan(0)
    expect(screen.getAllByText('Aktywna').length).toBeGreaterThan(0)

    expect(screen.getByText('BTS-LTE-ORANGE-3')).toBeInTheDocument()
    expect(screen.getByText('500 m')).toBeInTheDocument()
    expect(screen.getByText('50')).toBeInTheDocument()
    expect(screen.getAllByText(/Pozycja szacowana/i).length).toBeGreaterThan(0)
    expect(screen.getByTestId('bts-report-estimated-note')).toHaveTextContent(
      'Pozycja szacowana',
    )

    expect(screen.getByText('UKE: CC BY 4.0')).toBeInTheDocument()
    expect(
      screen.getByText('OpenCelliD: CC BY-SA 4.0'),
    ).toBeInTheDocument()
    expect(screen.getByText(UKE_ATTRIBUTION)).toBeInTheDocument()
    expect(screen.getByText(CELLS_ATTRIBUTION)).toBeInTheDocument()
    expect(
      screen.getByText(/Katalog połączony jest udostępniany na licencji CC BY-SA 4\.0/),
    ).toBeInTheDocument()

    expect(screen.getByTestId('report-footer')).toHaveTextContent(
      'Brak eksportu plikowego BTS — raport do użytku wewnętrznego',
    )
    expect(
      screen.queryByRole('link', { name: /eksport|pobierz/i }),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('button', { name: /eksport|pobierz/i }),
    ).not.toBeInTheDocument()
    expect(document.querySelector('[download]')).toBeNull()
    expectHeadingHierarchy()

    const text = document.body.textContent ?? ''
    for (const secret of [
      'raw-detail-secret',
      'raw-uke-secret',
      'raw-cell-secret',
      'raw-site-secret',
    ]) {
      expect(text).not.toContain(secret)
    }
  })

  it('never renders unsafe UKE source_url values as links or hrefs', async () => {
    const unsafeUrls = [
      'javascript:alert(1)',
      'data:text/html,<script>alert(1)</script>',
    ]
    server.use(
      btsDetailHandler(() =>
        makeDetail(makeSite(), {
          uke: unsafeUrls.map((source_url, index) =>
            makeUke({
              network_site_id: `11111111-1111-4111-8111-11111111111${index}`,
              permit_number: `PERMIT-${index}`,
              source_url,
            }),
          ),
        }),
      ),
    )

    renderApp({ route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print` })

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Orange' }),
    ).toBeInTheDocument()
    expect(screen.getByText('PERMIT-0')).toBeInTheDocument()
    expect(screen.getByText('PERMIT-1')).toBeInTheDocument()

    for (const element of Array.from(
      document.querySelectorAll<HTMLElement>('[href]'),
    )) {
      const href = element.getAttribute('href') ?? ''
      expect(href, href).not.toMatch(/^\s*(javascript|data):/i)
    }
    expect(screen.queryByRole('link')).not.toBeInTheDocument()
  })

  it('shows empty section notices when there are no UKE or OpenCelliD rows', async () => {
    const site = makeSite({
      has_uke: false,
      permit_count: 0,
      has_opencellid: false,
      cell_count: 0,
      licenses: [],
    })
    server.use(
      btsDetailHandler(() =>
        makeDetail(site, {
          uke: [],
          opencellid: [],
          cell_count: 0,
        }),
      ),
    )

    renderApp({ route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print` })

    expect(
      await screen.findByText('Brak pozwoleń UKE dla tej stacji.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Brak komórek OpenCelliD dla tej stacji.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByTestId('bts-report-estimated-note'),
    ).not.toBeInTheDocument()
  })

  it('maps detail errors to Polish, retries, and hides raw error text', async () => {
    const requests: URL[] = []
    server.use(
      btsDetailHandler((_url, call) => {
        if (call === 1) {
          return HttpResponse.json(
            {
              error: {
                code: 'internal_error',
                message: 'boom secret backend',
              },
            },
            { status: 500 },
          )
        }
        return makeDetail()
      }, requests),
    )
    const user = userEvent.setup()

    renderApp({ route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print` })

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom secret backend')

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Orange' }),
    ).toBeInTheDocument()
    expect(requests).toHaveLength(2)
  })

  it('shows a not-found state for a missing BTS', async () => {
    server.use(
      btsDetailHandler(() =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'BTS site not found' } },
          { status: 404 },
        ),
      ),
    )

    renderApp({ route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print` })

    expect(await screen.findByText('Nie znaleziono BTS')).toBeInTheDocument()
  })

  it('calls window.print and returns to the BTS detail with Wróć', async () => {
    const printSpy = vi.fn()
    vi.stubGlobal('print', printSpy)
    server.use(btsDetailHandler(() => makeDetail()))
    const user = userEvent.setup()

    const { router } = renderApp({
      route: `/bts/${encodeURIComponent(ORANGE_KEY)}/print`,
    })
    await screen.findByRole('heading', { level: 2, name: 'Orange' })

    await user.click(screen.getByRole('button', { name: 'Drukuj' }))
    expect(printSpy).toHaveBeenCalledTimes(1)

    await user.click(screen.getByRole('button', { name: 'Wróć' }))
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/bts')
    })
    expect(
      new URLSearchParams(router.state.location.search).get('site'),
    ).toBe(ORANGE_KEY)
  })

  it('is protected by authentication and preserves the return target', async () => {
    const route = `/bts/${encodeURIComponent(ORANGE_KEY)}/print`
    const { router } = renderApp({ route, user: null })

    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/login')
    })
    expect(router.state.location.search).toBe(
      `?returnTo=${encodeURIComponent(route)}`,
    )
  })
})
