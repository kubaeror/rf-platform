import { Badge } from '@/components/ui/badge'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { WorkerStatus } from '@/types/api'

import {
  formatWorkerAge,
  formatWorkerInterval,
  useWorkers,
  workerHealthLabel,
  workerStatusLabel,
} from './useWorkers'

function statusVariant(status: string) {
  if (status === 'FAILED') {
    return 'destructive' as const
  }

  if (status === 'RUNNING') {
    return 'default' as const
  }

  return status === 'OK' ? ('success' as const) : ('outline' as const)
}

function healthVariant(healthy: boolean | null) {
  if (healthy === null) {
    return 'outline' as const
  }

  return healthy ? ('success' as const) : ('destructive' as const)
}

function WorkerTable({ workers }: { workers: WorkerStatus[] }) {
  return (
    <Table data-testid="workers-table">
      <TableHeader>
        <TableRow>
          <TableHead>Worker</TableHead>
          <TableHead>Status</TableHead>
          <TableHead>Zdrowie</TableHead>
          <TableHead>Ostatni sukces</TableHead>
          <TableHead className="text-right">Interwał</TableHead>
          <TableHead className="text-right">Widziane</TableHead>
          <TableHead className="text-right">Zmienione</TableHead>
          <TableHead>Ostatni błąd</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {workers.map((worker) => (
          <TableRow key={worker.worker} data-testid="worker-row">
            <TableCell className="font-medium">{worker.worker}</TableCell>
            <TableCell>
              <Badge variant={statusVariant(worker.status)}>
                {workerStatusLabel(worker.status)}
              </Badge>
            </TableCell>
            <TableCell>
              <Badge variant={healthVariant(worker.healthy)}>
                {workerHealthLabel(worker.healthy)}
              </Badge>
            </TableCell>
            <TableCell>
              <div className="flex flex-col">
                <span>{formatWorkerAge(worker.age_seconds)}</span>
                <span className="text-xs text-muted-foreground">
                  {formatDateTime(worker.last_success_at)}
                </span>
              </div>
            </TableCell>
            <TableCell className="text-right">
              {formatWorkerInterval(worker.expected_interval_secs)}
            </TableCell>
            <TableCell className="text-right">
              {formatCount(worker.items_seen)}
            </TableCell>
            <TableCell className="text-right">
              {formatCount(worker.items_changed)}
            </TableCell>
            <TableCell className="max-w-64 whitespace-normal text-muted-foreground">
              {worker.last_error ?? EMPTY_VALUE}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

export function WorkersPage() {
  const { data, isPending, isError, refetch } = useWorkers()
  const workers = data?.workers ?? []

  return (
    <section
      data-testid="admin-workers-page"
      aria-labelledby="admin-workers-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-workers-title" className="text-lg font-semibold">
          Workery
        </h2>
        <p className="text-sm text-muted-foreground">
          Status workerów odświeżany co 15 sekund. Widok tylko do odczytu.
        </p>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {workers.length > 0
              ? 'Nie udało się odświeżyć statusu workerów. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać statusu workerów.'}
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
          Ładowanie statusu workerów…
        </p>
      ) : null}

      {!isPending && !isError && workers.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak danych o workerach.
        </p>
      ) : null}

      {workers.length > 0 ? (
        <div className="rounded-lg border border-border">
          <WorkerTable workers={workers} />
        </div>
      ) : null}
    </section>
  )
}
