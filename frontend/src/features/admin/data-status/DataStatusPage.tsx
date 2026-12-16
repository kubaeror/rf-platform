import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import { EMPTY_VALUE, formatCount, formatDate, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  DataStatusRunRef,
  DataStatusSource,
  IngestRunSummary,
  WorkerStatus,
} from '@/types/api'

import {
  RawCode,
  SourceIdentifier,
  workerDisplayCode,
  workerDisplayName,
} from '../adminLabels'
import { IngestProgress } from '../IngestProgress'
import { ingestPhaseLabel, isIngestRunStalled } from '../useIngestRuns'
import {
  formatWorkerAge,
  groupWorkersByCategory,
  workerHealthLabel,
  workerHealthTone,
  workerStatusLabel,
  workerStatusTone,
  WorkerCategoryBadge,
  WorkerEnabledBadge,
  WorkerFetchModeBadge,
  WorkerKindBadge,
  WorkerNotRunBadge,
} from '../workers/useWorkers'
import { DataQualityCards, DataStatusSummaryCards } from './DataStatusCards'
import {
  elapsedSecondsSince,
  formatByteSize,
  formatElapsedSeconds,
  useActiveIngestRuns,
  useDataStatus,
} from './useDataStatus'

function ActiveRunsTable({ runs }: { runs: IngestRunSummary[] }) {
  const columns: DataTableColumn<IngestRunSummary>[] = [
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'title',
      cell: (run) => <SourceIdentifier value={run.source_type} />,
    },
    {
      id: 'phase',
      header: 'Faza',
      mobile: 'meta',
      cell: (run) => ingestPhaseLabel(run.phase),
    },
    {
      id: 'progress',
      header: 'Postęp',
      mobile: 'body',
      cell: (run) => <IngestProgress run={run} />,
    },
    {
      id: 'processed',
      header: 'Przetworzone',
      align: 'right',
      mobile: 'meta',
      cell: (run) => formatCount(run.rows_processed),
    },
    {
      id: 'inserted',
      header: 'Wstawione',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_inserted),
    },
    {
      id: 'updated',
      header: 'Zaktualizowane',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_updated),
    },
    {
      id: 'expired',
      header: 'Wygaszone',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_expired),
    },
    {
      id: 'elapsed',
      header: 'Czas',
      mobile: 'meta',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatElapsedSeconds(elapsedSecondsSince(run.started_at))}
        </span>
      ),
    },
    {
      id: 'lastProgress',
      header: 'Ostatni postęp',
      mobile: 'body',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDateTime(run.last_progress_at)}
        </span>
      ),
    },
    {
      id: 'state',
      header: 'Stan',
      mobile: 'meta',
      cell: (run) =>
        isIngestRunStalled(run) ? (
          <StatusBadge tone="danger">Zawieszony</StatusBadge>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  return (
    <div data-testid="active-ingest-runs-table" className="min-w-0">
      <DataTable
        rows={runs}
        columns={columns}
        rowKey={(run) => run.id}
        rowTestId={() => 'active-ingest-run-row'}
        ariaLabel="Aktywne importy"
      />
    </div>
  )
}

function runTimestamp(run: DataStatusRunRef | null): string {
  return run ? formatDateTime(run.finished_at ?? run.started_at) : 'Brak'
}

function sourceSnapshot(source: DataStatusSource): string {
  return source.last_success
    ? formatDate(source.last_success.snapshot_date)
    : EMPTY_VALUE
}

function sourceAge(source: DataStatusSource): string {
  return source.last_success
    ? formatWorkerAge(source.last_success.age_seconds)
    : EMPTY_VALUE
}

function sourceCounts(source: DataStatusSource) {
  const run = source.last_success

  if (!run) {
    return <span className="text-muted-foreground">{EMPTY_VALUE}</span>
  }

  return (
    <div className="flex min-w-0 flex-col text-xs text-muted-foreground">
      <span>Odczytane: {formatCount(run.rows_read)}</span>
      <span>Pominięte: {formatCount(run.rows_skipped)}</span>
      <span>Scalone: {formatCount(run.rows_deduplicated)}</span>
      <span>Wstawione: {formatCount(run.rows_inserted)}</span>
      <span>Zaktualizowane: {formatCount(run.rows_updated)}</span>
      <span>Wygaszone: {formatCount(run.rows_expired)}</span>
    </div>
  )
}

function SourcesTable({ sources }: { sources: DataStatusSource[] }) {
  const columns: DataTableColumn<DataStatusSource>[] = [
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'title',
      cell: (source) => <SourceIdentifier value={source.source_type} />,
    },
    {
      id: 'lastSuccess',
      header: 'Ostatni sukces',
      mobile: 'meta',
      cell: (source) => (
        <span className="text-muted-foreground">
          {runTimestamp(source.last_success)}
        </span>
      ),
    },
    {
      id: 'lastAttempt',
      header: 'Ostatnia próba',
      mobile: 'meta',
      cell: (source) => (
        <span className="text-muted-foreground">
          {runTimestamp(source.last_attempt)}
        </span>
      ),
    },
    {
      id: 'snapshot',
      header: 'Migawka',
      mobile: 'body',
      cell: (source) => (
        <span className="text-muted-foreground">{sourceSnapshot(source)}</span>
      ),
    },
    {
      id: 'age',
      header: 'Wiek od sukcesu',
      mobile: 'meta',
      cell: (source) => (
        <span className="text-muted-foreground">{sourceAge(source)}</span>
      ),
    },
    {
      id: 'counts',
      header: 'Liczby',
      mobile: 'body',
      cell: (source) => sourceCounts(source),
    },
    {
      id: 'error',
      header: 'Błąd ostatniej próby',
      mobile: 'body',
      cell: (source) =>
        source.last_attempt?.error ? (
          <span
            className="block max-w-full break-words"
            title={source.last_attempt.error}
          >
            {source.last_attempt.error}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
    {
      id: 'state',
      header: 'Stan',
      mobile: 'meta',
      cell: (source) => (
        <StatusBadge tone={source.stale ? 'danger' : 'success'}>
          {labelOf('dataFreshness', source.stale ? 'STALE' : 'OK')}
        </StatusBadge>
      ),
    },
  ]

  return (
    <div data-testid="data-status-sources-table" className="min-w-0">
      <DataTable
        rows={sources}
        columns={columns}
        rowKey={(source) => source.source_type}
        rowTestId={() => 'data-status-source-row'}
        rowAttributes={(source) => ({ 'data-source': source.source_type })}
        ariaLabel="Źródła UKE"
      />
    </div>
  )
}

function WorkersTable({ workers }: { workers: WorkerStatus[] }) {
  const groups = groupWorkersByCategory(workers)

  const columns: DataTableColumn<WorkerStatus>[] = [
    {
      id: 'worker',
      header: 'Nazwa workera',
      mobile: 'title',
      cell: (worker) => {
        const code = workerDisplayCode(worker)

        return (
          <div className="flex min-w-0 flex-col gap-1">
            <span className="font-medium break-words">
              {workerDisplayName(worker)}
            </span>
            {code ? <RawCode>{code}</RawCode> : null}
            <div className="flex flex-wrap items-center gap-1">
              <WorkerEnabledBadge
                enabled={worker.enabled}
                hasCatalog={worker.has_catalog}
              />
              {!worker.has_run ? <WorkerNotRunBadge /> : null}
            </div>
          </div>
        )
      },
    },
    {
      id: 'category',
      header: 'Kategoria',
      mobile: 'meta',
      cell: (worker) => <WorkerCategoryBadge category={worker.category} />,
    },
    {
      id: 'kind',
      header: 'Rodzaj',
      mobile: 'meta',
      cell: (worker) => <WorkerKindBadge workerKind={worker.worker_kind} />,
    },
    {
      id: 'mode',
      header: 'Tryb',
      mobile: 'meta',
      cell: (worker) => (
        <WorkerFetchModeBadge fetchMode={worker.fetch_mode} />
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (worker) => (
        <StatusBadge tone={workerStatusTone(worker.status)}>
          {workerStatusLabel(worker.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'lastSuccess',
      header: 'Ostatni sukces',
      mobile: 'body',
      cell: (worker) =>
        worker.has_run && worker.last_success_at ? (
          formatWorkerAge(worker.age_seconds)
        ) : worker.has_run ? (
          'Brak sukcesu'
        ) : (
          'Jeszcze nie uruchomiono'
        ),
    },
    {
      id: 'seen',
      header: 'Widziane',
      align: 'right',
      mobile: 'body',
      cell: (worker) =>
        worker.has_run ? formatCount(worker.items_seen) : EMPTY_VALUE,
    },
    {
      id: 'health',
      header: 'Zdrowie',
      mobile: 'meta',
      cell: (worker) =>
        worker.has_run ? (
          <StatusBadge tone={workerHealthTone(worker.healthy)}>
            {workerHealthLabel(worker.healthy)}
          </StatusBadge>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  return (
    <div data-testid="data-status-workers-table" className="min-w-0">
      <DataTable
        rows={workers}
        columns={columns}
        groups={groups.map((group) => ({
          key: group.category,
          rows: group.workers,
          testId: 'data-status-worker-category-group',
          headingTestId: 'data-status-worker-category-heading',
          attributes: { 'data-category': group.category },
          label: (
            <div className="flex flex-wrap items-center gap-2">
              <h3 className="text-sm font-semibold">
                {labelOf('workerCategory', group.category)}
              </h3>
              <span className="text-xs font-normal text-muted-foreground">
                {formatCount(group.workers.length)}
              </span>
            </div>
          ),
        }))}
        rowKey={(worker) => worker.worker}
        rowTestId={() => 'data-status-worker-row'}
        rowAttributes={(worker) => ({ 'data-worker': worker.worker })}
        ariaLabel="Workery"
      />
    </div>
  )
}

function DatabaseCard({
  database,
}: {
  database: {
    postgres_version: string
    postgis_version: string
    schema_version: number
    size_bytes: number
  }
}) {
  const rows = [
    { label: 'PostgreSQL', value: database.postgres_version },
    { label: 'PostGIS', value: database.postgis_version },
    { label: 'Wersja migracji', value: formatCount(database.schema_version) },
    { label: 'Rozmiar', value: formatByteSize(database.size_bytes) },
  ]

  return (
    <Card data-testid="data-status-database">
      <CardHeader>
        <CardTitle>Baza</CardTitle>
      </CardHeader>
      <CardContent>
        <dl className="grid min-w-0 gap-2 sm:grid-cols-2">
          {rows.map((row) => (
            <div key={row.label} className="flex min-w-0 flex-col">
              <dt className="text-xs text-muted-foreground">{row.label}</dt>
              <dd className="text-sm font-medium break-words">{row.value}</dd>
            </div>
          ))}
        </dl>
      </CardContent>
    </Card>
  )
}

function SectionHeading({
  id,
  title,
  description,
}: {
  id: string
  title: string
  description: string
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <h2 id={id} className="text-base font-semibold">
        {title}
      </h2>
      <p className="text-sm break-words text-muted-foreground">
        {description}
      </p>
    </div>
  )
}

export function DataStatusPage() {
  const {
    data,
    isPending,
    isError,
    error,
    isFetching,
    refetch,
    dataUpdatedAt,
  } = useDataStatus()
  const activeRuns = useActiveIngestRuns()

  const refresh = () =>
    Promise.all([
      refetch({ throwOnError: true }),
      activeRuns.refetch({ throwOnError: true }),
    ])

  const refreshing = isFetching || activeRuns.isFetching
  const runs = activeRuns.data?.items ?? []

  return (
    <section
      data-testid="admin-data-status-page"
      aria-label="Status danych"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Status danych"
        description="Pełny widok odświeżany co 60 sekund. Aktywne importy co 5 sekund."
        actions={
          <div className="flex flex-wrap items-center gap-3">
            <p
              role="status"
              aria-live="polite"
              className="text-xs break-words text-muted-foreground"
            >
              Ostatnio odświeżono:{' '}
              {dataUpdatedAt > 0
                ? formatDateTime(new Date(dataUpdatedAt).toISOString())
                : EMPTY_VALUE}
            </p>
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() => {
                void refresh().catch(() => {})
              }}
              disabled={refreshing}
            >
              Odśwież
            </Button>
          </div>
        }
      />

      <QueryState
        isPending={isPending && !data}
        isError={isError && !data}
        error={error}
        onRetry={refresh}
        errorFallback="Nie udało się pobrać statusu danych."
        isEmpty={false}
        loading={
          <div
            data-testid="data-status-loading"
            className="flex flex-col gap-3"
          >
            <LoadingState variant="cards" />
            <div aria-hidden="true">
              <Skeleton className="h-56 w-full" />
            </div>
          </div>
        }
      >
        {data ? (
          <>
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć statusu danych. Pokazuję ostatnie znane dane."
                onRetry={refresh}
              />
            ) : null}

            <DataStatusSummaryCards counts={data.counts} />

            <section
              aria-labelledby="data-status-active-title"
              className="flex min-w-0 flex-col gap-2"
            >
              <SectionHeading
                id="data-status-active-title"
                title="Aktywne importy"
                description="Trwające importy odświeżane co 5 sekund."
              />
              <QueryState
                isPending={activeRuns.isPending && runs.length === 0}
                isError={activeRuns.isError && runs.length === 0}
                error={activeRuns.error}
                onRetry={() => activeRuns.refetch({ throwOnError: true })}
                errorFallback="Nie udało się pobrać aktywnych importów."
                isEmpty={
                  !activeRuns.isPending &&
                  !activeRuns.isError &&
                  runs.length === 0
                }
                loading={<LoadingState variant="table" />}
                empty={<EmptyState title="Brak danych." />}
              >
                <div className="flex min-w-0 flex-col gap-2">
                  {activeRuns.isError ? (
                    <ErrorState
                      message="Nie udało się odświeżyć aktywnych importów. Pokazuję ostatnie znane dane."
                      onRetry={() => activeRuns.refetch({ throwOnError: true })}
                    />
                  ) : null}
                  {runs.length > 0 ? <ActiveRunsTable runs={runs} /> : null}
                </div>
              </QueryState>
            </section>

            <section
              aria-labelledby="data-status-sources-title"
              className="flex min-w-0 flex-col gap-2"
            >
              <SectionHeading
                id="data-status-sources-title"
                title="Źródła UKE"
                description="Ostatni sukces, ostatnia próba i wiek danych dla każdego oczekiwanego źródła."
              />
              {data.sources.length === 0 ? (
                <EmptyState title="Brak danych." />
              ) : (
                <SourcesTable sources={data.sources} />
              )}
            </section>

            <section
              aria-labelledby="data-status-quality-title"
              className="flex min-w-0 flex-col gap-2"
            >
              <SectionHeading
                id="data-status-quality-title"
                title="Jakość danych"
                description="Metryki kompletności danych referencyjnych."
              />
              <DataQualityCards quality={data.quality} />
            </section>

            <section
              aria-labelledby="data-status-workers-title"
              className="flex min-w-0 flex-col gap-2"
            >
              <div className="flex flex-wrap items-end justify-between gap-2">
                <SectionHeading
                  id="data-status-workers-title"
                  title="Workery"
                  description="Ostatni heartbeat, wiek i zdrowie workerów pogrupowane według kategorii."
                />
                <Link
                  to="/admin/workers"
                  className="text-sm underline underline-offset-4"
                >
                  Otwórz katalog workerów
                </Link>
              </div>
              {data.workers.length === 0 ? (
                <EmptyState title="Brak danych." />
              ) : (
                <WorkersTable workers={data.workers} />
              )}
            </section>

            <DatabaseCard database={data.database} />
          </>
        ) : null}
      </QueryState>
    </section>
  )
}
