import { useMemo } from 'react'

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
import { PageHeader } from '@/components/layout/page-header'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { ALERT_EVENT_STATUSES } from '@/lib/watchdogLabels'
import type { AlertEventSummary } from '@/types/api'

import { RawCode } from '../adminLabels'
import {
  useAdminSearchState,
  useOutOfRangePageRecovery,
} from '../adminUrlState'
import {
  buildAlertEventsSearch,
  emptyAlertEventsSearch,
  parseAlertEventsSearch,
} from './alertEventsSearch'
import { useAlertEvents, type AlertEventsParams } from './useAlertEvents'

export const ALERT_EVENTS_PAGE_SIZE = 20

const ALL_STATUSES = 'ALL'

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

function EnumText({
  group,
  value,
}: {
  group: 'watchdogEvent' | 'alertEventStatus'
  value: string
}) {
  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <span className="break-words">{labelOf(group, value)}</span>
      {!isKnownLabel(group, value) ? <RawCode>{value}</RawCode> : null}
    </span>
  )
}

export function AlertEventsPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseAlertEventsSearch,
    build: buildAlertEventsSearch,
  })

  const params = useMemo<AlertEventsParams>(
    () => ({
      status: value.status || undefined,
      limit: ALERT_EVENTS_PAGE_SIZE,
      offset: (value.page - 1) * ALERT_EVENTS_PAGE_SIZE,
    }),
    [value.page, value.status],
  )

  const { data, isPending, isError, isFetching, error, refetch } =
    useAlertEvents(params)

  const events = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / ALERT_EVENTS_PAGE_SIZE))
  const hasActiveFilters = value.status !== ''
  const recoveringPage = useOutOfRangePageRecovery({
    page: value.page,
    pageSize: ALERT_EVENTS_PAGE_SIZE,
    total,
    itemCount: events.length,
    isError,
    onRecover: (page) => writeSearch({ ...value, page }, { replace: true }),
  })

  const columns: DataTableColumn<AlertEventSummary>[] = [
    {
      id: 'createdAt',
      header: 'Czas',
      mobile: 'meta',
      cell: (event) => (
        <span className="text-muted-foreground">
          {formatDateTime(event.created_at)}
        </span>
      ),
    },
    {
      id: 'eventType',
      header: 'Zdarzenie',
      mobile: 'meta',
      cell: (event) => (
        <EnumText group="watchdogEvent" value={event.event_type} />
      ),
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
        <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
          <StatusBadge tone={statusTone(event.status)}>
            {labelOf('alertEventStatus', event.status)}
          </StatusBadge>
          {!isKnownLabel('alertEventStatus', event.status) ? (
            <RawCode>{event.status}</RawCode>
          ) : null}
        </span>
      ),
    },
    {
      id: 'attempts',
      header: 'Próby',
      align: 'right',
      mobile: 'meta',
      cell: (event) => (
        <span className="text-muted-foreground tabular-nums">
          {formatCount(event.attempts)}
        </span>
      ),
    },
    {
      id: 'error',
      header: 'Błąd',
      mobile: 'body',
      cell: (event) =>
        event.error ? (
          <span className="block max-w-full min-w-0 break-words text-muted-foreground">
            {event.error}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  function clearFilters() {
    writeSearch(emptyAlertEventsSearch())
  }

  const queryPending = (isPending && !data) || recoveringPage
  const queryError = isError && events.length === 0
  const queryEmpty =
    !isPending && !isError && !recoveringPage && events.length === 0

  return (
    <section
      data-testid="admin-alert-events-page"
      aria-label="Alerty"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Alerty"
        description="Kolejka dostarczania alertów odświeżana co 15 sekund. Widok tylko do odczytu."
      />

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <Field
          id="alert-status-filter"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status || ALL_STATUSES}
              onValueChange={(next) => {
                writeSearch({
                  ...value,
                  status: next === ALL_STATUSES ? '' : next,
                  page: 1,
                })
              }}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Status"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszystkie statusy" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_STATUSES}>Wszystkie statusy</SelectItem>
                {ALERT_EVENT_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('alertEventStatus', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać alertów."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<EmptyState title="Brak alertów do wyświetlenia." />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć alertów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {events.length > 0 ? (
            <div data-testid="alert-events-table" className="min-w-0">
              <DataTable
                rows={events}
                columns={columns}
                rowKey={(event) => event.id}
                rowTestId={() => 'alert-event-row'}
                ariaLabel="Alerty"
              />
            </div>
          ) : null}

          {!isError && data && data.total > 0 ? (
            <Pagination
              page={value.page}
              pageCount={pageCount}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </section>
  )
}
