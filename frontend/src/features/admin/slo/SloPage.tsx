import type { ReactNode } from 'react'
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
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatDateTime,
} from '@/lib/format'
import { cn } from '@/lib/utils'
import type {
  BackupRunSummary,
  BackupSloRow,
  SloBackups,
  SloIngest,
  SloIngestFailure,
  SloResponse,
  SloSourceRow,
  SloSources,
  SloWorkerRow,
  SloWorkers,
} from '@/types/api'

import { RawCode } from '../adminLabels'
import { formatByteSize } from '../data-status/useDataStatus'
import { formatWorkerAge } from '../workers/useWorkers'
import {
  backupKindLabel,
  formatSloDuration,
  SLO_BACKUP_STATUS_NOTE,
  SLO_SOURCES_NOTE,
  sloBackupStaleLabel,
  sloBackupStaleTone,
  sloBackupStatusLabel,
  sloBackupStatusTone,
  sloPercentLabel,
  sloPercentTone,
  sloSourceStateLabel,
  sloSourceStateTone,
  sloThresholdLabel,
  sloWorkerStateLabel,
  sloWorkerStateTone,
  type SloThresholdTone,
} from './slo'
import { useSlo } from './useSlo'

const TONE_VALUE_CLASS: Record<SloThresholdTone, string> = {
  success: 'text-success',
  warning: 'text-warning',
  danger: 'text-destructive',
  neutral: 'text-muted-foreground',
}

function SloSummaryCard({
  testId,
  title,
  value,
  children,
}: {
  testId: string
  title: string
  value: number | null | undefined
  children: ReactNode
}) {
  const tone = sloPercentTone(value)
  const hasPercent = typeof value === 'number' && Number.isFinite(value)

  return (
    <Card data-testid={testId} data-tone={tone} className="min-w-0">
      <CardHeader className="gap-2">
        <CardTitle
          as="h2"
          className="text-sm font-medium text-muted-foreground"
        >
          {title}
        </CardTitle>
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <p
            data-testid={`${testId}-value`}
            className={cn(
              'text-3xl font-semibold tracking-tight break-words',
              TONE_VALUE_CLASS[tone],
            )}
          >
            {sloPercentLabel(value)}
          </p>
          {hasPercent ? (
            <StatusBadge tone={tone}>{sloThresholdLabel(value)}</StatusBadge>
          ) : null}
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-1 text-sm text-muted-foreground">
        {children}
      </CardContent>
    </Card>
  )
}

function SectionHeading({
  id,
  title,
  description,
  linkTo,
  linkTestId,
}: {
  id: string
  title: string
  description: string
  linkTo: string
  linkTestId: string
}) {
  return (
    <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
      <div className="flex min-w-0 flex-1 basis-64 flex-col gap-1">
        <h2 id={id} className="text-base font-semibold">
          {title}
        </h2>
        <p className="text-sm break-words text-muted-foreground">
          {description}
        </p>
      </div>
      <Button asChild variant="outline" size="sm">
        <Link to={linkTo} data-testid={linkTestId}>
          Zobacz szczegóły
        </Link>
      </Button>
    </div>
  )
}

function SourcesTable({ rows }: { rows: SloSourceRow[] }) {
  const columns: DataTableColumn<SloSourceRow>[] = [
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'title',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span className="font-medium break-words">{row.name}</span>
          <RawCode>{row.source_key}</RawCode>
        </div>
      ),
    },
    {
      id: 'state',
      header: 'Stan',
      mobile: 'meta',
      cell: (row) => (
        <StatusBadge tone={sloSourceStateTone(row.state)}>
          {sloSourceStateLabel(row.state)}
        </StatusBadge>
      ),
    },
    {
      id: 'lastSuccess',
      header: 'Ostatni sukces',
      mobile: 'meta',
      cell: (row) =>
        row.last_success_at ? (
          <span className="text-muted-foreground">
            {formatDateTime(row.last_success_at)}
          </span>
        ) : (
          <span className="text-muted-foreground">Brak</span>
        ),
    },
    {
      id: 'age',
      header: 'Wiek',
      mobile: 'meta',
      cell: (row) => formatWorkerAge(row.age_seconds),
    },
    {
      id: 'threshold',
      header: 'Próg',
      mobile: 'body',
      cell: (row) => (
        <span title={`${formatCount(row.stale_after_secs)} s`}>
          {formatSloDuration(row.stale_after_secs)}
        </span>
      ),
    },
  ]

  return (
    <div data-testid="slo-sources-table" className="min-w-0">
      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.source_key}
        rowTestId={() => 'slo-source-row'}
        rowAttributes={(row) => ({ 'data-source': row.source_key })}
        ariaLabel="Źródła SLO"
      />
    </div>
  )
}

function WorkersTable({ rows }: { rows: SloWorkerRow[] }) {
  const columns: DataTableColumn<SloWorkerRow>[] = [
    {
      id: 'worker',
      header: 'Nazwa workera',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-all">{row.worker}</span>
      ),
    },
    {
      id: 'state',
      header: 'Stan',
      mobile: 'meta',
      cell: (row) => (
        <StatusBadge tone={sloWorkerStateTone(row.state)}>
          {sloWorkerStateLabel(row.state)}
        </StatusBadge>
      ),
    },
    {
      id: 'lastSuccess',
      header: 'Ostatni sukces',
      mobile: 'body',
      cell: (row) => {
        if (row.last_success_at) {
          return (
            <span className="text-muted-foreground">
              {formatDateTime(row.last_success_at)}
            </span>
          )
        }

        return (
          <span className="text-muted-foreground">
            {row.state === 'NEVER_RUN' ? 'Jeszcze nie uruchomiono' : 'Brak'}
          </span>
        )
      },
    },
    {
      id: 'interval',
      header: 'Interwał',
      mobile: 'meta',
      cell: (row) =>
        row.expected_interval_secs > 0
          ? formatSloDuration(row.expected_interval_secs)
          : EMPTY_VALUE,
    },
    {
      id: 'age',
      header: 'Wiek',
      mobile: 'meta',
      cell: (row) => formatWorkerAge(row.age_seconds),
    },
  ]

  return (
    <div data-testid="slo-workers-table" className="min-w-0">
      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.worker}
        rowTestId={() => 'slo-worker-row'}
        rowAttributes={(row) => ({ 'data-worker': row.worker })}
        ariaLabel="Workery SLO"
      />
    </div>
  )
}

function FailuresTable({ rows }: { rows: SloIngestFailure[] }) {
  const columns: DataTableColumn<SloIngestFailure>[] = [
    {
      id: 'id',
      header: 'ID',
      mobile: 'meta',
      cell: (row) => formatCount(row.id),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-all">{row.source_type}</span>
      ),
    },
    {
      id: 'snapshot',
      header: 'Migawka',
      mobile: 'meta',
      cell: (row) => (
        <span className="text-muted-foreground">
          {formatDate(row.snapshot_date)}
        </span>
      ),
    },
    {
      id: 'finished',
      header: 'Zakończono',
      mobile: 'meta',
      cell: (row) => (
        <span className="text-muted-foreground">
          {formatDateTime(row.finished_at)}
        </span>
      ),
    },
    {
      id: 'error',
      header: 'Błąd',
      mobile: 'body',
      cell: (row) =>
        row.error ? (
          <span
            className="block max-w-full break-words text-destructive"
            title={row.error}
          >
            {row.error}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  return (
    <div data-testid="slo-ingest-failures-table" className="min-w-0">
      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.id}
        rowTestId={() => 'slo-ingest-failure-row'}
        rowAttributes={(row) => ({ 'data-id': String(row.id) })}
        ariaLabel="Ostatnie nieudane importy"
      />
    </div>
  )
}

function SourcesSection({ sources }: { sources: SloSources }) {
  return (
    <section
      data-testid="slo-sources-section"
      aria-labelledby="slo-sources-title"
      className="flex min-w-0 flex-col gap-2"
    >
      <SectionHeading
        id="slo-sources-title"
        title="Źródła"
        description="Stan włączonych źródeł danych z zatwierdzoną licencją według progu świeżości."
        linkTo="/admin/data-status"
        linkTestId="slo-sources-link"
      />
      <p
        data-testid="slo-sources-note"
        className="text-sm break-words text-muted-foreground"
      >
        {SLO_SOURCES_NOTE}
      </p>
      {sources.rows.length === 0 ? (
        <EmptyState
          title="Brak monitorowanych źródeł"
          description="Brak włączonych źródeł z zatwierdzoną licencją."
        />
      ) : (
        <SourcesTable rows={sources.rows} />
      )}
    </section>
  )
}

function WorkersSection({ workers }: { workers: SloWorkers }) {
  return (
    <section
      data-testid="slo-workers-section"
      aria-labelledby="slo-workers-title"
      className="flex min-w-0 flex-col gap-2"
    >
      <SectionHeading
        id="slo-workers-title"
        title="Workery"
        description="Zdrowie workerów według wspólnej reguły interwału i ostatniego sukcesu."
        linkTo="/admin/workers"
        linkTestId="slo-workers-link"
      />
      {workers.rows.length === 0 ? (
        <EmptyState
          title="Brak workerów"
          description="Katalog workerów i heartbeatów jest pusty."
        />
      ) : (
        <WorkersTable rows={workers.rows} />
      )}
    </section>
  )
}

function IngestSection({ ingest }: { ingest: SloIngest }) {
  return (
    <section
      data-testid="slo-ingest-section"
      aria-labelledby="slo-ingest-title"
      className="flex min-w-0 flex-col gap-2"
    >
      <SectionHeading
        id="slo-ingest-title"
        title="Importy"
        description={`Statusy importów z ostatnich ${formatCount(ingest.window_hours)} godzin oraz najnowsze błędy.`}
        linkTo="/admin/ingest-runs"
        linkTestId="slo-ingest-link"
      />
      <div
        data-testid="slo-ingest-summary"
        className="flex min-w-0 flex-wrap items-center gap-2"
      >
        <StatusBadge tone="neutral">
          {`Łącznie: ${formatCount(ingest.total_runs)}`}
        </StatusBadge>
        <StatusBadge tone="success">
          {`Zakończone: ${formatCount(ingest.succeeded)}`}
        </StatusBadge>
        <StatusBadge tone="danger">
          {`Nieudane: ${formatCount(ingest.failed)}`}
        </StatusBadge>
        <StatusBadge tone="info">
          {`W toku: ${formatCount(ingest.running)}`}
        </StatusBadge>
      </div>
      <h3 className="text-sm font-semibold">Ostatnie nieudane importy</h3>
      {ingest.recent_failures.length === 0 ? (
        <EmptyState title="Brak nieudanych importów w ostatnich 24 godzinach." />
      ) : (
        <FailuresTable rows={ingest.recent_failures} />
      )}
    </section>
  )
}

function BackupCard({
  kind,
  row,
  testId,
}: {
  kind: string
  row: BackupSloRow | null
  testId: string
}) {
  return (
    <Card
      data-testid={testId}
      data-stale={row ? String(row.stale) : 'missing'}
      data-kind={kind}
      className="min-w-0"
    >
      <CardHeader className="gap-2">
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
          <CardTitle as="h3" className="text-base font-medium">
            {backupKindLabel(kind)}
          </CardTitle>
          {row ? (
            <StatusBadge tone={sloBackupStaleTone(row.stale)}>
              {sloBackupStaleLabel(row.stale)}
            </StatusBadge>
          ) : (
            <StatusBadge tone="neutral">Brak danych</StatusBadge>
          )}
        </div>
      </CardHeader>
      <CardContent className="flex flex-col gap-1 text-sm">
        {row ? (
          <>
            <p className="break-words">
              <span className="text-muted-foreground">Ostatni sukces: </span>
              {formatDateTime(row.finished_at)}
            </p>
            <p className="break-words">
              <span className="text-muted-foreground">Wiek: </span>
              {formatWorkerAge(row.age_seconds)}
            </p>
            <p className="break-words">
              <span className="text-muted-foreground">Rozmiar: </span>
              {formatByteSize(row.size_bytes)}
            </p>
          </>
        ) : (
          <p className="break-words text-muted-foreground">
            Brak zapisu backupu
          </p>
        )}
      </CardContent>
    </Card>
  )
}

function BackupRunsTable({ rows }: { rows: BackupRunSummary[] }) {
  const columns: DataTableColumn<BackupRunSummary>[] = [
    {
      id: 'kind',
      header: 'Rodzaj',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-words">
          {backupKindLabel(row.kind)}
        </span>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (row) => (
        <StatusBadge tone={sloBackupStatusTone(row.status)}>
          {sloBackupStatusLabel(row.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'started',
      header: 'Rozpoczęto',
      mobile: 'meta',
      cell: (row) => (
        <span className="text-muted-foreground">
          {formatDateTime(row.started_at)}
        </span>
      ),
    },
    {
      id: 'finished',
      header: 'Zakończono',
      mobile: 'meta',
      cell: (row) => (
        <span className="text-muted-foreground">
          {formatDateTime(row.finished_at)}
        </span>
      ),
    },
    {
      id: 'size',
      header: 'Rozmiar',
      mobile: 'meta',
      cell: (row) => formatByteSize(row.size_bytes),
    },
    {
      id: 'error',
      header: 'Błąd',
      mobile: 'body',
      cell: (row) =>
        row.error ? (
          <span
            className="block max-w-full break-words text-destructive"
            title={row.error}
          >
            {row.error}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  return (
    <div data-testid="slo-backup-runs-table" className="min-w-0">
      <DataTable
        rows={rows}
        columns={columns}
        rowKey={(row) => row.id}
        rowTestId={() => 'slo-backup-run-row'}
        rowAttributes={(row) => ({
          'data-kind': row.kind,
          'data-status': row.status,
        })}
        ariaLabel="Ostatnie przebiegi backupów"
      />
    </div>
  )
}

function BackupsSection({ backups }: { backups: SloBackups }) {
  return (
    <section
      data-testid="slo-backups-section"
      aria-labelledby="slo-backups-title"
      className="flex min-w-0 flex-col gap-2"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h2 id="slo-backups-title" className="text-base font-semibold">
          Backupy
        </h2>
        <p className="text-sm break-words text-muted-foreground">
          {`Status ostatnich udanych backupów PostGIS i SeaweedFS (RPO ${formatCount(backups.rpo_hours)} h, nieaktualność po ${formatCount(backups.stale_after_secs / 3600)} h).`}
        </p>
      </div>
      <div className="grid min-w-0 gap-3 sm:grid-cols-2">
        <BackupCard
          kind="POSTGIS"
          row={backups.postgis}
          testId="slo-backup-postgis"
        />
        <BackupCard
          kind="SEAWEEDFS"
          row={backups.seaweedfs}
          testId="slo-backup-seaweedfs"
        />
      </div>
      <h3 className="text-sm font-semibold">Ostatnie przebiegi backupów</h3>
      {backups.recent_runs.length === 0 ? (
        <EmptyState title="Brak zarejestrowanych przebiegów backupu." />
      ) : (
        <BackupRunsTable rows={backups.recent_runs} />
      )}
    </section>
  )
}

function SloContent({ data }: { data: SloResponse }) {
  return (
    <div className="flex min-w-0 flex-col gap-5">
      <p
        data-testid="slo-generated-at"
        className="text-xs break-words text-muted-foreground"
      >
        Stan na: {formatDateTime(data.generated_at)}
      </p>

      <div
        data-testid="slo-summary-cards"
        className="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-3"
      >
        <SloSummaryCard
          testId="slo-card-sources"
          title="Źródła w normie"
          value={data.sources.fresh_percent}
        >
          <p>{`Świeże: ${formatCount(data.sources.fresh)}`}</p>
          <p>{`Nieaktualne: ${formatCount(data.sources.stale)}`}</p>
          <p>{`Nietestowane: ${formatCount(data.sources.untried)}`}</p>
        </SloSummaryCard>
        <SloSummaryCard
          testId="slo-card-workers"
          title="Workery zdrowe"
          value={data.workers.healthy_percent}
        >
          <p>{`Zdrowe: ${formatCount(data.workers.healthy)}`}</p>
          <p>{`Niesprawne: ${formatCount(data.workers.unhealthy)}`}</p>
          <p>
            {`Nieznane / bez uruchomienia: ${formatCount(data.workers.unknown)}`}
          </p>
        </SloSummaryCard>
        <SloSummaryCard
          testId="slo-card-ingest"
          title="Udane importy 24 h"
          value={data.ingest.success_percent}
        >
          <p>{`Zakończone: ${formatCount(data.ingest.succeeded)}`}</p>
          <p>{`Nieudane: ${formatCount(data.ingest.failed)}`}</p>
          <p>{`W toku: ${formatCount(data.ingest.running)}`}</p>
        </SloSummaryCard>
      </div>

      <SourcesSection sources={data.sources} />
      <WorkersSection workers={data.workers} />
      <IngestSection ingest={data.ingest} />
      <BackupsSection backups={data.backups} />

      <p
        data-testid="slo-backup-note"
        className="rounded-lg border border-border bg-muted/30 p-3 text-sm break-words text-muted-foreground"
      >
        {SLO_BACKUP_STATUS_NOTE}
      </p>
    </div>
  )
}

export function SloPage() {
  const { data, isPending, isError, error, refetch } = useSlo()

  const queryPending = isPending && !data
  const queryError = isError && !data

  return (
    <section
      data-testid="admin-slo-page"
      aria-label="SLO i zdrowie"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="SLO i zdrowie"
        description="Operacyjny przegląd zdrowia źródeł, workerów, importów i backupów. Widok tylko do odczytu, odświeżany co 60 sekund."
      />

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać wskaźników SLO."
        isEmpty={false}
        loading={
          <div className="flex min-w-0 flex-col gap-3">
            <LoadingState variant="cards" />
            <div aria-hidden="true">
              <LoadingState variant="table" />
            </div>
          </div>
        }
      >
        {data ? (
          <div className="flex min-w-0 flex-col gap-3">
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć wskaźników SLO. Pokazuję ostatnie znane dane."
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}
            <SloContent data={data} />
          </div>
        ) : (
          <EmptyState title="Brak danych SLO." />
        )}
      </QueryState>
    </section>
  )
}
