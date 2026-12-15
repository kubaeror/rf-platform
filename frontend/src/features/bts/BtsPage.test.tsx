import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeAll, beforeEach, describe, expect, it } from 'vitest'
import { Route, Routes, useLocation } from 'react-router-dom'

import { BtsPage } from '@/features/bts/BtsPage'
import { BtsDetailDrawer } from '@/features/bts/BtsDetailDrawer'
import { CELLS_ATTRIBUTION, CELLS_LICENSE } from '@/features/cells/cells'
import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import { useUiStore } from '@/stores/ui'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type {
  BtsCellMember,
  BtsListResponse,
  BtsSiteDetail,
  BtsSiteSummary,
  BtsUkeMember,
} from '@/types/api'

const ORANGE_KEY = 'uke:1111111111111111'
const PLUS_KEY = 'uke:2222222222222222'
const CELL_KEY = 'cell:42'
const FETCHED_AT = '2026-12-08T10:00:00Z'

const UKE_ATTRIBUTION = 'Urząd Komunikacji Elektronicznej'
const UKE_LICENSE = 'CC BY 4.0'

const listRequests: URL[] = []
const detailRequests: string[] = []

beforeAll(() => {
  // Radix Dialog, Sheet, and Select use pointer-capture and scroll APIs that
  // jsdom does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  listRequests.length = 0
  detailRequests.length = 0
  useUiStore.getState().resetUiState()
  window.history.replaceState(null, '', '/bts')
})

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

function makeList(
  items: BtsSiteSummary[],
  overrides: Partial<BtsListResponse> = {},
): BtsListResponse {
  return {
    items,
    total: items.length,
    limit: 50,
    offset: 0,
    refreshed_at: FETCHED_AT,
    source_enabled: true,
    ...overrides,
  }
}

function makeDetail(
  site: BtsSiteSummary,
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

function btsListHandler(response: BtsListResponse) {
  return http.get('/api/v1/bts', ({ request }) => {
    listRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

function btsDetailHandler(response: BtsSiteDetail) {
  return http.get('/api/v1/bts/:siteKey', ({ params }) => {
    detailRequests.push(String(params.siteKey))
    return HttpResponse.json(response)
  })
}

function btsDetailHandlerForKey(details: Record<string, BtsSiteDetail>) {
  return http.get('/api/v1/bts/:siteKey', ({ params }) => {
    const siteKey = String(params.siteKey)
    detailRequests.push(siteKey)
    const detail = details[siteKey]
    return detail
      ? HttpResponse.json(detail)
      : HttpResponse.json(
          { error: { code: 'not_found', message: 'BTS site not found' } },
          { status: 404 },
        )
  })
}

function btsDetailNotFoundHandler() {
  return http.get('/api/v1/bts/:siteKey', ({ params }) => {
    detailRequests.push(String(params.siteKey))
    return HttpResponse.json(
      { error: { code: 'not_found', message: 'BTS site not found' } },
      { status: 404 },
    )
  })
}

function LocationDisplay() {
  const location = useLocation()

  return (
    <div data-testid="location">{`${location.pathname}${location.search}`}</div>
  )
}

function renderPage(route = '/bts') {
  return renderWithProviders(
    <>
      <Routes>
        <Route path="/bts" element={<BtsPage />} />
        <Route path="/map" element={<div data-testid="map-page">Mapa</div>} />
      </Routes>
      <LocationDisplay />
    </>,
    { route },
  )
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('BtsPage', () => {
  it('renders the grouped UKE site with both source badges', async () => {
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    const row = await screen.findByTestId('bts-row')
    expect(within(row).getByText('Orange')).toBeInTheDocument()
    expect(within(row).getByText('LTE')).toBeInTheDocument()
    expect(within(row).getByText('5G NR')).toBeInTheDocument()
    expect(within(row).getByText('UKE — pozwolenie')).toBeInTheDocument()
    expect(
      within(row).getByText('OpenCelliD — obserwacja'),
    ).toBeInTheDocument()
    expect(within(row).getByText('Połączone')).toBeInTheDocument()
    expect(within(row).getByText('Aktywna')).toBeInTheDocument()
    expect(within(row).getByText('Warszawa')).toBeInTheDocument()
    expect(within(row).getByText('99%')).toBeInTheDocument()

    const params = listRequests.at(-1)?.searchParams
    expect(params?.get('bbox')).toBe(POLAND_BOUNDS.join(','))
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
    expect(params?.get('source')).toBeNull()
    expect(params?.has('as_of')).toBe(false)

    const attribution = screen.getByTestId('bts-attribution')
    expect(attribution).toHaveTextContent(CELLS_ATTRIBUTION)
    expect(attribution).toHaveTextContent('CC BY-SA 4.0')
  })

  it('labels matched, UKE-only, and OpenCelliD-only sites', async () => {
    const ukeOnly = makeSite({
      site_key: PLUS_KEY,
      operator_key: 'plus',
      operator_name: 'Plus',
      match_state: 'UKE_ONLY',
      has_opencellid: false,
      cell_count: 0,
      licenses: [ukeLicense()],
    })
    const cellOnly = makeSite({
      site_key: CELL_KEY,
      operator_key: 'plus',
      operator_name: null,
      match_state: 'OPENCELLID_ONLY',
      has_uke: false,
      permit_count: 0,
      status: 'OBSERVED',
      network_types: ['LTE'],
      location: { lat: 51, lon: 18 },
      location_precision: 'ESTIMATED',
      location_name: null,
      licenses: [openCellIdLicense()],
    })

    server.use(btsListHandler(makeList([makeSite(), ukeOnly, cellOnly])))

    renderPage()

    expect(await screen.findByText('Połączone')).toBeInTheDocument()
    expect(screen.getByText('Tylko pozwolenie (UKE)')).toBeInTheDocument()
    expect(screen.getByText('Tylko obserwacja (OpenCelliD)')).toBeInTheDocument()
    expect(screen.getByText('Obserwowana')).toBeInTheDocument()
    expect(screen.getByText('Szacowana OpenCelliD')).toBeInTheDocument()
  })

  it('sends source filters and resets offset', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([], { total: 120 })))

    renderPage()

    await screen.findByTestId('bts-empty-no-results')
    expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await selectOption(user, 'Filtr źródła BTS', 'Z pozwoleniem UKE')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('uke')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr źródła BTS', 'Z obserwacją OpenCelliD')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('opencellid')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr źródła BTS', 'Połączone')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('matched')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr źródła BTS', 'Wymagające weryfikacji')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('ambiguous')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('debounces the search and sends it as q', async () => {
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    await screen.findByTestId('bts-row')
    const before = listRequests.length
    const input = screen.getByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })

    fireEvent.change(input, { target: { value: 'O' } })
    // The debounce is 250 ms. Waiting 100 ms proves the request is not issued
    // on the state change itself: a non-debounced implementation would have
    // sent `q=O` by now.
    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(listRequests).toHaveLength(before)

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('O')
    })

    fireEvent.change(input, { target: { value: 'Orange' } })
    // The second change restarts the 250 ms window; 100 ms later the previous
    // `q=O` must still be the only request.
    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(listRequests.at(-1)?.searchParams.get('q')).toBe('O')

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(listRequests.length).toBeGreaterThan(before)
  })

  it('opens the detail drawer with UKE permits and OpenCelliD cells', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage()

    const row = await screen.findByTestId('bts-row')
    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'Pozwolenia UKE' }),
    ).toBeInTheDocument()
    expect(
      within(drawer).getByRole('heading', { name: 'Komórki OpenCelliD' }),
    ).toBeInTheDocument()
    expect(within(drawer).getByText('PERMIT-ORANGE-LTE')).toBeInTheDocument()
    expect(within(drawer).getByText('BTS-LTE-ORANGE-3')).toBeInTheDocument()
    expect(detailRequests).toContain(ORANGE_KEY)
  })

  it('opens the detail drawer from a site query parameter', async () => {
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage(`/bts?site=${encodeURIComponent(ORANGE_KEY)}`)

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'Pozwolenia UKE' }),
    ).toBeInTheDocument()
    expect(detailRequests).toContain(ORANGE_KEY)
  })

  it('writes and removes the site query parameter when the drawer opens and closes', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage()

    const row = await screen.findByTestId('bts-row')
    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      new URLSearchParams(
        screen.getByTestId('location').textContent?.split('?')[1] ?? '',
      ).get('site'),
    ).toBe(ORANGE_KEY)

    await user.click(within(drawer).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe('/bts')
    })
  })

  it('shows UKE attribution only for a UKE-only site', async () => {
    const site = makeSite({
      site_key: PLUS_KEY,
      operator_key: 'plus',
      operator_name: 'Plus',
      match_state: 'UKE_ONLY',
      has_opencellid: false,
      cell_count: 0,
      licenses: [ukeLicense()],
    })
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage(`/bts?site=${encodeURIComponent(PLUS_KEY)}`)

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByTestId('bts-uke-license'),
    ).toHaveTextContent('UKE: CC BY 4.0')
    expect(within(drawer).getByTestId('bts-uke-attribution')).toHaveTextContent(
      UKE_ATTRIBUTION,
    )
    expect(
      within(drawer).queryByTestId('bts-opencellid-license'),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).queryByText(CELLS_ATTRIBUTION),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).queryByTestId('bts-estimated-note'),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).getByTestId('bts-opencellid-empty'),
    ).toHaveTextContent('Brak komórek OpenCelliD dla tej stacji.')
  })

  it('shows both per-source licences and the estimated note for a matched site', async () => {
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage(`/bts?site=${encodeURIComponent(ORANGE_KEY)}`)

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByTestId('bts-uke-license'),
    ).toHaveTextContent('UKE: CC BY 4.0')
    expect(
      within(drawer).getByTestId('bts-opencellid-license'),
    ).toHaveTextContent('OpenCelliD: CC BY-SA 4.0')
    expect(
      within(drawer).getByTestId('bts-opencellid-attribution'),
    ).toHaveTextContent(CELLS_ATTRIBUTION)
    expect(within(drawer).getByTestId('bts-estimated-note')).toHaveTextContent(
      'Pozycja szacowana',
    )
  })

  it('reports the OpenCelliD detail cell cap', async () => {
    const site = makeSite({
      has_uke: false,
      permit_count: 0,
      match_state: 'OPENCELLID_ONLY',
      cell_count: 1005,
      licenses: [openCellIdLicense()],
    })
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(
        makeDetail(site, {
          uke: [],
          opencellid: [makeCell()],
          cell_count: 1005,
          cells_truncated: true,
        }),
      ),
    )

    renderPage(`/bts?site=${encodeURIComponent(ORANGE_KEY)}`)

    const truncated = await screen.findByTestId('bts-cells-truncated')
    expect(truncated).toHaveTextContent('Pokazano 1000 z')
    expect(truncated).toHaveTextContent('komórek — zawęź obszar mapy')
  })

  it('distinguishes no results, no matcher run, and a disabled matcher', async () => {
    server.use(btsListHandler(makeList([], { total: 0 })))
    const first = renderPage()
    expect(await screen.findByTestId('bts-empty-no-results')).toHaveTextContent(
      'Brak stacji bazowych w tym obszarze.',
    )
    first.unmount()

    server.use(
      btsListHandler(makeList([], { total: 0, refreshed_at: null })),
    )
    const second = renderPage()
    expect(await screen.findByTestId('bts-empty-no-matcher')).toHaveTextContent(
      'Matcher BTS nie uruchomił się jeszcze',
    )
    second.unmount()

    server.use(
      btsListHandler(
        makeList([], {
          total: 0,
          refreshed_at: null,
          source_enabled: false,
        }),
      ),
    )
    renderPage()
    expect(await screen.findByTestId('bts-empty-disabled')).toHaveTextContent(
      'Katalog BTS jest wyłączony',
    )
  })

  it('opens the map with the BTS deep link and enables the BTS layer', async () => {
    const user = userEvent.setup()
    useUiStore.setState({
      asOf: '2026-01-01T00:00:00Z',
      filters: { ...useUiStore.getState().filters, showCellSites: true },
    })
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    expect(await screen.findByTestId('bts-current-only')).toHaveTextContent(
      'BTS jest dostępny tylko dla teraz; widok historyczny dotyczy UKE',
    )

    const row = await screen.findByTestId('bts-row')
    await user.click(within(row).getByRole('button', { name: 'Pokaż na mapie' }))

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    const location = screen.getByTestId('location').textContent ?? ''
    const params = new URLSearchParams(location.split('?')[1] ?? '')
    expect(params.get('bts')).toBe(ORANGE_KEY)
    expect(params.has('as_of')).toBe(false)
    expect(useUiStore.getState().asOf).toBeNull()
    expect(useUiStore.getState().filters.showBtsSites).toBe(true)
    expect(useUiStore.getState().filters.showCellSites).toBe(true)
    expect(listRequests.every((url) => !url.searchParams.has('as_of'))).toBe(
      true,
    )
  })

  it('disables the map action for a site without coordinates', async () => {
    const site = makeSite({
      site_key: CELL_KEY,
      has_uke: false,
      match_state: 'OPENCELLID_ONLY',
      location: null,
      location_precision: 'UNKNOWN',
      location_name: null,
    })
    server.use(btsListHandler(makeList([site])))

    renderPage()

    const row = await screen.findByTestId('bts-row')
    expect(
      within(row).getByRole('button', { name: 'Pokaż na mapie' }),
    ).toBeDisabled()
    expect(within(row).getByText('Nieznana')).toBeInTheDocument()
  })

  it('shows an explicit not-found state for an unknown site parameter', async () => {
    server.use(btsListHandler(makeList([])), btsDetailNotFoundHandler())

    renderPage(`/bts?site=${encodeURIComponent('uke:missing')}`)

    expect(await screen.findByTestId('bts-detail-not-found')).toHaveTextContent(
      'Nie znaleziono BTS',
    )
    expect(
      screen.queryByText('Ładowanie szczegółów BTS…'),
    ).not.toBeInTheDocument()
  })

  it('sends operator, network type and status filters and resets offset', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([], { total: 120 })))

    renderPage()

    await screen.findByTestId('bts-empty-no-results')
    expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await selectOption(user, 'Filtr operatora BTS', 'Orange')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('operator')).toBe('orange')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr technologii BTS', 'LTE')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('network_type')).toBe('LTE')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr statusu BTS', 'Aktywna')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('status')).toBe('ACTIVE')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('resets every active filter with Wyczyść filtry', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    await screen.findByTestId('bts-row')

    await selectOption(user, 'Filtr operatora BTS', 'Orange')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('operator')).toBe('orange')
    })

    fireEvent.change(
      screen.getByRole('searchbox', { name: 'Szukaj stacji bazowych' }),
      { target: { value: 'Orange' } },
    )
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      const params = listRequests.at(-1)?.searchParams
      expect(params?.get('operator')).toBeNull()
      expect(params?.get('q')).toBeNull()
      expect(params?.get('offset')).toBe('0')
    })
    expect(
      screen.queryByRole('button', { name: 'Wyczyść filtry' }),
    ).not.toBeInTheDocument()
  })

  it('shows the list error state and retries the request', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/v1/bts', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać katalogu BTS.',
    )

    server.use(btsListHandler(makeList([makeSite()])))

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    expect(await screen.findByTestId('bts-row')).toBeInTheDocument()
  })

  it('reopens the detail from browser history navigation', async () => {
    const orange = makeSite()
    const plus = makeSite({
      site_key: PLUS_KEY,
      operator_key: 'plus',
      operator_name: 'Plus',
      match_state: 'UKE_ONLY',
      has_opencellid: false,
      cell_count: 0,
      licenses: [ukeLicense()],
    })
    server.use(
      btsListHandler(makeList([orange, plus])),
      btsDetailHandlerForKey({
        [ORANGE_KEY]: makeDetail(orange),
        [PLUS_KEY]: makeDetail(plus),
      }),
    )

    const { router } = renderApp({ route: '/bts' })
    await screen.findAllByTestId('bts-row')
    expect(detailRequests).toHaveLength(0)

    await act(async () => {
      await router.navigate(`/bts?site=${encodeURIComponent(PLUS_KEY)}`)
    })
    let drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'Plus' }),
    ).toBeInTheDocument()
    expect(detailRequests).toContain(PLUS_KEY)
    expect(detailRequests).not.toContain(ORANGE_KEY)

    await act(async () => {
      await router.navigate('/bts')
    })
    await waitFor(() => {
      expect(
        screen.queryByTestId('bts-detail-drawer'),
      ).not.toBeInTheDocument()
    })

    await act(async () => {
      await router.navigate(-1)
    })
    drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'Plus' }),
    ).toBeInTheDocument()
  })

  it('never paints the previous site body while a new site loads', async () => {
    renderWithProviders(
      <BtsDetailDrawer
        siteKey={PLUS_KEY}
        detail={makeDetail(makeSite())}
        isPending={false}
        isError={false}
        error={null}
        onRetry={() => {}}
        onClose={() => {}}
      />,
    )

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      within(drawer).getByText('Ładowanie szczegółów BTS…'),
    ).toBeInTheDocument()
    expect(within(drawer).queryByText('Orange')).not.toBeInTheDocument()
    expect(within(drawer).queryByText('PERMIT-ORANGE-LTE')).not.toBeInTheDocument()
  })
})
