import { useMemo, useState } from 'react'

import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { formatCount } from '@/lib/format'
import type { IngestRunSort, SortDirection } from '@/types/api'

import { IngestRunsTable } from './IngestRunsTable'
import {
  INGEST_STATUSES,
  useIngestRuns,
  type IngestRunsParams,
} from './useIngestRuns'

export const INGEST_RUNS_PAGE_SIZE = 20

const ALL_STATUSES = 'ALL'

interface IngestRunSorting {
  sort: IngestRunSort
  order: SortDirection
}

/** Newest runs first, matching the historical default. */
const DEFAULT_SORTING: IngestRunSorting = {
  sort: 'started_at',
  order: 'desc',
}

/** The direction a column starts with when it becomes the active sort. */
const INITIAL_ORDER: Record<IngestRunSort, SortDirection> = {
  started_at: 'desc',
  source_type: 'asc',
  status: 'asc',
  rows_read: 'asc',
}

export function IngestRunsPage() {
  const [status, setStatus] = useState<string>(ALL_STATUSES)
  const [sourceType, setSourceType] = useState('')
  const [sorting, setSorting] = useState<IngestRunSorting>(DEFAULT_SORTING)
  const [offset, setOffset] = useState(0)
  const { sort, order } = sorting

  const params = useMemo<IngestRunsParams>(
    () => ({
      status: status === ALL_STATUSES ? undefined : status,
      source_type: sourceType.trim() || undefined,
      sort,
      order,
      limit: INGEST_RUNS_PAGE_SIZE,
      offset,
    }),
    [offset, order, sort, sourceType, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useIngestRuns(params)

  const runs = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / INGEST_RUNS_PAGE_SIZE))
  const page = Math.floor(offset / INGEST_RUNS_PAGE_SIZE) + 1
  const canGoPrevious = offset > 0
  const canGoNext = offset + INGEST_RUNS_PAGE_SIZE < total

  function changeSort(nextSort: IngestRunSort) {
    setOffset(0)
    setSorting((current) =>
      current.sort === nextSort
        ? {
            sort: current.sort,
            order: current.order === 'asc' ? 'desc' : 'asc',
          }
        : { sort: nextSort, order: INITIAL_ORDER[nextSort] },
    )
  }

  return (
    <section
      data-testid="admin-ingest-runs-page"
      aria-labelledby="admin-ingest-runs-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-ingest-runs-title" className="text-lg font-semibold">
          Historia importów
        </h2>
        <p className="text-sm text-muted-foreground">
          Historia importów jest tylko do odczytu.
        </p>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Status</span>
          <Select
            value={status}
            onValueChange={(value) => {
              setStatus(value)
              setOffset(0)
            }}
          >
            <SelectTrigger aria-label="Status" className="w-44">
              <SelectValue placeholder="Wszystkie statusy" />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL_STATUSES}>Wszystkie statusy</SelectItem>
              {INGEST_STATUSES.map((option) => (
                <SelectItem key={option.value} value={option.value}>
                  {option.label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Źródło danych</span>
          <Input
            type="search"
            aria-label="Źródło danych"
            placeholder="np. wykaz"
            value={sourceType}
            onChange={(event) => {
              setSourceType(event.target.value)
              setOffset(0)
            }}
            className="w-56"
          />
        </div>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać historii importów.</p>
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
          Ładowanie historii importów…
        </p>
      ) : null}

      {!isPending && !isError && runs.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak importów do wyświetlenia.
        </p>
      ) : null}

      {!isError && runs.length > 0 ? (
        <div className="rounded-lg border border-border">
          <IngestRunsTable
            runs={runs}
            sort={sort}
            order={order}
            onSort={changeSort}
          />
        </div>
      ) : null}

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
              setOffset(Math.max(0, offset - INGEST_RUNS_PAGE_SIZE))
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
            onClick={() => setOffset(offset + INGEST_RUNS_PAGE_SIZE)}
          >
            Następna strona
          </Button>
        </div>
      </div>
    </section>
  )
}
