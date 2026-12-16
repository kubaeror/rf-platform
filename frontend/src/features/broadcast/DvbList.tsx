import { useMemo } from 'react'

import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { Badge } from '@/components/ui/badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'

import {
  OpenDataAttribution,
  OpenDataEmptyState,
  OpenDataNote,
} from '../open-data/OpenDataParts'
import {
  buildDvbSearch,
  emptyDvbSearch,
  OPEN_DATA_ALL,
  parseDvbSearch,
} from '../open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '../open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../open-data/useOpenDataSearch'
import { SitesTable, Summary } from './BroadcastListParts'
import {
  DVB_ATTRIBUTION,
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

/**
 * Current UKE DVB-T/T2 permit sites. The list is current-only and uses the
 * broadcast API, which excludes the stored 5G Broadcast experiment. The source
 * attribution and processed-data note are mandatory for CC BY 4.0.
 */
export function DvbList() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseDvbSearch,
    build: buildDvbSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const scopeActive = value.scope !== OPEN_DATA_ALL

  // Scope is not a server-side site filter (a site can carry several network
  // labels). When it is active, fetch the complete current set across API
  // pages and paginate the scope-filtered rows locally.
  const baseParams = useMemo(
    () => ({
      q: value.q || undefined,
      voivodeship:
        value.voivodeship === OPEN_DATA_ALL
          ? undefined
          : value.voivodeship,
      network: value.network || undefined,
    }),
    [value.network, value.q, value.voivodeship],
  )
  const pageParams = useMemo(
    () => ({
      ...baseParams,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [baseParams, value.page],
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
          site.networks.some((label) => dvbNetworkScope(label) === value.scope),
        )
      : rawSites
  const pageOffset = (value.page - 1) * OPEN_DATA_PAGE_SIZE
  const sites = scopeIncomplete
    ? []
    : scopeActive
      ? scopedSites.slice(pageOffset, pageOffset + OPEN_DATA_PAGE_SIZE)
      : rawSites
  const total = scopeIncomplete
    ? 0
    : scopeActive
      ? scopedSites.length
      : (activeQuery.data?.total ?? 0)
  const networks = networksQuery.data?.items ?? []
  const hasActiveFilters =
    searchField.value.trim() !== '' ||
    value.voivodeship !== OPEN_DATA_ALL ||
    value.network !== '' ||
    value.scope !== OPEN_DATA_ALL
  const queryPending =
    !activeQuery.isError &&
    (activeQuery.isPending ||
      (activeQuery.isPlaceholderData &&
        rawSites.length === 0 &&
        !scopeIncomplete))
  const queryEmpty =
    !activeQuery.isError &&
    !queryPending &&
    !scopeIncomplete &&
    sites.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyDvbSearch())
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-dvb"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj stacji DVB-T"
          placeholder="nazwa, miasto, adres lub UKE ID"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-dvb-voivodeship"
          label="Województwo"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.voivodeship}
              onValueChange={(next) =>
                writeSearch({ ...value, voivodeship: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr województwa DVB-T"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie województwa
                </SelectItem>
                {DVB_VOIVODESHIPS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {option}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-dvb-network"
          label="Sieć"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.network || OPEN_DATA_ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  network: next === OPEN_DATA_ALL ? '' : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr sieci DVB-T"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie sieci
                </SelectItem>
                {networks.map((option) => (
                  <SelectItem key={option.key} value={option.key}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-dvb-scope"
          label="Zasięg"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.scope}
              onValueChange={(next) =>
                writeSearch({ ...value, scope: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr zasięgu DVB-T"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie zasięgi
                </SelectItem>
                {DVB_SCOPE_FILTERS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {dvbScopeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataAttribution testId="dvb-provenance">
        <p>
          {`${DVB_ATTRIBUTION} · Licencja: ${DVB_LICENSE} · `}
          <a
            href={DVB_SOURCE_URL}
            target="_blank"
            rel="noreferrer"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full break-words [overflow-wrap:anywhere] underline underline-offset-2 hover:text-foreground"
          >
            {DVB_SOURCE_LINK_LABEL}
          </a>
        </p>
      </OpenDataAttribution>
      <div className="flex flex-wrap items-center gap-2">
        <Badge
          variant="outline"
          data-testid="dvb-processed-note"
          className="break-words"
        >
          {DVB_PROCESSED_NOTE}
        </Badge>
      </div>

      {networksQuery.isError ? (
        <ErrorState
          message="Nie udało się pobrać listy sieci DVB-T. Filtr sieci może być niepełny."
          onRetry={() => networksQuery.refetch({ throwOnError: true })}
        />
      ) : null}
      {networksQuery.isPending ? (
        <div data-testid="dvb-networks-loading">
          <LoadingState variant="inline" />
        </div>
      ) : null}

      <Summary
        summary={summaryQuery.data}
        testId="dvb-summary"
        isPending={summaryQuery.isPending}
        isError={summaryQuery.isError}
        onRetry={() => summaryQuery.refetch({ throwOnError: true })}
      />

      {scopeOverflow ? (
        <OpenDataNote
          tone="danger"
          role="alert"
          testId="dvb-scope-overflow"
          className="p-3"
        >
          Filtr zasięgu nie może zostać zastosowany: bieżący zbiór przekracza{' '}
          {DVB_SCOPE_SITE_CAP} stacji. Zawęź województwo lub sieć, aby otrzymać
          kompletną listę.
        </OpenDataNote>
      ) : null}

      {scopePartial ? (
        <OpenDataNote
          tone="danger"
          role="alert"
          testId="dvb-scope-partial"
          className="p-3"
        >
          Filtr zasięgu nie może zostać zastosowany: pobrano {rawSites.length} z{' '}
          {scopeQuery.data?.total ?? 0} stacji. Zawęź województwo lub sieć, aby
          otrzymać kompletną listę.
        </OpenDataNote>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={activeQuery.isError && sites.length === 0}
        error={activeQuery.error}
        onRetry={() => activeQuery.refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać stacji DVB-T."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {activeQuery.isError && sites.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć stacji DVB-T. Pokazuję ostatnie znane dane."
              onRetry={() => activeQuery.refetch({ throwOnError: true })}
            />
          ) : null}

          {!scopeIncomplete && sites.length > 0 ? (
            <SitesTable
              sites={sites}
              tableTestId="dvb-table"
              rowTestId="dvb-site-row"
            />
          ) : null}

          {!activeQuery.isError &&
          !scopeIncomplete &&
          activeQuery.data &&
          total > 0 &&
          sites.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(total / OPEN_DATA_PAGE_SIZE),
              )}
              total={total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={activeQuery.isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
