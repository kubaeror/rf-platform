import { useCallback, useEffect, useMemo, useRef, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { PageHeader } from '@/components/layout/page-header'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import { mapHref } from '@/features/map/mapLinks'
import { layersFromFilters } from '@/features/map/mapSearch'
import { OPEN_DATA_PAGE_SIZE } from '@/features/open-data/useOpenData'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import { useUiStore } from '@/stores/ui'
import type { BtsListParams, BtsSiteSummary } from '@/types/api'

import { BtsDetailDrawer } from './BtsDetailDrawer'
import { BtsTable } from './BtsTable'
import {
  BTS_ALL,
  BTS_NETWORK_TYPES,
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_OPERATORS,
  BTS_SOURCE_OPTIONS,
  BTS_STATUSES,
  BTS_UKE_LICENSE,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsStatusLabel,
} from './bts'
import {
  buildBtsSearch,
  emptyBtsSearch,
  parseBtsSearch,
  type BtsSearch,
} from './btsSearch'
import { useBtsDetail, useBtsList } from './useBts'

const SEARCH_DEBOUNCE_MS = 250

function BtsEmptyState({
  sourceEnabled,
  refreshedAt,
  hasActiveFilters,
}: {
  sourceEnabled: boolean | undefined
  refreshedAt: string | null | undefined
  hasActiveFilters: boolean
}) {
  if (sourceEnabled === false) {
    return (
      <div data-testid="bts-empty-disabled">
        <EmptyState
          title="Katalog BTS jest wyłączony"
          description="Źródło połączonego katalogu stacji bazowych nie jest obecnie aktywne. Spróbuj ponownie później lub skontaktuj się z administratorem."
        />
      </div>
    )
  }

  if (!refreshedAt) {
    return (
      <div data-testid="bts-empty-no-matcher">
        <EmptyState
          title="Dane katalogowe nie są jeszcze dostępne"
          description="Połączony katalog stacji bazowych nie został jeszcze przygotowany. Spróbuj ponownie za chwilę."
        />
      </div>
    )
  }

  return (
    <div data-testid="bts-empty-no-results">
      <EmptyState
        title={
          hasActiveFilters
            ? 'Brak wyników spełniających wybrane filtry.'
            : 'Brak stacji bazowych w tym obszarze.'
        }
        description={
          hasActiveFilters
            ? 'Zmień filtry lub rozszerz obszar mapy.'
            : 'Przesuń lub oddal mapę, aby zmienić obszar wyszukiwania.'
        }
      />
    </div>
  )
}

/**
 * Phase C14b unified BTS catalog. One row is one canonical site; UKE permits
 * and OpenCelliD observations are provenance badges, not separate categories.
 * The list is current-only and viewport-scoped: the API requires a bbox, and
 * `as_of` is never sent.
 */
export function BtsPage() {
  const location = useLocation()
  const navigate = useNavigate()
  const mapBbox = useUiStore((state) => state.mapView.bbox)
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const setFilters = useUiStore((state) => state.setFilters)

  const parsed = useMemo(
    () => parseBtsSearch(location.search),
    [location.search],
  )
  const value = parsed.value
  const urlQ = value.q
  const [searchInput, setSearchInput] = useState(urlQ)
  const debouncedSearchInput = useDebouncedValue(
    searchInput,
    SEARCH_DEBOUNCE_MS,
  )
  const lastCommittedQRef = useRef(urlQ)
  const pendingSearchRef = useRef(false)
  const bbox = mapBbox.trim() || POLAND_BOUNDS.join(',')

  const writeSearch = useCallback(
    (next: BtsSearch) => {
      const search = buildBtsSearch(next).toString()
      navigate(
        {
          pathname: location.pathname,
          search: search ? `?${search}` : '',
          hash: location.hash,
        },
        { replace: true },
      )
    },
    [location.hash, location.pathname, navigate],
  )

  // Keep the URL canonical: drop unknown/invalid params and omitted defaults
  // once, without pushing extra browser history entries.
  useEffect(() => {
    const canonical = buildBtsSearch(value).toString()
    const current = location.search.startsWith('?')
      ? location.search.slice(1)
      : location.search

    if (canonical === current && parsed.invalidKeys.length === 0) {
      return
    }

    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }, [
    location.hash,
    location.pathname,
    location.search,
    navigate,
    parsed.invalidKeys,
    value,
  ])

  // Follow external URL changes (refresh/back-forward/filter clear), but do
  // not overwrite the raw local draft when our own trimmed commit lands.
  useEffect(() => {
    if (urlQ === lastCommittedQRef.current) {
      return
    }

    lastCommittedQRef.current = urlQ
    pendingSearchRef.current = false
    setSearchInput(urlQ)
  }, [urlQ])

  // Debounce URL writes and API queries together. The visible input keeps raw
  // spaces while typing; only the committed URL/API query is trimmed.
  useEffect(() => {
    if (!pendingSearchRef.current || debouncedSearchInput !== searchInput) {
      return
    }

    const committedQ = debouncedSearchInput.trim()
    pendingSearchRef.current = false

    if (committedQ === urlQ) {
      return
    }

    lastCommittedQRef.current = committedQ
    writeSearch({ ...value, q: committedQ, page: 1 })
  }, [debouncedSearchInput, searchInput, urlQ, value, writeSearch])

  function updateListSearch(patch: Partial<BtsSearch>) {
    writeSearch({
      ...value,
      ...patch,
      page: patch.page ?? 1,
    })
  }

  function clearFilters() {
    pendingSearchRef.current = false
    lastCommittedQRef.current = ''
    setSearchInput('')
    writeSearch({
      ...emptyBtsSearch(),
      site: value.site,
    })
  }

  function openDetails(siteKey: string) {
    writeSearch({ ...value, site: siteKey })
  }

  function closeDetails() {
    writeSearch({ ...value, site: null })
  }

  function showOnMap(site: BtsSiteSummary) {
    if (!site.location) {
      return
    }

    // BTS is current-only. Leaving a historical UKE view must not carry
    // `as_of` onto the map (or this catalog); the map link is always live.
    // Layers are URL-owned: carry the full active layer set plus BTS so the
    // map preserves other enabled layers and shows the selected site.
    const layers = layersFromFilters({
      ...useUiStore.getState().filters,
      showBtsSites: true,
    })
    setAsOf(null)
    setFilters({ showBtsSites: true })
    navigate(mapHref({ bts: site.site_key, layers }))
  }

  const params = useMemo<BtsListParams>(
    () => ({
      bbox,
      source: value.source === BTS_ALL ? undefined : value.source,
      q: urlQ || undefined,
      operator: value.operator === BTS_ALL ? undefined : value.operator,
      network_type: value.network === BTS_ALL ? undefined : value.network,
      status: value.status === BTS_ALL ? undefined : value.status,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [
      bbox,
      urlQ,
      value.network,
      value.operator,
      value.page,
      value.source,
      value.status,
    ],
  )

  const {
    data,
    isPending,
    isError,
    isPlaceholderData,
    isFetching,
    error,
    refetch,
  } = useBtsList(params)
  const detailQuery = useBtsDetail(value.site)
  const sites = data?.items ?? []
  const hasActiveFilters =
    value.source !== BTS_ALL ||
    searchInput.trim() !== '' ||
    value.operator !== BTS_ALL ||
    value.network !== BTS_ALL ||
    value.status !== BTS_ALL

  const queryPending =
    !isError && (isPending || (isPlaceholderData && sites.length === 0))
  const queryEmpty =
    !isError &&
    !isPending &&
    !isPlaceholderData &&
    sites.length === 0 &&
    (data?.total ?? 0) === 0

  return (
    <section
      data-testid="bts-page"
      aria-label="BTS — stacje bazowe"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="BTS — stacje bazowe"
        description="Połączony katalog stacji bazowych z pozwoleń UKE i obserwacji OpenCelliD — jeden wpis na stację. Wyniki obejmują bieżący obszar mapy."
      />

      {asOf !== null ? (
        <p
          role="status"
          data-testid="bts-current-only"
          className="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-sm break-words text-warning"
        >
          BTS jest dostępny tylko dla teraz — widok historyczny dotyczy
          wyłącznie UKE.
        </p>
      ) : null}

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <SearchField
          label="Szukaj stacji bazowych"
          placeholder="operator, pozwolenie, identyfikator stacji lub CID"
          value={searchInput}
          onChange={(next) => {
            pendingSearchRef.current = true
            setSearchInput(next)
          }}
          className="min-w-0 flex-1 basis-64"
        />

        <Field
          id="bts-source-filter"
          label="Źródło"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.source}
              onValueChange={(next) => updateListSearch({ source: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Źródło"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {BTS_SOURCE_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="bts-operator-filter"
          label="Operator"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.operator}
              onValueChange={(next) => updateListSearch({ operator: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Operator"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={BTS_ALL}>Wszyscy operatorzy</SelectItem>
                {BTS_OPERATORS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {btsOperatorLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="bts-network-filter"
          label="Technologia"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.network}
              onValueChange={(next) => updateListSearch({ network: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Technologia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={BTS_ALL}>
                  Wszystkie technologie
                </SelectItem>
                {BTS_NETWORK_TYPES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {btsNetworkTypeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="bts-status-filter"
          label="Status"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) => updateListSearch({ status: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Status"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={BTS_ALL}>Wszystkie statusy</SelectItem>
                {BTS_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {btsStatusLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <div className="flex min-w-0 flex-col gap-1 text-xs text-muted-foreground">
        <p data-testid="bts-bbox" className="break-words">
          {mapBbox.trim()
            ? `Obszar: bieżący widok mapy (${bbox}).`
            : 'Obszar: Polska (domyślny — bieżący widok mapy nie został jeszcze zgłoszony).'}
        </p>
        <p className="break-words">
          Wyszukiwanie jest ograniczone do obszaru mapy — szeroki zakres kraju
          może zwrócić tylko pierwsze strony wyników.
        </p>
      </div>

      {isFetching && !queryPending && !isError ? (
        <p
          role="status"
          data-testid="bts-refreshing"
          className="text-xs text-muted-foreground"
        >
          Aktualizowanie wyników…
        </p>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => void refetch()}
        errorFallback="Nie udało się pobrać katalogu BTS."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <BtsEmptyState
            sourceEnabled={data?.source_enabled}
            refreshedAt={data?.refreshed_at}
            hasActiveFilters={hasActiveFilters}
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {sites.length > 0 ? (
            <BtsTable
              sites={sites}
              onOpenDetails={openDetails}
              onShowOnMap={showOnMap}
            />
          ) : null}

          {!isError && data && data.total > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / OPEN_DATA_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(page) => updateListSearch({ page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>

      <div
        data-testid="bts-attribution"
        className="flex min-w-0 flex-col gap-0.5 text-xs break-words text-muted-foreground"
      >
        <p>
          {`Źródła: UKE — pozwolenia (${BTS_UKE_LICENSE}) · OpenCelliD — obserwacje (${BTS_OPENCELLID_LICENSE}).`}
        </p>
        <p>
          Katalog połączony jest udostępniany na licencji CC BY-SA 4.0; źródła
          zachowują własne warunki: UKE — CC BY 4.0, OpenCelliD — CC BY-SA 4.0.
        </p>
        <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
        <p>
          Pozycje komórek OpenCelliD są szacowane; pełna atrybucja źródła
          znajduje się również w szczegółach stacji.
        </p>
        <p>
          <a
            href="https://opencellid.org/"
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            OpenCelliD
          </a>
          {' · '}
          <a
            href="https://creativecommons.org/licenses/by-sa/4.0/"
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            CC BY-SA 4.0
          </a>
          {' · '}
          <a
            href="https://www.uke.gov.pl/"
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            UKE
          </a>
        </p>
      </div>

      <BtsDetailDrawer
        siteKey={value.site}
        detail={detailQuery.data}
        isPending={detailQuery.isPending}
        isError={detailQuery.isError}
        error={detailQuery.error}
        onRetry={() => void detailQuery.refetch()}
        onClose={closeDetails}
      />
    </section>
  )
}
