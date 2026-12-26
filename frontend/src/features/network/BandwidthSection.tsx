import { useMemo, type ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount, safeExternalUrl } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type {
  CountryBandwidthPoint,
  DeclaredIxpCapacityRow,
  MeasuredPerformanceSample,
} from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  BANDWIDTH_ATTRIBUTION,
  COUNTRY_BANDWIDTH_METRIC_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_GATED_NOTE,
  bandwidthIndicatorLabel,
  bandwidthSourceLabel,
  formatSpeedMbps,
  networkKindLabel,
} from './network'
import {
  BANDWIDTH_SOURCES,
  NETWORK_KINDS,
  networkSearchCodec,
} from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkBandwidth } from './useNetwork'

const ALL = 'all'

const UNAVAILABLE_MESSAGE = 'Brak danych dla wybranych filtrów lub źródła'

const BANDWIDTH_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 2,
  useGrouping: false,
})

function formatBandwidthNumber(value: number | null): string {
  if (value === null || !Number.isFinite(value)) {
    return 'Brak danych'
  }
  return BANDWIDTH_NUMBER_FORMAT.format(value)
}

function formatMeasuredSpeed(value: number | null): string {
  if (value === null || !Number.isFinite(value)) {
    return 'Brak danych'
  }
  return formatSpeedMbps(value)
}

function formatLatency(value: number | null): string {
  if (value === null || !Number.isFinite(value)) {
    return 'Brak danych'
  }
  return `${BANDWIDTH_NUMBER_FORMAT.format(value)} ms`
}

function countryBandwidthUnitLabel(unit: string): string {
  switch (unit.trim()) {
    case 'Mbps':
      return 'Mbps'
    case 'bps_per_user':
      return 'bit/s/użytkownika'
    default:
      return 'Brak danych'
  }
}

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

const ixpColumns: DataTableColumn<DeclaredIxpCapacityRow>[] = [
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'title',
    cell: (row) => <span className="font-medium break-words">{row.name}</span>,
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (row) => row.city_name ?? 'Brak danych',
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (row) => row.country_code ?? 'Brak danych',
  },
  {
    id: 'speed',
    header: 'Gb/s',
    mobile: 'body',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium">
          {formatSpeedMbps(row.declared_speed_mbps)}
        </span>
        <span className="text-xs text-muted-foreground">
          {`Operacyjna: ${formatSpeedMbps(row.operational_speed_mbps)}`}
        </span>
      </div>
    ),
  },
  {
    id: 'ports',
    header: 'Porty',
    mobile: 'body',
    cell: (row) =>
      `${formatCount(row.declared_port_count)} (operacyjne: ${formatCount(row.operational_port_count)})`,
  },
]

const countryColumns: DataTableColumn<CountryBandwidthPoint>[] = [
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'title',
    cell: (row) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{row.country_name_pl}</span>
        <span className="text-xs text-muted-foreground">{row.country_code}</span>
      </div>
    ),
  },
  {
    id: 'year',
    header: 'Rok',
    mobile: 'meta',
    cell: (row) => String(row.year),
  },
  {
    id: 'indicator',
    header: 'Wskaźnik',
    mobile: 'body',
    cell: (row) => bandwidthIndicatorLabel(row.indicator),
  },
  {
    id: 'value',
    header: 'Wartość',
    mobile: 'meta',
    cell: (row) => formatBandwidthNumber(row.value),
  },
  {
    id: 'unit',
    header: 'Jednostka',
    mobile: 'meta',
    cell: (row) => countryBandwidthUnitLabel(row.unit),
  },
]

const measuredColumns: DataTableColumn<MeasuredPerformanceSample>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => bandwidthSourceLabel(row.source_key),
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (row) => row.country_code,
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (row) => row.city_name ?? 'Brak danych',
  },
  {
    id: 'operator',
    header: 'Operator',
    mobile: 'meta',
    cell: (row) => row.operator_name ?? 'Brak danych',
  },
  {
    id: 'kind',
    header: 'Typ',
    mobile: 'meta',
    cell: (row) => networkKindLabel(row.network_kind),
  },
  {
    id: 'period',
    header: 'Okres',
    mobile: 'body',
    cell: (row) => `${row.period_start} – ${row.period_end}`,
  },
  {
    id: 'samples',
    header: 'Próbki',
    mobile: 'meta',
    cell: (row) => formatCount(row.sample_count),
  },
  {
    id: 'download',
    header: 'Mediana pobierania',
    mobile: 'body',
    cell: (row) => formatMeasuredSpeed(row.median_download_mbps),
  },
  {
    id: 'upload',
    header: 'Mediana wysyłania',
    mobile: 'body',
    cell: (row) => formatMeasuredSpeed(row.median_upload_mbps),
  },
  {
    id: 'latency',
    header: 'Opóźnienie',
    mobile: 'body',
    cell: (row) => formatLatency(row.median_latency_ms),
  },
]

export function BandwidthSection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const yearField = useDebouncedUrlField({
    urlValue: value.year !== null ? String(value.year) : '',
    onCommit: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        writeSearch({ ...value, year: null, page: 1 })
        return
      }
      const parsed = Number(trimmed)
      if (
        Number.isSafeInteger(parsed) &&
        parsed >= 2000 &&
        parsed <= 2100
      ) {
        writeSearch({ ...value, year: parsed, page: 1 })
      }
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      return /^\d{1,4}$/.test(trimmed) ? trimmed : null
    },
  })
  const cityField = useDebouncedUrlField({
    urlValue:
      value.measuredCity !== null ? String(value.measuredCity) : '',
    onCommit: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        writeSearch({ ...value, measuredCity: null, page: 1 })
        return
      }
      const parsed = Number(trimmed)
      if (Number.isSafeInteger(parsed) && parsed >= 1) {
        writeSearch({ ...value, measuredCity: parsed, page: 1 })
      }
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      return /^\d+$/.test(trimmed) ? trimmed : null
    },
  })

  const params = useMemo(
    () => ({
      country: value.country ?? undefined,
      city_id: value.measuredCity ?? undefined,
      source: value.bwSource ?? undefined,
      network_kind: value.networkKind ?? undefined,
      year: value.year ?? undefined,
      limit: NETWORK_PAGE_SIZE,
    }),
    [
      value.bwSource,
      value.country,
      value.measuredCity,
      value.networkKind,
      value.year,
    ],
  )

  const { data, isPending, isError, error, refetch } =
    useNetworkBandwidth(params)
  const hasActiveFilters =
    value.country !== null ||
    value.year !== null ||
    value.bwSource !== null ||
    value.networkKind !== null ||
    value.measuredCity !== null ||
    yearField.value.trim() !== '' ||
    cityField.value.trim() !== ''

  function clearFilters() {
    yearField.reset('')
    cityField.reset('')
    writeSearch({
      ...value,
      country: null,
      year: null,
      bwSource: null,
      networkKind: null,
      measuredCity: null,
      page: 1,
    })
  }

  const gated = data?.gated === true
  const sourceScope = value.bwSource
  const declaredAvailable = Boolean(
    data?.declared_ixp_available &&
      (sourceScope === null || sourceScope === 'PEERINGDB'),
  )
  const countryAvailable = Boolean(
    data?.country_bandwidth_available &&
      (sourceScope === null ||
        sourceScope === 'WORLD_BANK_BANDWIDTH' ||
        sourceScope === 'ITU_DATAHUB_BANDWIDTH'),
  )
  const measuredAvailable = Boolean(
    data?.measured_available &&
      (sourceScope === null ||
        sourceScope === 'MLAB_NDT' ||
        sourceScope === 'OOKLA_OPEN'),
  )

  const attributionLinks = (data?.freshness ?? [])
    .map((source) => ({
      key: source.key,
      name: source.name,
      href: safeExternalUrl(source.terms_url),
    }))
    .filter((item) => item.href !== null)

  return (
    <div
      data-testid="network-bandwidth"
      className="flex min-w-0 flex-col gap-4"
    >
      <NetworkSectionHeading>Przepustowość</NetworkSectionHeading>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-bandwidth-source"
          label="Źródło"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.bwSource ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  bwSource:
                    next === ALL ? null : (next as typeof value.bwSource),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr źródła przepustowości"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie źródła</SelectItem>
                {BANDWIDTH_SOURCES.map((source) => (
                  <SelectItem key={source} value={source}>
                    {bandwidthSourceLabel(source)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-bandwidth-kind"
          label="Typ sieci"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.networkKind ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  networkKind:
                    next === ALL ? null : (next as typeof value.networkKind),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr typu sieci"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie typy</SelectItem>
                {NETWORK_KINDS.map((kind) => (
                  <SelectItem key={kind} value={kind}>
                    {networkKindLabel(kind)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-bandwidth-year"
          label="Rok"
          className="min-w-0 flex-1 basis-full sm:basis-32"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={yearField.value}
              placeholder="np. 2024"
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => yearField.onChange(event.target.value)}
            />
          )}
        </Field>
        <Field
          id="network-bandwidth-city"
          label="Miasto (ID)"
          className="min-w-0 flex-1 basis-full sm:basis-32"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={cityField.value}
              placeholder="np. 1"
              inputMode="numeric"
              autoComplete="off"
              onChange={(event) => cityField.onChange(event.target.value)}
            />
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać danych przepustowości."
        isEmpty={!isPending && !isError && gated}
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Dane przepustowości są niedostępne"
            description={NETWORK_GATED_NOTE}
          />
        }
      >
        {data && !gated ? (
          <div className="flex min-w-0 flex-col gap-5">
            <section
              data-testid="network-bandwidth-declared"
              className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
            >
              <h3 className="text-base font-semibold break-words">
                Deklarowana pojemność portów IXP (PeeringDB)
              </h3>
              {declaredAvailable ? (
                <>
                  <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-5">
                    <KpiCard
                      label="Deklarowana pojemność"
                      value={formatSpeedMbps(
                        data.declared_ixp.total_declared_speed_mbps,
                      )}
                      testId="network-bandwidth-declared-total"
                    />
                    <KpiCard
                      label="Pojemność operacyjna"
                      value={formatSpeedMbps(
                        data.declared_ixp.total_operational_speed_mbps,
                      )}
                      testId="network-bandwidth-operational-total"
                    />
                    <KpiCard
                      label="Porty deklarowane"
                      value={formatCount(
                        data.declared_ixp.total_declared_port_count,
                      )}
                      testId="network-bandwidth-declared-ports"
                    />
                    <KpiCard
                      label="Porty operacyjne"
                      value={formatCount(
                        data.declared_ixp.total_operational_port_count,
                      )}
                      testId="network-bandwidth-operational-ports"
                    />
                    <KpiCard
                      label="Liczba IXP"
                      value={formatCount(data.declared_ixp.ixp_count)}
                      testId="network-bandwidth-ixp-count"
                    />
                  </div>
                  <DataTable
                    rows={data.declared_ixp.top_ixps}
                    columns={ixpColumns}
                    rowKey={(row) => row.ixp_id}
                    rowTestId={() => 'network-bandwidth-ixp-row'}
                    ariaLabel="Top IXP według deklarowanej pojemności portów"
                    empty={<EmptyState title={UNAVAILABLE_MESSAGE} />}
                  />
                </>
              ) : (
                <EmptyState title={UNAVAILABLE_MESSAGE} />
              )}
              <NetworkNote>{DECLARED_IXP_METRIC_NOTE}</NetworkNote>
            </section>

            <section
              data-testid="network-bandwidth-country"
              className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
            >
              <h3 className="text-base font-semibold break-words">
                Międzynarodowa przepustowość krajowa (ITU/World Bank)
              </h3>
              {countryAvailable ? (
                <DataTable
                  rows={data.country_bandwidth}
                  columns={countryColumns}
                  rowKey={(row) =>
                    `${row.country_code}-${row.year}-${row.indicator}`
                  }
                  rowTestId={() => 'network-bandwidth-country-row'}
                  ariaLabel="Międzynarodowa przepustowość krajowa"
                  empty={<EmptyState title={UNAVAILABLE_MESSAGE} />}
                />
              ) : (
                <EmptyState title={UNAVAILABLE_MESSAGE} />
              )}
              <NetworkNote>{COUNTRY_BANDWIDTH_METRIC_NOTE}</NetworkNote>
            </section>

            <section
              data-testid="network-bandwidth-measured"
              className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4"
            >
              <h3 className="text-base font-semibold break-words">
                Zmierzona przepustowość i opóźnienie (M-Lab/Ookla)
              </h3>
              {measuredAvailable ? (
                <DataTable
                  rows={data.measured}
                  columns={measuredColumns}
                  rowKey={(row) =>
                    `${row.source_key}-${row.country_code}-${row.city_id ?? 'none'}-${row.network_kind}-${row.period_start}-${row.period_end}-${row.operator_name ?? ''}`
                  }
                  rowTestId={() => 'network-bandwidth-measured-row'}
                  ariaLabel="Zmierzona przepustowość i opóźnienie"
                  empty={<EmptyState title={UNAVAILABLE_MESSAGE} />}
                />
              ) : (
                <EmptyState title={UNAVAILABLE_MESSAGE} />
              )}
              <NetworkNote>{MEASURED_PERF_METRIC_NOTE}</NetworkNote>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <NetworkNote>{BANDWIDTH_ATTRIBUTION}</NetworkNote>
              {attributionLinks.length > 0 ? (
                <div className="flex min-w-0 flex-wrap gap-x-4 gap-y-1">
                  {attributionLinks.map((link) => (
                    <a
                      key={link.key}
                      href={link.href ?? undefined}
                      target="_blank"
                      rel="noopener noreferrer"
                      className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
                    >
                      {`Warunki użycia: ${link.name}`}
                    </a>
                  ))}
                </div>
              ) : null}
            </section>
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
