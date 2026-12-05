import { Search } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BroadcastSite } from '@/types/api'

import { OPEN_DATA_PAGE_SIZE, useDebouncedValue } from '../open-data/useOpenData'
import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  DAB_PROCESSED_NOTE,
  DAB_SCOPE_FILTERS,
  DAB_SOURCE_LINK_LABEL,
  DAB_SOURCE_URL,
  DAB_VOIVODESHIPS,
  dabNetworkScope,
  dabScopeLabel,
} from './dab'
import { useDabNetworks, useDabSites, useDabSummary } from './useDab'

const ALL = 'ALL'

/** The scope filter needs the complete site set; the source has ~99 sites. */
const SCOPE_FILTER_LIMIT = 200

function FilterSelect({
  label,
  ariaLabel,
  value,
  onChange,
  children,
}: {
  label: string
  ariaLabel: string
  value: string
  onChange: (value: string) => void
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">{label}</span>
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger aria-label={ariaLabel} className="w-56">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>{children}</SelectContent>
      </Select>
    </div>
  )
}

function SearchField({
  value,
  onChange,
}: {
  value: string
  onChange: (value: string) => void
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">Szukaj</span>
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          type="search"
          aria-label="Szukaj stacji DAB+"
          placeholder="nazwa, miasto, adres lub UKE ID"
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className="w-72 pl-8"
        />
      </div>
    </div>
  )
}

function SitesTable({ sites }: { sites: BroadcastSite[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="dab-table">
        <TableHeader>
          <TableRow>
            <TableHead>Stacja</TableHead>
            <TableHead>Województwo</TableHead>
            <TableHead>Sieci</TableHead>
            <TableHead>Bloki</TableHead>
            <TableHead className="text-right">Nadajniki</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sites.map((site) => (
            <TableRow key={site.id} data-testid="dab-site-row">
              <TableCell>
                <div className="flex max-w-96 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{site.name}</span>
                  <span className="text-xs text-muted-foreground">
                    {site.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{site.voivodeship ?? EMPTY_VALUE}</TableCell>
              <TableCell>
                <div className="flex max-w-72 flex-wrap gap-1">
                  {site.networks.length > 0
                    ? site.networks.map((network) => (
                        <Badge key={network} variant="outline">
                          {network}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell>
                <div className="flex flex-wrap gap-1">
                  {site.blocks.length > 0
                    ? site.blocks.map((block) => (
                        <Badge key={block} variant="secondary">
                          {block}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell className="text-right">
                {formatCount(site.transmitter_count)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function Summary({
  summary,
}: {
  summary: ReturnType<typeof useDabSummary>['data']
}) {
  if (!summary) {
    return null
  }

  const stale = summary.stale || summary.source?.stale === true

  return (
    <div
      data-testid="dab-summary"
      className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border bg-card/60 px-3 py-2 text-sm"
    >
      <span>{`Sieci: ${formatCount(summary.network_count)}`}</span>
      <span>{`Stacje: ${formatCount(summary.site_count)}`}</span>
      <span>{`Nadajniki: ${formatCount(summary.transmitter_count)}`}</span>
      <span className="text-muted-foreground">
        {`Stan danych: ${formatDateTime(summary.as_of)}`}
      </span>
      {stale ? (
        <Badge variant="destructive">Dane nieaktualne</Badge>
      ) : (
        <Badge variant="success">Dane aktualne</Badge>
      )}
    </div>
  )
}

function Pagination({
  total,
  offset,
  isFetching,
  onOffsetChange,
}: {
  total: number
  offset: number
  isFetching: boolean
  onOffsetChange: (offset: number) => void
}) {
  const pageCount = Math.max(1, Math.ceil(total / OPEN_DATA_PAGE_SIZE))
  const page = Math.floor(offset / OPEN_DATA_PAGE_SIZE) + 1
  const canGoPrevious = offset > 0
  const canGoNext = offset + OPEN_DATA_PAGE_SIZE < total

  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <span className="text-xs text-muted-foreground">
        {isFetching ? 'Ładowanie…' : `Łącznie: ${formatCount(total)}`}
      </span>
      <div className="flex items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canGoPrevious || isFetching}
          onClick={() =>
            onOffsetChange(Math.max(0, offset - OPEN_DATA_PAGE_SIZE))
          }
        >
          Poprzednia strona
        </Button>
        <span className="text-xs text-muted-foreground">
          Strona {page} z {pageCount}
        </span>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canGoNext || isFetching}
          onClick={() => onOffsetChange(offset + OPEN_DATA_PAGE_SIZE)}
        >
          Następna strona
        </Button>
      </div>
    </div>
  )
}

/**
 * Current UKE DAB+ permit sites. The list is current-only and uses the
 * broadcast API, never the legacy `stations` tables. The source attribution
 * and processed-data note are mandatory for the CC BY 4.0 licence.
 */
export function DabList() {
  const [search, setSearch] = useState('')
  const [voivodeship, setVoivodeship] = useState(ALL)
  const [network, setNetwork] = useState(ALL)
  const [scope, setScope] = useState(ALL)
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()
  const scopeActive = scope !== ALL

  // Scope is not a server-side site filter (a site can carry several network
  // labels). When it is active, fetch the complete current set once and
  // paginate the scope-filtered rows locally. The dataset is ~99 sites.
  const params = useMemo(
    () => ({
      q: query || undefined,
      voivodeship: voivodeship === ALL ? undefined : voivodeship,
      network: network === ALL ? undefined : network,
      limit: scopeActive ? SCOPE_FILTER_LIMIT : OPEN_DATA_PAGE_SIZE,
      offset: scopeActive ? 0 : offset,
    }),
    [network, offset, query, scopeActive, voivodeship],
  )

  const summaryQuery = useDabSummary()
  const networksQuery = useDabNetworks({ limit: SCOPE_FILTER_LIMIT })
  const { data, isPending, isError, isFetching, refetch } = useDabSites(params)
  const rawSites = data?.items ?? []
  // The scope filter needs the entire current set. If the API reports more
  // rows than the request limit, do not present a partial count as complete.
  const scopeOverflow =
    scopeActive && (data?.total ?? 0) > SCOPE_FILTER_LIMIT
  const scopedSites =
    scopeActive && !scopeOverflow
      ? rawSites.filter((site) =>
          site.networks.some((label) => dabNetworkScope(label) === scope),
        )
      : rawSites
  const sites = scopeOverflow
    ? []
    : scopeActive
      ? scopedSites.slice(offset, offset + OPEN_DATA_PAGE_SIZE)
      : rawSites
  const total = scopeOverflow
    ? 0
    : scopeActive
      ? scopedSites.length
      : (data?.total ?? 0)
  const networks = networksQuery.data?.items ?? []
  const hasActiveFilters =
    search.trim() !== '' ||
    voivodeship !== ALL ||
    network !== ALL ||
    scope !== ALL

  function clearFilters() {
    setSearch('')
    setVoivodeship(ALL)
    setNetwork(ALL)
    setScope(ALL)
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-dab">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Województwo"
          ariaLabel="Filtr województwa DAB+"
          value={voivodeship}
          onChange={(value) => {
            setOffset(0)
            setVoivodeship(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie województwa</SelectItem>
          {DAB_VOIVODESHIPS.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Sieć"
          ariaLabel="Filtr sieci DAB+"
          value={network}
          onChange={(value) => {
            setOffset(0)
            setNetwork(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie sieci</SelectItem>
          {networks.map((option) => (
            <SelectItem key={option.key} value={option.key}>
              {option.label}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Zasięg"
          ariaLabel="Filtr zasięgu DAB+"
          value={scope}
          onChange={(value) => {
            setOffset(0)
            setScope(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie zasięgi</SelectItem>
          {DAB_SCOPE_FILTERS.map((option) => (
            <SelectItem key={option} value={option}>
              {dabScopeLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <p
        className="text-xs text-muted-foreground"
        data-testid="dab-provenance"
      >
        {`${DAB_ATTRIBUTION} · Licencja: ${DAB_LICENSE} · `}
        <a
          href={DAB_SOURCE_URL}
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-2 hover:text-foreground"
        >
          {DAB_SOURCE_LINK_LABEL}
        </a>
      </p>
      <p className="-mt-2" data-testid="dab-processed-note">
        <Badge variant="outline">{DAB_PROCESSED_NOTE}</Badge>
      </p>

      <Summary summary={summaryQuery.data} />

      {scopeOverflow ? (
        <div
          role="alert"
          data-testid="dab-scope-overflow"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          Filtr zasięgu nie może zostać zastosowany: bieżący zbiór przekracza{' '}
          {SCOPE_FILTER_LIMIT} stacji. Zawęź województwo lub sieć, aby otrzymać
          kompletną listę.
        </div>
      ) : null}

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {sites.length > 0
              ? 'Nie udało się odświeżyć stacji DAB+. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać stacji DAB+.'}
          </p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie stacji DAB+…
        </p>
      ) : null}

      {!isPending && !isError && !scopeOverflow && sites.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {hasActiveFilters
            ? 'Brak wyników spełniających wybrane filtry.'
            : 'Brak danych — worker nie uruchomił się jeszcze.'}
        </p>
      ) : null}

      {sites.length > 0 ? <SitesTable sites={sites} /> : null}

      {!scopeOverflow ? (
        <Pagination
          total={total}
          offset={offset}
          isFetching={isFetching}
          onOffsetChange={setOffset}
        />
      ) : null}
    </div>
  )
}
