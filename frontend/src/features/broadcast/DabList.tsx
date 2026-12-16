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
  buildDabSearch,
  emptyDabSearch,
  OPEN_DATA_ALL,
  parseDabSearch,
} from '../open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '../open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../open-data/useOpenDataSearch'
import { Summary, SitesTable } from './BroadcastListParts'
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

/** The scope filter needs the complete site set; the source has ~99 sites. */
const SCOPE_FILTER_LIMIT = 200

/**
 * Current UKE DAB+ permit sites. The list is current-only and uses the
 * broadcast API, never the legacy `stations` tables. The source attribution
 * and processed-data note are mandatory for the CC BY 4.0 licence.
 */
export function DabList() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseDabSearch,
    build: buildDabSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const scopeActive = value.scope !== OPEN_DATA_ALL

  // Scope is not a server-side site filter (a site can carry several network
  // labels). When it is active, fetch the complete current set once and
  // paginate the scope-filtered rows locally. The dataset is ~99 sites.
  const params = useMemo(
    () => ({
      q: value.q || undefined,
      voivodeship:
        value.voivodeship === OPEN_DATA_ALL
          ? undefined
          : value.voivodeship,
      network: value.network || undefined,
      limit: scopeActive ? SCOPE_FILTER_LIMIT : OPEN_DATA_PAGE_SIZE,
      offset: scopeActive ? 0 : (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [
      scopeActive,
      value.network,
      value.page,
      value.q,
      value.voivodeship,
    ],
  )

  const summaryQuery = useDabSummary()
  const networksQuery = useDabNetworks({ limit: SCOPE_FILTER_LIMIT })
  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useDabSites(params)
  const rawSites = data?.items ?? []
  // The scope filter needs the entire current set. If the API reports more
  // rows than the request limit, do not present a partial count as complete.
  const scopeOverflow =
    scopeActive && (data?.total ?? 0) > SCOPE_FILTER_LIMIT
  const scopedSites =
    scopeActive && !scopeOverflow
      ? rawSites.filter((site) =>
          site.networks.some((label) => dabNetworkScope(label) === value.scope),
        )
      : rawSites
  const offset = (value.page - 1) * OPEN_DATA_PAGE_SIZE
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
    searchField.value.trim() !== '' ||
    value.voivodeship !== OPEN_DATA_ALL ||
    value.network !== '' ||
    value.scope !== OPEN_DATA_ALL
  const queryPending =
    !isError &&
    (isPending ||
      (isPlaceholderData && rawSites.length === 0 && !scopeOverflow))
  const queryEmpty =
    !isError && !queryPending && !scopeOverflow && sites.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyDabSearch())
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-dab"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj stacji DAB+"
          placeholder="nazwa, miasto, adres lub UKE ID"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-dab-voivodeship"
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
                aria-label="Filtr województwa DAB+"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie województwa
                </SelectItem>
                {DAB_VOIVODESHIPS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {option}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-dab-network"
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
                aria-label="Filtr sieci DAB+"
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
          id="open-data-dab-scope"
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
                aria-label="Filtr zasięgu DAB+"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie zasięgi
                </SelectItem>
                {DAB_SCOPE_FILTERS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {dabScopeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataAttribution testId="dab-provenance">
        <p>
          {`${DAB_ATTRIBUTION} · Licencja: ${DAB_LICENSE} · `}
          <a
            href={DAB_SOURCE_URL}
            target="_blank"
            rel="noreferrer"
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center max-w-full break-words [overflow-wrap:anywhere] underline underline-offset-2 hover:text-foreground"
          >
            {DAB_SOURCE_LINK_LABEL}
          </a>
        </p>
      </OpenDataAttribution>
      <div className="flex flex-wrap items-center gap-2">
        <Badge
          variant="outline"
          data-testid="dab-processed-note"
          className="break-words"
        >
          {DAB_PROCESSED_NOTE}
        </Badge>
      </div>

      {networksQuery.isError ? (
        <ErrorState
          message="Nie udało się pobrać listy sieci DAB+. Filtr sieci może być niepełny."
          onRetry={() => networksQuery.refetch({ throwOnError: true })}
        />
      ) : null}
      {networksQuery.isPending ? (
        <div data-testid="dab-networks-loading">
          <LoadingState variant="inline" />
        </div>
      ) : null}

      <Summary
        summary={summaryQuery.data}
        testId="dab-summary"
        isPending={summaryQuery.isPending}
        isError={summaryQuery.isError}
        onRetry={() => summaryQuery.refetch({ throwOnError: true })}
      />

      {scopeOverflow ? (
        <OpenDataNote
          tone="danger"
          role="alert"
          testId="dab-scope-overflow"
          className="p-3"
        >
          Filtr zasięgu nie może zostać zastosowany: bieżący zbiór przekracza{' '}
          {SCOPE_FILTER_LIMIT} stacji. Zawęź województwo lub sieć, aby otrzymać
          kompletną listę.
        </OpenDataNote>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={isError && sites.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać stacji DAB+."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && sites.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć stacji DAB+. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {!scopeOverflow && sites.length > 0 ? (
            <SitesTable
              sites={sites}
              tableTestId="dab-table"
              rowTestId="dab-site-row"
            />
          ) : null}

          {!isError &&
          !scopeOverflow &&
          data &&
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
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
