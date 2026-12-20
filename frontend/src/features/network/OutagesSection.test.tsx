import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { OutagesSection } from './OutagesSection'
import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  IXP_TRAFFIC_PENDING_NOTE,
  NETWORK_GATED_NOTE,
  OONI_ANOMALY_NOTE,
  OUTAGES_ATTRIBUTION,
  PCH_TRAFFIC_UNIT_NOTE,
} from './network'
import {
  CLOUDFLARE_RADAR_SOURCE,
  IODA_SOURCE,
  ISOC_PULSE_SOURCE,
  IXP_TRAFFIC_OPTIONAL_SOURCE,
  OONI_SOURCE,
  PCH_IXP_SOURCE,
  makeIxpTrafficResponse,
  makeIxpTrafficSummary,
  makeOutageAnalytics,
  makeOutageEvent,
  makePage,
} from './testFixtures'
import type { NetworkOutageEventSummary } from '@/types/api'

const requests = {
  outages: [] as URL[],
  analytics: [] as URL[],
  ixp: [] as URL[],
}

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="outages-location">{location.search}</output>
}

function outageFixtures(): NetworkOutageEventSummary[] {
  return [
    makeOutageEvent(),
    makeOutageEvent({
      id: 902,
      external_id: 'synthetic-radar-as64500-002',
      title: 'Testowa awaria sieci AS64500 (dane syntetyczne)',
      scope: 'ASN',
      country_code: 'PL',
      asn: 64500,
      severity: 'MEDIUM',
      started_at: '2026-12-12T14:00:00Z',
      ended_at: null,
      detected_at: '2026-12-12T14:10:00Z',
      source_url: null,
    }),
    makeOutageEvent({
      id: 903,
      external_id: 'synthetic-radar-de-003',
      title: 'Testowa awaria sieci w Niemczech (dane syntetyczne)',
      scope: 'COUNTRY',
      country_code: 'DE',
      asn: null,
      city_id: 2,
      city_name: 'Testburg',
      severity: 'LOW',
      started_at: '2026-12-11T09:00:00Z',
      ended_at: '2026-12-11T09:45:00Z',
      detected_at: '2026-12-11T09:05:00Z',
      source_url: null,
    }),
  ]
}

function parseDateBoundary(raw: string | null, endOfDay: boolean): number | null {
  if (!raw) return null
  const start = Date.parse(`${raw}T00:00:00Z`)
  if (Number.isNaN(start)) return null
  return endOfDay ? start + 86_400_000 - 1 : start
}

function outagesHandlers() {
  return [
    http.get('/api/infra/v1/network/outages', ({ request }) => {
      const url = new URL(request.url)
      requests.outages.push(url)
      const country = url.searchParams.get('country')
      const asn = url.searchParams.get('asn')
      const scope = url.searchParams.get('scope')
      const from = parseDateBoundary(url.searchParams.get('from'), false)
      const to = parseDateBoundary(url.searchParams.get('to'), true)
      const items = outageFixtures().filter((outage) => {
        if (country && outage.country_code !== country) return false
        if (asn && String(outage.asn) !== asn) return false
        if (scope && outage.scope !== scope) return false
        const detected = Date.parse(outage.detected_at)
        if (from !== null && detected < from) return false
        if (to !== null && detected > to) return false
        return true
      })
      return HttpResponse.json(makePage(items, items.length))
    }),
    http.get('/api/v1/analytics/network/outages', ({ request }) => {
      const url = new URL(request.url)
      requests.analytics.push(url)
      const country = url.searchParams.get('country')
      const from = parseDateBoundary(url.searchParams.get('from'), false)
      const to = parseDateBoundary(url.searchParams.get('to'), true)
      const base = makeOutageAnalytics()
      if (country && country !== 'PL') {
        return HttpResponse.json({
          ...base,
          totals: { outages: 0, countries: 0, asns: 0, metric_points: 0 },
          by_country: [],
          by_metric: [],
          outages: [],
          ixp_samples: [],
        })
      }
      if (
        (from !== null && from > Date.parse('2026-12-31T23:59:59Z')) ||
        (to !== null && to < Date.parse('2026-12-01T00:00:00Z'))
      ) {
        return HttpResponse.json({
          ...base,
          totals: { outages: 0, countries: 0, asns: 0, metric_points: 0 },
          by_country: [],
          by_metric: [],
          outages: [],
          ixp_samples: [],
        })
      }
      return HttpResponse.json(base)
    }),
    http.get('/api/v1/analytics/network/ixp-traffic', ({ request }) => {
      const url = new URL(request.url)
      requests.ixp.push(url)
      return HttpResponse.json(makeIxpTrafficResponse())
    }),
  ]
}

beforeEach(() => {
  requests.outages.length = 0
  requests.analytics.length = 0
  requests.ixp.length = 0
  server.use(...outagesHandlers())
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('OutagesSection', () => {
  it('renders notices, KPIs, outage rows, metric latest markers and IXP samples without raw fields', async () => {
    const rawOutages = outageFixtures().map((row) => ({
      ...row,
      raw: 'secret-raw-outage-payload',
      ip: '198.51.100.88',
      uuid: '00000000-0000-4000-8000-000000000000',
      probe_id: 'probe-secret-1',
      measurement_id: 'measurement-secret-1',
      test_url: 'https://test.example/secret',
      email: 'raw@example.test',
    }))
    server.use(
      http.get('/api/infra/v1/network/outages', ({ request }) => {
        requests.outages.push(new URL(request.url))
        return HttpResponse.json(makePage(rawOutages, rawOutages.length))
      }),
    )

    renderWithProviders(
      <>
        <OutagesSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=outages' },
    )

    expect(
      await screen.findByRole('heading', { level: 2, name: 'Awarie i ruch' }),
    ).toBeInTheDocument()
    expect(await screen.findByText(CLOUDFLARE_RADAR_SAMPLE_NOTE)).toBeInTheDocument()
    expect(screen.getByText(OONI_ANOMALY_NOTE)).toBeInTheDocument()
    expect(screen.getByText(PCH_TRAFFIC_UNIT_NOTE)).toBeInTheDocument()
    expect(screen.getByText(IXP_TRAFFIC_PENDING_NOTE)).toBeInTheDocument()
    expect(screen.getByText(OUTAGES_ATTRIBUTION)).toBeInTheDocument()

    const pendingNote = screen.getByTestId(
      'network-outages-pending-sources-note',
    )
    expect(pendingNote).toHaveTextContent('IODA')
    expect(pendingNote).toHaveTextContent('Statystyki IXP (opcjonalne)')
    expect(pendingNote).toHaveTextContent('Internet Society Pulse')
    expect(pendingNote).toHaveTextContent('dane nie są wyświetlane')

    expect(
      screen.getByRole('link', { name: 'Warunki użycia: Cloudflare Radar' }),
    ).toHaveAttribute('href', 'https://developers.cloudflare.com/radar/')
    expect(
      screen.getByRole('link', { name: 'Warunki użycia: Cloudflare Radar' }),
    ).toHaveAttribute('target', '_blank')
    expect(
      screen.getByRole('link', { name: 'Warunki użycia: Cloudflare Radar' }),
    ).toHaveAttribute('rel', 'noopener noreferrer')
    expect(
      screen.getByRole('link', { name: 'Warunki użycia: PCH IXP Directory' }),
    ).toHaveAttribute('href', 'https://www.pch.net/ixp/data')

    expect(
      screen.getByTestId('network-outages-kpi-outages'),
    ).toHaveTextContent('3')
    expect(
      screen.getByTestId('network-outages-kpi-countries'),
    ).toHaveTextContent('2')
    expect(screen.getByTestId('network-outages-kpi-asns')).toHaveTextContent('1')
    expect(
      screen.getByTestId('network-outages-kpi-metric-points'),
    ).toHaveTextContent('14')
    expect(
      screen.getByTestId('network-outages-kpi-ixp-samples'),
    ).toHaveTextContent('2')
    const flags = screen.getByTestId('network-outages-flags')
    expect(flags).toHaveTextContent('Awarie: dostępne')
    expect(flags).toHaveTextContent('Metryki: dostępne')
    expect(flags).toHaveTextContent('Ruch IXP: dostępne')

    const outageRows = await screen.findAllByTestId('network-outage-row')
    expect(outageRows).toHaveLength(3)
    const as64500Row = outageRows.find((row) =>
      row.textContent?.includes('AS64500'),
    )
    expect(as64500Row).toBeDefined()
    expect(as64500Row).toHaveTextContent(
      'Testowa awaria sieci AS64500 (dane syntetyczne)',
    )
    expect(as64500Row).toHaveTextContent('PL')
    expect(as64500Row).toHaveTextContent('AS64500')
    expect(as64500Row).toHaveTextContent('Średni')
    expect(as64500Row).toHaveTextContent('Cloudflare Radar')
    expect(as64500Row).toHaveTextContent('Testowo')
    expect(
      within(as64500Row!).queryByRole('link', { name: /Zobacz źródło/ }),
    ).not.toBeInTheDocument()

    const sourceLink = within(outageRows[0]!).getByRole('link', {
      name: /Zobacz źródło/,
    })
    expect(sourceLink).toHaveAttribute(
      'href',
      'https://example.test/radar/outages/synthetic-pl-001',
    )
    expect(sourceLink).toHaveAttribute('target', '_blank')
    expect(sourceLink).toHaveAttribute('rel', 'noopener noreferrer')
    expect(sourceLink.className).toContain('pointer-coarse:min-h-11')
    expect(sourceLink.className).toContain('pointer-coarse:min-w-11')

    const metricRows = screen.getAllByTestId('network-metric-row')
    expect(metricRows).toHaveLength(6)
    for (const label of [
      'Wskaźnik jakości',
      'Wskaźnik ruchu',
      'Opóźnienie',
      'Jitter',
      'Utrata pakietów',
      'Wskaźnik anomalii OONI',
    ]) {
      expect(
        metricRows.some((row) => row.textContent?.includes(label)),
        label,
      ).toBe(true)
    }
    const anomalyRow = metricRows.find((row) =>
      row.textContent?.includes('Wskaźnik anomalii OONI'),
    )
    expect(anomalyRow).toHaveTextContent('12,5%')
    expect(anomalyRow).toHaveTextContent('%')
    expect(anomalyRow).toHaveTextContent('2')
    const marker = within(anomalyRow!).getByRole('img', {
      name: 'Najnowsza wartość: Wskaźnik anomalii OONI',
    })
    expect(marker.tagName.toLowerCase()).toBe('svg')
    expect(marker.querySelector('title')?.textContent).toContain(
      'Najnowsza wartość',
    )
    expect(marker.querySelector('title')?.textContent).toContain('12,5%')
    expect(marker.querySelector('title')?.textContent).toContain(
      'brak serii historycznej',
    )
    // Only a single latest marker — no line/polyline/path implying a series.
    expect(marker.querySelectorAll('line, polyline, path')).toHaveLength(0)
    expect(marker.querySelectorAll('circle')).toHaveLength(1)
    expect(anomalyRow).toHaveTextContent('Brak serii historycznej')
    expect(screen.queryByText(/Wykres trendu/)).not.toBeInTheDocument()
    expect(screen.queryByRole('columnheader', { name: 'Trend' })).not.toBeInTheDocument()
    expect(
      screen.getAllByRole('img', { name: /^Najnowsza wartość:/ }),
    ).toHaveLength(6)

    const countryRows = screen.getAllByTestId('network-outage-country-row')
    expect(countryRows).toHaveLength(2)
    const plCountry = countryRows.find((row) =>
      row.textContent?.includes('Polska'),
    )
    expect(plCountry).toHaveTextContent('Polska')
    expect(plCountry).toHaveTextContent('2')
    expect(plCountry).toHaveTextContent('14')

    const ixpRows = screen.getAllByTestId('network-ixp-traffic-row')
    expect(ixpRows).toHaveLength(2)
    expect(ixpRows[0]).toHaveTextContent('TEST-IX-A')
    expect(ixpRows[0]).toHaveTextContent('Ruch średni')
    expect(ixpRows[0]).toHaveTextContent('120,5 Gb/s')
    expect(ixpRows[0]).toHaveTextContent('PCH IXP Directory')
    expect(ixpRows[0]).toHaveTextContent('Publiczne statystyki')
    expect(ixpRows[0]).toHaveTextContent('01.12.2026')
    expect(ixpRows[1]).toHaveTextContent('Ruch szczytowy')
    expect(ixpRows[1]).toHaveTextContent('180,25 Gb/s')

    // Raw enum values, hidden payload fields and PII must never be rendered.
    for (const forbidden of [
      'secret-raw-outage-payload',
      '198.51.100.88',
      '00000000-0000-4000-8000-000000000000',
      'probe-secret-1',
      'measurement-secret-1',
      'https://test.example/secret',
      'raw@example.test',
      'CLOUDFLARE_RADAR',
      'PCH_IXP_DIRECTORY',
      'ANOMALY_INDEX',
      'QUALITY_INDEX',
      'TRAFFIC_INDEX',
      'LATENCY_MS',
      'JITTER_MS',
      'PACKET_LOSS_PCT',
      'PUBLIC_STATS',
      'TRAFFIC_GBPS_AVG',
      'COUNTRY',
      'percent',
    ]) {
      expect(document.body.textContent, forbidden).not.toContain(forbidden)
    }

    expect(requests.outages[0]?.searchParams.get('limit')).toBe('50')
    expect(requests.outages[0]?.searchParams.get('offset')).toBe('0')
    expect(requests.ixp[0]?.searchParams.get('limit')).toBe('50')
  })

  it('writes country, ASN and date range filters to the URL and API and clears them', async () => {
    const user = userEvent.setup()
    renderWithProviders(
      <>
        <OutagesSection />
        <LocationProbe />
      </>,
      { route: '/network?tab=outages' },
    )
    await screen.findAllByTestId('network-outage-row')

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'pl')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('outages_country')).toBe('PL')
      expect(requests.outages.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(requests.analytics.at(-1)?.searchParams.get('country')).toBe('PL')
      expect(requests.outages.at(-1)?.searchParams.get('asn')).toBeNull()
    })

    await user.type(screen.getByLabelText('ASN'), '64500')
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('outages_asn')).toBe('64500')
      expect(requests.outages.at(-1)?.searchParams.get('asn')).toBe('64500')
      expect(requests.analytics.at(-1)?.searchParams.get('asn')).toBeNull()
    })
    await waitFor(() =>
      expect(screen.getAllByTestId('network-outage-row')).toHaveLength(1),
    )
    expect(screen.getByTestId('network-outage-row')).toHaveTextContent(
      'AS64500',
    )

    fireEvent.change(screen.getByLabelText('Data od'), {
      target: { value: '2026-12-01' },
    })
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('outages_from')).toBe('2026-12-01')
      expect(requests.outages.at(-1)?.searchParams.get('from')).toBe(
        '2026-12-01',
      )
      expect(requests.analytics.at(-1)?.searchParams.get('from')).toBe(
        '2026-12-01',
      )
      expect(requests.ixp.at(-1)?.searchParams.get('from')).toBe('2026-12-01')
    })

    fireEvent.change(screen.getByLabelText('Data do'), {
      target: { value: '2026-12-31' },
    })
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('outages_to')).toBe('2026-12-31')
      expect(requests.outages.at(-1)?.searchParams.get('to')).toBe(
        '2026-12-31',
      )
      expect(requests.analytics.at(-1)?.searchParams.get('to')).toBe(
        '2026-12-31',
      )
      expect(requests.ixp.at(-1)?.searchParams.get('to')).toBe('2026-12-31')
    })

    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('tab')).toBe('outages')
      expect(params.get('outages_country')).toBeNull()
      expect(params.get('outages_asn')).toBeNull()
      expect(params.get('outages_from')).toBeNull()
      expect(params.get('outages_to')).toBeNull()
      expect(requests.outages.at(-1)?.searchParams.get('country')).toBeNull()
      expect(requests.outages.at(-1)?.searchParams.get('asn')).toBeNull()
      expect(requests.outages.at(-1)?.searchParams.get('from')).toBeNull()
      expect(requests.outages.at(-1)?.searchParams.get('to')).toBeNull()
    })
    expect(screen.getByLabelText('Kraj (ISO2)')).toHaveValue('')
    expect(screen.getByLabelText('ASN')).toHaveValue('')
    expect(screen.getByLabelText('Data od')).toHaveValue('')
    expect(screen.getByLabelText('Data do')).toHaveValue('')
    expect(screen.getAllByTestId('network-outage-row')).toHaveLength(3)
  })

  it('canonicalizes malformed outage URL filters and ignores unsafe source links', async () => {
    server.use(
      http.get('/api/v1/analytics/network/outages', ({ request }) => {
        requests.analytics.push(new URL(request.url))
        return HttpResponse.json(
          makeOutageAnalytics({
            freshness: [
              {
                ...CLOUDFLARE_RADAR_SOURCE,
                terms_url: 'javascript:alert(1)',
              },
              OONI_SOURCE,
              PCH_IXP_SOURCE,
              IODA_SOURCE,
              IXP_TRAFFIC_OPTIONAL_SOURCE,
              ISOC_PULSE_SOURCE,
            ],
          }),
        )
      }),
      http.get('/api/v1/analytics/network/ixp-traffic', ({ request }) => {
        requests.ixp.push(new URL(request.url))
        return HttpResponse.json(
          makeIxpTrafficResponse({
            available: false,
            gated: true,
            samples: [],
          }),
        )
      }),
    )
    renderWithProviders(
      <>
        <OutagesSection />
        <LocationProbe />
      </>,
      {
        route:
          '/network?tab=outages&outages_country=pl&outages_asn=0&outages_from=2026-12-31&outages_to=2026-12-01',
      },
    )
    await screen.findByRole('heading', { level: 2, name: 'Awarie i ruch' })
    await waitFor(() => {
      expect(screen.getByTestId('outages-location').textContent).toBe(
        '?tab=outages',
      )
    })
    await waitFor(() => {
      expect(requests.outages.at(-1)?.searchParams.get('country')).toBeNull()
      expect(requests.outages.at(-1)?.searchParams.get('asn')).toBeNull()
    })
    expect(
      document.querySelector('a[href^="javascript:"]'),
    ).not.toBeInTheDocument()
    expect(
      screen.getByText('Brak dostępnego źródła ruchu IXP.'),
    ).toBeInTheDocument()
    expect(
      await screen.findByTestId('network-outages-date-error'),
    ).toHaveTextContent(/Zakres dat jest nieprawidłowy/)
  })

  it('prevents silently dropping an invalid date range and shows a Polish hint', async () => {
    renderWithProviders(
      <>
        <OutagesSection />
        <LocationProbe />
      </>,
      {
        route:
          '/network?tab=outages&outages_from=2026-12-01&outages_to=2026-12-31',
      },
    )
    await screen.findAllByTestId('network-outage-row')

    const fromInput = screen.getByLabelText('Data od')
    const toInput = screen.getByLabelText('Data do')
    fireEvent.change(fromInput, { target: { value: '2027-01-15' } })
    expect(
      await screen.findByTestId('network-outages-date-error'),
    ).toHaveTextContent('Zakres dat jest nieprawidłowy')
    expect(fromInput).toHaveValue('2027-01-15')
    expect(toInput).toHaveValue('2026-12-31')
    let params = new URLSearchParams(
      screen.getByTestId('outages-location').textContent ?? '',
    )
    expect(params.get('outages_from')).toBe('2026-12-01')
    expect(params.get('outages_to')).toBe('2026-12-31')
    expect(requests.analytics.at(-1)?.searchParams.get('from')).toBe(
      '2026-12-01',
    )

    fireEvent.change(toInput, { target: { value: '2027-02-01' } })
    await waitFor(() => {
      params = new URLSearchParams(
        screen.getByTestId('outages-location').textContent ?? '',
      )
      expect(params.get('outages_from')).toBe('2027-01-15')
      expect(params.get('outages_to')).toBe('2027-02-01')
      expect(requests.analytics.at(-1)?.searchParams.get('from')).toBe(
        '2027-01-15',
      )
      expect(requests.analytics.at(-1)?.searchParams.get('to')).toBe(
        '2027-02-01',
      )
    })
    expect(
      screen.queryByTestId('network-outages-date-error'),
    ).not.toBeInTheDocument()

    fireEvent.change(toInput, { target: { value: '2028-02-01' } })
    expect(
      await screen.findByTestId('network-outages-date-error'),
    ).toHaveTextContent('366')
    params = new URLSearchParams(
      screen.getByTestId('outages-location').textContent ?? '',
    )
    expect(params.get('outages_from')).toBe('2027-01-15')
    expect(params.get('outages_to')).toBe('2027-02-01')
  })

  it('keeps previous analytics rendered while a country filter refetch is pending', async () => {
    const user = userEvent.setup()
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/analytics/network/outages', async ({ request }) => {
        const url = new URL(request.url)
        requests.analytics.push(url)
        if (url.searchParams.get('country') === 'DE') {
          await pending
          return HttpResponse.json(
            makeOutageAnalytics({
              totals: { outages: 1, countries: 1, asns: 0, metric_points: 0 },
              by_country: [
                {
                  country_code: 'DE',
                  country_name_pl: 'Niemcy',
                  outages: 1,
                  asns: 0,
                  metric_points: 0,
                },
              ],
              by_metric: [],
              outages: [],
              ixp_samples: [],
            }),
          )
        }
        return HttpResponse.json(makeOutageAnalytics())
      }),
    )
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    expect(
      await screen.findByTestId('network-outages-kpi-outages'),
    ).toHaveTextContent('3')

    await user.type(screen.getByLabelText('Kraj (ISO2)'), 'de')
    await waitFor(() => {
      expect(requests.analytics.at(-1)?.searchParams.get('country')).toBe('DE')
    })
    expect(screen.getByTestId('network-outages-kpi-outages')).toHaveTextContent(
      '3',
    )
    expect(document.querySelector('[data-slot="loading-state"]')).toBeNull()
    release?.()
    await waitFor(() =>
      expect(
        screen.getByTestId('network-outages-kpi-outages'),
      ).toHaveTextContent('1'),
    )
  })

  it('shows no marker or fabricated series for missing metric values', async () => {
    server.use(
      http.get('/api/v1/analytics/network/outages', () =>
        HttpResponse.json(
          makeOutageAnalytics({
            by_metric: [
              {
                metric: 'QUALITY_INDEX',
                unit: 'index',
                points: 0,
                latest_value: Number.NaN,
                latest_period_end: '2026-12-13T00:00:00Z',
              },
            ],
          }),
        ),
      ),
    )
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    const row = await screen.findByTestId('network-metric-row')
    expect(row).toHaveTextContent('Brak danych')
    expect(row).toHaveTextContent('Brak serii historycznej')
    const marker = within(row).getByRole('img', {
      name: 'Najnowsza wartość: Wskaźnik jakości',
    })
    expect(
      marker.querySelectorAll('circle, line, polyline, path'),
    ).toHaveLength(0)
    expect(marker.querySelector('title')?.textContent).toContain(
      'brak serii historycznej',
    )
    expect(marker.querySelector('title')?.textContent).toContain('brak danych')
  })

  it('shows loading, gated empty and error/retry states in Polish', async () => {
    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/v1/analytics/network/outages', async ({ request }) => {
        requests.analytics.push(new URL(request.url))
        await pending
        return HttpResponse.json(makeOutageAnalytics({ gated: true }))
      }),
    )
    const { unmount } = renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    expect(
      await screen.findByRole('status', { name: 'Ładowanie…' }),
    ).toBeInTheDocument()
    release?.()
    expect(
      await screen.findByText('Dane o awariach i ruchu są niedostępne'),
    ).toBeInTheDocument()
    expect(screen.getByText(NETWORK_GATED_NOTE)).toBeInTheDocument()
    expect(
      screen.queryByTestId('network-outages-kpi-outages'),
    ).not.toBeInTheDocument()
    unmount()

    const user = userEvent.setup()
    let calls = 0
    server.use(
      http.get('/api/v1/analytics/network/outages', ({ request }) => {
        requests.analytics.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw outage failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeOutageAnalytics())
      }),
    )
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw outage failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByTestId('network-outages-kpi-outages'),
    ).toHaveTextContent('3')
  })

  it('shows Polish empty states when filters match no rows or sources are unavailable', async () => {
    server.use(
      http.get('/api/infra/v1/network/outages', () =>
        HttpResponse.json(makePage([], 0)),
      ),
      http.get('/api/v1/analytics/network/outages', () =>
        HttpResponse.json(
          makeOutageAnalytics({
            outages_available: false,
            metrics_available: false,
            ixp_traffic_available: false,
            totals: { outages: 0, countries: 0, asns: 0, metric_points: 0 },
            by_country: [],
            by_metric: [],
            outages: [],
            ixp_samples: [],
          }),
        ),
      ),
      http.get('/api/v1/analytics/network/ixp-traffic', () =>
        HttpResponse.json(
          makeIxpTrafficResponse({ available: false, gated: true, samples: [] }),
        ),
      ),
    )
    const { unmount } = renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    expect(
      await screen.findByText('Brak dostępnego źródła awarii.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Brak dostępnego źródła metryk.'),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Brak dostępnego źródła ruchu IXP.'),
    ).toBeInTheDocument()
    expect(screen.getByText(PCH_TRAFFIC_UNIT_NOTE)).toBeInTheDocument()
    expect(screen.getByText(IXP_TRAFFIC_PENDING_NOTE)).toBeInTheDocument()
    expect(screen.getByTestId('network-outages-flags')).toHaveTextContent(
      'Awarie: brak',
    )
    unmount()

    server.use(
      http.get('/api/infra/v1/network/outages', () =>
        HttpResponse.json(makePage([], 0)),
      ),
      http.get('/api/v1/analytics/network/outages', () =>
        HttpResponse.json(
          makeOutageAnalytics({
            by_metric: [],
            outages: [],
            ixp_samples: [],
          }),
        ),
      ),
      http.get('/api/v1/analytics/network/ixp-traffic', () =>
        HttpResponse.json(
          makeIxpTrafficResponse({ available: true, gated: false, samples: [] }),
        ),
      ),
    )
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    expect(
      await screen.findByText('Brak awarii w wybranych filtrach.'),
    ).toBeInTheDocument()
    expect(
      await screen.findByText('Brak metryk w wybranych filtrach.'),
    ).toBeInTheDocument()
    expect(
      await screen.findByText('Brak próbek ruchu IXP w wybranych filtrach.'),
    ).toBeInTheDocument()
  })

  it('uses mobile cards for outage, metric and IXP tables', async () => {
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
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    expect(await screen.findAllByTestId('network-outage-row')).toHaveLength(3)
    expect(
      document.querySelectorAll('[data-slot="data-table-cards"]').length,
    ).toBeGreaterThan(0)
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('network-ixp-traffic-row')).toHaveLength(2)
  })

  it('renders IXP sample fallbacks without inventing missing values', async () => {
    server.use(
      http.get('/api/v1/analytics/network/outages', () =>
        HttpResponse.json(
          makeOutageAnalytics({
            ixp_samples: [
              makeIxpTrafficSummary({
                ixp_name: null,
                ixp_external_id: 'ix:test-fallback',
                value: Number.NaN,
              }),
            ],
          }),
        ),
      ),
      http.get('/api/v1/analytics/network/ixp-traffic', () =>
        HttpResponse.json(
          makeIxpTrafficResponse({
            samples: [
              makeIxpTrafficSummary({
                ixp_name: null,
                ixp_external_id: 'ix:test-fallback',
                value: Number.NaN,
              }),
            ],
          }),
        ),
      ),
    )
    renderWithProviders(<OutagesSection />, {
      route: '/network?tab=outages',
    })
    const row = await screen.findByTestId('network-ixp-traffic-row')
    expect(row).toHaveTextContent('ix:test-fallback')
    expect(row).toHaveTextContent('Brak danych')
  })
})
