import { Download, Loader2 } from 'lucide-react'
import { useEffect, useMemo, useRef, useState } from 'react'
import { Link, useLocation } from 'react-router-dom'
import { toast } from 'sonner'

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
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { saveBlob } from '@/features/export/download'
import { apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { RequestLogEntry } from '@/types/api'

import {
  normalizeAdminSearch,
  useAdminSearchState,
  useDebouncedAdminField,
  useOutOfRangePageRecovery,
} from '../adminUrlState'
import { formatByteSize } from '../data-status/useDataStatus'
import {
  buildRequestLogSearch,
  emptyRequestLogSearch,
  isValidRequestLogStatus,
  parseRequestLogSearch,
  REQUEST_LOG_METHOD_FILTER_VALUES,
  REQUEST_LOG_STATUS_ERROR,
  requestLogDateRangeError,
  requestLogDateRangeQuery,
  type RequestLogMethod,
  type RequestLogSearch,
} from './requestLogSearch'
import { useRequestLog, type RequestLogParams } from './useRequestLog'

export const REQUEST_LOG_PAGE_SIZE = 50
export const REQUEST_LOG_SEARCH_DEBOUNCE_MS = 250
export const REQUEST_LOG_EXPORT_LIMIT = 10_000
export const REQUEST_LOG_EXPORT_MAX_LIMIT = 50_000

export const REQUEST_LOG_DESCRIPTION =
  'Log zapytań do API (kto, jaki endpoint, status, czas). Nie zapisuje ciał żądań, ciasteczek ani sekretów; retencja 30 dni.'

export function requestLogStatusTone(status: number): StatusTone {
  if (status >= 500) {
    return 'danger'
  }

  if (status === 401 || status === 403) {
    return 'danger'
  }

  if (status >= 400) {
    return 'warning'
  }

  if (status >= 200 && status < 400) {
    return 'success'
  }

  return 'neutral'
}

function RequestLogDetailDialog({
  entry,
  onOpenChange,
}: {
  entry: RequestLogEntry | null
  onOpenChange: (open: boolean) => void
}) {
  return (
    <Dialog open={entry !== null} onOpenChange={onOpenChange}>
      <DialogContent
        data-testid="request-log-detail-dialog"
        size="lg"
        showCloseButton={false}
        className="min-w-0"
      >
        <DialogHeader>
          <DialogTitle>Szczegóły zapisu logu</DialogTitle>
          <DialogDescription>
            Zredagowany zapis żądania (bez ciał, ciasteczek ani sekretów).
            Wartości są wyświetlane jako tekst.
          </DialogDescription>
        </DialogHeader>

        {entry ? (
          <dl className="grid min-w-0 gap-3 text-sm">
            <div className="min-w-0">
              <dt className="text-xs font-medium text-muted-foreground">
                Query
              </dt>
              <dd className="min-w-0">
                <pre
                  data-testid="request-log-detail-query"
                  className="mt-1 min-w-0 max-w-full overflow-auto rounded-lg border border-border bg-muted/40 p-3 font-mono text-xs break-all whitespace-pre-wrap"
                >
                  {entry.query ?? EMPTY_VALUE}
                </pre>
              </dd>
            </div>

            <div className="min-w-0">
              <dt className="text-xs font-medium text-muted-foreground">
                Klucze query
              </dt>
              <dd className="min-w-0">
                <code
                  data-testid="request-log-detail-query-keys"
                  className="font-mono text-xs break-all"
                >
                  {entry.query_keys.length > 0
                    ? entry.query_keys.join(', ')
                    : EMPTY_VALUE}
                </code>
              </dd>
            </div>

            <div className="min-w-0">
              <dt className="text-xs font-medium text-muted-foreground">
                User-Agent
              </dt>
              <dd className="min-w-0">
                <pre
                  data-testid="request-log-detail-user-agent"
                  className="mt-1 min-w-0 max-w-full overflow-auto rounded-lg border border-border bg-muted/40 p-3 font-mono text-xs break-all whitespace-pre-wrap"
                >
                  {entry.user_agent ?? EMPTY_VALUE}
                </pre>
              </dd>
            </div>
          </dl>
        ) : null}

        <DialogFooter showCloseButton />
      </DialogContent>
    </Dialog>
  )
}

export function RequestLogPage() {
  const location = useLocation()
  const { value, writeSearch } = useAdminSearchState({
    parse: parseRequestLogSearch,
    build: buildRequestLogSearch,
  })

  // Two debounced text fields can commit in the same tick; merge each commit
  // onto the latest known search state so a sibling commit's navigation is not
  // overwritten by a stale render closure.
  const latestValueRef = useRef(value)
  useEffect(() => {
    latestValueRef.current = value
  }, [value])

  function commitSearch(
    next: RequestLogSearch,
    options?: { replace?: boolean },
  ) {
    latestValueRef.current = next
    writeSearch(next, options)
  }

  const usernameField = useDebouncedAdminField({
    urlValue: value.username,
    onCommit: (next) =>
      commitSearch({
        ...latestValueRef.current,
        username: next,
        page: 1,
      }),
    delayMs: REQUEST_LOG_SEARCH_DEBOUNCE_MS,
  })
  const routeField = useDebouncedAdminField({
    urlValue: value.route,
    onCommit: (next) =>
      commitSearch({
        ...latestValueRef.current,
        route: next,
        page: 1,
      }),
    delayMs: REQUEST_LOG_SEARCH_DEBOUNCE_MS,
  })

  const [dateDraft, setDateDraft] = useState({
    from: value.from,
    to: value.to,
  })
  const [previousRange, setPreviousRange] = useState({
    from: value.from,
    to: value.to,
  })
  const [dateError, setDateError] = useState<string | null>(null)

  const [statusDraft, setStatusDraft] = useState(value.status)
  const [previousStatus, setPreviousStatus] = useState(value.status)
  const [statusError, setStatusError] = useState<string | null>(null)

  const [selected, setSelected] = useState<RequestLogEntry | null>(null)
  const [pendingExport, setPendingExport] = useState<'csv' | 'json' | null>(
    null,
  )

  // Adopt router-driven date/status changes during render so the first paint
  // already shows the URL values without an effect-driven cascading update.
  if (previousRange.from !== value.from || previousRange.to !== value.to) {
    setPreviousRange({ from: value.from, to: value.to })
    setDateDraft({ from: value.from, to: value.to })
    setDateError(null)
  }
  if (previousStatus !== value.status) {
    setPreviousStatus(value.status)
    setStatusDraft(value.status)
    setStatusError(null)
  }

  const { username, method, route, status, from, to, page } = value

  const filterParams = useMemo<
    Omit<RequestLogParams, 'limit' | 'offset'>
  >(() => {
    const next: Omit<RequestLogParams, 'limit' | 'offset'> = {}

    if (username) {
      next.username = username
    }
    if (method !== 'ALL') {
      next.method = method
    }
    if (route) {
      next.route = route
    }
    if (status) {
      next.status = Number(status)
    }
    Object.assign(next, requestLogDateRangeQuery({ from, to }))

    return next
  }, [from, method, route, status, to, username])

  const params = useMemo<RequestLogParams>(
    () => ({
      ...filterParams,
      limit: REQUEST_LOG_PAGE_SIZE,
      offset: (page - 1) * REQUEST_LOG_PAGE_SIZE,
    }),
    [filterParams, page],
  )

  const { data, isPending, isError, isFetching, error, refetch } =
    useRequestLog(params)

  const entries = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / REQUEST_LOG_PAGE_SIZE))
  const recoveringPage = useOutOfRangePageRecovery({
    page,
    pageSize: REQUEST_LOG_PAGE_SIZE,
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
    value.username !== '' ||
    usernameField.value.trim() !== '' ||
    value.method !== 'ALL' ||
    value.route !== '' ||
    routeField.value.trim() !== '' ||
    value.status !== '' ||
    statusDraft.trim() !== '' ||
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

    const validation = requestLogDateRangeError(nextDraft.from, nextDraft.to)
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

  function handleStatusChange(nextValue: string) {
    setStatusDraft(nextValue)
    const trimmed = nextValue.trim()

    if (trimmed === '') {
      setStatusError(null)
      const current = latestValueRef.current
      if (current.status !== '') {
        commitSearch({ ...current, status: '', page: 1 })
      }
      return
    }

    if (!isValidRequestLogStatus(trimmed)) {
      setStatusError(REQUEST_LOG_STATUS_ERROR)
      return
    }

    setStatusError(null)
    const current = latestValueRef.current
    if (current.status !== trimmed) {
      commitSearch({ ...current, status: trimmed, page: 1 })
    }
  }

  function clearFilters() {
    usernameField.reset('')
    routeField.reset('')
    setDateDraft({ from: '', to: '' })
    setDateError(null)
    setStatusDraft('')
    setStatusError(null)

    const next = emptyRequestLogSearch()
    const targetSearch = buildRequestLogSearch(next).toString()
    if (normalizeAdminSearch(location.search) === targetSearch) {
      latestValueRef.current = next
      return
    }

    const alreadyAtDefaults =
      value.username === '' &&
      value.method === 'ALL' &&
      value.route === '' &&
      value.status === '' &&
      value.from === '' &&
      value.to === '' &&
      value.page === 1
    commitSearch(next, { replace: alreadyAtDefaults })
  }

  async function handleExport(format: 'csv' | 'json') {
    if (pendingExport !== null) {
      return
    }

    setPendingExport(format)
    try {
      const { blob, filename } = await apiDownload(
        '/api/v1/admin/request-log/export',
        {
          format,
          ...filterParams,
          limit: REQUEST_LOG_EXPORT_LIMIT,
        },
      )
      saveBlob(blob, filename)
      toast.success('Pobrano eksport logu zapytań.')
    } catch (exportError) {
      toast.error(
        apiErrorMessage(
          exportError,
          'Nie udało się wyeksportować logu zapytań.',
        ),
      )
    } finally {
      setPendingExport(null)
    }
  }

  const columns: DataTableColumn<RequestLogEntry>[] = [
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
      id: 'username',
      header: 'Użytkownik',
      mobile: 'meta',
      cell: (entry) => (
        <span className="font-medium break-words">
          {entry.username?.trim() || 'Anonim'}
        </span>
      ),
    },
    {
      id: 'method',
      header: 'Metoda',
      mobile: 'meta',
      cell: (entry) => (
        <span className="font-mono text-xs">{entry.method}</span>
      ),
    },
    {
      id: 'route',
      header: 'Endpoint',
      mobile: 'title',
      cell: (entry) => (
        <code className="font-mono text-xs break-all">{entry.route}</code>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (entry) => (
        <StatusBadge tone={requestLogStatusTone(entry.status)}>
          {entry.status}
        </StatusBadge>
      ),
    },
    {
      id: 'duration',
      header: 'Czas (ms)',
      align: 'right',
      mobile: 'meta',
      cell: (entry) => (
        <span className="tabular-nums">{entry.duration_ms} ms</span>
      ),
    },
    {
      id: 'responseBytes',
      header: 'Rozmiar',
      align: 'right',
      mobile: 'meta',
      cell: (entry) => (
        <span className="tabular-nums">
          {formatByteSize(entry.response_bytes)}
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
      data-testid="admin-request-log-page"
      aria-label="Log zapytań"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Log zapytań"
        description={REQUEST_LOG_DESCRIPTION}
        actions={
          <>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={pendingExport !== null}
              aria-busy={pendingExport === 'csv' || undefined}
              onClick={() => {
                void handleExport('csv')
              }}
            >
              {pendingExport === 'csv' ? (
                <Loader2 aria-hidden="true" className="animate-spin" />
              ) : (
                <Download aria-hidden="true" />
              )}
              Eksportuj CSV
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={pendingExport !== null}
              aria-busy={pendingExport === 'json' || undefined}
              onClick={() => {
                void handleExport('json')
              }}
            >
              {pendingExport === 'json' ? (
                <Loader2 aria-hidden="true" className="animate-spin" />
              ) : (
                <Download aria-hidden="true" />
              )}
              Eksportuj JSON
            </Button>
          </>
        }
      />

      <div className="flex min-w-0 flex-col gap-1 text-sm text-muted-foreground">
        <p className="min-w-0 break-words">
          Zasady przetwarzania i retencji opisuje sekcja{' '}
          <Link
            to="/about?sekcja=rodo"
            data-testid="request-log-about-link"
            className="rounded-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center"
          >
            RODO i prywatność
          </Link>
          .
        </p>
        <p
          data-testid="request-log-export-note"
          className="min-w-0 break-words"
        >
          {`Eksport obejmuje maksymalnie 10 000 najnowszych wierszy (limit API: 50 000). Zawęż filtry, aby pobrać pełny zakres.`}
        </p>
      </div>

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <Field
          id="request-log-username-filter"
          label="Użytkownik"
          hint="Dokładna nazwa użytkownika (bez względu na wielkość liter)."
          className="min-w-0 flex-1 basis-full sm:basis-56"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="text"
              value={usernameField.value}
              onChange={(event) => usernameField.onChange(event.target.value)}
              placeholder="np. anna"
              autoComplete="off"
              spellCheck={false}
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="request-log-method-filter"
          label="Metoda"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.method}
              onValueChange={(next) =>
                commitSearch({
                  ...latestValueRef.current,
                  method: next as RequestLogMethod,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Metoda"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszystkie metody" />
              </SelectTrigger>
              <SelectContent>
                {REQUEST_LOG_METHOD_FILTER_VALUES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {option === 'ALL' ? 'Wszystkie metody' : option}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="request-log-route-filter"
          label="Endpoint"
          hint="Fragment ścieżki (bez względu na wielkość liter)."
          className="min-w-0 flex-1 basis-full sm:basis-64"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="text"
              value={routeField.value}
              onChange={(event) => routeField.onChange(event.target.value)}
              placeholder="np. /api/v1/bts"
              autoComplete="off"
              spellCheck={false}
              className="min-w-0 font-mono"
            />
          )}
        </Field>

        <Field
          id="request-log-status-filter"
          label="Status"
          error={statusError ?? undefined}
          className="min-w-0 flex-1 basis-32"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="text"
              inputMode="numeric"
              value={statusDraft}
              onChange={(event) => handleStatusChange(event.target.value)}
              placeholder="np. 404"
              autoComplete="off"
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="request-log-from-filter"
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
              aria-describedby={dateError ? 'request-log-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>

        <Field
          id="request-log-to-filter"
          label="Data do"
          className="min-w-0 flex-1 basis-40"
        >
          {({ id }) => (
            <Input
              id={id}
              type="date"
              value={dateDraft.to}
              onChange={(event) => handleDateChange('to', event.target.value)}
              aria-invalid={dateError ? true : undefined}
              aria-describedby={dateError ? 'request-log-date-error' : undefined}
              className="min-w-0"
            />
          )}
        </Field>
      </FilterBar>

      {dateError ? (
        <p
          id="request-log-date-error"
          role="alert"
          data-testid="request-log-date-error"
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
        errorFallback="Nie udało się pobrać logu zapytań."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak zapisów w wybranym zakresie"
            description={
              hasActiveFilters
                ? 'Zmień filtry lub wyczyść wyszukiwanie.'
                : 'Nowe żądania API pojawią się tutaj automatycznie.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć logu zapytań. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {entries.length > 0 ? (
            <div data-testid="request-log-table" className="min-w-0">
              <DataTable
                rows={entries}
                columns={columns}
                rowKey={(entry) => entry.id}
                rowTestId={() => 'request-log-row'}
                ariaLabel="Log zapytań"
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

      <RequestLogDetailDialog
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
