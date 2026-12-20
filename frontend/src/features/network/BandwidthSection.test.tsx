import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { BandwidthSection } from './BandwidthSection'
import {
  BANDWIDTH_ATTRIBUTION,
  COUNTRY_BANDWIDTH_METRIC_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_GATED_NOTE,
} from './network'
import {
  MLAB_SOURCE,
  OOKLA_SOURCE,
  PEERINGDB_SOURCE,
  WORLD_BANK_SOURCE,
  makeBandwidthAnalytics,
} from './testFixtures'

const bandwidthRequests: URL[] = []

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="bandwidth-location">{location.search}</output>
}

function bandwidthHandler(response = makeBandwidthAnalytics()) {
  return http.get('/api/v1/analytics/network/bandwidth', ({ request }) => {
    bandwidthRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  bandwidthRequests.length = 0
  server.use(bandwidthHandler())
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('BandwidthSection', () => {
  it('renders three separate metric blocks with notes, attribution, values and no raw fields', async () => {
    const rawResponse = {
      ...makeBandwidthAnalytics(),
      measured: [
        {
          ...makeBandwidthAnalytics().measured[0]!,
          raw: { ip: '198.51.100.9' },
          email: 'raw@example.test',
          ipaddr4: '198.51.100.9',
          notes: 'raw notes',
        },
        makeBandwidthAnalytics().measured[1]!,
      ],
    }
    server.use(
      bandwidthHandler(rawResponse as ReturnType<typeof makeBandwidthAnalytics>),
    )

    renderWithProviders(
      <>
        <BandwidthSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=bandwidth' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Przepustowość' }),
    ).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', {
        level: 3,
        name: 'Deklarowana pojemność portów IXP (PeeringDB)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Międzynarodowa przepustowość krajowa (ITU/World Bank)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla)',
      }),
    ).toBeInTheDocument()

    expect(screen.getByText(DECLARED_IXP_METRIC_NOTE)).toBeInTheDocument()
    expect(screen.getByText(COUNTRY_BANDWIDTH_METRIC_NOTE)).toBeInTheDocument()
    expect(screen.getByText(MEASURED_PERF_METRIC_NOTE)).toBeInTheDocument()
    expect(screen.getByText(BANDWIDTH_ATTRIBUTION)).toBeInTheDocument()

    expect(
      screen.getByTestId('network-bandwidth-declared-total'),
    ).toHaveTextContent('140 Gb/s')
    expect(
      screen.getByTestId('network-bandwidth-operational-total'),
    ).toHaveTextContent('100 Gb/s')
    const ixpRow = screen.getByTestId('network-bandwidth-ixp-row')
    expect(within(ixpRow).getByText('TEST-IX-A')).toBeInTheDocument()
    expect(within(ixpRow).getByText('Warszawa')).toBeInTheDocument()
    expect(within(ixpRow).getByText('PL')).toBeInTheDocument()
    expect(within(ixpRow).getByText('140 Gb/s')).toBeInTheDocument()

    const countryRows = screen.getAllByTestId('network-bandwidth-country-row')
    expect(within(countryRows[0]!).getByText('Polska')).toBeInTheDocument()
    expect(within(countryRows[0]!).getByText('2024')).toBeInTheDocument()
    expect(
      within(countryRows[0]!).getByText('Międzynarodowa przepustowość internetowa'),
    ).toBeInTheDocument()
    expect(within(countryRows[0]!).getByText('1234,5')).toBeInTheDocument()
    expect(within(countryRows[0]!).getByText('Mbps')).toBeInTheDocument()
    expect(
      within(countryRows[1]!).getByText('Przepustowość na użytkownika'),
    ).toBeInTheDocument()
    expect(
      within(countryRows[1]!).getByText('bit/s/użytkownika'),
    ).toBeInTheDocument()

    const measuredRows = screen.getAllByTestId('network-bandwidth-measured-row')
    expect(within(measuredRows[0]!).getByText('M-Lab NDT')).toBeInTheDocument()
    expect(within(measuredRows[0]!).getByText('Zagregowany')).toBeInTheDocument()
    expect(within(measuredRows[0]!).getByText('250')).toBeInTheDocument()
    expect(within(measuredRows[0]!).getByText('350,5 Mb/s')).toBeInTheDocument()
    expect(within(measuredRows[0]!).getByText('18,4 ms')).toBeInTheDocument()
    expect(
      within(measuredRows[1]!).getByText('Speedtest by Ookla'),
    ).toBeInTheDocument()
    expect(within(measuredRows[1]!).getByText('Stacjonarna')).toBeInTheDocument()
    expect(within(measuredRows[1]!).getByText('Test ISP')).toBeInTheDocument()
    expect(within(measuredRows[1]!).getByText('850 Mb/s')).toBeInTheDocument()

    expect(
      screen.getByRole('link', { name: 'Warunki użycia: World Bank Open Data (ITU)' }),
    ).toHaveAttribute(
      'href',
      'https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets',
    )
    expect(
      screen.getByRole('link', { name: 'Warunki użycia: Speedtest by Ookla' }),
    ).toHaveAttribute('href', 'https://github.com/teamookla/ookla-open-data')

    expect(screen.queryByText('raw@example.test')).not.toBeInTheDocument()
    expect(screen.queryByText('198.51.100.9')).not.toBeInTheDocument()
    expect(screen.queryByText('raw notes')).not.toBeInTheDocument()
    expect(screen.queryByText('IT.NET.BNDW')).not.toBeInTheDocument()
    expect(screen.queryByText('FIXED')).not.toBeInTheDocument()
    expect(screen.queryByText('MLAB_NDT')).not.toBeInTheDocument()
    expect(screen.queryByText('OOKLA_OPEN')).not.toBeInTheDocument()
    expect(within(measuredRows[0]!).getByText('PL')).toBeInTheDocument()
    expect(bandwidthRequests[0]?.searchParams.get('limit')).toBe('50')
  })

  it('narrows to the source section when source is set and restores all blocks when cleared', async () => {
    const user = userEvent.setup()
    const narrowed = makeBandwidthAnalytics({
      declared_ixp_available: false,
      country_bandwidth_available: false,
      measured_available: true,
      declared_ixp: {
        total_declared_speed_mbps: 0,
        total_operational_speed_mbps: 0,
        total_declared_port_count: 0,
        total_operational_port_count: 0,
        ixp_count: 0,
        top_ixps: [],
      },
      country_bandwidth: [],
      measured: [makeBandwidthAnalytics().measured[1]!],
      by_source: [makeBandwidthAnalytics().by_source[3]!],
      freshness: [OOKLA_SOURCE],
    })
    server.use(
      http.get('/api/v1/analytics/network/bandwidth', ({ request }) => {
        const url = new URL(request.url)
        bandwidthRequests.push(url)
        return HttpResponse.json(
          url.searchParams.get('source') === 'OOKLA_OPEN'
            ? narrowed
            : makeBandwidthAnalytics(),
        )
      }),
    )

    renderWithProviders(
      <>
        <BandwidthSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=bandwidth&source=OOKLA_OPEN' },
    )

    expect(
      await screen.findByRole('heading', {
        level: 3,
        name: 'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla)',
      }),
    ).toBeInTheDocument()
    expect(bandwidthRequests[0]?.searchParams.get('source')).toBe('OOKLA_OPEN')
    expect(
      screen.getAllByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveLength(2)
    expect(screen.queryByTestId('network-bandwidth-ixp-row')).not.toBeInTheDocument()
    expect(screen.queryByText('Polska')).not.toBeInTheDocument()
    const measuredRows = screen.getAllByTestId('network-bandwidth-measured-row')
    expect(measuredRows).toHaveLength(1)
    expect(
      within(measuredRows[0]!).getByText('Speedtest by Ookla'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Speedtest by Ookla', { selector: 'span' }),
    ).toBeInTheDocument()

    await selectOption(user, 'Filtr źródła przepustowości', 'Wszystkie źródła')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('bandwidth-location').textContent ?? '',
      )
      expect(params.get('source')).toBeNull()
      expect(bandwidthRequests.at(-1)?.searchParams.get('source')).toBeNull()
    })
    expect(
      await screen.findByTestId('network-bandwidth-ixp-row'),
    ).toBeInTheDocument()
    expect((await screen.findAllByText('Polska')).length).toBeGreaterThan(0)
    expect(
      screen.queryByText('Brak danych dla wybranych filtrów lub źródła'),
    ).not.toBeInTheDocument()
  })

  it('hides non-selected blocks when source is in the URL even if availability flags are stale', async () => {
    renderWithProviders(<BandwidthSection />, {
      route: '/network?tab=bandwidth&source=PEERINGDB',
    })
    expect(
      await screen.findByTestId('network-bandwidth-ixp-row'),
    ).toBeInTheDocument()
    expect(
      screen.getAllByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveLength(2)
  })

  it('writes source, year, network kind, country and city filters to the URL and API', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <BandwidthSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=bandwidth' },
    )
    await screen.findByTestId('network-bandwidth-ixp-row')

    await selectOption(user, 'Filtr źródła przepustowości', 'Speedtest by Ookla')
    await waitFor(() => {
      expect(bandwidthRequests.at(-1)?.searchParams.get('source')).toBe(
        'OOKLA_OPEN',
      )
    })

    await selectOption(user, 'Filtr typu sieci', 'Stacjonarna')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('bandwidth-location').textContent ?? '',
      )
      expect(params.get('network_kind')).toBe('FIXED')
      expect(bandwidthRequests.at(-1)?.searchParams.get('network_kind')).toBe(
        'FIXED',
      )
    })

    await user.type(screen.getByLabelText('Rok'), '2024')
    await waitFor(() => {
      expect(bandwidthRequests.at(-1)?.searchParams.get('year')).toBe('2024')
    })

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'de')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('bandwidth-location').textContent ?? '',
      )
      expect(params.get('country')).toBe('DE')
      expect(bandwidthRequests.at(-1)?.searchParams.get('country')).toBe('DE')
    })

    await user.type(screen.getByLabelText('Miasto (ID)'), '7')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('bandwidth-location').textContent ?? '',
      )
      expect(params.get('city_id')).toBe('7')
      expect(bandwidthRequests.at(-1)?.searchParams.get('city_id')).toBe('7')
    })
  })

  it('shows an EmptyState per unavailable section and invalid terms URLs are not linked', async () => {
    const response = makeBandwidthAnalytics({
      country_bandwidth_available: false,
      country_bandwidth: [],
      freshness: [
        PEERINGDB_SOURCE,
        { ...WORLD_BANK_SOURCE, terms_url: 'javascript:alert(1)' },
        MLAB_SOURCE,
        OOKLA_SOURCE,
      ],
    })
    server.use(bandwidthHandler(response))
    renderWithProviders(<BandwidthSection />, {
      route: '/network?tab=bandwidth',
    })

    expect(
      await screen.findByTestId('network-bandwidth-ixp-row'),
    ).toBeInTheDocument()
    expect(
      screen.getAllByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 3,
        name: 'Międzynarodowa przepustowość krajowa (ITU/World Bank)',
      }),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('Międzynarodowa przepustowość internetowa'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByRole('link', {
        name: 'Warunki użycia: World Bank Open Data (ITU)',
      }),
    ).not.toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Warunki użycia: PeeringDB' }),
    ).toHaveAttribute('href', 'https://www.peeringdb.com/aup')
  })

  it('shows a gated empty state when all bandwidth sources are disabled', async () => {
    server.use(
      bandwidthHandler(
        makeBandwidthAnalytics({
          gated: true,
          declared_ixp_available: false,
          country_bandwidth_available: false,
          measured_available: false,
          declared_ixp: {
            total_declared_speed_mbps: 0,
            total_operational_speed_mbps: 0,
            total_declared_port_count: 0,
            total_operational_port_count: 0,
            ixp_count: 0,
            top_ixps: [],
          },
          country_bandwidth: [],
          measured: [],
          by_source: [],
          freshness: [],
        }),
      ),
    )
    renderWithProviders(<BandwidthSection />, {
      route: '/network?tab=bandwidth',
    })
    expect(
      await screen.findByText('Dane przepustowości są niedostępne'),
    ).toBeInTheDocument()
    expect(screen.getByText(NETWORK_GATED_NOTE)).toBeInTheDocument()
    expect(
      screen.queryByTestId('network-bandwidth-ixp-row'),
    ).not.toBeInTheDocument()
  })

  it('shows a safe error state and retries', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/analytics/network/bandwidth', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw bandwidth failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeBandwidthAnalytics())
      }),
    )
    renderWithProviders(<BandwidthSection />, {
      route: '/network?tab=bandwidth',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw bandwidth failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('network-bandwidth-ixp-row'),
    ).toBeInTheDocument()
  })
})
