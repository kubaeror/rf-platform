import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import { OPEN_DATA_PAGE_SIZE, useDebouncedValue } from '../open-data/useOpenData'
import {
  FilterSelect,
  Pagination,
  SearchField,
  SitesTable,
  Summary,
} from './BroadcastListParts'
import {
  DVB_ATTRIBUTION,
  DVB_LAYER_LABEL,
  DVB_LICENSE,
  DVB_PROCESSED_NOTE,
  DVB_SCOPE_FILTERS,
  DVB_SOURCE_LINK_LABEL,
  DVB_SOURCE_URL,
  DVB_VOIVODESHIPS,
  dvbNetworkScope,
  dvbScopeLabel,
} from './dvb'
import {
  DVB_SCOPE_SITE_CAP,
  useDvbNetworks,
  useDvbScopeSites,
  useDvbSites,
  useDvbSummary,
} from './useDvb'

const ALL = 'ALL'

/**
 * Current UKE DVB-T/T2 permit sites. The list is current-only and uses the
 * broadcast API, which excludes the stored 5G Broadcast experiment. The source
 * attribution and processed-data note are mandatory for CC BY 4.0.
 */
export function DvbList() {
  const [search, setSearch] = useState('')
  const [voivodeship, setVoivodeship] = useState(ALL)
  const [network, setNetwork] = useState(ALL)
  const [scope, setScope] = useState(ALL)
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()
  const scopeActive = scope !== ALL

  // Scope is not a server-side site filter (a site can carry several network
  // labels). When it is active, fetch the complete current set across API
  // pages and paginate the scope-filtered rows locally.
  const baseParams = useMemo(
    () => ({
      q: query || undefined,
      voivodeship: voivodeship === ALL ? undefined : voivodeship,
      network: network === ALL ? undefined : network,
    }),
    [network, query, voivodeship],
  )
  const pageParams = useMemo(
    () => ({
      ...baseParams,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [baseParams, offset],
  )

  const summaryQuery = useDvbSummary()
  const networksQuery = useDvbNetworks({ limit: OPEN_DATA_PAGE_SIZE })
  const sitesQuery = useDvbSites(pageParams, !scopeActive)
  const scopeQuery = useDvbScopeSites(baseParams, scopeActive)
  const activeQuery = scopeActive ? scopeQuery : sitesQuery
  const rawSites = activeQuery.data?.items ?? []
  // The scope filter needs the entire current set. If the API reports more
  // rows than the safety cap, do not present a partial count as complete.
  const scopeOverflow =
    scopeActive && (scopeQuery.data?.total ?? 0) > DVB_SCOPE_SITE_CAP
  const scopePartial =
    scopeActive && !scopeOverflow && scopeQuery.data?.partial === true
  const scopeIncomplete = scopeOverflow || scopePartial
  const scopedSites =
    scopeActive && !scopeIncomplete
      ? rawSites.filter((site) =>
          site.networks.some((label) => dvbNetworkScope(label) === scope),
        )
      : rawSites
  const sites = scopeIncomplete
    ? []
    : scopeActive
      ? scopedSites.slice(offset, offset + OPEN_DATA_PAGE_SIZE)
      : rawSites
  const total = scopeIncomplete
    ? 0
    : scopeActive
      ? scopedSites.length
      : (activeQuery.data?.total ?? 0)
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
    <div className="flex flex-col gap-4" data-testid="open-data-dvb">
      <h2 className="text-lg font-semibold">{DVB_LAYER_LABEL}</h2>

      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj stacji DVB-T"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Województwo"
          ariaLabel="Filtr województwa DVB-T"
          value={voivodeship}
          onChange={(value) => {
            setOffset(0)
            setVoivodeship(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie województwa</SelectItem>
          {DVB_VOIVODESHIPS.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Sieć"
          ariaLabel="Filtr sieci DVB-T"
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
          ariaLabel="Filtr zasięgu DVB-T"
          value={scope}
          onChange={(value) => {
            setOffset(0)
            setScope(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie zasięgi</SelectItem>
          {DVB_SCOPE_FILTERS.map((option) => (
            <SelectItem key={option} value={option}>
              {dvbScopeLabel(option)}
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
        data-testid="dvb-provenance"
      >
        {`${DVB_ATTRIBUTION} · Licencja: ${DVB_LICENSE} · `}
        <a
          href={DVB_SOURCE_URL}
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-2 hover:text-foreground"
        >
          {DVB_SOURCE_LINK_LABEL}
        </a>
      </p>
      <p className="-mt-2" data-testid="dvb-processed-note">
        <Badge variant="outline">{DVB_PROCESSED_NOTE}</Badge>
      </p>

      <Summary summary={summaryQuery.data} testId="dvb-summary" />

      {scopeOverflow ? (
        <div
          role="alert"
          data-testid="dvb-scope-overflow"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          Filtr zasięgu nie może zostać zastosowany: bieżący zbiór przekracza{' '}
          {DVB_SCOPE_SITE_CAP} stacji. Zawęź województwo lub sieć, aby otrzymać
          kompletną listę.
        </div>
      ) : null}

      {scopePartial ? (
        <div
          role="alert"
          data-testid="dvb-scope-partial"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          Filtr zasięgu nie może zostać zastosowany: pobrano{' '}
          {rawSites.length} z {scopeQuery.data?.total ?? 0} stacji. Zawęź
          województwo lub sieć, aby otrzymać kompletną listę.
        </div>
      ) : null}

      {activeQuery.isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {sites.length > 0
              ? 'Nie udało się odświeżyć stacji DVB-T. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać stacji DVB-T.'}
          </p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void activeQuery.refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {activeQuery.isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie stacji DVB-T…
        </p>
      ) : null}

      {!activeQuery.isPending &&
      !activeQuery.isError &&
      !scopeIncomplete &&
      sites.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {hasActiveFilters
            ? 'Brak wyników spełniających wybrane filtry.'
            : 'Brak danych — worker nie uruchomił się jeszcze.'}
        </p>
      ) : null}

      {sites.length > 0 ? (
        <SitesTable
          sites={sites}
          tableTestId="dvb-table"
          rowTestId="dvb-site-row"
        />
      ) : null}

      {!scopeIncomplete ? (
        <Pagination
          total={total}
          offset={offset}
          isFetching={activeQuery.isFetching}
          onOffsetChange={setOffset}
        />
      ) : null}
    </div>
  )
}
