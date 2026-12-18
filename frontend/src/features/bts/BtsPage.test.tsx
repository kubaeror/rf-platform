import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import type { ForwardedRef } from 'react'
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { Route, Routes, useLocation } from 'react-router-dom'
import { toast } from 'sonner'

import { BtsPage } from '@/features/bts/BtsPage'
import { BtsDetailDrawer } from '@/features/bts/BtsDetailDrawer'
import { CELLS_ATTRIBUTION, CELLS_LICENSE } from '@/features/cells/cells'
import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import { defaultMapLayersWith } from '@/features/map/mapSearch'
import { renderApp, renderWithProviders } from '@/test/render'
import { server } from '@/test/msw'
import type {
  BtsCellMember,
  BtsListResponse,
  BtsSiteDetail,
  BtsSiteSummary,
  BtsUkeMember,
} from '@/types/api'

const mapViewProps = vi.hoisted(() => ({
  current: null as Record<string, unknown> | null,
}))

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

vi.mock('@/features/map/MapView', async () => {
  const React = await import('react')

  return {
    MapView: React.forwardRef(function MockMapView(
      props: Record<string, unknown>,
      ref: ForwardedRef<{ flyTo: () => void }>,
    ) {
      // eslint-disable-next-line react-hooks/immutability
      mapViewProps.current = props
      React.useImperativeHandle(ref, () => ({ flyTo: () => {} }), [])

      return React.createElement('div', { 'data-testid': 'map-view' })
    }),
  }
})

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
  mapViewProps.current = null
  window.history.replaceState(null, '', '/bts')
})

function installMobileMatchMedia() {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: query === '(max-width: 767px)',
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  )
}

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

/** Find the semantic table row or mobile card containing the site key. */
async function findRow(siteKey: string): Promise<HTMLElement> {
  const key = await screen.findByText(siteKey)
  const row = key.closest('tr, li')

  if (!row) {
    throw new Error(`No table row or card found for ${siteKey}`)
  }

  return row as HTMLElement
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
  it('renders the grouped UKE site with Polish header, filters and source badges', async () => {
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    const row = await findRow(ORANGE_KEY)
    expect(
      screen.getByRole('heading', { level: 1, name: 'BTS — stacje bazowe' }),
    ).toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 1 })).toHaveLength(1)
    expect(screen.getByRole('group', { name: 'Filtry' })).toBeInTheDocument()

    const search = screen.getByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })
    expect(search).toHaveAttribute(
      'placeholder',
      'operator, pozwolenie, identyfikator stacji lub CID',
    )
    expect(search.getAttribute('placeholder')).not.toContain('site_ref')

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
    expect(
      within(row).getByRole('button', {
        name: `Kopiuj identyfikator stacji ${ORANGE_KEY}`,
      }),
    ).toBeInTheDocument()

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

  it('describes the nationwide catalog scope without map-viewport status', async () => {
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    await findRow(ORANGE_KEY)
    const page = screen.getByTestId('bts-page')
    expect(screen.getByTestId('bts-scope')).toHaveTextContent(
      'Zakres: cała Polska (stały obszar katalogu).',
    )
    expect(page).toHaveTextContent(
      'Katalog obejmuje całą Polskę; wyniki można filtrować i przeglądać stronicami.',
    )
    expect(page).toHaveTextContent(
      'Wyniki obejmują stacje z całej Polski i są stronicowane — użyj filtrów lub wyszukiwania, aby zawęzić listę.',
    )
    expect(page).not.toHaveTextContent(/bieżący widok mapy/i)
    expect(page).not.toHaveTextContent(/bieżący obszar mapy/i)
    expect(page).not.toHaveTextContent(/Przesuń lub oddal mapę/i)
    expect(screen.queryByTestId('bts-bbox')).not.toBeInTheDocument()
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

    expect(await screen.findByText('Tylko pozwolenie (UKE)')).toBeInTheDocument()
    expect(
      screen.getByText('Tylko obserwacja (OpenCelliD)'),
    ).toBeInTheDocument()
    expect(screen.getByText('Obserwowana')).toBeInTheDocument()
    expect(screen.getByText('Szacowana OpenCelliD')).toBeInTheDocument()
  })

  it('translates known enums and shows unknown enum values as a Polish fallback, never raw codes', async () => {
    const site = makeSite({
      status: 'MYSTERY',
      match_state: 'OTHER',
      location_precision: 'WEIRD',
    })
    server.use(btsListHandler(makeList([site])))

    renderPage()

    const row = await findRow(ORANGE_KEY)
    expect(within(row).getAllByText('Nieznana wartość')).toHaveLength(3)
    expect(within(row).queryByText('MYSTERY')).not.toBeInTheDocument()
    expect(within(row).queryByText('OTHER')).not.toBeInTheDocument()
    expect(within(row).queryByText('WEIRD')).not.toBeInTheDocument()
  })

  it('sends source filters and resets offset', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([], { total: 120 })))

    renderPage()

    await screen.findByRole('button', { name: 'Następna strona' })
    expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await selectOption(user, 'Źródło', 'Z pozwoleniem UKE')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('uke')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Źródło', 'Z obserwacją OpenCelliD')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('opencellid')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Źródło', 'Połączone')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('matched')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Źródło', 'Wymagające weryfikacji')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('source')).toBe('ambiguous')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('debounces the search and sends it as q', async () => {
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    await findRow(ORANGE_KEY)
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

  it('keeps spaces in a multi-word search while typing and commits a debounced trimmed query', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([makeSite()])))

    const first = renderPage()
    await findRow(ORANGE_KEY)

    const input = screen.getByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })
    await user.click(input)
    for (const character of 'Orange ') {
      await user.keyboard(character)
    }

    expect(input).toHaveValue('Orange ')

    // The own debounced commit of the trimmed query must not clobber the raw
    // trailing space in the controlled input.
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
      const params = new URLSearchParams(
        (screen.getByTestId('location').textContent ?? '').split('?')[1] ??
          '',
      )
      expect(params.get('q')).toBe('Orange')
    })
    expect(input).toHaveValue('Orange ')
    expect(
      listRequests.every((url) => {
        const q = url.searchParams.get('q')
        return q === null || q === q.trim()
      }),
    ).toBe(true)

    expect(input).toHaveFocus()
    for (const character of 'LTE') {
      await user.keyboard(character)
    }
    expect(input).toHaveValue('Orange LTE')

    // API/URL writes wait for the 250 ms debounce; the previous request still
    // carries the trimmed first word.
    await new Promise((resolve) => setTimeout(resolve, 100))
    expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange')

    await waitFor(() => {
      const params = listRequests.at(-1)?.searchParams
      expect(params?.get('q')).toBe('Orange LTE')
      expect(params?.get('offset')).toBe('0')
      const search = new URLSearchParams(
        (screen.getByTestId('location').textContent ?? '').split('?')[1] ??
          '',
      )
      expect(search.get('q')).toBe('Orange LTE')
    })
    expect(input).toHaveValue('Orange LTE')

    const address = screen.getByTestId('location').textContent ?? ''
    first.unmount()
    listRequests.length = 0

    renderPage(address)
    await waitFor(() => {
      expect(
        screen.getByRole('searchbox', { name: 'Szukaj stacji bazowych' }),
      ).toHaveValue('Orange LTE')
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange LTE')
    })
  })

  it('syncs the search input when the URL query changes through router navigation', async () => {
    server.use(btsListHandler(makeList([makeSite()])))
    const { router } = renderApp({ route: '/bts?q=Orange' })

    const input = await screen.findByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })
    expect(input).toHaveValue('Orange')

    await act(async () => {
      await router.navigate('/bts?q=Orange+LTE')
    })

    await waitFor(() => {
      expect(input).toHaveValue('Orange LTE')
    })
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange LTE')
    })
  })

  it('keeps a pending search draft across a sibling page change and commits it', async () => {
    server.use(btsListHandler(makeList([makeSite()], { total: 250 })))
    renderPage('/bts?q=Orange')

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })
    expect(searchbox).toHaveValue('Orange')
    await findRow(ORANGE_KEY)
    expect(screen.getByText('Strona 1 z 5')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Następna strona' }),
    ).toBeEnabled()

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'Orange LTE ' } })
      expect(searchbox).toHaveValue('Orange LTE ')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(100)
      })

      await act(async () => {
        fireEvent.click(
          screen.getByRole('button', { name: 'Następna strona' }),
        )
      })

      expect(screen.getByTestId('location').textContent).toBe(
        '/bts?q=Orange&page=2',
      )
      expect(searchbox).toHaveValue('Orange LTE ')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(200)
      })

      expect(screen.getByTestId('location').textContent).toBe(
        '/bts?q=Orange+LTE',
      )
      expect(searchbox).toHaveValue('Orange LTE ')
    } finally {
      vi.useRealTimers()
    }
  })

  it('cancels a pending search debounce when Back changes only sibling params', async () => {
    server.use(btsListHandler(makeList([makeSite()], { total: 250 })))
    const { router } = renderApp({ route: '/bts?q=Orange' })

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj stacji bazowych',
    })
    expect(searchbox).toHaveValue('Orange')
    await findRow(ORANGE_KEY)

    await act(async () => {
      await router.navigate('/bts?q=Orange&page=2')
    })
    expect(router.state.location.search).toBe('?q=Orange&page=2')

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'Orange LTE' } })
      expect(searchbox).toHaveValue('Orange LTE')

      await act(async () => {
        await router.navigate(-1)
      })

      expect(router.state.location.search).toBe('?q=Orange')
      expect(searchbox).toHaveValue('Orange')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(300)
      })

      expect(searchbox).toHaveValue('Orange')
      expect(router.state.location.search).toBe('?q=Orange')
      expect(
        listRequests.some(
          (url) => url.searchParams.get('q') === 'Orange LTE',
        ),
      ).toBe(false)
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
    } finally {
      vi.useRealTimers()
    }
  })

  it('restores filters and page from a refreshable URL and writes changes back', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([makeSite()], { total: 250 })))

    const first = renderPage(
      '/bts?q=Orange&source=uke&operator=orange&network=LTE&status=ACTIVE&page=3',
    )

    await findRow(ORANGE_KEY)
    await waitFor(() => {
      const params = listRequests.at(-1)?.searchParams
      expect(params?.get('q')).toBe('Orange')
      expect(params?.get('source')).toBe('uke')
      expect(params?.get('operator')).toBe('orange')
      expect(params?.get('network_type')).toBe('LTE')
      expect(params?.get('status')).toBe('ACTIVE')
      expect(params?.get('offset')).toBe('100')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj stacji bazowych' }),
    ).toHaveValue('Orange')
    expect(screen.getByRole('combobox', { name: 'Źródło' })).toHaveTextContent(
      'Z pozwoleniem UKE',
    )
    expect(screen.getByRole('combobox', { name: 'Operator' })).toHaveTextContent(
      'Orange',
    )
    expect(
      screen.getByRole('combobox', { name: 'Technologia' }),
    ).toHaveTextContent('LTE')
    expect(screen.getByRole('combobox', { name: 'Status' })).toHaveTextContent(
      'Aktywna',
    )
    expect(screen.getByText('Strona 3 z 5')).toBeInTheDocument()

    const address = screen.getByTestId('location').textContent ?? ''
    first.unmount()
    listRequests.length = 0

    renderPage(address)
    await findRow(ORANGE_KEY)
    await waitFor(() => {
      const params = listRequests.at(-1)?.searchParams
      expect(params?.get('q')).toBe('Orange')
      expect(params?.get('source')).toBe('uke')
      expect(params?.get('operator')).toBe('orange')
      expect(params?.get('network_type')).toBe('LTE')
      expect(params?.get('status')).toBe('ACTIVE')
      expect(params?.get('offset')).toBe('100')
    })

    // Changing a filter resets page to 1 and updates the URL.
    await selectOption(user, 'Operator', 'Plus')
    await waitFor(() => {
      const search = screen.getByTestId('location').textContent ?? ''
      const params = new URLSearchParams(search.split('?')[1] ?? '')
      expect(params.get('operator')).toBe('plus')
      expect(params.has('page')).toBe(false)
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('canonicalizes invalid URL parameters and omits defaults', async () => {
    server.use(btsListHandler(makeList([makeSite()], { total: 0 })))

    renderPage('/bts?source=bogus&page=0&operator=all&site=')

    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe('/bts')
    })
    const params = listRequests.at(-1)?.searchParams
    expect(params?.get('source')).toBeNull()
    expect(params?.get('operator')).toBeNull()
    expect(params?.get('offset')).toBe('0')
  })

  it('opens the detail drawer with UKE permits and OpenCelliD cells', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage()

    const row = await findRow(ORANGE_KEY)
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

  it('opens the watchdog dialog from BTS detail and creates a BTS watchdog', async () => {
    const user = userEvent.setup()
    const webhook =
      'https://discord.com/api/webhooks/123456789012345678/token'
    let posted: Record<string, unknown> | null = null
    const site = makeSite()
    vi.mocked(toast.success).mockClear()

    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
      http.post('/api/v1/watchdogs', async ({ request }) => {
        posted = (await request.json()) as Record<string, unknown>
        return HttpResponse.json(
          { id: 'watchdog-new', name: 'Obserwuj BTS' },
          { status: 201 },
        )
      }),
    )

    renderPage()
    const row = await findRow(ORANGE_KEY)
    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))
    const drawer = await screen.findByTestId('bts-detail-drawer')
    await within(drawer).findByRole('heading', { name: 'Pozwolenia UKE' })
    await user.click(
      within(drawer).getByRole('button', { name: 'Obserwuj BTS' }),
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(within(dialog).getByTestId('watchdog-bts-target')).toHaveTextContent(
      'Orange · uke:1111111111111111',
    )
    for (const label of [
      'Nowy BTS',
      'Zmiana BTS',
      'Zmiana dopasowania BTS',
      'BTS wygasł',
    ]) {
      expect(
        within(dialog).getByRole('checkbox', { name: label }),
      ).toBeChecked()
    }
    expect(
      within(dialog).getByRole('checkbox', { name: 'Nowa stacja' }),
    ).not.toBeChecked()
    expect(
      within(dialog).getByRole('checkbox', { name: 'Nowy przemiennik' }),
    ).not.toBeChecked()

    await user.type(within(dialog).getByLabelText('Nazwa'), 'Obserwuj BTS')
    await user.type(within(dialog).getByLabelText('Adres docelowy'), webhook)
    await user.click(
      within(dialog).getByRole('button', { name: 'Utwórz watchdoga' }),
    )

    await waitFor(() => {
      expect(posted).toEqual({
        name: 'Obserwuj BTS',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: webhook,
        center: null,
        radius_meters: null,
        teryt_code: null,
        station_id: null,
        bts_site_key: ORANGE_KEY,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [
          'BTS_NEW',
          'BTS_CHANGED',
          'BTS_MATCH_CHANGED',
          'BTS_EXPIRED',
        ],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
      })
    })
    expect(toast.success).toHaveBeenCalledWith(
      'Utworzono watchdog',
      expect.objectContaining({
        action: expect.objectContaining({
          label: 'Przejdź do watchdogów',
        }),
      }),
    )
    await waitFor(() => {
      expect(
        screen.queryByRole('dialog', { name: 'Nowy watchdog' }),
      ).not.toBeInTheDocument()
    })
  })

  it('opens a deep-linked site even when list filters do not include it', async () => {
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage(
      `/bts?source=opencellid&operator=play&site=${encodeURIComponent(ORANGE_KEY)}`,
    )

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'Pozwolenia UKE' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      const params = listRequests.at(-1)?.searchParams
      expect(params?.get('source')).toBe('opencellid')
      expect(params?.get('operator')).toBe('play')
    })
    expect(detailRequests).toContain(ORANGE_KEY)
  })

  it('writes and removes the site query parameter when the drawer opens and closes', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage('/bts?source=uke&page=2')

    const row = await findRow(ORANGE_KEY)
    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const drawer = await screen.findByTestId('bts-detail-drawer')
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        `/bts?source=uke&page=2&site=${encodeURIComponent(ORANGE_KEY)}`,
      )
    })
    expect(
      within(drawer).getByRole('button', { name: 'Zamknij' }),
    ).toBeInTheDocument()
    expect(
      within(drawer).queryByRole('button', { name: /close/i }),
    ).not.toBeInTheDocument()

    await user.click(within(drawer).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.getByTestId('location').textContent).toBe(
        '/bts?source=uke&page=2',
      )
    })
    expect(screen.queryByTestId('bts-detail-drawer')).not.toBeInTheDocument()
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
    expect(truncated).toHaveTextContent(
      'komórek — lista komórek została ograniczona',
    )
  })

  it('distinguishes no results, no data yet, and a disabled catalog with user-friendly copy', async () => {
    server.use(btsListHandler(makeList([], { total: 0 })))
    const first = renderPage()
    const empty = await screen.findByTestId('bts-empty-no-results')
    expect(empty).toHaveTextContent('Brak stacji bazowych w katalogu.')
    expect(empty).toHaveTextContent(
      'Katalog obejmuje stacje bazowe z całej Polski — obecnie nie znaleziono żadnych pozycji.',
    )
    expect(empty).not.toHaveTextContent(/mapę|obszar mapy/i)
    first.unmount()

    server.use(btsListHandler(makeList([], { total: 0 })))
    const filtered = renderPage('/bts?source=uke')
    const filteredEmpty = await screen.findByTestId('bts-empty-no-results')
    expect(filteredEmpty).toHaveTextContent(
      'Brak wyników spełniających wybrane filtry.',
    )
    expect(filteredEmpty).toHaveTextContent(
      'Zmień filtry lub wyczyść wyszukiwanie, aby zobaczyć więcej stacji.',
    )
    expect(filteredEmpty).not.toHaveTextContent(/mapę|obszar mapy/i)
    filtered.unmount()

    server.use(
      btsListHandler(makeList([], { total: 0, refreshed_at: null })),
    )
    const second = renderPage()
    const noData = await screen.findByTestId('bts-empty-no-matcher')
    expect(noData).toHaveTextContent('Dane katalogowe nie są jeszcze dostępne')
    expect(noData).not.toHaveTextContent(/matcher|BTS_MATCH/i)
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
    const disabled = await screen.findByTestId('bts-empty-disabled')
    expect(disabled).toHaveTextContent('Katalog BTS jest wyłączony')
    expect(disabled).not.toHaveTextContent(/matcher|BTS_MATCH/i)
  })

  it('opens the map with the BTS deep link and explicit default-plus-BTS layers', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([makeSite()])))

    renderPage()

    const row = await findRow(ORANGE_KEY)
    await user.click(within(row).getByRole('button', { name: 'Pokaż na mapie' }))

    expect(await screen.findByTestId('map-page')).toBeInTheDocument()
    const location = screen.getByTestId('location').textContent ?? ''
    const params = new URLSearchParams(location.split('?')[1] ?? '')
    expect(params.get('bts')).toBe(ORANGE_KEY)
    expect(params.has('as_of')).toBe(false)
    expect(params.get('layers')).toBe(defaultMapLayersWith('bts').join(','))
    expect(listRequests.every((url) => !url.searchParams.has('as_of'))).toBe(
      true,
    )
  })

  it('opens the real map with the BTS layer, deep link and popover', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    const { router } = renderApp({ route: '/bts' })

    const row = await findRow(ORANGE_KEY)
    await user.click(within(row).getByRole('button', { name: 'Pokaż na mapie' }))

    expect(await screen.findByTestId('map-view')).toBeInTheDocument()
    await waitFor(() => {
      expect(mapViewProps.current).toMatchObject({
        filters: expect.objectContaining({
          showBtsSites: true,
          showStations: true,
          showLinks: true,
        }),
      })
    })
    expect(await screen.findByTestId('bts-map-popover')).toBeInTheDocument()
    const params = new URLSearchParams(router?.state.location.search ?? '')
    expect(params.get('bts')).toBe(ORANGE_KEY)
    expect(params.get('layers')).toBe(defaultMapLayersWith('bts').join(','))
    expect(params.has('as_of')).toBe(false)
  })

  it('disables the map action for a site without coordinates and shows the reason accessibly', async () => {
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

    const row = await findRow(CELL_KEY)
    const mapButton = within(row).getByRole('button', {
      name: 'Pokaż na mapie',
    })
    expect(mapButton).toBeDisabled()
    expect(within(row).getByText('Nieznana')).toBeInTheDocument()

    const describedBy = mapButton.getAttribute('aria-describedby')
    expect(describedBy).toBeTruthy()
    const reason = document.getElementById(describedBy as string)
    expect(reason).not.toBeNull()
    expect(reason).toHaveTextContent(
      'Brak współrzędnych — stacja dostępna tylko w szczegółach.',
    )
    expect(within(row).getByText(/Brak współrzędnych/)).toBeVisible()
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

    await screen.findByRole('button', { name: 'Następna strona' })
    expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')

    await user.click(screen.getByRole('button', { name: 'Następna strona' }))
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await selectOption(user, 'Operator', 'Orange')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('operator')).toBe('orange')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Technologia', 'LTE')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('network_type')).toBe('LTE')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Status', 'Aktywna')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('status')).toBe('ACTIVE')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('resets every active filter and page with Wyczyść filtry', async () => {
    const user = userEvent.setup()
    server.use(btsListHandler(makeList([makeSite()], { total: 250 })))

    renderPage('/bts?page=2&operator=orange')

    await findRow(ORANGE_KEY)
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('operator')).toBe('orange')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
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
    expect(screen.getByTestId('location').textContent).toBe('/bts')
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj stacji bazowych' }),
    ).toHaveValue('')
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

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(alert).not.toHaveTextContent('boom')

    server.use(btsListHandler(makeList([makeSite()])))

    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))

    await findRow(ORANGE_KEY)
  })

  it('hides the empty state and pagination when a refresh fails', async () => {
    const user = userEvent.setup()
    let shouldFail = false
    server.use(
      http.get('/api/v1/bts', ({ request }) => {
        listRequests.push(new URL(request.url))
        if (shouldFail) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeList([makeSite()], { total: 120 }))
      }),
    )

    renderPage()
    await findRow(ORANGE_KEY)
    expect(
      screen.getByRole('navigation', { name: 'Paginacja' }),
    ).toBeInTheDocument()

    shouldFail = true
    await selectOption(user, 'Operator', 'Orange')

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Wystąpił błąd serwera. Spróbuj ponownie później.',
    )
    expect(screen.queryByTestId('bts-empty-no-results')).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('bts-table')).not.toBeInTheDocument()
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
    await screen.findAllByRole('button', { name: 'Szczegóły' })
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
      within(drawer).getByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    expect(within(drawer).queryByText('Orange')).not.toBeInTheDocument()
    expect(
      within(drawer).queryByText('PERMIT-ORANGE-LTE'),
    ).not.toBeInTheDocument()
  })

  it('renders the list and both detail tables as cards on narrow screens with no clipped width', async () => {
    installMobileMatchMedia()
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    try {
      renderPage()

      const row = await findRow(ORANGE_KEY)
      expect(row.tagName).toBe('LI')
      const listTable = row.closest('[data-slot="data-table"]')
      expect(listTable).toHaveAttribute('data-mode', 'cards')
      expect(within(row).getByText('Technologie:')).toBeInTheDocument()
      expect(within(row).getByText('Lokalizacja')).toBeInTheDocument()
      expect(within(row).getByText('Ostatnio widziana')).toBeInTheDocument()

      await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))
      const drawer = await screen.findByTestId('bts-detail-drawer')
      expect(drawer).toHaveAttribute('data-size', 'xl')
      expect(drawer.className).toContain('w-full')
      expect(drawer.className).not.toContain('max-w-5xl')

      await within(drawer).findByRole('heading', { name: 'Pozwolenia UKE' })
      const detailTables = drawer.querySelectorAll('[data-slot="data-table"]')
      expect(detailTables).toHaveLength(2)
      detailTables.forEach((table) => {
        expect(table).toHaveAttribute('data-mode', 'cards')
      })
      expect(within(drawer).getByTestId('bts-uke-table')).toBeInTheDocument()
      expect(within(drawer).getByTestId('bts-cells-table')).toBeInTheDocument()
      expect(within(drawer).getByText('PERMIT-ORANGE-LTE')).toBeInTheDocument()
      expect(within(drawer).getByText('BTS-LTE-ORANGE-3')).toBeInTheDocument()
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('links the detail drawer to the printable BTS report and offers no file export', async () => {
    const user = userEvent.setup()
    const site = makeSite()
    server.use(
      btsListHandler(makeList([site])),
      btsDetailHandler(makeDetail(site)),
    )

    renderPage()

    const row = await findRow(ORANGE_KEY)
    await user.click(within(row).getByRole('button', { name: 'Szczegóły' }))

    const drawer = await screen.findByTestId('bts-detail-drawer')
    expect(
      await within(drawer).findByRole('link', {
        name: 'Raport BTS do druku',
      }),
    ).toHaveAttribute(
      'href',
      `/bts/${encodeURIComponent(ORANGE_KEY)}/print`,
    )
    expect(
      within(drawer).queryByRole('button', { name: /Eksportuj/i }),
    ).not.toBeInTheDocument()
  })

  it('copies the raw site key from the secondary copy control', async () => {
    const user = userEvent.setup()
    const original = Object.getOwnPropertyDescriptor(navigator, 'clipboard')
    const writeText = vi.fn().mockResolvedValue(undefined)
    Object.defineProperty(navigator, 'clipboard', {
      configurable: true,
      value: { writeText },
    })
    server.use(btsListHandler(makeList([makeSite()])))

    try {
      renderPage()

      const row = await findRow(ORANGE_KEY)
      await user.click(
        within(row).getByRole('button', {
          name: `Kopiuj identyfikator stacji ${ORANGE_KEY}`,
        }),
      )

      expect(writeText).toHaveBeenCalledWith(ORANGE_KEY)
      expect(within(row).getByRole('status')).toHaveTextContent(
        'Skopiowano identyfikator stacji',
      )
    } finally {
      if (original) {
        Object.defineProperty(navigator, 'clipboard', original)
      } else {
        Reflect.deleteProperty(navigator, 'clipboard')
      }
    }
  })
})
