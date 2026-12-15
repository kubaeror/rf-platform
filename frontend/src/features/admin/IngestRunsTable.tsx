import { useState } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Button } from '@/components/ui/button'
import { EMPTY_VALUE, formatCount, formatDate, formatDateTime } from '@/lib/format'
import type {
  IngestRunSort,
  IngestRunSummary,
  SortDirection,
} from '@/types/api'

import { RawCode, SourceIdentifier } from './adminLabels'
import { SortableHeader, sortAriaValue } from './adminTable'
import { IngestProgress } from './IngestProgress'
import {
  ingestPhaseLabel,
  ingestStatusLabel,
  isIngestRunStalled,
} from './useIngestRuns'

export interface IngestRunsTableProps {
  runs: IngestRunSummary[]
  sort: IngestRunSort
  order: SortDirection
  onSort: (sort: IngestRunSort) => void
}

function statusTone(status: string): StatusTone {
  if (status === 'FAILED') {
    return 'danger'
  }

  return status === 'RUNNING' ? 'info' : 'success'
}

export function IngestRunsTable({
  runs,
  sort,
  order,
  onSort,
}: IngestRunsTableProps) {
  const [expandedId, setExpandedId] = useState<number | null>(null)

  const sortHeader = (field: IngestRunSort, label: string) => (
    <SortableHeader
      field={field}
      label={label}
      activeField={sort}
      order={order}
      onSort={(next) => onSort(next as IngestRunSort)}
    />
  )

  const columns: DataTableColumn<IngestRunSummary>[] = [
    {
      id: 'status',
      header: sortHeader('status', 'Status'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sort, order, 'status'),
      cell: (run) => (
        <div className="flex flex-wrap items-center gap-1">
          <StatusBadge tone={statusTone(run.status)}>
            {ingestStatusLabel(run.status)}
          </StatusBadge>
          {isIngestRunStalled(run) ? (
            <StatusBadge tone="danger">Zawieszony</StatusBadge>
          ) : null}
        </div>
      ),
    },
    {
      id: 'source',
      header: sortHeader('source_type', 'Źródło'),
      mobile: 'title',
      ariaSort: sortAriaValue(sort, order, 'source_type'),
      cell: (run) => <SourceIdentifier value={run.source_type} />,
    },
    {
      id: 'dataset',
      header: 'Zbiór danych',
      mobile: 'meta',
      cell: (run) =>
        run.dataset_id ? (
          <RawCode>{run.dataset_id}</RawCode>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
    {
      id: 'snapshot',
      header: 'Migawka',
      mobile: 'meta',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDate(run.snapshot_date)}
        </span>
      ),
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
      id: 'rowsRead',
      header: sortHeader('rows_read', 'Odczytane'),
      align: 'right',
      mobile: 'meta',
      ariaSort: sortAriaValue(sort, order, 'rows_read'),
      cell: (run) => formatCount(run.rows_read),
    },
    {
      id: 'rowsSkipped',
      header: 'Pominięte',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_skipped),
    },
    {
      id: 'rowsDeduplicated',
      header: 'Scalone',
      align: 'right',
      mobile: 'hidden',
      cell: (run) => formatCount(run.rows_deduplicated),
    },
    {
      id: 'rowsInserted',
      header: 'Wstawione',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_inserted),
    },
    {
      id: 'rowsUpdated',
      header: 'Zaktualizowane',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_updated),
    },
    {
      id: 'rowsExpired',
      header: 'Wygaszone',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.rows_expired),
    },
    {
      id: 'startedAt',
      header: sortHeader('started_at', 'Rozpoczęto'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sort, order, 'started_at'),
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDateTime(run.started_at)}
        </span>
      ),
    },
    {
      id: 'finishedAt',
      header: 'Zakończono',
      mobile: 'body',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDateTime(run.finished_at)}
        </span>
      ),
    },
    {
      id: 'lastProgressAt',
      header: 'Ostatni postęp',
      mobile: 'hidden',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDateTime(run.last_progress_at)}
        </span>
      ),
    },
    {
      id: 'error',
      header: 'Błąd',
      align: 'right',
      mobile: 'body',
      cell: (run) => {
        if (!run.error) {
          return <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        }

        const expanded = expandedId === run.id

        return (
          <div className="flex min-w-0 flex-col items-end gap-2 text-right">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-expanded={expanded}
              onClick={() => setExpandedId(expanded ? null : run.id)}
            >
              {expanded ? 'Ukryj błąd' : 'Pokaż błąd'}
            </Button>
            {expanded ? (
              <p
                role="alert"
                data-testid="ingest-run-error-details"
                className="max-w-full min-w-0 rounded-md border border-destructive/40 p-2 text-left text-sm break-words whitespace-pre-wrap text-destructive"
              >
                {run.error}
              </p>
            ) : null}
          </div>
        )
      },
    },
  ]

  return (
    <div data-testid="ingest-runs-table" className="min-w-0">
      <DataTable
        rows={runs}
        columns={columns}
        rowKey={(run) => run.id}
        rowTestId={() => 'ingest-run-row'}
        rowAttributes={(run) => ({ 'data-run-id': String(run.id) })}
        ariaLabel="Historia importów"
      />
    </div>
  )
}
