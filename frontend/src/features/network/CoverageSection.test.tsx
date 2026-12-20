import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { NetworkCoverageUnitSummary } from '@/types/api'

import { CoverageSection } from './CoverageSection'
import {
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  COVERAGE_GATED_NOTE,
  COVERAGE_PENDING_NOTE,
} from './network'
import {
  makeCoverageAnalytics,
  makeCoveragePack,
  makeCoveragePacks,
  makeCoverageUnit,
  makePage,
} from './testFixtures'

const requests = {
  coverage: [] as URL[],
  packs: [] as URL[],
  analytics: [] as URL[],
}

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="coverage-location">{location.search}</output>
}

function coverageUnitFixtures(): NetworkCoverageUnitSummary[] {
  return [
    makeCoverageUnit(),
    makeCoverageUnit({
      unit_id: 102,
      unit_code: 'FR-LAU-2',
      unit_name: 'Testbourg Beta',
      value: 60,
      has_geometry: false,
    }),
    makeCoverageUnit({
      unit_id: 401,
      unit_code: 'PT-LAU-1',
      unit_name: 'Testópolis',
      country_code: 'PT',
      technology: 'FIXED',
      metric: 'MAX_DOWNLOAD_MBPS',
      value: 940.5,
      unit: 'Mbps',
      source_key: 'ANACOM_COVERAGE',
    }),
  ]
}

function coverageHandlers(
  units = coverageUnitFixtures(),
  packs = makeCoveragePacks(),
  analytics = makeCoverageAnalytics(),
) {
  return [
    http.get('/api/infra/v1/network/coverage', ({ request }) => {
      const url = new URL(request.url)
      requests.coverage.push(url)
      const country = url.searchParams.get('country')
      const technology = url.searchParams.get('technology')
      const metric = url.searchParams.get('metric')
      const level = url.searchParams.get('level')
      const period = url.searchParams.get('period_date')
      const filtered = units.filter((unit) => {
        if (country && unit.country_code !== country) return false
        if (technology && unit.technology !== technology) return false
        if (metric && unit.metric !== metric) return false
        if (level && unit.level !== level) return false
        if (period && unit.period_date !== period) return false
        return true
      })
      return HttpResponse.json(makePage(filtered, filtered.length))
    }),
    http.get('/api/infra/v1/network/coverage/packs', ({ request }) => {
      requests.packs.push(new URL(request.url))
      return HttpResponse.json(packs)
    }),
    http.get('/api/v1/analytics/network/coverage', ({ request }) => {
      requests.analytics.push(new URL(request.url))
      return HttpResponse.json(analytics)
    }),
  ]
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  comboboxName: string,
  optionName: string,
) {
  await user.click(screen.getByRole('combobox', { name: comboboxName }))
  await user.click(await screen.findByRole('option', { name: optionName }))
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  requests.coverage.length = 0
  requests.packs.length = 0
  requests.analytics.length = 0
  server.use(...coverageHandlers())
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('CoverageSection', () => {
  it('renders notes, packs, KPIs, tables and safe links without raw values or address data', async () => {
    const rawUnit = {
      ...makeCoverageUnit(),
      address: 'ul. Testowa 1',
      postcode: '00-001',
      lat: 52.2297,
      lon: 21.0122,
      geom: 'POINT(0 0)',
      raw: { email: 'raw@example.test' },
      email: 'raw@example.test',
    } as unknown as NetworkCoverageUnitSummary
    const units = [
      rawUnit,
      makeCoverageUnit({
        unit_id: 102,
        unit_code: 'FR-LAU-2',
        unit_name: 'Testbourg Beta',
        value: 60,
        has_geometry: false,
      }),
      makeCoverageUnit({
        unit_id: 401,
        unit_code: 'PT-LAU-1',
        unit_name: 'Testópolis',
        country_code: 'PT',
        technology: 'FIXED',
        metric: 'MAX_DOWNLOAD_MBPS',
        value: 940.5,
        unit: 'Mbps',
        source_key: 'ANACOM_COVERAGE',
      }),
    ]
    server.use(...coverageHandlers(units))

    renderWithProviders(
      <>
        <CoverageSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=coverage' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 3, name: 'Pakiety źródeł' }),
    ).toBeInTheDocument()
    for (const heading of [
      'Pakiety źródeł',
      'Kraje',
      'Technologie',
      'Jednostki',
      'Źródła',
    ]) {
      expect(
        screen.getByRole('heading', { level: 3, name: heading }),
      ).toBeInTheDocument()
    }
    expect(
      screen.getByTestId('network-coverage-aggregate-note'),
    ).toHaveTextContent(COVERAGE_AGGREGATE_NOTE)
    expect(
      screen.getByTestId('network-coverage-pending-note'),
    ).toHaveTextContent(COVERAGE_PENDING_NOTE)
    expect(
      screen.getByTestId('network-coverage-attribution'),
    ).toHaveTextContent(COVERAGE_ATTRIBUTION)

    expect(
      screen.getByTestId('network-coverage-kpi-packs'),
    ).toHaveTextContent('4')
    expect(
      screen.getByTestId('network-coverage-kpi-countries'),
    ).toHaveTextContent('4')
    expect(
      screen.getByTestId('network-coverage-kpi-units'),
    ).toHaveTextContent('10')
    expect(
      screen.getByTestId('network-coverage-kpi-sources'),
    ).toHaveTextContent('4')

    const packCards = await screen.findAllByTestId('network-coverage-pack-card')
    expect(packCards).toHaveLength(4)
    const packsByKey = new Map(
      packCards.map((card) => [card.getAttribute('data-source-key'), card]),
    )
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent('FR')
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent(
      'Licence Ouverte / Open Licence (Etalab)',
    )
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent(
      'ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)',
    )
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent('arcep-2026-q3')
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent('30.09.2026')
    expect(packsByKey.get('ARCEP_COVERAGE')).toHaveTextContent('Dane dostępne')
    const ofcomCard = packsByKey.get('OFCOM_CONNECTED_NATIONS')
    expect(ofcomCard).toHaveTextContent('GB')
    expect(ofcomCard).not.toHaveTextContent(/\bUK\b/)
    expect(ofcomCard).toHaveTextContent('Open Government Licence v3.0')
    expect(ofcomCard).toHaveTextContent('ofcom-2026-q3')
    const rtrCard = packsByKey.get('RTR_BROADBAND_ATLAS')
    expect(rtrCard).toHaveTextContent('AT')
    expect(rtrCard).toHaveTextContent('CC BY 3.0 AT')
    expect(rtrCard).toHaveTextContent(
      'Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)',
    )
    const anacomCard = packsByKey.get('ANACOM_COVERAGE')
    expect(anacomCard).toHaveTextContent('PT')
    expect(anacomCard).toHaveTextContent('CC BY 4.0')
    expect(anacomCard).toHaveTextContent(
      'ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)',
    )

    const expectedLinks: Array<[string, string]> = [
      ['Warunki użycia: ARCEP', 'https://www.data.gouv.fr/datasets/mon-reseau-mobile'],
      [
        'Warunki użycia: Ofcom Connected Nations',
        'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
      ],
      ['Warunki użycia: RTR Breitbandatlas', 'https://www.data.gv.at/breitbandatlas'],
      [
        'Warunki użycia: ANACOM',
        'https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas',
      ],
    ]
    for (const [name, href] of expectedLinks) {
      const link = screen.getByRole('link', { name })
      expect(link).toHaveAttribute('href', href)
      expect(link).toHaveAttribute('target', '_blank')
      expect(link).toHaveAttribute('rel', 'noopener noreferrer')
    }

    const unitRows = await screen.findAllByTestId('network-coverage-unit-row')
    expect(unitRows).toHaveLength(3)
    const alphaRow = unitRows.find((row) =>
      row.textContent?.includes('Testbourg Alpha'),
    )
    expect(alphaRow).toBeDefined()
    expect(alphaRow).toHaveTextContent('FR-LAU-1')
    expect(alphaRow).toHaveTextContent('FR')
    expect(alphaRow).toHaveTextContent('Gmina / LAU')
    expect(alphaRow).toHaveTextContent('Światłowód FTTH')
    expect(alphaRow).toHaveTextContent('Zasięg pokrycia')
    expect(alphaRow).toHaveTextContent('80%')
    expect(alphaRow).toHaveTextContent('30.09.2026')
    expect(alphaRow).toHaveTextContent('Lokalizacje')
    expect(alphaRow).toHaveTextContent('Geometria dostępna')
    expect(alphaRow).toHaveTextContent('ARCEP')

    const betaRow = unitRows.find((row) =>
      row.textContent?.includes('Testbourg Beta'),
    )
    expect(betaRow).toHaveTextContent('60%')
    expect(betaRow).toHaveTextContent('Brak geometrii')

    const ptRow = unitRows.find((row) =>
      row.textContent?.includes('Testópolis'),
    )
    expect(ptRow).toHaveTextContent('940,5 Mbps')
    expect(ptRow).toHaveTextContent('Stacjonarna')
    expect(ptRow).toHaveTextContent('Maksymalna przepustowość pobierania')
    expect(ptRow).toHaveTextContent('ANACOM')

    await waitFor(() =>
      expect(screen.getAllByTestId('network-coverage-country-row')).toHaveLength(
        4,
      ),
    )
    expect(screen.getAllByTestId('network-coverage-technology-row')).toHaveLength(
      8,
    )
    expect(screen.getAllByTestId('network-coverage-source-row')).toHaveLength(4)
    expect(screen.getByText('Wielka Brytania')).toBeInTheDocument()
    const countryRows = screen.getAllByTestId('network-coverage-country-row')
    expect(
      countryRows.find((row) => row.getAttribute('data-country-code') === 'AT'),
    ).toHaveTextContent('Austria')

    for (const forbidden of [
      'COVERAGE_PCT',
      'MAX_DOWNLOAD_MBPS',
      'MUNICIPALITY',
      'PREMISES',
      'OUTDOOR',
      'ul. Testowa 1',
      '00-001',
      'POINT(0 0)',
      'raw@example.test',
    ]) {
      expect(screen.queryByText(forbidden)).not.toBeInTheDocument()
    }
    expect(document.body).not.toHaveTextContent('Średnia')
    expect(document.body).not.toHaveTextContent('average')
  })

  it('wires country, technology, metric, level and period filters to URL and API', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <CoverageSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=coverage' },
    )
    await screen.findAllByTestId('network-coverage-unit-row')
    expect(
      await screen.findByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).toBeInTheDocument()

    const country = screen.getByLabelText('Kraj (ISO2)')
    await user.type(country, 'fr')
    await waitFor(() => {
      expect(new URLSearchParams(screen.getByTestId('coverage-location').textContent ?? '').get('country')).toBe('FR')
      expect(requests.coverage.at(-1)?.searchParams.get('country')).toBe('FR')
      expect(requests.analytics.at(-1)?.searchParams.get('country')).toBe('FR')
    })

    await selectOption(
      user,
      'Filtr technologii pokrycia',
      'Światłowód FTTH',
    )
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('coverage-location').textContent ?? '',
      )
      expect(params.get('coverage_tech')).toBe('FTTH')
      expect(requests.coverage.at(-1)?.searchParams.get('technology')).toBe(
        'FTTH',
      )
      expect(requests.analytics.at(-1)?.searchParams.get('technology')).toBe(
        'FTTH',
      )
    })

    await selectOption(user, 'Filtr metryki pokrycia', 'Zasięg pokrycia')
    await waitFor(() => {
      expect(
        new URLSearchParams(
          screen.getByTestId('coverage-location').textContent ?? '',
        ).get('coverage_metric'),
      ).toBe('COVERAGE_PCT')
      expect(requests.coverage.at(-1)?.searchParams.get('metric')).toBe(
        'COVERAGE_PCT',
      )
    })

    await selectOption(user, 'Filtr poziomu pokrycia', 'Gmina / LAU')
    await waitFor(() => {
      expect(
        new URLSearchParams(
          screen.getByTestId('coverage-location').textContent ?? '',
        ).get('coverage_level'),
      ).toBe('LAU')
      expect(requests.coverage.at(-1)?.searchParams.get('level')).toBe('LAU')
    })

    fireEvent.change(screen.getByLabelText('Okres (data)'), {
      target: { value: '2026-09-30' },
    })
    await waitFor(() => {
      expect(
        new URLSearchParams(
          screen.getByTestId('coverage-location').textContent ?? '',
        ).get('coverage_period'),
      ).toBe('2026-09-30')
      expect(requests.coverage.at(-1)?.searchParams.get('period_date')).toBe(
        '2026-09-30',
      )
      expect(requests.coverage.at(-1)?.searchParams.get('limit')).toBe('50')
      expect(requests.coverage.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(screen.getAllByTestId('network-coverage-unit-row')).toHaveLength(2)
    expect(screen.queryByText('Testópolis')).not.toBeInTheDocument()

    const clear = screen.getByRole('button', { name: 'Wyczyść filtry' })
    await user.click(clear)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('coverage-location').textContent ?? '',
      )
      expect(params.get('tab')).toBe('coverage')
      expect(params.get('country')).toBeNull()
      expect(params.get('coverage_tech')).toBeNull()
      expect(params.get('coverage_metric')).toBeNull()
      expect(params.get('coverage_level')).toBeNull()
      expect(params.get('coverage_period')).toBeNull()
      const last = requests.coverage.at(-1)
      expect(last?.searchParams.get('country')).toBeNull()
      expect(last?.searchParams.get('technology')).toBeNull()
      expect(last?.searchParams.get('metric')).toBeNull()
      expect(last?.searchParams.get('level')).toBeNull()
      expect(last?.searchParams.get('period_date')).toBeNull()
    })
    expect(screen.getAllByTestId('network-coverage-unit-row')).toHaveLength(3)
    expect(screen.getByLabelText('Kraj (ISO2)')).toHaveValue('')
    expect(screen.getByLabelText('Okres (data)')).toHaveValue('')
  })

  it('renders null pack metadata with fallbacks and omits unsafe terms links', async () => {
    const packs = [
      makeCoveragePack({
        source_key: 'ARCEP_COVERAGE',
        license: null,
        attribution: null,
        terms_url: 'javascript:alert(1)',
        dataset_version: null,
        latest_period: null,
        unit_count: 0,
        data_available: false,
      }),
    ]
    server.use(
      ...coverageHandlers(
        [],
        packs,
        makeCoverageAnalytics({ packs }),
      ),
    )
    renderWithProviders(<CoverageSection />, {
      route: '/network?tab=coverage',
    })

    const card = await screen.findByTestId('network-coverage-pack-card')
    expect(card).toHaveAttribute('data-source-key', 'ARCEP_COVERAGE')
    expect(card).toHaveTextContent('Brak danych')
    expect(within(card).getAllByText('Brak danych').length).toBeGreaterThanOrEqual(
      4,
    )
    expect(screen.queryByRole('link', { name: 'Warunki użycia: ARCEP' })).not.toBeInTheDocument()
    expect(document.querySelector('a[href^="javascript:"]')).toBeNull()
    expect(
      screen.getByText('Brak danych pokrycia dla wybranych filtrów.'),
    ).toBeInTheDocument()
  })

  it('shows loading, gated empty and error/retry states in Polish', async () => {
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    const gated = makeCoverageAnalytics({
      gated: true,
      available: false,
      packs: [],
      by_country: [],
      by_technology: [],
      by_source: [],
    })
    server.use(
      http.get('/api/infra/v1/network/coverage/packs', async ({ request }) => {
        requests.packs.push(new URL(request.url))
        await pending
        return HttpResponse.json([])
      }),
      http.get('/api/v1/analytics/network/coverage', ({ request }) => {
        requests.analytics.push(new URL(request.url))
        return HttpResponse.json(gated)
      }),
    )
    const { unmount } = renderWithProviders(<CoverageSection />, {
      route: '/network?tab=coverage',
    })
    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    release?.()
    expect(
      await screen.findByText('Brak dostępnych pakietów pokrycia'),
    ).toBeInTheDocument()
    expect(screen.getByText(COVERAGE_GATED_NOTE)).toBeInTheDocument()
    expect(
      screen.queryByTestId('network-coverage-kpi-packs'),
    ).not.toBeInTheDocument()
    unmount()

    const user = userEvent.setup()
    let packCalls = 0
    server.use(
      http.get('/api/infra/v1/network/coverage/packs', ({ request }) => {
        requests.packs.push(new URL(request.url))
        packCalls += 1
        if (packCalls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw coverage failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeCoveragePacks())
      }),
      http.get('/api/v1/analytics/network/coverage', ({ request }) => {
        requests.analytics.push(new URL(request.url))
        return HttpResponse.json(makeCoverageAnalytics())
      }),
    )
    renderWithProviders(<CoverageSection />, {
      route: '/network?tab=coverage',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent('Wystąpił błąd serwera')
    expect(alert).not.toHaveTextContent('raw coverage failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('network-coverage-kpi-packs'),
    ).toHaveTextContent('4')
  })

  it('renders mobile cards and a filtered empty state without leaking raw fields', async () => {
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
    server.use(
      ...coverageHandlers(
        [],
        makeCoveragePacks(),
        makeCoverageAnalytics({
          by_country: [],
          by_technology: [],
          by_source: [
            {
              source_key: 'ANACOM_COVERAGE',
              units: 0,
              stats: 0,
              latest_period: null,
              data_available: false,
            },
            {
              source_key: 'ARCEP_COVERAGE',
              units: 0,
              stats: 0,
              latest_period: null,
              data_available: false,
            },
            {
              source_key: 'OFCOM_CONNECTED_NATIONS',
              units: 0,
              stats: 0,
              latest_period: null,
              data_available: false,
            },
            {
              source_key: 'RTR_BROADBAND_ATLAS',
              units: 0,
              stats: 0,
              latest_period: null,
              data_available: false,
            },
          ],
        }),
      ),
    )
    renderWithProviders(<CoverageSection />, {
      route: '/network?tab=coverage&country=ZZ',
    })
    expect(
      await screen.findByText('Brak danych pokrycia dla wybranych filtrów.'),
    ).toBeInTheDocument()
    expect(document.querySelector('[data-slot="data-table-cards"]')).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    expect(screen.getByTestId('network-coverage-kpi-countries')).toHaveTextContent(
      '0',
    )
    expect(screen.queryByText('raw@example.test')).not.toBeInTheDocument()
  })
})
