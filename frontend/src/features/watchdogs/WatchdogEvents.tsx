import { Badge } from '@/components/ui/badge'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { AlertEventSummary } from '@/types/api'

import {
  alertEventStatusLabel,
  useWatchdogEvents,
  watchdogEventLabel,
} from './useWatchdogs'

function statusVariant(status: string) {
  if (status === 'SENT') {
    return 'secondary' as const
  }

  if (status === 'FAILED') {
    return 'destructive' as const
  }

  return 'outline' as const
}

function EventTable({ events }: { events: AlertEventSummary[] }) {
  return (
    <Table data-testid="watchdog-events-table" aria-label="Ostatnie alerty">
      <TableHeader>
        <TableRow>
          <TableHead>Czas</TableHead>
          <TableHead>Zdarzenie</TableHead>
          <TableHead>Tytuł</TableHead>
          <TableHead>Status</TableHead>
          <TableHead>Próby</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {events.map((event) => (
          <TableRow key={event.id} data-testid="watchdog-event-row">
            <TableCell className="text-muted-foreground">
              {formatDateTime(event.created_at)}
            </TableCell>
            <TableCell>{watchdogEventLabel(event.event_type)}</TableCell>
            <TableCell className="max-w-96 whitespace-normal">
              {event.title || EMPTY_VALUE}
            </TableCell>
            <TableCell>
              <Badge variant={statusVariant(event.status)}>
                {alertEventStatusLabel(event.status)}
              </Badge>
            </TableCell>
            <TableCell className="text-muted-foreground">
              {event.attempts}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

export interface WatchdogEventsProps {
  watchdogId?: string
}

/** The recent alert outbox rows; endpoints and payloads are never rendered. */
export function WatchdogEvents({ watchdogId }: WatchdogEventsProps) {
  const { data, isPending, isError, refetch } = useWatchdogEvents(watchdogId)
  const events = data?.items ?? []

  return (
    <section
      aria-labelledby="watchdog-events-title"
      className="flex flex-col gap-3"
    >
      <div className="flex flex-col gap-1">
        <h3 id="watchdog-events-title" className="text-base font-semibold">
          Ostatnie alerty
        </h3>
        <p className="text-sm text-muted-foreground">
          Ostatnie zdarzenia zakolejkowane dla Twoich watchdogów.
        </p>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać ostatnich alertów.</p>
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
          Ładowanie alertów…
        </p>
      ) : null}

      {!isPending && !isError && events.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak ostatnich alertów.
        </p>
      ) : null}

      {!isError && events.length > 0 ? (
        <div className="rounded-lg border border-border">
          <EventTable events={events} />
        </div>
      ) : null}
    </section>
  )
}
