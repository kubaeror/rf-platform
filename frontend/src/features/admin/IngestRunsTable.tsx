import { Fragment, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDate, formatDateTime } from '@/lib/format'
import type { IngestRunSummary } from '@/types/api'

import { IngestProgress } from './IngestProgress'
import {
  ingestPhaseLabel,
  ingestStatusLabel,
  isIngestRunStalled,
} from './useIngestRuns'

export interface IngestRunsTableProps {
  runs: IngestRunSummary[]
}

const COLUMN_COUNT = 16

function statusVariant(status: string) {
  if (status === 'FAILED') {
    return 'destructive' as const
  }

  return status === 'RUNNING' ? ('default' as const) : ('secondary' as const)
}

export function IngestRunsTable({ runs }: IngestRunsTableProps) {
  const [expandedId, setExpandedId] = useState<number | null>(null)

  return (
    <Table data-testid="ingest-runs-table">
      <TableHeader>
        <TableRow>
          <TableHead>Status</TableHead>
          <TableHead>Źródło</TableHead>
          <TableHead>Dataset</TableHead>
          <TableHead>Snapshot</TableHead>
          <TableHead>Faza</TableHead>
          <TableHead>Postęp</TableHead>
          <TableHead className="text-right">Odczytane</TableHead>
          <TableHead className="text-right">Pominięte</TableHead>
          <TableHead className="text-right">Scalone</TableHead>
          <TableHead className="text-right">Wstawione</TableHead>
          <TableHead className="text-right">Zaktualizowane</TableHead>
          <TableHead className="text-right">Wygaszone</TableHead>
          <TableHead>Rozpoczęto</TableHead>
          <TableHead>Zakończono</TableHead>
          <TableHead>Ostatni progres</TableHead>
          <TableHead className="text-right">Błąd</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {runs.map((run) => {
          const expanded = expandedId === run.id
          const stalled = isIngestRunStalled(run)

          return (
            <Fragment key={run.id}>
              <TableRow data-testid="ingest-run-row">
                <TableCell>
                  <div className="flex items-center gap-1">
                    <Badge variant={statusVariant(run.status)}>
                      {ingestStatusLabel(run.status)}
                    </Badge>
                    {stalled ? (
                      <Badge variant="destructive">Zawieszony</Badge>
                    ) : null}
                  </div>
                </TableCell>
                <TableCell className="font-medium">{run.source_type}</TableCell>
                <TableCell>{run.dataset_id ?? EMPTY_VALUE}</TableCell>
                <TableCell className="text-muted-foreground">
                  {formatDate(run.snapshot_date)}
                </TableCell>
                <TableCell>{ingestPhaseLabel(run.phase)}</TableCell>
                <TableCell>
                  <IngestProgress run={run} />
                </TableCell>
                <TableCell className="text-right">
                  {formatCount(run.rows_read)}
                </TableCell>
                <TableCell className="text-right">
                  {formatCount(run.rows_skipped)}
                </TableCell>
                <TableCell className="text-right">
                  {formatCount(run.rows_deduplicated)}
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
                  {formatDateTime(run.started_at)}
                </TableCell>
                <TableCell className="text-muted-foreground">
                  {formatDateTime(run.finished_at)}
                </TableCell>
                <TableCell className="text-muted-foreground">
                  {formatDateTime(run.last_progress_at)}
                </TableCell>
                <TableCell className="text-right">
                  {run.error ? (
                    <Button
                      type="button"
                      variant="ghost"
                      size="sm"
                      aria-expanded={expanded}
                      onClick={() => setExpandedId(expanded ? null : run.id)}
                    >
                      {expanded ? 'Ukryj błąd' : 'Pokaż błąd'}
                    </Button>
                  ) : (
                    EMPTY_VALUE
                  )}
                </TableCell>
              </TableRow>
              {run.error && expanded ? (
                <TableRow data-testid="ingest-run-error-row">
                  <TableCell
                    colSpan={COLUMN_COUNT}
                    className="whitespace-normal"
                  >
                    <p
                      role="alert"
                      className="rounded-md border border-destructive/40 p-2 text-sm text-destructive"
                    >
                      {run.error}
                    </p>
                  </TableCell>
                </TableRow>
              ) : null}
            </Fragment>
          )
        })}
      </TableBody>
    </Table>
  )
}
