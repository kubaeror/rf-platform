import { useEffect, useMemo, useRef, useState } from 'react'
import { useLocation } from 'react-router-dom'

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
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { AdminAuditEntry } from '@/types/api'

import { RawCode } from '../adminLabels'
import {
  normalizeAdminSearch,
  useAdminSearchState,
  useDebouncedAdminField,
  useOutOfRangePageRecovery,
} from '../adminUrlState'
import {
  auditDateRangeError,
  auditDateRangeQuery,
  buildAuditSearch,
  emptyAuditSearch,
  parseAuditSearch,
  type AuditSearch,
} from './auditSearch'
import { useAdminAudit, type AdminAuditParams } from './useAdminAudit'

export const AUDIT_LOG_PAGE_SIZE = 20
export const AUDIT_LOG_SEARCH_DEBOUNCE_MS = 250

const OUTCOME_LABELS: Record<string, string> = {
  SUCCESS: 'Sukces',
  DENIED: 'Odmowa',
  ERROR: 'Błąd',
}

const OUTCOME_TONES: Record<string, StatusTone> = {
  SUCCESS: 'success',
  DENIED: 'danger',
  ERROR: 'warning',
}

function isKnownAuditOutcome(outcome: string): boolean {
  return Object.prototype.hasOwnProperty.call(OUTCOME_LABELS, outcome)
}

function auditOutcomeLabel(outcome: string): string {
  return isKnownAuditOutcome(outcome)
    ? OUTCOME_LABELS[outcome]
    : 'Nieznana wartość'
}

function auditOutcomeTone(outcome: string): StatusTone {
  return OUTCOME_TONES[outcome] ?? 'neutral'
}

/**
 * Format the stored audit `detail` JSON as indented plain text. The value is
 * always rendered as a React text child inside `<pre>`; it is never parsed as
 * HTML.
 */
export function formatAuditDetail(detail: unknown): string {
  if (typeof detail === 'string') {
    return detail
  }

  try {
    return JSON.stringify(detail, null, 2) ?? '{}'
  } catch {
    return '{}'
  }
}

function AuditDetailDialog({
  entry,
  onOpenChange,
}: {
  entry: AdminAuditEntry | null
  onOpenChange: (open: boolean) => void
}) {
  return (
    <Dialog open={entry !== null} onOpenChange={onOpenChange}>
      <DialogContent
        data-testid="audit-detail-dialog"
        size="lg"
        showCloseButton={false}
        className="min-w-0"
      >
        <DialogHeader>
          <DialogTitle>Szczegóły wpisu audytu</DialogTitle>
          <DialogDescription>
            Surowy zapis szczegółów operacji administracyjnej (tylko do
            odczytu).
          </DialogDescription>
        </DialogHeader>

        <pre
          data-testid="audit-detail-json"
          className="min-w-0 max-w-full overflow-auto rounded-lg border border-border bg-muted/40 p-3 font-mono text-xs break-all whitespace-pre-wrap"
        >
          {entry ? formatAuditDetail(entry.detail) : ''}
        </pre>

        <DialogFooter showCloseButton />
      </DialogContent>
    </Dialog>
  )
}

export function AuditLogPage() {
  const location = useLocation()
  const { value, writeSearch } = useAdminSearchState({
    parse: parseAuditSearch,
    build: buildAuditSearch,
  })

  // Two debounced text fields can commit in the same tick; merge each commit
  // onto the latest known search state so a sibling commit's navigation is not
  // overwritten by a stale render closure. Sync only when the parsed URL state
  // actually changes so a commit is not clobbered by an unrelated render.
  const latestValueRef = useRef(value)
  useEffect(() => {
    latestValueRef.current = value
  }, [value])

  function commitSearch(
    next: AuditSearch,
    options?: { replace?: boolean },
  ) {
    latestValueRef.current = next
    writeSearch(next, options)
  }

  const actionField = useDebouncedAdminField({
    urlValue: value.action,
    onCommit: (next) =>
      commitSearch({
        ...latestValueRef.current,
        action: next,
        page: 1,
      }),
    delayMs: AUDIT_LOG_SEARCH_DEBOUNCE_MS,
  })
  const actorField = useDebouncedAdminField({
    urlValue: value.actor,
    onCommit: (next) =>
      commitSearch({
        ...latestValueRef.current,
        actor: next,
        page: 1,
      }),
    delayMs: AUDIT_LOG_SEARCH_DEBOUNCE_MS,
  })

  const [dateDraft, setDateDraft] = useState({
    from: value.from,
    to: value.to,
  })
  const [previousRange, setPreviousRange] = useState({
    key: location.key,
    from: value.from,
    to: value.to,
  })
  const [dateError, setDateError] = useState<string | null>(null)
  const [selected, setSelected] = useState<AdminAuditEntry | null>(null)

  // Adopt router-driven date changes during render so the first paint already
  // shows the URL values without an effect-driven cascading update. Keying on
  // location.key also resets an invalid local draft on back/forward or repeated
  // navigation to the same date range.
  if (
    previousRange.key !== location.key ||
    previousRange.from !== value.from ||
    previousRange.to !== value.to
  ) {
    setPreviousRange({
      key: location.key,
      from: value.from,
      to: value.to,
    })
    setDateDraft({ from: value.from, to: value.to })
    setDateError(null)
  }

  const { action, actor, from, to, page } = value
  const params = useMemo<AdminAuditParams>(
    () => ({
      action: action || undefined,
      actor: actor || undefined,
      ...auditDateRangeQuery({ from, to }),
      limit: AUDIT_LOG_PAGE_SIZE,
      offset: (page - 1) * AUDIT_LOG_PAGE_SIZE,
    }),
    [action, actor, from, page, to],
  )

  const { data, isPending, isError, isFetching, error, refetch } =
    useAdminAudit(params)

  const entries = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / AUDIT_LOG_PAGE_SIZE))
  const recoveringPage = useOutOfRangePageRecovery({
    page,
    pageSize: AUDIT_LOG_PAGE_SIZE,
    total,
    itemCount: entries.length,
    isError,
    onRecover: (nextPage) =>
      commitSearch(
        { ...latestValueRef.current, page: nextPage },
        { replace: true },
      ),
  })

  const hasActiveFilters =
    value.action !== '' ||
    actionField.value.trim() !== '' ||
    value.actor !== '' ||
    actorField.value.trim() !== '' ||
    value.from !== '' ||
    value.to !== '' ||
    dateDraft.from !== '' ||
    dateDraft.to !== ''

  const queryPending = (isPending && !data) || recoveringPage
  const queryError = isError && entries.length === 0
  const queryEmpty =
    !isPending && !isError && !recoveringPage && entries.length === 0

  function handleDateChange(field: 'from' | 'to', nextValue: string) {
    const nextDraft = { ...dateDraft, [field]: nextValue }
    setDateDraft(nextDraft)

    const validation = auditDateRangeError(nextDraft.from, nextDraft.to)
    if (validation) {
      setDateError(validation)
      return
    }

    setDateError(null)
    const current = latestValueRef.current
    if (nextDraft.from !== current.from || nextDraft.to !== current.to) {
      commitSearch({
        ...current,
        from: nextDraft.from,
        to: nextDraft.to,
        page: 1,
      })
    }
  }

  function clearFilters() {
    actionField.reset('')
    actorField.reset('')
    setDateDraft({ from: '', to: '' })
    setDateError(null)

    const next = emptyAuditSearch()
    const targetSearch = buildAuditSearch(next).toString()
    if (normalizeAdminSearch(location.search) === targetSearch) {
      latestValueRef.current = next
      return
    }

    const alreadyAtDefaults =
      value.action === '' &&
      value.actor === '' &&
      value.from === '' &&
      value.to === '' &&
      value.page === 1
    commitSearch(next, { replace: alreadyAtDefaults })
  }

  const columns: DataTableColumn<AdminAuditEntry>[] = [
    {
      id: 'createdAt',
      header: 'Czas',
      mobile: 'meta',
      cell: (entry) => (
        <span className="text-muted-foreground">
          {formatDateTime(entry.created_at)}
        </span>
      ),
    },
    {
      id: 'actor',
      header: 'Aktor',
      mobile: 'meta',
      cell: (entry) => (
        <span className="font-medium break-words">
          {entry.actor_username || EMPTY_VALUE}
        </span>
      ),
    },
    {
      id: 'action',
      header: 'Akcja',
      mobile: 'title',
      cell: (entry) => (
        <code className="font-mono text-xs break-all">{entry.action}</code>
      ),
    },
    {
      id: 'target',
      header: 'Cel',
      mobile: 'body',
      cell: (entry) => (
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="break-words">
            {entry.target_type || EMPTY_VALUE}
          </span>
          {entry.target_id ? <RawCode>{entry.target_id}</RawCode> : null}
        </span>
      ),
    },
    {
      id: 'outcome',
      header: 'Wynik',
      mobile: 'meta',
      cell: (entry) => (
        <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
          <StatusBadge tone={auditOutcomeTone(entry.outcome)}>
            {auditOutcomeLabel(entry.outcome)}
          </StatusBadge>
          {!isKnownAuditOutcome(entry.outcome) && entry.outcome.trim() ? (
            <RawCode>{entry.outcome}</RawCode>
          ) : null}
        </span>
      ),
    },
    {
      id: 'sourceIp',
      header: 'IP',
      mobile: 'body',
      cell: (entry) =>
        entry.source_ip ? (
          <span className="font-mono text-xs break-all">
            {entry.source_ip}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (entry) => (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => setSelected(entry)}
        >
          Szczegóły
        </Button>
      ),
    },
  ]

  return (
    <section
      data-testid="admin-audit-page"
      aria-label="Dziennik audytu"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Dziennik audytu"
        description="Zapis operacji administracyjnych: kto, co, kiedy i z jakim wynikiem. Widok tylko do odczytu."
      />

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <Field
          id="audit-action-filter"
          label="Akcja"
          className="min-w-0 flex-1 basis-full sm:basis-64"
        >
          {({ id }) => (
            <Input
              id={id}
              type="text"
              value={actionField.value}
              onChange={(event) =>
                actionField.onChange(event.target.value)
              }
              placeholder="np. POST /api/v1/admin/users"
              autoComplete="off"
              spellCheck={false}
              className="min-w-0 font-mono"
            />
          )}
        </Field>

        <Field
          id="audit-actor-filter"
          label="Aktor"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id }) => (
            <Input
              id={id}
              type="text"
              value={actorField.value}
              onChange={(event) =>
                actorField.onChange(event.target.value)
              }
              placeholder="np. anna"
              autoComplete="off"
              spellCheck={false}
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="audit-from-filter"
          label="Data od"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id }) => (
            <Input
              id={id}
              type="date"
              value={dateDraft.from}
              onChange={(event) =>
                handleDateChange('from', event.target.value)
              }
              aria-invalid={dateError ? true : undefined}
              aria-describedby={dateError ? 'audit-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="audit-to-filter"
          label="Data do"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id }) => (
            <Input
              id={id}
              type="date"
              value={dateDraft.to}
              onChange={(event) =>
                handleDateChange('to', event.target.value)
              }
              aria-invalid={dateError ? true : undefined}
              aria-describedby={dateError ? 'audit-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>
      </FilterBar>

      {dateError ? (
        <p
          id="audit-date-error"
          role="alert"
          data-testid="audit-date-error"
          className="text-sm break-words text-destructive"
        >
          {dateError}
        </p>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać dziennika audytu."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak wpisów audytu"
            description={
              hasActiveFilters
                ? 'Zmień filtry lub wyczyść wyszukiwanie.'
                : 'Wpisy dziennika pojawią się po pierwszej operacji administracyjnej.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć dziennika audytu. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {entries.length > 0 ? (
            <div data-testid="audit-log-table" className="min-w-0">
              <DataTable
                rows={entries}
                columns={columns}
                rowKey={(entry) => entry.id}
                rowTestId={() => 'audit-entry-row'}
                ariaLabel="Dziennik audytu"
              />
            </div>
          ) : null}

          {!isError && data && data.total > 0 ? (
            <Pagination
              page={page}
              pageCount={pageCount}
              total={data.total}
              onPageChange={(nextPage) =>
                commitSearch({ ...latestValueRef.current, page: nextPage })
              }
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>

      <AuditDetailDialog
        entry={selected}
        onOpenChange={(open) => {
          if (!open) {
            setSelected(null)
          }
        }}
      />
    </section>
  )
}
