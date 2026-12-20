import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import {
  StatusBadge,
  type StatusTone,
} from '@/components/data/status-badge'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  btsMatchLabel,
  btsMatchTone,
  btsOperatorLabel,
  formatBtsConfidence,
} from '@/features/bts/bts'
import { formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type { BtsSiteEventSummary } from '@/types/api'

import {
  CHANGES_EVENT_TYPE_ALL,
  CHANGES_EVENT_TYPES,
  isValidBtsSiteKey,
  type ChangesSearch,
} from './changesSearch'
import { CHANGES_PAGE_SIZE, useBtsEvents } from './useChanges'

export interface BtsEventsTabProps {
  eventType: string
  siteKey: string
  page: number
  onChange: (
    next: Pick<ChangesSearch, 'eventType' | 'siteKey' | 'page'>,
  ) => void
}

export const BTS_EVENTS_DEBOUNCE_MS = 250

export const BTS_SITE_KEY_ERROR =
  'Nieprawidłowy format klucza stacji. Użyj uke:<16 znaków hex> lub cell:<numer>.'

function eventTypeLabel(eventType: string): string {
  return labelOf('watchdogEvent', eventType)
}

function eventTypeTone(eventType: string): StatusTone {
  switch (eventType) {
    case 'BTS_NEW':
      return 'success'
    case 'BTS_CHANGED':
      return 'info'
    case 'BTS_MATCH_CHANGED':
      return 'warning'
    case 'BTS_EXPIRED':
      return 'danger'
    default:
      return 'neutral'
  }
}

function btsSiteHref(siteKey: string): string {
  const params = new URLSearchParams()
  params.set('site', siteKey)

  return `/bts?${params.toString()}`
}

/**
 * Append-only BTS site-event feed with an allowlisted event-type select and a
 * debounced, client-validated `site_key` filter. Invalid keys never reach the
 * URL or API; an empty key clears the filter.
 */
export function BtsEventsTab({
  eventType,
  siteKey,
  page,
  onChange,
}: BtsEventsTabProps) {
  const siteKeyField = useDebouncedUrlField({
    urlValue: siteKey,
    onCommit: (next) => {
      if (next === siteKey) {
        return
      }
      onChange({ eventType, siteKey: next, page: 1 })
    },
    normalize: (raw) => {
      const trimmed = raw.trim()
      if (!trimmed) {
        return ''
      }

      return isValidBtsSiteKey(trimmed) ? trimmed : null
    },
    delayMs: BTS_EVENTS_DEBOUNCE_MS,
  })

  const trimmedDraft = siteKeyField.value.trim()
  const siteKeyError =
    trimmedDraft.length > 0 && !isValidBtsSiteKey(trimmedDraft)
      ? BTS_SITE_KEY_ERROR
      : undefined

  const offset = (Math.max(1, page) - 1) * CHANGES_PAGE_SIZE
  const {
    data,
    isPending,
    isError,
    isPlaceholderData,
    isFetching,
    error,
    refetch,
  } = useBtsEvents({
    eventType: eventType === CHANGES_EVENT_TYPE_ALL ? undefined : eventType,
    siteKey: siteKey || undefined,
    limit: CHANGES_PAGE_SIZE,
    offset,
  })

  const events = data?.items ?? []
  const queryPending =
    !isError && (isPending || (isPlaceholderData && events.length === 0))
  const queryEmpty =
    !isError &&
    !isPending &&
    !isPlaceholderData &&
    events.length === 0 &&
    (data?.total ?? 0) === 0
  const hasActiveFilters =
    eventType !== CHANGES_EVENT_TYPE_ALL || siteKey !== ''

  function clearFilters() {
    siteKeyField.reset('')
    onChange({ eventType: CHANGES_EVENT_TYPE_ALL, siteKey: '', page: 1 })
  }

  const columns: DataTableColumn<BtsSiteEventSummary>[] = [
    {
      id: 'createdAt',
      header: 'Data',
      mobile: 'meta',
      cell: (event) => (
        <span className="whitespace-normal">
          {formatDateTime(event.created_at)}
        </span>
      ),
    },
    {
      id: 'eventType',
      header: 'Typ zdarzenia',
      mobile: 'meta',
      cell: (event) => (
        <StatusBadge tone={eventTypeTone(event.event_type)}>
          {eventTypeLabel(event.event_type)}
        </StatusBadge>
      ),
    },
    {
      id: 'siteKey',
      header: 'Klucz stacji',
      mobile: 'title',
      cell: (event) => (
        <Link
          to={btsSiteHref(event.site_key)}
          className="inline-flex min-w-0 max-w-full items-center rounded-sm font-mono text-xs font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        >
          <code className="min-w-0 break-all">{event.site_key}</code>
        </Link>
      ),
    },
    {
      id: 'operator',
      header: 'Operator',
      mobile: 'meta',
      cell: (event) => (
        <span className="break-words">{btsOperatorLabel(event.operator_key)}</span>
      ),
    },
    {
      id: 'matchState',
      header: 'Dopasowanie',
      mobile: 'body',
      cell: (event) => (
        <StatusBadge tone={btsMatchTone(event.match_state)}>
          {btsMatchLabel(event.match_state)}
        </StatusBadge>
      ),
    },
    {
      id: 'confidence',
      header: 'Pewność',
      align: 'right',
      mobile: 'body',
      cell: (event) => formatBtsConfidence(event.confidence),
    },
  ]

  return (
    <div data-testid="bts-events-tab" className="flex min-w-0 flex-col gap-3">
      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <Field
          id="bts-events-event-type"
          label="Typ zdarzenia"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={eventType}
              onValueChange={(next) => {
                if (next === eventType) {
                  return
                }
                onChange({ eventType: next, siteKey, page: 1 })
              }}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Typ zdarzenia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={CHANGES_EVENT_TYPE_ALL}>Wszystkie</SelectItem>
                {CHANGES_EVENT_TYPES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {eventTypeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="bts-events-site-key"
          label="Klucz stacji (site_key)"
          hint="Format: uke:<16 znaków hex> lub cell:<numer>. Puste pole nie filtruje wyników."
          error={siteKeyError}
          className="min-w-0 flex-1 basis-64"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="text"
              value={siteKeyField.value}
              placeholder="uke:0123456789abcdef lub cell:42"
              autoComplete="off"
              spellCheck={false}
              onChange={(event) => siteKeyField.onChange(event.target.value)}
              className="min-w-0"
            />
          )}
        </Field>
      </FilterBar>

      {isFetching && !queryPending && !isError ? (
        <p
          role="status"
          data-testid="bts-events-refreshing"
          className="text-xs text-muted-foreground"
        >
          Aktualizowanie wyników…
        </p>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać zdarzeń BTS."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <div data-testid="bts-events-empty">
            <EmptyState
              title="Brak zdarzeń BTS"
              description={
                hasActiveFilters
                  ? 'Brak zdarzeń spełniających wybrane filtry.'
                  : 'Historia zdarzeń katalogu BTS jest pusta.'
              }
            />
          </div>
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {events.length > 0 ? (
            <div data-testid="bts-events-table" className="min-w-0">
              <DataTable
                rows={events}
                columns={columns}
                rowKey={(event) => event.id}
                rowTestId={(event) => `bts-event-row-${event.id}`}
                ariaLabel="Zdarzenia BTS"
              />
            </div>
          ) : null}

          {!isError && data && data.total > 0 ? (
            <Pagination
              page={page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / CHANGES_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(nextPage) =>
                onChange({ eventType, siteKey, page: nextPage })
              }
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
