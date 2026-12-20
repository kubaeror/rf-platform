import { useMemo, useState, type FormEvent } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { NetworkImportRunSummary } from '@/types/api'

import { useNetworkAdminImportRuns } from './useNetworkAdmin'

export const IMPORT_RUNS_PAGE_SIZE = 50

const ALL_STATUSES = 'ALL'

const IMPORT_STATUS_OPTIONS: readonly { value: string; label: string }[] = [
  { value: 'RUNNING', label: 'W trakcie' },
  { value: 'SUCCEEDED', label: 'Zakończony' },
  { value: 'FAILED', label: 'Nieudany' },
]

const IMPORT_STATUS_LABELS: Record<string, string> = {
  RUNNING: 'W trakcie',
  SUCCEEDED: 'Zakończony',
  FAILED: 'Nieudany',
}

function statusLabel(status: string): string {
  return IMPORT_STATUS_LABELS[status] ?? status
}

function statusTone(status: string): StatusTone {
  switch (status) {
    case 'SUCCEEDED':
      return 'success'
    case 'FAILED':
      return 'danger'
    case 'RUNNING':
      return 'info'
    default:
      return 'neutral'
  }
}

function summarizeRecordCounts(counts: Record<string, unknown>): string {
  const entries = Object.entries(counts)
  if (entries.length === 0) {
    return EMPTY_VALUE
  }
  return entries
    .map(([key, value]) => `${key}: ${String(value)}`)
    .join(' · ')
}

function truncateText(value: string, maxLength: number): string {
  if (value.length <= maxLength) {
    return value
  }
  return `${value.slice(0, maxLength)}…`
}

const columns: DataTableColumn<NetworkImportRunSummary>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (run) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <code className="font-mono text-xs break-all text-foreground">
          {run.source_key}
        </code>
        <span className="text-xs break-words text-muted-foreground">
          {run.import_kind}
        </span>
      </div>
    ),
  },
  {
    id: 'dataset',
    header: 'Zbiór danych',
    mobile: 'meta',
    cell: (run) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{run.dataset_name}</span>
        <span className="text-xs break-words text-muted-foreground">
          {`Wersja: ${run.dataset_version?.trim() || EMPTY_VALUE}`}
        </span>
      </div>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (run) => (
      <StatusBadge
        tone={statusTone(run.status)}
        data-run-status={run.status}
      >
        {statusLabel(run.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'counts',
    header: 'Liczby rekordów',
    mobile: 'body',
    cell: (run) => (
      <span className="text-xs break-words">
        {summarizeRecordCounts(run.record_counts)}
      </span>
    ),
  },
  {
    id: 'sha',
    header: 'SHA-256 pliku',
    mobile: 'meta',
    cell: (run) =>
      run.file_sha256 ? (
        <code
          title={run.file_sha256}
          className="text-xs break-all text-muted-foreground"
        >
          {`${run.file_sha256.slice(0, 12)}…`}
        </code>
      ) : (
        <span className="text-muted-foreground">{EMPTY_VALUE}</span>
      ),
  },
  {
    id: 'error',
    header: 'Błąd (sanitowany)',
    mobile: 'body',
    cell: (run) =>
      run.error ? (
        <span
          title={run.error}
          className="block max-w-full break-words [overflow-wrap:anywhere] text-xs"
        >
          {truncateText(run.error, 180)}
        </span>
      ) : (
        <span className="text-muted-foreground">{EMPTY_VALUE}</span>
      ),
  },
  {
    id: 'started',
    header: 'Rozpoczęto',
    mobile: 'meta',
    cell: (run) => (
      <span className="text-xs break-words text-muted-foreground">
        {formatDateTime(run.started_at)}
      </span>
    ),
  },
  {
    id: 'finished',
    header: 'Zakończono',
    mobile: 'meta',
    cell: (run) => (
      <span className="text-xs break-words text-muted-foreground">
        {formatDateTime(run.finished_at)}
      </span>
    ),
  },
]

export function ImportRunsPanel() {
  const [sourceDraft, setSourceDraft] = useState('')
  const [sourceFilter, setSourceFilter] = useState('')
  const [sourceError, setSourceError] = useState<string | null>(null)
  const [statusFilter, setStatusFilter] = useState<string>(ALL_STATUSES)
  const [page, setPage] = useState(1)

  const params = useMemo(
    () => ({
      source: sourceFilter || undefined,
      status: statusFilter === ALL_STATUSES ? undefined : statusFilter,
      limit: IMPORT_RUNS_PAGE_SIZE,
      offset: (page - 1) * IMPORT_RUNS_PAGE_SIZE,
    }),
    [page, sourceFilter, statusFilter],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    error,
    refetch,
  } = useNetworkAdminImportRuns(params)

  const runs = data?.items ?? []
  const total = data?.total ?? 0
  const queryPending = isPending && !data
  const queryError = isError && !data
  const hasActiveFilters =
    sourceDraft.trim() !== '' ||
    sourceFilter !== '' ||
    statusFilter !== ALL_STATUSES

  function applyFilters(event?: FormEvent<HTMLFormElement>) {
    event?.preventDefault()
    const normalized = sourceDraft.trim().toUpperCase()
    if (normalized !== '' && !/^[A-Z0-9_-]{1,64}$/.test(normalized)) {
      setSourceError(
        'Źródło może zawierać maks. 64 znaki: litery, cyfry, _ lub -.',
      )
      return
    }
    setSourceError(null)
    setSourceFilter(normalized)
    setPage(1)
  }

  function clearFilters() {
    setSourceDraft('')
    setSourceFilter('')
    setSourceError(null)
    setStatusFilter(ALL_STATUSES)
    setPage(1)
  }

  return (
    <section
      data-testid="network-admin-imports"
      aria-labelledby="network-admin-imports-heading"
      className="flex min-w-0 flex-col gap-4"
    >
      <h2
        id="network-admin-imports-heading"
        className="text-lg font-semibold tracking-tight text-foreground break-words"
      >
        Historia importów
      </h2>

      <form onSubmit={applyFilters} noValidate className="min-w-0">
        <FilterBar
          onClear={clearFilters}
          hasActiveFilters={hasActiveFilters}
        >
          <Field
            id="network-import-source"
            label="Źródło"
            error={sourceError}
            className="min-w-0 flex-1 basis-full sm:basis-56"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={sourceDraft}
                placeholder="np. PEERINGDB"
                autoComplete="off"
                onChange={(event) => {
                  setSourceDraft(event.target.value)
                  setSourceError(null)
                }}
              />
            )}
          </Field>
          <Field
            id="network-import-status"
            label="Status"
            className="min-w-0 flex-1 basis-full sm:basis-44"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={statusFilter}
                onValueChange={(next) => {
                  setStatusFilter(next)
                  setPage(1)
                }}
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
                  <SelectItem value={ALL_STATUSES}>
                    Wszystkie statusy
                  </SelectItem>
                  {IMPORT_STATUS_OPTIONS.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>
          <Button type="submit" variant="outline" size="sm">
            Filtruj
          </Button>
        </FilterBar>
      </form>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać historii importów sieciowych."
        isEmpty={!queryPending && !queryError && runs.length === 0}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak przebiegów importu"
            description={
              hasActiveFilters
                ? 'Brak importów spełniających wybrane filtry. Zmień lub wyczyść filtry.'
                : 'Historia importów sieciowych jest pusta.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && data ? (
            <ErrorState
              message="Nie udało się odświeżyć historii importów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {runs.length > 0 ? (
            <div data-testid="network-import-runs-table" className="min-w-0">
              <DataTable
                rows={runs}
                columns={columns}
                rowKey={(run) => run.id}
                rowTestId={(run) => `network-import-run-${run.id}`}
                ariaLabel="Przebiegi importu sieciowego"
              />
            </div>
          ) : null}

          {data && total > 0 && runs.length > 0 ? (
            <Pagination
              page={page}
              pageCount={Math.max(
                1,
                Math.ceil(total / IMPORT_RUNS_PAGE_SIZE),
              )}
              total={total}
              onPageChange={setPage}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </section>
  )
}
