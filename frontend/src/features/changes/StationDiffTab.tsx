import { useState } from 'react'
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
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
} from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { mapHref } from '@/features/map/mapLinks'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import { UNKNOWN_LABEL, labelOf } from '@/lib/labels'
import type { StationDiffItem } from '@/types/api'

import {
  changesDateRangeError,
  type ChangesSearch,
} from './changesSearch'
import { CHANGES_PAGE_SIZE, useStationDiff } from './useChanges'

export interface StationDiffTabProps {
  from: string
  to: string
  page: number
  onChange: (next: Pick<ChangesSearch, 'from' | 'to' | 'page'>) => void
}

const CHANGE_KIND_LABELS: Record<string, string> = {
  ADDED: 'Dodana',
  REMOVED: 'Usunięta',
  CHANGED: 'Zmieniona',
}

const CHANGE_KIND_TONES: Record<string, StatusTone> = {
  ADDED: 'success',
  REMOVED: 'danger',
  CHANGED: 'warning',
}

const CHANGED_FIELD_LABELS: Record<string, string> = {
  status: 'Status',
  station_name: 'Nazwa stacji',
  operator_id: 'Operator',
  teryt_code: 'TERYT',
  location: 'Lokalizacja',
  network_type: 'Typ sieci',
  callsign: 'Znak wywoławczy',
  source_type: 'Źródło',
}

function hasOwn(record: Record<string, string>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(record, key)
}

function changeKindLabel(changeKind: string): string {
  return hasOwn(CHANGE_KIND_LABELS, changeKind)
    ? CHANGE_KIND_LABELS[changeKind]
    : UNKNOWN_LABEL
}

function changeKindTone(changeKind: string): StatusTone {
  return CHANGE_KIND_TONES[changeKind] ?? 'neutral'
}

function changedFieldsLabel(fields: readonly string[]): string {
  if (fields.length === 0) {
    return EMPTY_VALUE
  }

  const labels = fields.map((field) =>
    hasOwn(CHANGED_FIELD_LABELS, field)
      ? CHANGED_FIELD_LABELS[field]
      : UNKNOWN_LABEL,
  )

  return [...new Set(labels)].join(', ')
}

function formatStatusTransition(
  fromStatus: string | null,
  toStatus: string | null,
): string {
  if (!fromStatus && !toStatus) {
    return EMPTY_VALUE
  }

  return `${labelOf('stationStatus', fromStatus)} → ${labelOf(
    'stationStatus',
    toStatus,
  )}`
}

function diffMapHref(
  item: StationDiffItem,
  from: string,
  to: string,
): string {
  const asOf = item.change_kind === 'REMOVED' ? from : to

  return mapHref({
    station: item.station_id,
    asOf: asOf || null,
    layers: ['stations'],
  })
}

function SummaryCard({
  label,
  value,
  testId,
}: {
  label: string
  value: number
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide break-words text-muted-foreground uppercase">
          {label}
        </p>
      </CardHeader>
      <CardContent className="px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {formatCount(value)}
        </p>
      </CardContent>
    </Card>
  )
}

/**
 * Historical station diff between two snapshot dates. Date inputs keep a
 * local draft so reversed or incomplete ranges show a Polish validation
 * message instead of issuing an invalid API request.
 */
export function StationDiffTab({
  from,
  to,
  page,
  onChange,
}: StationDiffTabProps) {
  const [draft, setDraft] = useState({ from, to })
  const [previousRange, setPreviousRange] = useState({ from, to })
  const [dateError, setDateError] = useState<string | null>(null)

  // Adopt router-driven date changes during render so the first paint already
  // shows the URL values without an effect-driven cascading update.
  if (previousRange.from !== from || previousRange.to !== to) {
    setPreviousRange({ from, to })
    setDraft({ from, to })
    setDateError(null)
  }

  const offset = (Math.max(1, page) - 1) * CHANGES_PAGE_SIZE
  const {
    data,
    isPending,
    isError,
    isPlaceholderData,
    isFetching,
    error,
    refetch,
  } = useStationDiff({ from, to, limit: CHANGES_PAGE_SIZE, offset })

  const items = data?.items ?? []
  const queryPending =
    !isError && (isPending || (isPlaceholderData && items.length === 0))
  const queryEmpty =
    !isError &&
    !isPending &&
    !isPlaceholderData &&
    items.length === 0 &&
    (data?.total ?? 0) === 0
  const hasError = dateError !== null

  function handleDateChange(field: 'from' | 'to', nextValue: string) {
    const nextDraft = { ...draft, [field]: nextValue }
    setDraft(nextDraft)

    const validation = changesDateRangeError(nextDraft.from, nextDraft.to)
    if (validation) {
      setDateError(validation)
      return
    }

    setDateError(null)
    if (nextDraft.from !== from || nextDraft.to !== to) {
      onChange({ from: nextDraft.from, to: nextDraft.to, page: 1 })
    }
  }

  const columns: DataTableColumn<StationDiffItem>[] = [
    {
      id: 'station',
      header: 'Stacja',
      mobile: 'title',
      cell: (item) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span className="font-medium break-words">
            {item.station_name ?? EMPTY_VALUE}
          </span>
          <span className="font-mono text-xs break-all text-muted-foreground">
            {item.station_id}
          </span>
        </div>
      ),
    },
    {
      id: 'changeKind',
      header: 'Typ zmiany',
      mobile: 'meta',
      cell: (item) => (
        <StatusBadge tone={changeKindTone(item.change_kind)}>
          {changeKindLabel(item.change_kind)}
        </StatusBadge>
      ),
    },
    {
      id: 'changedFields',
      header: 'Zmienione pola',
      mobile: 'body',
      cell: (item) => (
        <span className="break-words">
          {changedFieldsLabel(item.changed_fields)}
        </span>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'body',
      cell: (item) => (
        <span className="break-words">
          {formatStatusTransition(item.from_status, item.to_status)}
        </span>
      ),
    },
    {
      id: 'teryt',
      header: 'TERYT',
      mobile: 'meta',
      cell: (item) => (
        <span className="break-words">{item.teryt_code ?? EMPTY_VALUE}</span>
      ),
    },
    {
      id: 'operator',
      header: 'Operator',
      mobile: 'meta',
      cell: (item) => (
        <span className="break-words">
          {item.operator_id === null ? EMPTY_VALUE : String(item.operator_id)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      cell: (item) => (
        <Button asChild variant="ghost" size="sm">
          <Link to={diffMapHref(item, from, to)}>Pokaż na mapie</Link>
        </Button>
      ),
    },
  ]

  return (
    <div data-testid="station-diff-tab" className="flex min-w-0 flex-col gap-3">
      <FilterBar>
        <Field
          id="changes-from-date"
          label="Data od"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id }) => (
            <Input
              id={id}
              type="date"
              value={draft.from}
              onChange={(event) =>
                handleDateChange('from', event.target.value)
              }
              aria-invalid={hasError ? true : undefined}
              aria-describedby={hasError ? 'changes-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="changes-to-date"
          label="Data do"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id }) => (
            <Input
              id={id}
              type="date"
              value={draft.to}
              onChange={(event) => handleDateChange('to', event.target.value)}
              aria-invalid={hasError ? true : undefined}
              aria-describedby={hasError ? 'changes-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>
      </FilterBar>

      {dateError ? (
        <p
          id="changes-date-error"
          role="alert"
          data-testid="changes-date-error"
          className="text-sm break-words text-destructive"
        >
          {dateError}
        </p>
      ) : null}

      {data && !isError ? (
        <div
          data-testid="station-diff-totals"
          className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-4"
        >
          <SummaryCard
            label="Dodane"
            value={data.totals.added}
            testId="station-diff-total-added"
          />
          <SummaryCard
            label="Usunięte"
            value={data.totals.removed}
            testId="station-diff-total-removed"
          />
          <SummaryCard
            label="Zmienione"
            value={data.totals.changed}
            testId="station-diff-total-changed"
          />
          <SummaryCard
            label="Bez zmian"
            value={data.totals.unchanged}
            testId="station-diff-total-unchanged"
          />
        </div>
      ) : null}

      {isFetching && !queryPending && !isError ? (
        <p
          role="status"
          data-testid="station-diff-refreshing"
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
        errorFallback="Nie udało się pobrać różnic stacji."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <div data-testid="station-diff-empty">
            <EmptyState
              title="Brak różnic między wybranymi datami"
              description="W wybranym zakresie dat nie zmieniono żadnych stacji."
            />
          </div>
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {items.length > 0 ? (
            <div data-testid="station-diff-table" className="min-w-0">
              <DataTable
                rows={items}
                columns={columns}
                rowKey={(item) => item.station_id}
                rowTestId={(item) => `station-diff-row-${item.station_id}`}
                ariaLabel="Różnice stacji"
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
                onChange({ from, to, page: nextPage })
              }
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
