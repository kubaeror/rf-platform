import { Link } from 'react-router-dom'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Skeleton } from '@/components/ui/skeleton'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDate, formatDateTime } from '@/lib/format'
import type {
  DataStatusRunRef,
  DataStatusSource,
  IngestRunSummary,
  WorkerStatus,
} from '@/types/api'

import { IngestProgress } from '../IngestProgress'
import { ingestPhaseLabel, isIngestRunStalled } from '../useIngestRuns'
import {
  formatWorkerAge,
  groupWorkersByCategory,
  workerHealthLabel,
  workerHealthVariant,
  workerStatusLabel,
  workerStatusVariant,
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

function ErrorPanel({
  message,
  onRetry,
}: {
  message: string
  onRetry: () => void
}) {
  return (
    <div
      role="alert"
      className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
    >
      <p>{message}</p>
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

function ActiveRunsTable({ runs }: { runs: IngestRunSummary[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="active-ingest-runs-table">
        <TableHeader>
          <TableRow>
            <TableHead>Źródło</TableHead>
            <TableHead>Faza</TableHead>
            <TableHead>Postęp</TableHead>
            <TableHead className="text-right">Przetworzone</TableHead>
            <TableHead className="text-right">Wstawione</TableHead>
            <TableHead className="text-right">Zaktualizowane</TableHead>
            <TableHead className="text-right">Wygaszone</TableHead>
            <TableHead>Czas</TableHead>
            <TableHead>Ostatni progres</TableHead>
            <TableHead>Stan</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {runs.map((run) => (
            <TableRow key={run.id} data-testid="active-ingest-run-row">
              <TableCell className="font-medium">{run.source_type}</TableCell>
              <TableCell>{ingestPhaseLabel(run.phase)}</TableCell>
              <TableCell>
                <IngestProgress run={run} />
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.rows_processed)}
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.rows_inserted)}
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.rows_updated)}
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.rows_expired)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatElapsedSeconds(elapsedSecondsSince(run.started_at))}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDateTime(run.last_progress_at)}
              </TableCell>
              <TableCell>
                {isIngestRunStalled(run) ? (
                  <Badge variant="destructive">Zawieszony</Badge>
                ) : (
                  <span className="text-muted-foreground">{EMPTY_VALUE}</span>
                )}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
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
    <div className="flex flex-col text-xs text-muted-foreground">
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
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="data-status-sources-table">
        <TableHeader>
          <TableRow>
            <TableHead>Źródło</TableHead>
            <TableHead>Ostatni sukces</TableHead>
            <TableHead>Ostatnia próba</TableHead>
            <TableHead>Snapshot (ostatni sukces)</TableHead>
            <TableHead>Wiek od sukcesu</TableHead>
            <TableHead>Liczby (ostatni sukces)</TableHead>
            <TableHead>Błąd ostatniej próby</TableHead>
            <TableHead>Stan</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sources.map((source) => (
            <TableRow key={source.source_type} data-testid="data-status-source-row">
              <TableCell className="font-medium">{source.source_type}</TableCell>
              <TableCell className="text-muted-foreground">
                {runTimestamp(source.last_success)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {runTimestamp(source.last_attempt)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {sourceSnapshot(source)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {sourceAge(source)}
              </TableCell>
              <TableCell>{sourceCounts(source)}</TableCell>
              <TableCell>
                {source.last_attempt?.error ? (
                  <span
                    className="block max-w-[24rem] truncate"
                    title={source.last_attempt.error}
                  >
                    {source.last_attempt.error}
                  </span>
                ) : (
                  <span className="text-muted-foreground">{EMPTY_VALUE}</span>
                )}
              </TableCell>
              <TableCell>
                <Badge variant={source.stale ? 'destructive' : 'success'}>
                  {source.stale ? 'STALE' : 'OK'}
                </Badge>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function WorkersTable({ workers }: { workers: WorkerStatus[] }) {
  const groups = groupWorkersByCategory(workers)

  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="data-status-workers-table">
        <TableHeader>
          <TableRow>
            <TableHead>Worker</TableHead>
            <TableHead>Kategoria</TableHead>
            <TableHead>Kind</TableHead>
            <TableHead>Tryb</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Ostatni sukces</TableHead>
            <TableHead className="text-right">Widziane</TableHead>
            <TableHead>Zdrowie</TableHead>
          </TableRow>
        </TableHeader>
        {groups.map((group) => (
          <TableBody
            key={group.category}
            data-testid="data-status-worker-category-group"
            data-category={group.category}
          >
            <TableRow className="bg-muted/40 hover:bg-muted/40">
              <TableHead
                scope="colgroup"
                colSpan={8}
                data-testid="data-status-worker-category-heading"
                data-category={group.category}
                className="py-2"
              >
                <div className="flex items-center gap-2">
                  <WorkerCategoryBadge category={group.category} />
                  <span className="text-xs font-normal text-muted-foreground">
                    {formatCount(group.workers.length)}
                  </span>
                </div>
              </TableHead>
            </TableRow>
            {group.workers.map((worker) => (
              <TableRow
                key={worker.worker}
                data-testid="data-status-worker-row"
                data-worker={worker.worker}
              >
                <TableCell>
                  <div className="flex flex-wrap items-center gap-1">
                    <span className="font-medium">{worker.worker}</span>
                    <WorkerEnabledBadge
                      enabled={worker.enabled}
                      hasCatalog={worker.has_catalog}
                    />
                    {!worker.has_run ? <WorkerNotRunBadge /> : null}
                  </div>
                </TableCell>
                <TableCell>
                  <WorkerCategoryBadge category={worker.category} />
                </TableCell>
                <TableCell>
                  <WorkerKindBadge workerKind={worker.worker_kind} />
                </TableCell>
                <TableCell>
                  <WorkerFetchModeBadge fetchMode={worker.fetch_mode} />
                </TableCell>
                <TableCell>
                  <Badge variant={workerStatusVariant(worker.status)}>
                    {workerStatusLabel(worker.status)}
                  </Badge>
                </TableCell>
                <TableCell className="text-muted-foreground">
                  {worker.has_run && worker.last_success_at ? (
                    formatWorkerAge(worker.age_seconds)
                  ) : worker.has_run ? (
                    'Brak sukcesu'
                  ) : (
                    'Jeszcze nie uruchomiono'
                  )}
                </TableCell>
                <TableCell className="text-right">
                  {worker.has_run ? formatCount(worker.items_seen) : EMPTY_VALUE}
                </TableCell>
                <TableCell>
                  {worker.has_run ? (
                    <Badge variant={workerHealthVariant(worker.healthy)}>
                      {workerHealthLabel(worker.healthy)}
                    </Badge>
                  ) : (
                    <span className="text-muted-foreground">{EMPTY_VALUE}</span>
                  )}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        ))}
      </Table>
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
        <dl className="grid gap-2 sm:grid-cols-2">
          {rows.map((row) => (
            <div key={row.label} className="flex flex-col">
              <dt className="text-xs text-muted-foreground">{row.label}</dt>
              <dd className="text-sm font-medium">{row.value}</dd>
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
    <div className="flex flex-col gap-1">
      <h3 id={id} className="text-base font-semibold">
        {title}
      </h3>
      <p className="text-sm text-muted-foreground">{description}</p>
    </div>
  )
}

function EmptyHint() {
  return (
    <p role="status" className="text-sm text-muted-foreground">
      Brak danych.
    </p>
  )
}

export function DataStatusPage() {
  const {
    data,
    isPending,
    isError,
    isFetching,
    refetch,
    dataUpdatedAt,
  } = useDataStatus()
  const activeRuns = useActiveIngestRuns()

  const refresh = () => {
    void refetch()
    void activeRuns.refetch()
  }

  const refreshing = isFetching || activeRuns.isFetching
  const runs = activeRuns.data?.items ?? []

  return (
    <section
      data-testid="admin-data-status-page"
      aria-labelledby="admin-data-status-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-data-status-title" className="text-lg font-semibold">
            Status danych
          </h2>
          <p className="text-sm text-muted-foreground">
            Pełny widok odświeżany co 60 sekund. Aktywne importy co 5 sekund.
          </p>
        </div>
        <div className="flex items-center gap-3">
          <p role="status" aria-live="polite" className="text-xs text-muted-foreground">
            Ostatnio odświeżono:{' '}
            {dataUpdatedAt > 0
              ? formatDateTime(new Date(dataUpdatedAt).toISOString())
              : EMPTY_VALUE}
          </p>
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={refresh}
            disabled={refreshing}
          >
            Odśwież
          </Button>
        </div>
      </div>

      {isPending ? (
        <div
          data-testid="data-status-loading"
          role="status"
          aria-label="Ładowanie statusu danych"
          className="flex flex-col gap-3"
        >
          <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
            {Array.from({ length: 6 }, (_, index) => (
              <Skeleton key={index} className="h-28 w-full" />
            ))}
          </div>
          <Skeleton className="h-56 w-full" />
        </div>
      ) : null}

      {isError && !data ? (
        <ErrorPanel
          message="Nie udało się pobrać statusu danych."
          onRetry={refresh}
        />
      ) : null}

      {isError && data ? (
        <ErrorPanel
          message="Nie udało się odświeżyć statusu danych. Pokazuję ostatnie znane dane."
          onRetry={refresh}
        />
      ) : null}

      {data ? (
        <>
          <DataStatusSummaryCards counts={data.counts} />

          <section
            aria-labelledby="data-status-active-title"
            className="flex flex-col gap-2"
          >
            <SectionHeading
              id="data-status-active-title"
              title="Aktywne importy"
              description="Trwające importy odświeżane co 5 sekund."
            />
            {activeRuns.isPending ? (
              <Skeleton className="h-24 w-full" />
            ) : null}
            {activeRuns.isError ? (
              <ErrorPanel
                message="Nie udało się pobrać aktywnych importów."
                onRetry={() => void activeRuns.refetch()}
              />
            ) : null}
            {!activeRuns.isPending &&
            !activeRuns.isError &&
            runs.length === 0 ? (
              <EmptyHint />
            ) : null}
            {runs.length > 0 ? <ActiveRunsTable runs={runs} /> : null}
          </section>

          <section
            aria-labelledby="data-status-sources-title"
            className="flex flex-col gap-2"
          >
            <SectionHeading
              id="data-status-sources-title"
              title="Źródła UKE"
              description="Ostatni sukces, ostatnia próba i wiek danych dla każdego oczekiwanego źródła."
            />
            {data.sources.length === 0 ? (
              <EmptyHint />
            ) : (
              <SourcesTable sources={data.sources} />
            )}
          </section>

          <section
            aria-labelledby="data-status-quality-title"
            className="flex flex-col gap-2"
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
            className="flex flex-col gap-2"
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
              <EmptyHint />
            ) : (
              <WorkersTable workers={data.workers} />
            )}
          </section>

          <DatabaseCard database={data.database} />
        </>
      ) : null}
    </section>
  )
}
