import {
  act,
  fireEvent,
  screen,
  waitFor,
  within,
} from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import {
  afterEach,
  beforeAll,
  beforeEach,
  describe,
  expect,
  it,
  vi,
} from 'vitest'

import { server } from '@/test/msw'
import { renderApp, renderWithProviders } from '@/test/render'
import type {
  AirQualityStation,
  AirQualitySummary,
  EnvironmentSource,
} from '@/types/api'

import { AirQualityList } from './AirQualityList'

const listRequests: URL[] = []
const summaryRequests: URL[] = []

beforeAll(() => {
  // Radix Select uses pointer-capture and scroll APIs that jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  listRequests.length = 0
  summaryRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

function makeSource(overrides: Partial<EnvironmentSource> = {}): EnvironmentSource {
  return {
    key: 'GIOS',
    name: 'GIOŚ - EKOINFONET',
    license: 'CC BY 4.0',
    attribution: 'Źródło danych: GIOŚ - EKOINFONET',
    terms_url: 'https://powietrze.gios.gov.pl/pjp/content/terms_of_service',
    data_freshness: 'LIVE',
    enabled: true,
    license_status: 'approved',
    refresh_interval_secs: 3600,
    stale_after_secs: 10800,
    last_success_at: '2026-12-04T09:20:00Z',
    last_attempt_at: '2026-12-04T09:20:00Z',
    last_error: null,
    stale: false,
    ...overrides,
  }
}

function makeSummary(
  overrides: Partial<AirQualitySummary> = {},
): AirQualitySummary {
  return {
    source_key: 'GIOS',
    generated_at: '2026-12-04T09:30:00Z',
    station_count: 288,
    station_with_aqi_count: 280,
    worst_aqi: 3,
    worst_category: 'Dostateczny',
    mean_aqi: 1.42,
    as_of: '2026-12-04T09:20:00Z',
    stale: false,
    source: makeSource(),
    ...overrides,
  }
}

function makeStation(
  overrides: Partial<AirQualityStation> = {},
): AirQualityStation {
  return {
    id: '11111111-1111-4111-8111-111111111111',
    source_key: 'GIOS',
    external_id: '52',
    name: 'Warszawa Krucza',
    city: 'Warszawa',
    voivodeship: 'mazowieckie',
    lat: 52.2297,
    lon: 21.0067,
    location_precision: 'EXACT',
    license: 'CC BY 4.0',
    attribution: 'Źródło danych: GIOŚ - EKOINFONET',
    aqi: 3,
    category: 'Dostateczny',
    observed_at: '2026-12-04T09:20:00Z',
    stale: false,
    ...overrides,
  }
}

function page<T>(items: T[]) {
  return { items, total: items.length, limit: 50, offset: 0 }
}

function summaryHandler(getSummary: () => AirQualitySummary = makeSummary) {
  return http.get(
    '/api/v1/environment/air-quality/summary',
    ({ request }) => {
      summaryRequests.push(new URL(request.url))
      return HttpResponse.json(getSummary())
    },
  )
}

function stationsHandler(
  getItems: () => AirQualityStation[] = () => [],
  total?: number,
) {
  return http.get(
    '/api/v1/environment/air-quality/stations',
    ({ request }) => {
      listRequests.push(new URL(request.url))
      const items = getItems()
      return HttpResponse.json({
        ...page(items),
        total: total ?? items.length,
      })
    },
  )
}

function renderList() {
  return renderWithProviders(<AirQualityList />, { route: '/open-data' })
}

function renderSection(route = '/open-data/air-quality') {
  return renderApp({ route })
}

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

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string | RegExp,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('AirQualityList', () => {
  it('renders stations, AQI category, source time and exact attribution', async () => {
    server.use(
      summaryHandler(),
      stationsHandler(() => [
        makeStation(),
        makeStation({
          id: '22222222-2222-4222-8222-222222222222',
          external_id: '53',
          name: 'Gdańsk Wrzeszcz',
          city: 'Gdańsk',
          aqi: null,
          category: null,
          observed_at: null,
          stale: true,
        }),
      ]),
    )

    renderList()

    const rows = await screen.findAllByTestId('air-quality-row')
    expect(rows).toHaveLength(2)

    const [warsaw, gdansk] = rows
    expect(within(warsaw).getByText('Warszawa Krucza')).toBeInTheDocument()
    expect(within(warsaw).getByText('Warszawa')).toBeInTheDocument()
    expect(within(warsaw).getByText(/Dostateczny/)).toBeInTheDocument()
    expect(within(warsaw).getByText('04.12.2026 09:20 UTC')).toBeInTheDocument()
    expect(within(warsaw).getByText('Aktualne')).toBeInTheDocument()

    expect(within(gdansk).getByText('Gdańsk Wrzeszcz')).toBeInTheDocument()
    expect(within(gdansk).getByTestId('aqi-missing')).toHaveTextContent(
      'Brak danych',
    )
    expect(within(gdansk).queryByTestId('aqi-badge')).not.toBeInTheDocument()
    expect(within(gdansk).getByText('Nieaktualne')).toBeInTheDocument()

    const provenance = screen.getByTestId('air-quality-provenance')
    expect(provenance).toHaveTextContent(
      'Źródło danych: GIOŚ - EKOINFONET',
    )
    expect(provenance).toHaveTextContent('CC BY 4.0')
    const sourceLink = within(provenance).getByRole('link', {
      name: 'powietrze.gios.gov.pl',
    })
    expect(sourceLink).toHaveAttribute('href', 'https://powietrze.gios.gov.pl/')
    expect(screen.getByTestId('air-quality-processed-note')).toHaveTextContent(
      'Dane zostały przetworzone i zagregowane przez RF Platform.',
    )
  })

  it('uses the numeric AQI category when a source label contradicts it', async () => {
    server.use(
      summaryHandler(),
      stationsHandler(() => [
        makeStation({ aqi: 3, category: 'Umiarkowany' }),
      ]),
    )

    renderList()

    const row = await screen.findByTestId('air-quality-row')
    expect(within(row).getByTestId('aqi-badge')).toHaveTextContent(
      'Dostateczny · 3',
    )
    expect(within(row).queryByText(/Umiarkowany/)).not.toBeInTheDocument()
  })

  it('shows the summary count, worst index and stale state', async () => {
    server.use(
      summaryHandler(() =>
        makeSummary({ stale: true, worst_category: 'Zły', worst_aqi: 4 }),
      ),
      stationsHandler(() => []),
    )

    renderList()

    const summary = await screen.findByTestId('air-quality-summary')
    expect(within(summary).getByText('Stacje: 288')).toBeInTheDocument()
    expect(within(summary).getByText('Z indeksem AQI: 280')).toBeInTheDocument()
    expect(within(summary).getByText('Najgorszy: Zły (4)')).toBeInTheDocument()
    expect(within(summary).getByText('Dane nieaktualne')).toBeInTheDocument()
  })

  it('sends the station search as a debounced q parameter and resets offset', async () => {
    const user = userEvent.setup()
    server.use(summaryHandler(), stationsHandler(() => [makeStation()]))

    renderList()

    await user.type(
      await screen.findByRole('searchbox', {
        name: 'Szukaj stacji jakości powietrza',
      }),
      'Warszawa',
    )

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Warszawa')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('sends the AQI filter and resets offset', async () => {
    const user = userEvent.setup()
    server.use(summaryHandler(), stationsHandler(() => [makeStation()]))

    renderList()

    await screen.findAllByTestId('air-quality-row')
    await selectOption(
      user,
      'Filtr indeksu jakości powietrza',
      /3 — Dostateczny/,
    )

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('aqi')).toBe('3')
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('pages through the station list without dropping filters', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      stationsHandler(() => [makeStation()], 120),
    )

    renderList()

    await screen.findAllByTestId('air-quality-row')
    await user.click(screen.getByRole('button', { name: 'Następna strona' }))

    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })
  })

  it('shows the empty state when no station matches', async () => {
    server.use(summaryHandler(), stationsHandler(() => []))

    renderList()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
  })

  it('restores filters and page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(
      summaryHandler(),
      http.get(
        '/api/v1/environment/air-quality/stations',
        ({ request }) => {
          const url = new URL(request.url)
          listRequests.push(url)
          return HttpResponse.json({
            items: [makeStation()],
            total: 120,
            limit: 50,
            offset: Number(url.searchParams.get('offset') ?? 0),
          })
        },
      ),
    )
    const { router } = renderSection(
      '/open-data/air-quality?q=Warszawa&aqi=3&page=2',
    )

    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj stacji jakości powietrza',
      }),
    ).toHaveValue('Warszawa')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      const url = listRequests.at(-1)
      expect(url?.searchParams.get('q')).toBe('Warszawa')
      expect(url?.searchParams.get('aqi')).toBe('3')
      expect(url?.searchParams.get('offset')).toBe('50')
    })

    await user.click(
      screen.getByRole('button', { name: 'Wyczyść filtry' }),
    )
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
      expect(listRequests.at(-1)?.searchParams.get('aqi')).toBeNull()
      expect(listRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })
    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=Warszawa&aqi=3&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', {
        name: 'Szukaj stacji jakości powietrza',
      }),
    ).toHaveValue('Warszawa')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the search draft while typing and commits after debounce', async () => {
    server.use(summaryHandler(), stationsHandler(() => [makeStation()]))
    const { router } = renderSection()

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj stacji jakości powietrza',
    })
    const requestCount = listRequests.length

    fireEvent.change(searchbox, { target: { value: 'Warszawa ' } })

    expect(searchbox).toHaveValue('Warszawa ')
    expect(router.state.location.search).toBe('')
    expect(listRequests.length).toBe(requestCount)

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=Warszawa')
    })
    expect(searchbox).toHaveValue('Warszawa ')
    await waitFor(() => {
      expect(listRequests.at(-1)?.searchParams.get('q')).toBe('Warszawa')
    })
  })

  it('refetches the station list from the retry button after an error', async () => {
    let attempts = 0
    server.use(
      summaryHandler(),
      http.get(
        '/api/v1/environment/air-quality/stations',
        ({ request }) => {
          listRequests.push(new URL(request.url))
          attempts += 1
          if (attempts === 1) {
            return HttpResponse.json(
              { error: { code: 'internal', message: 'boom' } },
              { status: 500 },
            )
          }
          return HttpResponse.json(page([makeStation()]))
        },
      ),
    )

    const user = userEvent.setup()
    renderSection()

    const alert = await screen.findByRole('alert')
    const retry = within(alert).getByRole('button', {
      name: 'Spróbuj ponownie',
    })
    expect(retry).toBeInTheDocument()
    const requestsBefore = listRequests.length

    await user.click(retry)

    expect(await screen.findByTestId('air-quality-row')).toBeInTheDocument()
    await waitFor(() => {
      expect(listRequests.length).toBeGreaterThan(requestsBefore)
    })
    expect(attempts).toBe(2)
    expect(
      screen.queryByText('Nie udało się pobrać stacji jakości powietrza.'),
    ).not.toBeInTheDocument()
  })

  it('wraps the long provenance source link with touch and wrapping classes', async () => {
    server.use(summaryHandler(), stationsHandler(() => [makeStation()]))

    renderList()

    const provenance = await screen.findByTestId('air-quality-provenance')
    expect(provenance).toHaveClass('min-w-0', 'break-words')
    const sourceLink = within(provenance).getByRole('link', {
      name: 'powietrze.gios.gov.pl',
    })
    expect(sourceLink).toHaveAttribute(
      'href',
      'https://powietrze.gios.gov.pl/',
    )
    expect(sourceLink).toHaveClass(
      'max-w-full',
      'break-words',
      '[overflow-wrap:anywhere]',
      'pointer-coarse:inline-flex',
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
      'pointer-coarse:items-center',
    )
  })

  it('shows an exclusive retryable error without empty state or pagination', async () => {
    server.use(
      summaryHandler(),
      http.get('/api/v1/environment/air-quality/stations', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderSection()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('air-quality-row')).not.toBeInTheDocument()
  })

  it('keeps stations visible and reports a secondary summary failure', async () => {
    server.use(
      http.get(
        '/api/v1/environment/air-quality/summary',
        ({ request }) => {
          summaryRequests.push(new URL(request.url))
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        },
      ),
      stationsHandler(() => [makeStation()]),
    )

    renderSection()

    const user = userEvent.setup()

    expect(await screen.findByTestId('air-quality-row')).toBeInTheDocument()
    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(
      'Nie udało się pobrać podsumowania jakości powietrza.',
    )
    const retry = within(alert).getByRole('button', {
      name: 'Spróbuj ponownie',
    })
    expect(retry).toBeInTheDocument()
    expect(screen.queryByTestId('air-quality-summary')).not.toBeInTheDocument()

    const summaryRequestsBefore = summaryRequests.length
    await user.click(retry)
    await waitFor(() => {
      expect(summaryRequests.length).toBeGreaterThan(summaryRequestsBefore)
    })
  })

  it('shows a loading state instead of a blank list while data is pending', async () => {
    let resolveRequest: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      resolveRequest = resolve
    })
    server.use(
      summaryHandler(),
      http.get(
        '/api/v1/environment/air-quality/stations',
        async () => {
          await pending
          return HttpResponse.json(page([makeStation()]))
        },
      ),
    )

    renderSection()

    expect(await screen.findByTestId('open-data-air-quality')).toBeInTheDocument()
    expect(
      document.querySelector('[data-slot="loading-state"]'),
    ).not.toBeNull()
    expect(
      screen.queryByText(/worker nie uruchomił się jeszcze/i),
    ).not.toBeInTheDocument()

    await act(async () => {
      resolveRequest?.()
    })
    expect(await screen.findByTestId('air-quality-row')).toBeInTheDocument()
  })

  it('wraps long station identifiers and renders mobile cards', async () => {
    installMobileMatchMedia()
    const longId = `station-${'x'.repeat(180)}`
    server.use(
      summaryHandler(),
      stationsHandler(() => [makeStation({ external_id: longId })]),
    )

    renderList()

    expect(await screen.findByText(longId)).toHaveClass('break-all')
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })
})
