import { Link } from 'react-router-dom'
import { useMemo, type ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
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
import { formatCount, formatDate, safeExternalUrl } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type {
  NetworkAsnSummary,
  NetworkPeeringEdgeSummary,
  NetworkPrefixSummary,
  NetworkRoutingSourceStats,
  NetworkSource,
} from '@/types/api'

import {
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  NETWORK_GATED_NOTE,
  RELATIONSHIP_LABELS,
  ROUTING_ATTRIBUTION,
  ROUTING_LOGICAL_NOTICE,
  ROUTING_PENDING_NOTE,
  RPKI_STATUS_NOTE,
  formatAsn,
  isNetworkSourcePending,
  networkSourceStatusLabel,
  networkSourceStatusTone,
  relationshipLabel,
  routingSourceLabel,
  rpkiStatusLabel,
} from './network'
import {
  ROUTING_RELATIONSHIPS,
  canonicalizeRoutingPrefix,
  networkSearchCodec,
} from './networkSearch'
import {
  NETWORK_PAGE_SIZE,
  useNetworkAsns,
  useNetworkPeering,
  useNetworkPrefixes,
  useNetworkRoutingAnalytics,
} from './useNetwork'

const ALL = 'all'
const MAX_ASN = 4_294_967_295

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

function observedLabel(value: string | null): string {
  return value ? formatDate(value) : 'Brak danych'
}

function prefixFamilyLabel(af: number): string {
  if (af === 4) return 'IPv4'
  if (af === 6) return 'IPv6'
  return 'Brak danych'
}

interface RoutingSourceRow {
  key: string
  source?: NetworkSource
  stats?: NetworkRoutingSourceStats
  name: string
}

export function RoutingSection() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)

  const countryField = useDebouncedUrlField({
    urlValue: value.routingCountry ?? '',
    onCommit: (next) => {
      const canonical = next.trim().toUpperCase()
      writeSearch({
        ...value,
        routingCountry: /^[A-Z]{2}$/.test(canonical) ? canonical : null,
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
  const searchField = useDebouncedUrlField({
    urlValue: value.q ?? '',
    onCommit: (next) => {
      const trimmed = next.trim()
      writeSearch({ ...value, q: trimmed ? trimmed : null, page: 1 })
    },
    normalize: (next) => next.trim().slice(0, 120),
  })
  const prefixField = useDebouncedUrlField({
    urlValue: value.routingPrefix ?? '',
    onCommit: (next) => {
      const canonical = canonicalizeRoutingPrefix(next)
      writeSearch({
        ...value,
        routingPrefix: canonical,
        page: 1,
      })
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      return canonicalizeRoutingPrefix(trimmed) ?? null
    },
  })
  const asnField = useDebouncedUrlField({
    urlValue: value.routingAsn !== null ? String(value.routingAsn) : '',
    onCommit: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        writeSearch({ ...value, routingAsn: null, page: 1 })
        return
      }
      const parsed = Number(trimmed)
      if (
        Number.isSafeInteger(parsed) &&
        parsed >= 1 &&
        parsed <= MAX_ASN
      ) {
        writeSearch({ ...value, routingAsn: parsed, page: 1 })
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
        parsed > MAX_ASN
      ) {
        return null
      }
      return String(parsed)
    },
  })

  const analyticsParams = useMemo(
    () => ({ country: value.routingCountry ?? undefined }),
    [value.routingCountry],
  )
  const asnParams = useMemo(
    () => ({
      country: value.routingCountry ?? undefined,
      q: value.q ?? undefined,
      relationship: value.routingRelationship ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }),
    [
      value.page,
      value.q,
      value.routingCountry,
      value.routingRelationship,
    ],
  )
  const prefixParams = useMemo(
    () => ({
      prefix: value.routingPrefix ?? undefined,
      origin_asn: value.routingAsn ?? undefined,
      country: value.routingCountry ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: 0,
    }),
    [
      value.routingAsn,
      value.routingCountry,
      value.routingPrefix,
    ],
  )
  const peeringParams = useMemo(
    () => ({
      asn: value.routingAsn ?? undefined,
      relationship: value.routingRelationship ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: 0,
    }),
    [value.routingAsn, value.routingRelationship],
  )

  const analyticsQuery = useNetworkRoutingAnalytics(analyticsParams)
  const asnsQuery = useNetworkAsns(asnParams)
  const prefixesQuery = useNetworkPrefixes(prefixParams)
  const peeringQuery = useNetworkPeering(peeringParams)

  const analytics = analyticsQuery.data
  const asns = asnsQuery.data?.items ?? []
  const asnTotal = asnsQuery.data?.total ?? 0
  const prefixes = prefixesQuery.data?.items ?? []
  const peering = peeringQuery.data?.items ?? []

  const queries = [analyticsQuery, asnsQuery, prefixesQuery, peeringQuery]
  const firstError = queries.find((query) => query.isError)?.error

  const sourceRows = useMemo<RoutingSourceRow[]>(() => {
    if (!analytics) {
      return []
    }
    const freshness = new Map(
      analytics.freshness.map((source) => [source.key, source]),
    )
    const stats = new Map(
      analytics.by_source.map((source) => [source.source_key, source]),
    )
    const keys = [
      ...new Set([
        ...analytics.freshness.map((source) => source.key),
        ...analytics.by_source.map((source) => source.source_key),
      ]),
    ]
    return keys.map((key) => {
      const source = freshness.get(key)
      const stat = stats.get(key)
      return {
        key,
        source,
        stats: stat,
        name: source?.name ?? routingSourceLabel(key),
      }
    })
  }, [analytics])

  const hasPendingSource = Boolean(
    analytics?.freshness.some((source) => isNetworkSourcePending(source)) ||
      analytics?.by_source.some((source) => !source.data_available),
  )

  const attributionLinks = (analytics?.freshness ?? [])
    .map((source) => ({
      key: source.key,
      name: source.name,
      href: safeExternalUrl(source.terms_url),
    }))
    .filter((item) => item.href !== null)

  const hasActiveFilters =
    value.routingCountry !== null ||
    value.q !== null ||
    value.routingRelationship !== null ||
    value.routingPrefix !== null ||
    value.routingAsn !== null

  function clearFilters() {
    countryField.reset('')
    searchField.reset('')
    prefixField.reset('')
    asnField.reset('')
    writeSearch({
      ...value,
      q: null,
      routingCountry: null,
      routingRelationship: null,
      routingPrefix: null,
      routingAsn: null,
      page: 1,
    })
  }

  function retryAll() {
    return Promise.all(
      queries.map((query) => query.refetch({ throwOnError: true })),
    )
  }

  const asnColumns: DataTableColumn<NetworkAsnSummary>[] = [
    {
      id: 'asn',
      header: 'ASN',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium whitespace-nowrap">
          {formatAsn(row.asn)}
        </span>
      ),
    },
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (row) => <span className="break-words">{row.name}</span>,
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: (row) => row.country_code ?? 'Brak danych',
    },
    {
      id: 'operator',
      header: 'Operator',
      mobile: 'body',
      cell: (row) => row.operator_name ?? 'Brak danych',
    },
    {
      id: 'ixp',
      header: 'IXP',
      mobile: 'meta',
      cell: (row) => formatCount(row.ixp_count),
    },
    {
      id: 'cities',
      header: 'Miasta',
      mobile: 'meta',
      cell: (row) => formatCount(row.city_count),
    },
    {
      id: 'prefixV4',
      header: 'Prefiksy IPv4',
      mobile: 'meta',
      cell: (row) => formatCount(row.prefix_count_v4),
    },
    {
      id: 'prefixV6',
      header: 'Prefiksy IPv6',
      mobile: 'meta',
      cell: (row) => formatCount(row.prefix_count_v6),
    },
    {
      id: 'invalidRpki',
      header: 'Nieprawidłowe RPKI',
      mobile: 'meta',
      cell: (row) => formatCount(row.prefix_count_invalid_rpki),
    },
    {
      id: 'sources',
      header: 'Źródła',
      mobile: 'body',
      cell: (row) =>
        row.sources.length > 0
          ? row.sources.map((source) => routingSourceLabel(source)).join(', ')
          : 'Brak danych',
    },
    {
      id: 'observedAt',
      header: 'Obserwowano',
      mobile: 'meta',
      cell: (row) => observedLabel(row.observed_at),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      align: 'right',
      cell: (row) => {
        const detailSearch = networkSearchCodec
          .build({ ...value, tab: 'routing', routingAsn: row.asn })
          .toString()
        return (
          <div className="flex min-w-0 flex-wrap items-center justify-end gap-2">
            <button
              type="button"
              onClick={() =>
                writeSearch({
                  ...value,
                  tab: 'routing',
                  routingAsn: row.asn,
                })
              }
              className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 items-center rounded-md border border-border bg-background px-3 text-xs font-medium text-foreground outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              Szczegóły
            </button>
            <Link
              to={`/network?${detailSearch}`}
              className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-8 items-center rounded-sm text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              Obecność IXP
            </Link>
          </div>
        )
      },
    },
  ]

  const peeringColumns: DataTableColumn<NetworkPeeringEdgeSummary>[] = [
    {
      id: 'from',
      header: 'Od',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium whitespace-nowrap">
            {formatAsn(row.from_asn)}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {row.from_name}
          </span>
        </div>
      ),
    },
    {
      id: 'to',
      header: 'Do',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium whitespace-nowrap">
            {formatAsn(row.to_asn)}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {row.to_name}
          </span>
        </div>
      ),
    },
    {
      id: 'relationship',
      header: 'Relacja',
      mobile: 'meta',
      cell: (row) => relationshipLabel(row.relationship),
    },
    {
      id: 'collectors',
      header: 'Kolektory',
      mobile: 'meta',
      cell: (row) => formatCount(row.collectors_count),
    },
    {
      id: 'observedAt',
      header: 'Obserwowano',
      mobile: 'meta',
      cell: (row) => observedLabel(row.observed_at),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'meta',
      cell: (row) => routingSourceLabel(row.source_key),
    },
  ]

  const prefixColumns: DataTableColumn<NetworkPrefixSummary>[] = [
    {
      id: 'prefix',
      header: 'Prefiks',
      mobile: 'title',
      cell: (row) => (
        <code className="text-xs font-medium break-all">{row.prefix}</code>
      ),
    },
    {
      id: 'family',
      header: 'Rodzina',
      mobile: 'meta',
      cell: (row) => prefixFamilyLabel(row.af),
    },
    {
      id: 'origin',
      header: 'Origin',
      mobile: 'body',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium whitespace-nowrap">
            {row.origin_asn !== null ? formatAsn(row.origin_asn) : 'Brak danych'}
          </span>
          <span className="text-xs break-words text-muted-foreground">
            {row.origin_name ?? 'Brak danych'}
          </span>
        </div>
      ),
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: (row) => row.country_code ?? 'Brak danych',
    },
    {
      id: 'rpki',
      header: 'RPKI',
      mobile: 'meta',
      cell: (row) => rpkiStatusLabel(row.rpki_status),
    },
    {
      id: 'observedAt',
      header: 'Obserwowano',
      mobile: 'meta',
      cell: (row) => observedLabel(row.observed_at),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'meta',
      cell: (row) => routingSourceLabel(row.source_key),
    },
  ]

  const sourceColumns: DataTableColumn<RoutingSourceRow>[] = [
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5">
          <span className="font-medium break-words">{row.name}</span>
          <code className="text-xs break-all text-muted-foreground">
            {row.key}
          </code>
        </div>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (row) =>
        row.source ? (
          <StatusBadge tone={networkSourceStatusTone(row.source)}>
            {networkSourceStatusLabel(row.source)}
          </StatusBadge>
        ) : (
          'Brak danych'
        ),
    },
    {
      id: 'availability',
      header: 'Dane',
      mobile: 'meta',
      cell: (row) => {
        const available =
          row.stats?.data_available ?? row.source?.data_available ?? false
        return available ? (
          <StatusBadge tone="success">Dane dostępne</StatusBadge>
        ) : (
          <StatusBadge tone="warning">Brak danych</StatusBadge>
        )
      },
    },
    {
      id: 'asns',
      header: 'ASN',
      mobile: 'meta',
      cell: (row) => formatCount(row.stats?.asns ?? 0),
    },
    {
      id: 'prefixes',
      header: 'Prefiksy',
      mobile: 'meta',
      cell: (row) => formatCount(row.stats?.prefixes ?? 0),
    },
    {
      id: 'edges',
      header: 'Krawędzie',
      mobile: 'meta',
      cell: (row) => formatCount(row.stats?.edges ?? 0),
    },
    {
      id: 'observations',
      header: 'Obserwacje',
      mobile: 'meta',
      cell: (row) => formatCount(row.stats?.observations ?? 0),
    },
  ]

  return (
    <div data-testid="network-routing" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>ASN i routing</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <div
          role="note"
          data-testid="network-routing-logical-notice"
          className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-xs break-words [overflow-wrap:anywhere] text-muted-foreground"
        >
          {ROUTING_LOGICAL_NOTICE}
        </div>
        {hasPendingSource ? (
          <NetworkNote
            tone="warning"
            testId="network-routing-pending-note"
          >
            {ROUTING_PENDING_NOTE}
          </NetworkNote>
        ) : null}
        <NetworkNote testId="network-routing-attribution">
          {ROUTING_ATTRIBUTION}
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
          id="network-routing-country"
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
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj ASN"
          placeholder="nazwa lub AS<n>"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-56"
        />
        <Field
          id="network-routing-relationship"
          label="Relacja"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.routingRelationship ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  routingRelationship:
                    next === ALL
                      ? null
                      : (next as typeof value.routingRelationship),
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr relacji"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie relacje</SelectItem>
                {ROUTING_RELATIONSHIPS.map((relationship) => (
                  <SelectItem key={relationship} value={relationship}>
                    {RELATIONSHIP_LABELS[relationship]}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="network-routing-prefix"
          label="Prefiks"
          className="min-w-0 flex-1 basis-full sm:basis-56"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              value={prefixField.value}
              placeholder="np. 198.51.100.0/24"
              autoComplete="off"
              onChange={(event) => prefixField.onChange(event.target.value)}
            />
          )}
        </Field>
        <Field
          id="network-routing-asn"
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
      </FilterBar>

      <QueryState
        isPending={analyticsQuery.isPending}
        isError={queries.some((query) => query.isError)}
        error={firstError}
        onRetry={retryAll}
        errorFallback="Nie udało się pobrać danych routingu ASN."
        isEmpty={
          !analyticsQuery.isPending &&
          !queries.some((query) => query.isError) &&
          analytics?.gated === true
        }
        loading={<LoadingState variant="cards" />}
        empty={
          <EmptyState
            title="Dane routingu ASN są niedostępne"
            description={NETWORK_GATED_NOTE}
          />
        }
      >
        {analytics && !analytics.gated ? (
          <div className="flex min-w-0 flex-col gap-5">
            <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-5">
              <KpiCard
                label="ASN"
                value={formatCount(analytics.totals.asns)}
                testId="network-routing-kpi-asns"
              />
              <KpiCard
                label="Prefiksy IPv4"
                value={formatCount(analytics.totals.prefixes_v4)}
                testId="network-routing-kpi-prefixes-v4"
              />
              <KpiCard
                label="Prefiksy IPv6"
                value={formatCount(analytics.totals.prefixes_v6)}
                testId="network-routing-kpi-prefixes-v6"
              />
              <KpiCard
                label="Krawędzie"
                value={formatCount(analytics.totals.edges)}
                testId="network-routing-kpi-edges"
              />
              <KpiCard
                label="Obserwacje"
                value={formatCount(analytics.totals.observations)}
                testId="network-routing-kpi-observations"
              />
            </div>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Lista ASN</SectionHeading>
              <QueryState
                isPending={asnsQuery.isPending}
                isError={false}
                error={null}
                isEmpty={!asnsQuery.isPending && asns.length === 0}
                loading={<LoadingState variant="table" />}
                empty={
                  <EmptyState title="Brak ASN w wybranych filtrach." />
                }
              >
                <div
                  data-testid="network-routing-asn-table"
                  className="flex min-w-0 flex-col gap-3"
                >
                  <DataTable
                    rows={asns}
                    columns={asnColumns}
                    rowKey={(row) => row.id}
                    rowTestId={() => 'network-asn-row'}
                    ariaLabel="ASN — logiczna topologia BGP"
                  />
                  {asnTotal > 0 && asns.length > 0 ? (
                    <Pagination
                      page={value.page}
                      pageCount={Math.max(
                        1,
                        Math.ceil(asnTotal / NETWORK_PAGE_SIZE),
                      )}
                      total={asnTotal}
                      onPageChange={(page) =>
                        writeSearch({ ...value, page })
                      }
                      disabled={asnsQuery.isFetching}
                    />
                  ) : null}
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Połączenia peeringowe</SectionHeading>
              <QueryState
                isPending={peeringQuery.isPending}
                isError={false}
                error={null}
                isEmpty={!peeringQuery.isPending && peering.length === 0}
                loading={<LoadingState variant="table" />}
                empty={
                  <EmptyState title="Brak połączeń peeringowych w wybranych filtrach." />
                }
              >
                <div
                  data-testid="network-routing-peering-table"
                  className="min-w-0"
                >
                  <DataTable
                    rows={peering}
                    columns={peeringColumns}
                    rowKey={(row) =>
                      `${row.source_key}-${row.from_asn}-${row.to_asn}-${row.relationship}-${row.observed_at}`
                    }
                    rowTestId={() => 'network-routing-peering-row'}
                    ariaLabel="Połączenia peeringowe — logiczna topologia BGP"
                  />
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Prefiksy</SectionHeading>
              <NetworkNote testId="network-routing-rpki-note">
                {RPKI_STATUS_NOTE}
              </NetworkNote>
              <QueryState
                isPending={prefixesQuery.isPending}
                isError={false}
                error={null}
                isEmpty={!prefixesQuery.isPending && prefixes.length === 0}
                loading={<LoadingState variant="table" />}
                empty={
                  <EmptyState title="Brak prefiksów w wybranych filtrach." />
                }
              >
                <div
                  data-testid="network-routing-prefix-table"
                  className="min-w-0"
                >
                  <DataTable
                    rows={prefixes}
                    columns={prefixColumns}
                    rowKey={(row) =>
                      `${row.prefix}-${row.origin_asn ?? 'none'}-${row.source_key}-${row.observed_at}`
                    }
                    rowTestId={() => 'network-routing-prefix-row'}
                    ariaLabel="Prefiksy — logiczna topologia BGP"
                  />
                </div>
              </QueryState>
            </section>

            <section className="flex min-w-0 flex-col gap-2">
              <SectionHeading>Źródła routingu</SectionHeading>
              <div data-testid="network-routing-sources" className="min-w-0">
                <DataTable
                  rows={sourceRows}
                  columns={sourceColumns}
                  rowKey={(row) => row.key}
                  rowTestId={() => 'network-routing-source-row'}
                  ariaLabel="Źródła i świeżość danych routingu"
                  empty={<EmptyState title="Brak danych o źródłach routingu." />}
                />
              </div>
            </section>
          </div>
        ) : null}
      </QueryState>
    </div>
  )
}
