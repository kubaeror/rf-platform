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
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type { AirQualityStation } from '@/types/api'

import { OPEN_DATA_PAGE_SIZE, useDebouncedValue } from '../open-data/useOpenData'
import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_CATEGORIES,
  AIR_QUALITY_LICENSE,
  AIR_QUALITY_MISSING_COLOR,
  AIR_QUALITY_PROCESSED_NOTE,
  AIR_QUALITY_SOURCE_LINK_LABEL,
  AIR_QUALITY_SOURCE_URL,
  airQualityCategoryLabel,
  airQualityColor,
  formatAirQualityObservedAt,
} from './airQuality'
import {
  useAirQualityStations,
  useAirQualitySummary,
} from './useAirQuality'

const ALL = 'ALL'

const AQI_FILTER_OPTIONS = AIR_QUALITY_CATEGORIES.map((label, value) => ({
  value: String(value),
  label: `${value} — ${label}`,
}))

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
        <SelectTrigger aria-label={ariaLabel} className="w-52">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>{children}</SelectContent>
      </Select>
    </div>
  )
}

function SearchField({
  label,
  ariaLabel,
  placeholder,
  value,
  onChange,
}: {
  label: string
  ariaLabel: string
  placeholder: string
  value: string
  onChange: (value: string) => void
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">{label}</span>
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          type="search"
          aria-label={ariaLabel}
          placeholder={placeholder}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className="w-64 pl-8"
        />
      </div>
    </div>
  )
}

function AqiBadge({ station }: { station: AirQualityStation }) {
  if (station.aqi === null) {
    return (
      <Badge
        data-testid="aqi-missing"
        variant="outline"
        style={{
          backgroundColor: `${AIR_QUALITY_MISSING_COLOR}33`,
          color: AIR_QUALITY_MISSING_COLOR,
        }}
      >
        Brak danych
      </Badge>
    )
  }

  const color = airQualityColor(station.aqi)

  return (
    <Badge
      data-testid="aqi-badge"
      data-aqi={station.aqi}
      variant="outline"
      style={{ backgroundColor: color, color: '#0f172a' }}
    >
      {airQualityCategoryLabel(station.category, station.aqi)} · {station.aqi}
    </Badge>
  )
}

function StationsTable({ stations }: { stations: AirQualityStation[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="air-quality-table">
        <TableHeader>
          <TableRow>
            <TableHead>Stacja</TableHead>
            <TableHead>Miasto</TableHead>
            <TableHead>Indeks AQI</TableHead>
            <TableHead>Obserwacja źródła</TableHead>
            <TableHead>Status</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {stations.map((station) => (
            <TableRow key={station.id} data-testid="air-quality-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{station.name}</span>
                  <span className="text-xs text-muted-foreground">
                    {station.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{station.city ?? EMPTY_VALUE}</TableCell>
              <TableCell>
                <AqiBadge station={station} />
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatAirQualityObservedAt(station.observed_at)}
              </TableCell>
              <TableCell>
                {station.stale ? (
                  <Badge variant="destructive">Nieaktualne</Badge>
                ) : (
                  <Badge variant="success">Aktualne</Badge>
                )}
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
  summary: ReturnType<typeof useAirQualitySummary>['data']
}) {
  if (!summary) {
    return null
  }

  return (
    <div
      data-testid="air-quality-summary"
      className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border bg-card/60 px-3 py-2 text-sm"
    >
      <span>{`Stacje: ${formatCount(summary.station_count)}`}</span>
      <span>{`Z indeksem AQI: ${formatCount(summary.station_with_aqi_count)}`}</span>
      {summary.worst_category !== null ? (
        <span>
          {`Najgorszy: ${summary.worst_category} (${summary.worst_aqi ?? EMPTY_VALUE})`}
        </span>
      ) : null}
      <span className="text-muted-foreground">
        {`Stan danych: ${formatAirQualityObservedAt(summary.as_of)}`}
      </span>
      {summary.stale ? (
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
 * Current GIOŚ air-quality stations. The list is separate from the UKE
 * registers and never mixes station rows: it carries the exact EKOINFONET
 * attribution, the CC BY 4.0 licence and a processed/aggregated data note.
 */
export function AirQualityList() {
  const [search, setSearch] = useState('')
  const [aqi, setAqi] = useState(ALL)
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()

  const params = useMemo(
    () => ({
      q: query || undefined,
      aqi: aqi === ALL ? undefined : Number(aqi),
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [aqi, offset, query],
  )

  const summaryQuery = useAirQualitySummary()
  const { data, isPending, isError, isFetching, refetch } =
    useAirQualityStations(params)
  const stations = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters = search.trim() !== '' || aqi !== ALL

  function clearFilters() {
    setSearch('')
    setAqi(ALL)
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-air-quality">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj stacji jakości powietrza"
          placeholder="nazwa, miasto lub województwo"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Indeks AQI"
          ariaLabel="Filtr indeksu jakości powietrza"
          value={aqi}
          onChange={(value) => {
            setOffset(0)
            setAqi(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie indeksy</SelectItem>
          {AQI_FILTER_OPTIONS.map((option) => (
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

      <p
        className="text-xs text-muted-foreground"
        data-testid="air-quality-provenance"
      >
        {`${AIR_QUALITY_ATTRIBUTION} · Licencja: ${AIR_QUALITY_LICENSE} · `}
        <a
          href={AIR_QUALITY_SOURCE_URL}
          target="_blank"
          rel="noreferrer"
          className="underline underline-offset-2 hover:text-foreground"
        >
          {AIR_QUALITY_SOURCE_LINK_LABEL}
        </a>
      </p>
      <p
        className="-mt-2 text-xs text-muted-foreground"
        data-testid="air-quality-processed-note"
      >
        {AIR_QUALITY_PROCESSED_NOTE}
      </p>

      <Summary summary={summaryQuery.data} />

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {stations.length > 0
              ? 'Nie udało się odświeżyć stacji jakości powietrza. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać stacji jakości powietrza.'}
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
          Ładowanie stacji jakości powietrza…
        </p>
      ) : null}

      {!isPending && !isError && stations.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {hasActiveFilters
            ? 'Brak wyników spełniających wybrane filtry.'
            : 'Brak danych — worker nie uruchomił się jeszcze.'}
        </p>
      ) : null}

      {stations.length > 0 ? <StationsTable stations={stations} /> : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}
