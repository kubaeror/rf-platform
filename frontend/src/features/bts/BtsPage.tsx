import { useEffect, useMemo, useState } from 'react'
import { useLocation, useNavigate } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import {
  FilterSelect,
  Pagination,
  SearchField,
} from '@/features/broadcast/BroadcastListParts'
import { POLAND_BOUNDS } from '@/features/map/mapConfig'
import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
} from '@/features/open-data/useOpenData'
import { useUiStore } from '@/stores/ui'
import type { BtsListParams, BtsSiteSummary } from '@/types/api'

import { BtsDetailDrawer } from './BtsDetailDrawer'
import { BtsTable } from './BtsTable'
import {
  BTS_NETWORK_TYPES,
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_SOURCE_OPTIONS,
  BTS_OPERATORS,
  BTS_STATUSES,
  BTS_UKE_LICENSE,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsStatusLabel,
} from './bts'
import { useBtsDetail, useBtsList } from './useBts'

const ALL = 'all'

/** Read the current-only `site` parameter once, on mount. */
function readSiteParam(search: string): string | null {
  const value = new URLSearchParams(search).get('site')?.trim()

  return value ? value : null
}

/** Keep the address bar in sync without adding a history entry. */
function writeSiteParam(siteKey: string | null): void {
  if (typeof window === 'undefined') {
    return
  }

  const url = new URL(window.location.href)

  if (siteKey) {
    url.searchParams.set('site', siteKey)
  } else {
    url.searchParams.delete('site')
  }

  window.history.replaceState(
    window.history.state,
    '',
    `${url.pathname}${url.search}${url.hash}`,
  )
}

function EmptyState({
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
      <p
        role="status"
        data-testid="bts-empty-disabled"
        className="text-sm text-muted-foreground"
      >
        Katalog BTS jest wyłączony — źródło BTS_MATCH nie jest aktywne.
      </p>
    )
  }

  if (!refreshedAt) {
    return (
      <p
        role="status"
        data-testid="bts-empty-no-matcher"
        className="text-sm text-muted-foreground"
      >
        Matcher BTS nie uruchomił się jeszcze — brak danych katalogowych.
      </p>
    )
  }

  return (
    <p
      role="status"
      data-testid="bts-empty-no-results"
      className="text-sm text-muted-foreground"
    >
      {hasActiveFilters
        ? 'Brak wyników spełniających wybrane filtry.'
        : 'Brak stacji bazowych w tym obszarze.'}
    </p>
  )
}

function QueryError({
  hasData,
  onRetry,
}: {
  hasData: boolean
  onRetry: () => void
}) {
  return (
    <div
      role="alert"
      className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
    >
      <p>
        {hasData
          ? 'Nie udało się odświeżyć katalogu BTS. Pokazuję ostatnie znane dane.'
          : 'Nie udało się pobrać katalogu BTS.'}
      </p>
      <Button
        type="button"
        variant="ghost"
        size="sm"
        className="mt-2 underline underline-offset-4"
        onClick={onRetry}
      >
        Spróbuj ponownie
      </Button>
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

  const [source, setSource] = useState<string>(ALL)
  const [search, setSearch] = useState('')
  const [operator, setOperator] = useState<string>(ALL)
  const [networkType, setNetworkType] = useState<string>(ALL)
  const [status, setStatus] = useState<string>(ALL)
  const [offset, setOffset] = useState(0)
  const [selectedSiteKey, setSelectedSiteKey] = useState<string | null>(() =>
    readSiteParam(location.search),
  )

  // Opening/closing the drawer uses `replaceState`, so the selected key never
  // follows browser back/forward on its own. Re-read the `site` parameter on
  // every history navigation while the page stays mounted.
  useEffect(() => {
    const handlePopState = () => {
      setSelectedSiteKey(readSiteParam(window.location.search))
    }

    window.addEventListener('popstate', handlePopState)
    return () => window.removeEventListener('popstate', handlePopState)
  }, [])

  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()
  const bbox = mapBbox.trim() || POLAND_BOUNDS.join(',')

  const params = useMemo<BtsListParams>(
    () => ({
      bbox,
      source: source === ALL ? undefined : source,
      q: query || undefined,
      operator: operator === ALL ? undefined : operator,
      network_type: networkType === ALL ? undefined : networkType,
      status: status === ALL ? undefined : status,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [bbox, networkType, offset, operator, query, source, status],
  )

  const { data, isPending, isError, isFetching, refetch } = useBtsList(params)
  const detailQuery = useBtsDetail(selectedSiteKey)
  const sites = data?.items ?? []
  const hasActiveFilters =
    source !== ALL ||
    search.trim() !== '' ||
    operator !== ALL ||
    networkType !== ALL ||
    status !== ALL

  function clearFilters() {
    setSource(ALL)
    setSearch('')
    setOperator(ALL)
    setNetworkType(ALL)
    setStatus(ALL)
    setOffset(0)
  }

  function openDetails(siteKey: string) {
    setSelectedSiteKey(siteKey)
    writeSiteParam(siteKey)
  }

  function closeDetails() {
    setSelectedSiteKey(null)
    writeSiteParam(null)
  }

  function showOnMap(site: BtsSiteSummary) {
    if (!site.location) {
      return
    }

    // BTS is current-only. Leaving a historical UKE view must not carry
    // `as_of` onto the map (or this catalog); the map link is always live.
    setAsOf(null)
    setFilters({ showBtsSites: true })
    navigate(`/map?bts=${encodeURIComponent(site.site_key)}`)
  }

  return (
    <section
      data-testid="bts-page"
      aria-labelledby="bts-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="bts-title" className="text-lg font-semibold">
          BTS — stacje bazowe
        </h2>
        <p className="text-sm text-muted-foreground">
          Zunifikowany katalog stacji bazowych: pozwolenia UKE i obserwacje
          OpenCelliD połączone w jeden wpis na stację. Wyszukiwanie obejmuje
          bieżący obszar mapy, nie cały kraj.
        </p>
      </div>

      {asOf !== null ? (
        <p
          role="status"
          data-testid="bts-current-only"
          className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-sm text-amber-200"
        >
          BTS jest dostępny tylko dla teraz; widok historyczny dotyczy UKE.
        </p>
      ) : null}

      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj stacji bazowych"
          placeholder="operator, pozwolenie, site_ref lub CID"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Źródło"
          ariaLabel="Filtr źródła BTS"
          value={source}
          onChange={(value) => {
            setOffset(0)
            setSource(value)
          }}
        >
          {BTS_SOURCE_OPTIONS.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Operator"
          ariaLabel="Filtr operatora BTS"
          value={operator}
          onChange={(value) => {
            setOffset(0)
            setOperator(value)
          }}
        >
          <SelectItem value={ALL}>Wszyscy operatorzy</SelectItem>
          {BTS_OPERATORS.map((option) => (
            <SelectItem key={option} value={option}>
              {btsOperatorLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Technologia"
          ariaLabel="Filtr technologii BTS"
          value={networkType}
          onChange={(value) => {
            setOffset(0)
            setNetworkType(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie technologie</SelectItem>
          {BTS_NETWORK_TYPES.map((option) => (
            <SelectItem key={option} value={option}>
              {btsNetworkTypeLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu BTS"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {BTS_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {btsStatusLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <div className="flex flex-col gap-1 text-xs text-muted-foreground">
        <p data-testid="bts-bbox">
          {mapBbox.trim()
            ? `Obszar: bieżący widok mapy (${bbox}).`
            : 'Obszar: Polska (domyślny — bieżący widok mapy nie został jeszcze zgłoszony).'}
        </p>
        <p>
          Wyszukiwanie jest ograniczone do obszaru mapy — szeroki zakres kraju
          może zwrócić tylko pierwsze strony wyników.
        </p>
      </div>

      {isError ? (
        <QueryError hasData={sites.length > 0} onRetry={() => void refetch()} />
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie stacji bazowych…
        </p>
      ) : null}

      {!isPending && !isError && sites.length === 0 ? (
        <EmptyState
          sourceEnabled={data?.source_enabled}
          refreshedAt={data?.refreshed_at}
          hasActiveFilters={hasActiveFilters}
        />
      ) : null}

      {sites.length > 0 ? (
        <BtsTable
          sites={sites}
          onOpenDetails={openDetails}
          onShowOnMap={showOnMap}
        />
      ) : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />

      <div
        data-testid="bts-attribution"
        className="flex flex-col gap-0.5 text-xs text-muted-foreground"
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
        siteKey={selectedSiteKey}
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
