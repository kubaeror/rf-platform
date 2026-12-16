import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { AlertEventSummary } from '@/types/api'

import { useWatchdogEvents } from './useWatchdogs'

function statusTone(status: string): StatusTone {
  if (status === 'SENT') {
    return 'success'
  }

  if (status === 'FAILED') {
    return 'danger'
  }

  if (status === 'PENDING') {
    return 'warning'
  }

  return 'neutral'
}

const eventColumns: DataTableColumn<AlertEventSummary>[] = [
  {
    id: 'created',
    header: 'Czas',
    mobile: 'meta',
    cell: (event) => (
      <span className="text-muted-foreground">
        {formatDateTime(event.created_at)}
      </span>
    ),
  },
  {
    id: 'event',
    header: 'Zdarzenie',
    mobile: 'meta',
    cell: (event) => labelOf('watchdogEvent', event.event_type),
  },
  {
    id: 'title',
    header: 'Tytuł',
    mobile: 'title',
    cell: (event) => (
      <span className="break-words">{event.title || EMPTY_VALUE}</span>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (event) => (
      <StatusBadge tone={statusTone(event.status)}>
        {labelOf('alertEventStatus', event.status)}
      </StatusBadge>
    ),
  },
  {
    id: 'attempts',
    header: 'Próby',
    align: 'right',
    mobile: 'meta',
    cell: (event) => (
      <span className="text-muted-foreground tabular-nums">
        {event.attempts}
      </span>
    ),
  },
]

export interface WatchdogEventsProps {
  /**
   * True when the admin list above shows watchdogs owned by every user. The
   * events API only returns the current user's alerts, so the heading and
   * description must say so instead of implying an all-users event log.
   */
  showAllUsers?: boolean
}

/** The recent alert outbox rows; endpoints and payloads are never rendered. */
export function WatchdogEvents({ showAllUsers = false }: WatchdogEventsProps) {
  const { data, isPending, isError, error, refetch } = useWatchdogEvents()
  const events = data?.items ?? []
  const title = showAllUsers ? 'Twoje ostatnie alerty' : 'Ostatnie alerty'
  const description = showAllUsers
    ? 'Alerty dotyczą wyłącznie Twoich watchdogów — nie obejmują watchdogów innych użytkowników.'
    : 'Ostatnie zdarzenia zakolejkowane dla Twoich watchdogów.'

  return (
    <section
      aria-labelledby="watchdog-events-title"
      className="flex min-w-0 flex-col gap-3"
    >
      <div className="flex min-w-0 flex-col gap-1">
        <h2 id="watchdog-events-title" className="text-base font-semibold">
          {title}
        </h2>
        <p className="text-sm break-words text-muted-foreground">
          {description}
        </p>
      </div>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać ostatnich alertów."
        isEmpty={events.length === 0}
        loading={<LoadingState variant="table" />}
        empty={<EmptyState title="Brak ostatnich alertów." />}
      >
        <div data-testid="watchdog-events-table" className="min-w-0">
          <DataTable
            rows={events}
            columns={eventColumns}
            rowKey={(event) => event.id}
            rowTestId={() => 'watchdog-event-row'}
            ariaLabel={title}
          />
        </div>
      </QueryState>
    </section>
  )
}
