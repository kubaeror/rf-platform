import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
  safeExternalUrl,
} from '@/lib/format'
import type { AtlasProbe } from '@/types/api'
import {
  FilterSelect,
  Pagination,
  SearchField,
} from '@/features/broadcast/BroadcastListParts'
import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
} from '@/features/open-data/useOpenData'

import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_NON_COMMERCIAL_NOTE,
  ATLAS_PEERINGDB_PENDING,
  ATLAS_TERMS_URL,
  atlasStatusLabel,
  atlasStatusVariant,
  formatAtlasLocation,
} from './atlas'
import {
  ATLAS_COUNTRY_DEFAULT,
  useAtlasProbes,
  useAtlasSources,
  type AtlasProbeStatus,
} from './useAtlas'

const STATUS_OPTIONS: readonly {
  value: AtlasProbeStatus
  label: string
}[] = [
  { value: 'connected', label: 'Połączone' },
  { value: 'disconnected', label: 'Rozłączone' },
  { value: 'abandoned', label: 'Porzucone' },
  { value: 'never_connected', label: 'Nigdy niepołączone' },
  { value: 'written_off', label: 'Wycofane' },
  { value: 'all', label: 'Wszystkie statusy' },
]

function PanelFeedback({
  label,
  isPending,
  isError,
  isFetching,
  hasRows,
  hasActiveFilters,
  onRetry,
}: {
  label: string
  isPending: boolean
  isError: boolean
  isFetching: boolean
  hasRows: boolean
  hasActiveFilters: boolean
  onRetry: () => void
}) {
  if (isError) {
    return (
      <div
        role="alert"
        className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
      >
        <p>
          {hasRows
            ? `Nie udało się odświeżyć ${label}. Pokazuję ostatnie znane dane.`
            : `Nie udało się pobrać ${label}.`}
        </p>
        <button
          type="button"
          className="mt-2 min-h-8 underline underline-offset-4"
          onClick={onRetry}
        >
          Spróbuj ponownie
        </button>
      </div>
    )
  }

  if (isPending) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {`Ładowanie ${label}…`}
      </p>
    )
  }

  if (!isFetching && !hasRows) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {hasActiveFilters
          ? 'Brak wyników spełniających wybrane filtry.'
          : 'Brak danych — worker nie uruchomił się jeszcze.'}
      </p>
    )
  }

  return null
}

function AtlasSourceSummary() {
  const { data, isError } = useAtlasSources()
  const sources = data?.sources ?? []
  const atlas = sources.find((source) => source.key === 'RIPE_ATLAS')
  const termsUrl = safeExternalUrl(atlas?.terms_url) ?? ATLAS_TERMS_URL
  const hasSuccessfulSync = atlas?.last_success_at != null
  const current =
    atlas?.data_available === true &&
    hasSuccessfulSync &&
    atlas?.stale !== true

  return (
    <div className="flex flex-col gap-2">
      <div
        data-testid="atlas-attribution"
        className="flex flex-col gap-0.5 text-xs text-muted-foreground"
      >
        <p>{atlas?.attribution ?? ATLAS_ATTRIBUTION}</p>
        <p>{`Licencja: ${atlas?.license ?? 'RIPE Atlas Service Terms v3.5'}`}</p>
        <p>
          <a
            href={termsUrl}
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            Regulamin RIPE Atlas
          </a>
        </p>
      </div>

      <p
        data-testid="atlas-approximate-note"
        className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
      >
        {ATLAS_APPROXIMATE_NOTE}
      </p>

      <p
        data-testid="atlas-terms-note"
        className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
      >
        {ATLAS_NON_COMMERCIAL_NOTE}
      </p>

      {atlas ? (
        <div
          data-testid="atlas-sources-summary"
          className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border bg-card/60 px-3 py-2 text-sm"
        >
          <span>{`RIPE Atlas: ${formatCount(atlas.record_count)} rekordów`}</span>
          <span className="text-muted-foreground">
            {`Ostatnia synchronizacja: ${formatDateTime(atlas.last_success_at)}`}
          </span>
          {!hasSuccessfulSync ? (
            <Badge variant="secondary">Brak synchronizacji</Badge>
          ) : current ? (
            <Badge variant="success">Dane aktualne</Badge>
          ) : (
            <Badge variant="destructive">Dane nieaktualne</Badge>
          )}
        </div>
      ) : null}

      {isError ? (
        <p role="status" className="text-xs text-muted-foreground">
          Nie udało się pobrać katalogu źródeł infrastruktury. Statystyki źródła
          mogą być niepełne.
        </p>
      ) : null}

      <p
        data-testid="atlas-pending-sources"
        className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
      >
        {ATLAS_PEERINGDB_PENDING}
      </p>
    </div>
  )
}

function ProbesTable({ probes }: { probes: AtlasProbe[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="atlas-probes-table">
        <TableHeader>
          <TableRow>
            <TableHead>ID</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>ASN</TableHead>
            <TableHead>Anchor</TableHead>
            <TableHead>Publiczny</TableHead>
            <TableHead>Tagi</TableHead>
            <TableHead>Pierwsze połączenie</TableHead>
            <TableHead>Ostatnie połączenie</TableHead>
            <TableHead>Lokalizacja (przybliżona)</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {probes.map((probe) => (
            <TableRow key={probe.id} data-testid="atlas-probe-row">
              <TableCell>
                <code className="font-mono text-sm">{probe.id}</code>
              </TableCell>
              <TableCell>
                <Badge variant={atlasStatusVariant(probe.status)}>
                  {atlasStatusLabel(probe.status)}
                </Badge>
              </TableCell>
              <TableCell>
                {probe.asn !== null ? String(probe.asn) : EMPTY_VALUE}
              </TableCell>
              <TableCell>
                {probe.is_anchor === null
                  ? EMPTY_VALUE
                  : probe.is_anchor
                    ? 'Tak'
                    : 'Nie'}
              </TableCell>
              <TableCell>
                {probe.is_public === null
                  ? EMPTY_VALUE
                  : probe.is_public
                    ? 'Tak'
                    : 'Nie'}
              </TableCell>
              <TableCell>
                <div className="flex max-w-72 flex-wrap gap-1">
                  {probe.tags.length > 0
                    ? probe.tags.map((tag) => (
                        <Badge key={tag} variant="outline">
                          {tag}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDateTime(probe.first_connected)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDateTime(probe.last_connected)}
              </TableCell>
              <TableCell>
                {formatAtlasLocation(
                  probe.lat,
                  probe.lon,
                  probe.country_code,
                )}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

/**
 * Phase C13a “Infrastruktura sieci” tab. RIPE Atlas probes are current-only,
 * read-only and Poland-scoped; a probe without geometry stays in the list but
 * is never given a fabricated location. PeeringDB is a pending notice only:
 * there is no table, worker data, or map layer behind it.
 */
export function AtlasPage() {
  const [status, setStatus] = useState<AtlasProbeStatus>('connected')
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const params = useMemo(
    () => ({
      status,
      country: ATLAS_COUNTRY_DEFAULT,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [offset, query, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useAtlasProbes(params)
  const probes = data?.items ?? []
  const hasActiveFilters = status !== 'connected' || search.trim() !== ''

  function clearFilters() {
    setStatus('connected')
    setSearch('')
    setOffset(0)
  }

  return (
    <div data-testid="open-data-atlas" className="flex flex-col gap-4">
      <AtlasSourceSummary />

      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj próbnika RIPE Atlas"
          placeholder="ID, ASN, prefiks lub tag"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu próbnika RIPE Atlas"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value as AtlasProbeStatus)
          }}
        >
          {STATUS_OPTIONS.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label="próbników RIPE Atlas"
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={probes.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={() => void refetch()}
      />

      {probes.length > 0 ? <ProbesTable probes={probes} /> : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}
