import { useMemo, type ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount, formatDate, formatDateTime, safeExternalUrl } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type {
  NetworkIxpTrafficSummary,
  NetworkMetricSummary,
  NetworkOutageCountryStats,
  NetworkOutageEventSummary,
} from '@/types/api'

import {
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  IXP_TRAFFIC_PENDING_NOTE,
  NETWORK_GATED_NOTE,
  OONI_ANOMALY_NOTE,
  OUTAGES_ATTRIBUTION,
  PCH_TRAFFIC_UNIT_NOTE,
  formatAsn,
  formatIxpTrafficGbps,
  formatNetworkMetricValue,
  formatOutageWindow,
  isNetworkSourcePending,
  ixpSampleKindLabel,
  ixpTrafficMetricLabel,
  metricUnitLabel,
  networkMetricLabel,
  outageScopeLabel,
  outageSeverityLabel,
  outageSourceLabel,
} from './network'
import { isValidIsoDate, networkSearchCodec } from './networkSearch'
import {
  NETWORK_PAGE_SIZE,
  useNetworkIxpTraffic,
  useNetworkOutageAnalytics,
  useNetworkOutages,
} from './useNetwork'

function KpiCard({
  label,
  value,
  testId,
}: {
  label: string
  value: ReactNode
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {value}
        </p>
      </CardContent>
    </Card>
  )
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-base font-semibold tracking-tight break-words">
      {children}
    </h3>
  )
}

function MetricSparkline({
  label,
  value,
  unit,
  points,
}: {
  label: string
  value: number
  unit: string
  points: number
}) {
  const width = 96
  const height = 28
  const pad = 4
  const finite = Number.isFinite(value)
  const title = finite
    ? `Wykres trendu: ${label} — ${formatNetworkMetricValue(value, unit)} (${formatCount(points)} ${points === 1 ? 'punkt' : 'punkty'})`
    : `Wykres trendu: ${label} — brak danych`
  const x = finite ? width - pad : width / 2
  const y = finite ? height / 2 : height / 2

  return (
    <svg
      role="img"
      aria-label={`Wykres trendu: ${label}`}
      viewBox={`0 0 ${width} ${height}`}
      data-testid="network-metric-sparkline"
      className="h-7 w-24 max-w-full text-primary"
    >
      <title>{title}</title>
      <line
        x1={pad}
        y1={height / 2}
        x2={width - pad}
        y2={height / 2}
        stroke="currentColor"
        strokeOpacity="0.25"
        strokeWidth="1"
        strokeDasharray="2 2"
      />
      {finite ? (
        <>
          <line
            x1={pad}
            y1={y}
            x2={x}
            y2={y}
            stroke="currentColor"
            strokeWidth="2"
            strokeLinecap="round"
          />
          <circle cx={x} cy={y} r="2.5" fill="currentColor" />
        </>
      ) : null}
    </svg>
  )
}

function availabilityText(available: boolean, availableLabel: string): string {
  return available ? `${availableLabel}: dostępne` : `${availableLabel}: brak`
}

export function OutagesSection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)

  const countryField = useDebouncedUrlField({
    urlValue: value.outagesCountry ?? '',
    onCommit: (next) => {
      const canonical = next.trim().toUpperCase()
      writeSearch({
        ...value,
        outagesCountry: /^[A-Z]{2}$/.test(canonical) ? canonical : null,
        page: 1,
      })
    },
    normalize: (next) => {
      const canonical = next.trim().toUpperCase()
      if (canonical === '') {
        return ''
      }
      return /^[A-Z]{2}$/.test(canonical) ? canonical : null
    },
  })
  const asnField = useDebouncedUrlField({
    urlValue: value.outagesAsn !== null ? String(value.outagesAsn) : '',
    onCommit: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        writeSearch({ ...value, outagesAsn: null, page: 1 })
        return
      }
      const parsed = Number(trimmed)
      if (
        Number.isSafeInteger(parsed) &&
        parsed >= 1 &&
        parsed <= 4_294_967_295
      ) {
        writeSearch({ ...value, outagesAsn: parsed, page: 1 })
      }
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      if (!/^\d+$/.test(trimmed)) {
        return null
      }
      const parsed = Number(trimmed)
      if (
        !Number.isSafeInteger(parsed) ||
        parsed < 1 ||
        parsed > 4_294_967_295
      ) {
        return null
      }
      return String(parsed)
    },
  })

  function updateDate(
    field: 'outagesFrom' | 'outagesTo',
    next: string,
  ) {
    const trimmed = next.trim()
    if (trimmed !== '' && !isValidIsoDate(trimmed)) {
      return
    }
    writeSearch({
      ...value,
      [field]: trimmed === '' ? null : trimmed,
      page: 1,
    })
  }

  const outagesParams = useMemo(
    () => ({
      country: value.outagesCountry ?? undefined,
      asn: value.outagesAsn ?? undefined,
      from: value.outagesFrom ?? undefined,
      to: value.outagesTo ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: 0,
    }),
    [
      value.outagesAsn,
      value.outagesCountry,
      value.outagesFrom,
      value.outagesTo,
    ],
  )
  const analyticsParams = useMemo(
    () => ({
      country: value.outagesCountry ?? undefined,
      from: value.outagesFrom ?? undefined,
      to: value.outagesTo ?? undefined,
    }),
    [value.outagesCountry, value.outagesFrom, value.outagesTo],
  )
  const ixpTrafficParams = useMemo(
    () => ({
      from: value.outagesFrom ?? undefined,
      to: value.outagesTo ?? undefined,
      limit: NETWORK_PAGE_SIZE,
    }),
    [value.outagesFrom, value.outagesTo],
  )

  const analyticsQuery = useNetworkOutageAnalytics(analyticsParams)
  const outagesQuery = useNetworkOutages(outagesParams)
  const ixpTrafficQuery = useNetworkIxpTraffic(ixpTrafficParams)

  const analytics = analyticsQuery.data
  const outages = outagesQuery.data?.items ?? []
  const ixpTraffic = ixpTrafficQuery.data
  const ixpSamples = ixpTraffic?.samples ?? []

  const queries = [analyticsQuery, outagesQuery, ixpTrafficQuery]
  const firstError = queries.find((query) => query.isError)?.error

  const pendingSourceNames = useMemo(() => {
    const seen = new Set<string>()
    const names: string[] = []
    for (const source of analytics?.freshness ?? []) {
      if (!isNetworkSourcePending(source)) continue
      const label = outageSourceLabel(source.key)
      if (!seen.has(label)) {
        seen.add(label)
        names.push(label)
      }
    }
    return names
  }, [analytics])

  const attributionLinks = (analytics?.freshness ?? [])
    .map((source) => ({
      key: source.key,
      name: source.name,
      href: safeExternalUrl(source.terms_url),
    }))
    .filter((item) => item.href !== null)

  const showIxpPendingNotice = analytics
    ? analytics.notices.includes(IXP_TRAFFIC_PENDING_NOTE)
    : true
  const ixpUnavailable =
    !ixpTraffic ||
    !ixpTraffic.available ||
    !analytics ||
    !analytics.ixp_traffic_available

  const hasActiveFilters =
    value.outagesCountry !== null ||
    value.outagesAsn !== null ||
    value.outagesFrom !== null ||
    value.outagesTo !== null

  function clearFilters() {
    countryField.reset('')
    asnField.reset('')
    writeSearch({
      ...value,
      outagesCountry: null,
      outagesAsn: null,
      outagesFrom: null,
      outagesTo: null,
      page: 1,
    })
  }

  function retryAll() {
    return Promise.all(
      queries.map((query) => query.refetch({ throwOnError: true })),
    )
  }

  const outageColumns: DataTableColumn<NetworkOutageEventSummary>[] = [
    {
      id: 'title',
      header: 'Zdarzenie',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">{row.title}</span>
          {row.city_name ? (
            <span className="text-xs break-words text-muted-foreground">
              {row.city_name}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: 'scope',
      header: 'Zakres',
      mobile: 'meta',
      cell: (row) => outageScopeLabel(row.scope),
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: (row) => row.country_code ?? 'Brak danych',
    },
    {
      id: 'asn',
      header: 'ASN',
      mobile: 'meta',
      cell: (row) =>
        row.asn !== null ? formatAsn(row.asn) : 'Brak danych',
    },
    {
      id: 'severity',
      header: 'Ważność',
      mobile: 'meta',
      cell: (row) =>
        row.severity ? outageSeverityLabel(row.severity) : 'Brak danych',
    },
    {
      id: 'detected',
      header: 'Wykryto',
      mobile: 'meta',
      cell: (row) => formatDateTime(row.detected_at),
    },
    {
      id: 'window',
      header: 'Początek – koniec',
      mobile: 'body',
      cell: (row) => formatOutageWindow(row.started_at, row.ended_at),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'body',
      cell: (row) => {
        const href = safeExternalUrl(row.source_url)
        return (
          <div className="flex min-w-0 flex-col items-start gap-1">
            <span className="break-words">
              {outageSourceLabel(row.source_key)}
            </span>
            {href ? (
              <a
                href={href}
                target="_blank"
                rel="noopener noreferrer"
                aria-label={`Zobacz źródło: ${row.title}`}
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-8 items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
              >
                Zobacz źródło
              </a>
            ) : null}
          </div>
        )
      },
    },
  ]

  const metricColumns: DataTableColumn<NetworkMetricSummary>[] = [
    {
      id: 'metric',
      header: 'Wskaźnik',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">
            {networkMetricLabel(row.metric)}
          </span>
          {row.metric === 'ANOMALY_INDEX' ? (
            <span className="text-xs break-words text-muted-foreground">
              {outageSourceLabel('OONI')}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: 'latest',
      header: 'Najnowsza wartość',
      mobile: 'body',
      cell: (row) => (
        <span className="font-medium whitespace-nowrap tabular-nums">
          {formatNetworkMetricValue(row.latest_value, row.unit)}
        </span>
      ),
    },
    {
      id: 'unit',
      header: 'Jednostka',
      mobile: 'meta',
      cell: (row) => metricUnitLabel(row.unit),
    },
    {
      id: 'points',
      header: 'Punkty',
      mobile: 'meta',
      cell: (row) => formatCount(row.points),
    },
    {
      id: 'periodEnd',
      header: 'Koniec okresu',
      mobile: 'meta',
      cell: (row) => formatDate(row.latest_period_end),
    },
    {
      id: 'trend',
      header: 'Trend',
      mobile: 'body',
      cell: (row) => (
        <MetricSparkline
          label={networkMetricLabel(row.metric)}
          value={row.latest_value}
          unit={row.unit}
          points={row.points}
        />
      ),
    },
  ]

  const countryColumns: DataTableColumn<NetworkOutageCountryStats>[] = [
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">
            {row.country_name_pl}
          </span>
          <span className="text-xs text-muted-foreground">
            {row.country_code}
          </span>
        </div>
      ),
    },
    {
      id: 'outages',
      header: 'Awarie',
      mobile: 'meta',
      cell: (row) => formatCount(row.outages),
    },
    {
      id: 'asns',
      header: 'ASN',
      mobile: 'meta',
      cell: (row) => formatCount(row.asns),
    },
    {
      id: 'metricPoints',
      header: 'Punkty metryk',
      mobile: 'meta',
      cell: (row) => formatCount(row.metric_points),
    },
  ]

  const ixpColumns: DataTableColumn<NetworkIxpTrafficSummary>[] = [
    {
      id: 'ixp',
      header: 'IXP',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-words">
          {row.ixp_name?.trim() || row.ixp_external_id || 'Brak danych'}
        </span>
      ),
    },
    {
      id: 'metric',
      header: 'Wskaźnik',
      mobile: 'meta',
      cell: (row) => ixpTrafficMetricLabel(row.metric),
    },
    {
      id: 'period',
      header: 'Okres',
      mobile: 'body',
      cell: (row) =>
        `${formatDate(row.period_start)} – ${formatDate(row.period_end)}`,
    },
    {
      id: 'value',
      header: 'Wartość',
      mobile: 'body',
      cell: (row) => (
        <span className="font-medium whitespace-nowrap tabular-nums">
          {formatIxpTrafficGbps(row.value)}
        </span>
      ),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'meta',
      cell: (row) => outageSourceLabel(row.source_key),
    },
    {
      id: 'kind',
      header: 'Rodzaj',
      mobile: 'meta',
      cell: (row) => ixpSampleKindLabel(row.sample_kind),
    },
  ]

  return (
    <div data-testid="network-outages" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Awarie i ruch</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote testId="network-outages-sample-note">
          {CLOUDFLARE_RADAR_SAMPLE_NOTE}
        </NetworkNote>
        <NetworkNote testId="network-outages-ooni-note">
          {OONI_ANOMALY_NOTE}
        </NetworkNote>
        {pendingSourceNames.length > 0 ? (
          <NetworkNote
            tone="warning"
            testId="network-outages-pending-sources-note"
          >
            {`Źródła oczekujące na zgodę/weryfikację: ${pendingSourceNames.join(', ')} — dane nie są wyświetlane.`}
          </NetworkNote>
        ) : null}
        <NetworkNote testId="network-outages-attribution">
          {OUTAGES_ATTRIBUTION}
        </NetworkNote>
        {attributionLinks.length > 0 ? (
          <div className="flex min-w-0 flex-wrap gap-x-4 gap-y-1">
            {attributionLinks.map((link) => (
              <a
                key={link.key}
                href={link.href ?? undefined}
                target="_blank"
                rel="noopener noreferrer"
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
              >
                {`Warunki użycia: ${link.name}`}
              </a>
            ))}
          </div>
        ) : null}
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <Field
          id="network-outages-country"
          label="Kraj (ISO2)"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={countryField.value.toUpperCase()}
              placeholder="np. PL, DE"
              autoComplete="off"
              onChange={(event) =>
                countryField.onChange(event.target.value.toUpperCase())
              }
            />
          )}
        </Field>
        <Field
          id="network-outages-asn"
          label="ASN"
          className="min-w-0 flex-1 basis-full sm:basis-36"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={asnField.value}
              placeholder="np. 64500"
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => asnField.onChange(event.target.value)}
            />
          )}
        </Field>
        <Field
          id="network-outages-from"
          label="Data od"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="date"
              value={value.outagesFrom ?? ''}
              autoComplete="off"
              onChange={(event) =>
                updateDate('outagesFrom', event.target.value)
              }
            />
          )}
        </Field>
        <Field
          id="network-outages-to"
          label="Data do"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="date"
              value={value.outagesTo ?? ''}
              autoComplete="off"
              onChange={(event) => updateDate('outagesTo', event.target.value)}
            />
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={analyticsQuery.isPending}
        isError={queries.some((query) => query.isError)}
        error={firstError}
        onRetry={retryAll}
        errorFallback="Nie udało się pobrać danych o awariach i ruchu."
        isEmpty={
          !analyticsQuery.isPending &&
          !queries.some((query) => query.isError) &&
          analytics?.gated === true
        }
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Dane o awariach i ruchu są niedostępne"
            description={NETWORK_GATED_NOTE}
          />
        }
      >
        {analytics && !analytics.gated ? (
          <div className="flex min-w-0 flex-col gap-5">
            <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-5">
              <KpiCard
                label="Awarie"
                value={formatCount(analytics.totals.outages)}
                testId="network-outages-kpi-outages"
              />
              <KpiCard
                label="Kraje"
                value={formatCount(analytics.totals.countries)}
                testId="network-outages-kpi-countries"
              />
              <KpiCard
                label="ASN"
                value={formatCount(analytics.totals.asns)}
                testId="network-outages-kpi-asns"
              />
              <KpiCard
                label="Punkty metryk"
                value={formatCount(analytics.totals.metric_points)}
                testId="network-outages-kpi-metric-points"
              />
              <KpiCard
                label="Próbki IXP"
                value={formatCount(analytics.ixp_samples.length)}
                testId="network-outages-kpi-ixp-samples"
              />
            </div>

            <div
              data-testid="network-outages-flags"
              className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-muted-foreground"
            >
              <span>Dostępność danych:</span>
              <StatusBadge
                tone={analytics.outages_available ? 'success' : 'warning'}
              >
                {availabilityText(
                  analytics.outages_available,
                  'Awarie',
                )}
              </StatusBadge>
              <StatusBadge
                tone={analytics.metrics_available ? 'success' : 'warning'}
              >
                {availabilityText(
                  analytics.metrics_available,
                  'Metryki',
                )}
              </StatusBadge>
              <StatusBadge
                tone={analytics.ixp_traffic_available ? 'success' : 'warning'}
              >
                {availabilityText(
                  analytics.ixp_traffic_available,
                  'Ruch IXP',
                )}
              </StatusBadge>
            </div>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Awarie</SectionHeading>
              <QueryState
                isPending={outagesQuery.isPending}
                isError={false}
                error={null}
                isEmpty={
                  !outagesQuery.isPending &&
                  (outages.length === 0 || !analytics.outages_available)
                }
                loading={<LoadingState variant="table" />}
                empty={
                  !analytics.outages_available ? (
                    <EmptyState
                      title="Brak dostępnego źródła awarii."
                      description="Źródła awarii są niedostępne lub oczekują na zgodę — dane nie są wyświetlane."
                    />
                  ) : (
                    <EmptyState title="Brak awarii w wybranych filtrach." />
                  )
                }
              >
                <div className="min-w-0">
                  <DataTable
                    rows={outages}
                    columns={outageColumns}
                    rowKey={(row) => row.id}
                    rowTestId={() => 'network-outage-row'}
                    ariaLabel="Awarie sieci — zdarzenia"
                  />
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Metryki jakości i ruchu</SectionHeading>
              <QueryState
                isPending={false}
                isError={false}
                error={null}
                isEmpty={
                  analytics.by_metric.length === 0 ||
                  !analytics.metrics_available
                }
                empty={
                  !analytics.metrics_available ? (
                    <EmptyState
                      title="Brak dostępnego źródła metryk."
                      description="Źródła metryk są niedostępne lub oczekują na zgodę — dane nie są wyświetlane."
                    />
                  ) : (
                    <EmptyState title="Brak metryk w wybranych filtrach." />
                  )
                }
              >
                <div
                  data-testid="network-metric-table"
                  className="min-w-0"
                >
                  <DataTable
                    rows={analytics.by_metric}
                    columns={metricColumns}
                    rowKey={(row) => `${row.metric}-${row.unit}`}
                    rowTestId={() => 'network-metric-row'}
                    ariaLabel="Metryki jakości i ruchu — podsumowanie"
                  />
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Kraje</SectionHeading>
              <div data-testid="network-outage-country-table" className="min-w-0">
                <DataTable
                  rows={analytics.by_country}
                  columns={countryColumns}
                  rowKey={(row) => row.country_code}
                  rowTestId={() => 'network-outage-country-row'}
                  ariaLabel="Kraje — awarie i metryki"
                  empty={
                    <EmptyState title="Brak krajów w wybranych filtrach." />
                  }
                />
              </div>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Ruch IXP</SectionHeading>
              <NetworkNote testId="network-outages-pch-note">
                {PCH_TRAFFIC_UNIT_NOTE}
              </NetworkNote>
              {showIxpPendingNotice ? (
                <NetworkNote
                  tone="warning"
                  testId="network-outages-ixp-pending-note"
                >
                  {IXP_TRAFFIC_PENDING_NOTE}
                </NetworkNote>
              ) : null}
              <QueryState
                isPending={ixpTrafficQuery.isPending}
                isError={false}
                error={null}
                isEmpty={
                  !ixpTrafficQuery.isPending &&
                  (ixpUnavailable || ixpSamples.length === 0)
                }
                loading={<LoadingState variant="table" />}
                empty={
                  ixpUnavailable ? (
                    <EmptyState
                      title="Brak dostępnego źródła ruchu IXP."
                      description="Brak zatwierdzonego źródła publicznych statystyk IXP — dane nie są wyświetlane."
                    />
                  ) : (
                    <EmptyState title="Brak próbek ruchu IXP w wybranych filtrach." />
                  )
                }
              >
                <div
                  data-testid="network-ixp-traffic-table"
                  className="min-w-0"
                >
                  <DataTable
                    rows={ixpSamples}
                    columns={ixpColumns}
                    rowKey={(row) =>
                      `${row.source_key}-${row.ixp_external_id}-${row.metric}-${row.period_start}-${row.period_end}`
                    }
                    rowTestId={() => 'network-ixp-traffic-row'}
                    ariaLabel="Ruch IXP — próbki"
                  />
                </div>
              </QueryState>
            </section>
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
