import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { toast } from 'sonner'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  SortDirection,
  WorkerRunSummary,
  WorkerSort,
  WorkerStatus,
} from '@/types/api'

import {
  AdminEnumBadge,
  RawCode,
  SourceIdentifier,
  workerDisplayCode,
  workerDisplayName,
} from '../adminLabels'
import {
  useAdminSearchState,
  useDebouncedAdminField,
} from '../adminUrlState'
import { SortableHeader, sortAriaValue } from '../adminTable'
import {
  buildWorkersSearch,
  emptyWorkersSearch,
  parseWorkersSearch,
} from './workersSearch'
import {
  formatWorkerAge,
  formatWorkerInterval,
  formatWorkerRetention,
  groupWorkersByCategory,
  useUpdateWorkerEnabled,
  useWorkerDetail,
  useWorkers,
  WorkerCategoryBadge,
  workerHealthLabel,
  workerHealthTone,
  workerStatusLabel,
  workerStatusTone,
  WorkerEnabledBadge,
  WorkerFetchModeBadge,
  WorkerKindBadge,
  WorkerNotRunBadge,
  WORKER_CATEGORIES,
  WORKER_DATA_CATEGORIES,
  WORKER_KINDS,
  WORKERS_SEARCH_DEBOUNCE_MS,
  WORKER_STATUSES,
} from './useWorkers'

const ALL = 'ALL'
type EnabledFilter = 'ALL' | 'true' | 'false'

const INITIAL_ORDER: Record<WorkerSort, SortDirection> = {
  worker: 'asc',
  category: 'asc',
  data_category: 'asc',
  kind: 'asc',
  status: 'asc',
  last_success_at: 'desc',
  items_seen: 'desc',
  priority: 'asc',
  expected_interval_secs: 'asc',
  items_changed: 'desc',
}

function DetailItem({
  label,
  children,
  className,
}: {
  label: string
  children: ReactNode
  className?: string
}) {
  return (
    <div className={`flex min-w-0 flex-col gap-0.5 ${className ?? ''}`}>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

function RunsTable({ runs }: { runs: WorkerRunSummary[] }) {
  const columns: DataTableColumn<WorkerRunSummary>[] = [
    {
      id: 'startedAt',
      header: 'Rozpoczęto',
      mobile: 'meta',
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
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (run) => (
        <StatusBadge tone={workerStatusTone(run.status)}>
          {workerStatusLabel(run.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'seen',
      header: 'Widziane',
      align: 'right',
      mobile: 'meta',
      cell: (run) => formatCount(run.items_seen),
    },
    {
      id: 'changed',
      header: 'Zmienione',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.items_changed),
    },
    {
      id: 'error',
      header: 'Błąd',
      mobile: 'body',
      cell: (run) =>
        run.error ? (
          <span className="block max-w-full break-words text-destructive">
            {run.error}
          </span>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  return (
    <div data-testid="worker-runs-table" className="min-w-0">
      <DataTable
        rows={runs}
        columns={columns}
        rowKey={(run) => run.id}
        rowTestId={() => 'worker-run-row'}
        ariaLabel="Ostatnie uruchomienia workera"
      />
    </div>
  )
}

function WorkerDetailDrawer({
  workerName,
  onClose,
}: {
  workerName: string
  onClose: () => void
}) {
  const { data, isPending, isError, error, refetch } =
    useWorkerDetail(workerName)
  const updateWorker = useUpdateWorkerEnabled()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [confirmError, setConfirmError] = useState<string | null>(null)
  const triggerRef = useRef<HTMLButtonElement>(null)
  const cancelRef = useRef<HTMLButtonElement>(null)
  const wasConfirmingRef = useRef(false)

  const worker = data?.worker
  const runs = data?.runs ?? []
  const displayName = worker
    ? workerDisplayName(worker)
    : workerName
  const displayCode = worker ? workerDisplayCode(worker) : workerName

  useEffect(() => {
    if (confirmOpen) {
      wasConfirmingRef.current = true
      cancelRef.current?.focus()
      return
    }

    if (wasConfirmingRef.current) {
      wasConfirmingRef.current = false
      triggerRef.current?.focus()
    }
  }, [confirmOpen])

  async function confirmToggle() {
    if (!worker || !worker.has_catalog) {
      return
    }

    setConfirmError(null)

    try {
      await updateWorker.mutateAsync({
        worker: worker.worker,
        enabled: !worker.enabled,
      })
      toast.success('Zapisano flagę katalogową workera.')
      setConfirmOpen(false)
    } catch (mutationError) {
      const message = apiErrorMessage(
        mutationError,
        'Nie udało się zmienić flagi katalogowej workera.',
      )
      setConfirmError(message)
      toast.error(message)
    }
  }

  function cancelConfirm() {
    setConfirmError(null)
    setConfirmOpen(false)
  }

  return (
    <Sheet open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent
        side="right"
        size="xl"
        className="w-full overflow-x-hidden"
        data-testid="worker-detail-drawer"
      >
        <SheetHeader>
          <SheetTitle>{displayName}</SheetTitle>
          <SheetDescription>
            <span className="flex min-w-0 flex-wrap items-center gap-1">
              <span>Kod workera:</span>
              <RawCode>{displayCode ?? workerName}</RawCode>
            </span>
          </SheetDescription>
        </SheetHeader>

        {isPending && !worker ? (
          <div className="px-4">
            <LoadingState variant="detail" />
          </div>
        ) : null}

        {isError && !worker ? (
          <div className="px-4">
            <ErrorState
              message={apiErrorMessage(
                error,
                'Nie udało się pobrać szczegółów workera.',
              )}
              onRetry={() => refetch({ throwOnError: true })}
            />
          </div>
        ) : null}

        {worker ? (
          <div className="flex min-w-0 flex-col gap-4 px-4 pb-6">
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć szczegółów workera. Pokazuję ostatnie znane dane."
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            <div className="flex flex-wrap items-center gap-2">
              <WorkerEnabledBadge
                enabled={worker.enabled}
                hasCatalog={worker.has_catalog}
              />
              <StatusBadge tone={workerStatusTone(worker.status)}>
                {workerStatusLabel(worker.status)}
              </StatusBadge>
              {worker.has_run ? (
                <StatusBadge tone={workerHealthTone(worker.healthy)}>
                  {workerHealthLabel(worker.healthy)}
                </StatusBadge>
              ) : (
                <WorkerNotRunBadge />
              )}
            </div>

            <dl className="grid min-w-0 gap-3 sm:grid-cols-2">
              <DetailItem label="Klucz źródła">
                <SourceIdentifier value={worker.source_key} />
              </DetailItem>
              <DetailItem label="Nazwa źródła">
                {worker.source_name ?? EMPTY_VALUE}
              </DetailItem>
              <DetailItem label="Kategoria">
                <WorkerCategoryBadge category={worker.category} />
              </DetailItem>
              <DetailItem label="Dane">
                <AdminEnumBadge
                  group="workerDataCategory"
                  value={worker.data_category}
                />
              </DetailItem>
              <DetailItem label="Rodzaj">
                <WorkerKindBadge workerKind={worker.worker_kind} />
              </DetailItem>
              <DetailItem label="Tryb pobierania">
                <WorkerFetchModeBadge fetchMode={worker.fetch_mode} />
              </DetailItem>
              <DetailItem label="Wdrożenie">
                <AdminEnumBadge
                  group="workerDeploymentKind"
                  value={worker.deployment_kind}
                />
              </DetailItem>
              <DetailItem label="Tryb zdrowia">
                <AdminEnumBadge
                  group="workerHealthMode"
                  value={worker.health_mode}
                />
              </DetailItem>
              <DetailItem label="Priorytet">
                {formatCount(worker.priority)}
              </DetailItem>
              <DetailItem label="Harmonogram">
                {worker.schedule ?? EMPTY_VALUE}
              </DetailItem>
              <DetailItem label="Retencja">
                {formatWorkerRetention(worker.retention_days)}
              </DetailItem>
              <DetailItem label="Interwał">
                {formatWorkerInterval(worker.expected_interval_secs)}
              </DetailItem>
              <DetailItem label="Ostatni start">
                {formatDateTime(worker.last_started_at)}
              </DetailItem>
              <DetailItem label="Ostatnie zakończenie">
                {formatDateTime(worker.last_finished_at)}
              </DetailItem>
              <DetailItem label="Ostatni sukces">
                {worker.has_run && worker.last_success_at ? (
                  <span>
                    {formatWorkerAge(worker.age_seconds)} (
                    {formatDateTime(worker.last_success_at)})
                  </span>
                ) : (
                  <span className="text-muted-foreground">
                    {worker.has_run ? 'Brak sukcesu' : 'Jeszcze nie uruchomiono'}
                  </span>
                )}
              </DetailItem>
              <DetailItem label="Widziane / zmienione">
                {worker.has_run
                  ? `${formatCount(worker.items_seen)} / ${formatCount(worker.items_changed)}`
                  : EMPTY_VALUE}
              </DetailItem>
              <DetailItem
                label="Punkt końcowy (zredagowany przez API)"
                className="sm:col-span-2"
              >
                {worker.endpoint ? (
                  <RawCode className="block">{worker.endpoint}</RawCode>
                ) : (
                  EMPTY_VALUE
                )}
              </DetailItem>
              <DetailItem label="Ostatni błąd" className="sm:col-span-2">
                {worker.last_error ? (
                  <span
                    role="alert"
                    className="block max-w-full break-words text-destructive"
                  >
                    {worker.last_error}
                  </span>
                ) : (
                  <span className="text-muted-foreground">{EMPTY_VALUE}</span>
                )}
              </DetailItem>
            </dl>

            {worker.has_catalog ? (
              <div
                className="flex min-w-0 flex-col gap-3 rounded-lg border border-border p-3"
                data-testid="worker-catalog-flag"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex min-w-0 flex-col gap-1">
                    <span className="text-sm font-medium">
                      Flaga katalogowa
                    </span>
                    <span className="max-w-96 text-xs text-muted-foreground">
                      Steruje tylko flagą w katalogu. Egzekwowanie flagi przez
                      runtime workera pojawi się wraz z wdrożeniem worker
                      runtime.
                    </span>
                  </div>
                  {!confirmOpen ? (
                    <Button
                      ref={triggerRef}
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={updateWorker.isPending}
                      onClick={() => {
                        setConfirmError(null)
                        setConfirmOpen(true)
                      }}
                    >
                      {worker.enabled ? 'Wyłącz flagę' : 'Włącz flagę'}
                    </Button>
                  ) : null}
                </div>

                {confirmOpen ? (
                  <div
                    data-testid="worker-flag-confirm"
                    role="group"
                    aria-label="Potwierdzenie zmiany flagi katalogowej"
                    className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted/30 p-3"
                  >
                    <h3 className="text-sm font-medium">
                      Zmienić flagę katalogową?
                    </h3>
                    <p className="text-sm break-words text-muted-foreground">
                      {worker.enabled
                        ? `Wyłączyć flagę katalogową workera ${worker.worker}?`
                        : `Włączyć flagę katalogową workera ${worker.worker}?`}{' '}
                      Ta zmiana steruje tylko katalogiem; runtime workera
                      zacznie ją egzekwować wraz z wdrożeniem worker runtime.
                    </p>

                    {confirmError ? (
                      <p
                        role="alert"
                        className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
                      >
                        {confirmError}
                      </p>
                    ) : null}

                    <div className="flex flex-wrap items-center gap-2">
                      <Button
                        ref={cancelRef}
                        type="button"
                        variant="outline"
                        size="sm"
                        disabled={updateWorker.isPending}
                        onClick={cancelConfirm}
                      >
                        Anuluj
                      </Button>
                      <Button
                        type="button"
                        size="sm"
                        disabled={updateWorker.isPending || !worker}
                        onClick={() => void confirmToggle()}
                      >
                        {updateWorker.isPending
                          ? 'Zapisywanie…'
                          : 'Zapisz flagę'}
                      </Button>
                    </div>
                  </div>
                ) : null}
              </div>
            ) : (
              <p
                data-testid="worker-no-catalog-note"
                className="rounded-lg border border-border p-3 text-sm text-muted-foreground"
              >
                Proces nie ma wpisu w katalogu — flagi katalogowej nie można
                zmienić. Dane pochodzą wyłącznie z ostatniego heartbeatu.
              </p>
            )}

            <div className="flex min-w-0 flex-col gap-2">
              <h4 className="text-sm font-semibold">Ostatnie uruchomienia</h4>
              {!worker.has_run && runs.length === 0 ? (
                <p role="status" className="text-sm text-muted-foreground">
                  Proces jeszcze nie był uruchamiany.
                </p>
              ) : null}
              {worker.has_run && runs.length === 0 ? (
                <p role="status" className="text-sm text-muted-foreground">
                  Brak zarejestrowanych uruchomień.
                </p>
              ) : null}
              {runs.length > 0 ? <RunsTable runs={runs} /> : null}
            </div>
          </div>
        ) : null}
      </SheetContent>
    </Sheet>
  )
}

function FleetSummary({ workers }: { workers: WorkerStatus[] }) {
  const summary = useMemo(
    () => ({
      total: workers.length,
      enabled: workers.filter((worker) => worker.enabled).length,
      healthy: workers.filter((worker) => worker.healthy === true).length,
      unhealthy: workers.filter((worker) => worker.healthy === false).length,
      notRun: workers.filter((worker) => !worker.has_run).length,
      disabled: workers.filter((worker) => !worker.enabled).length,
    }),
    [workers],
  )

  const items = [
    ['total', 'Workery', summary.total],
    ['enabled', 'Włączone', summary.enabled],
    ['healthy', 'Zdrowi', summary.healthy],
    ['unhealthy', 'Niesprawne / nieaktualne', summary.unhealthy],
    ['notRun', 'Bez uruchomienia', summary.notRun],
    ['disabled', 'Wyłączone', summary.disabled],
  ] as const

  return (
    <dl
      data-testid="worker-fleet-summary"
      aria-label="Podsumowanie floty workerów"
      className="grid min-w-0 grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6"
    >
      {items.map(([key, label, value]) => (
        <div
          key={key}
          data-testid="worker-fleet-summary-item"
          data-metric={key}
          className="min-w-0 rounded-lg border border-border bg-card px-3 py-2"
        >
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="text-lg font-semibold">{formatCount(value)}</dd>
        </div>
      ))}
    </dl>
  )
}

interface WorkerTableProps {
  workers: WorkerStatus[]
  sorting: { sort: WorkerSort | null; order: SortDirection }
  onSort: (sort: WorkerSort) => void
  onOpenDetails: (worker: WorkerStatus) => void
}

function WorkerGroupTable({
  workers,
  sorting,
  onSort,
  onOpenDetails,
}: WorkerTableProps) {
  const groups = useMemo(
    () =>
      groupWorkersByCategory(
        workers,
        sorting.sort === 'category' ? sorting.order : 'asc',
      ),
    [sorting.order, sorting.sort, workers],
  )

  const sortHeader = (field: WorkerSort, label: string) => (
    <SortableHeader
      field={field}
      label={label}
      activeField={sorting.sort}
      order={sorting.order}
      onSort={(next) => onSort(next as WorkerSort)}
    />
  )

  const columns: DataTableColumn<WorkerStatus>[] = [
    {
      id: 'worker',
      header: sortHeader('worker', 'Nazwa workera'),
      mobile: 'title',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'worker'),
      cell: (worker) => {
        const code = workerDisplayCode(worker)

        return (
          <div className="flex min-w-0 flex-col gap-1 whitespace-normal">
            <span className="font-medium break-words">
              {workerDisplayName(worker)}
            </span>
            {code ? <RawCode>{code}</RawCode> : null}
            <div className="flex flex-wrap gap-1">
              <WorkerEnabledBadge
                enabled={worker.enabled}
                hasCatalog={worker.has_catalog}
              />
              {!worker.has_run ? <WorkerNotRunBadge /> : null}
            </div>
          </div>
        )
      },
    },
    {
      id: 'category',
      header: sortHeader('category', 'Kategoria'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'category'),
      cell: (worker) => <WorkerCategoryBadge category={worker.category} />,
    },
    {
      id: 'dataCategory',
      header: sortHeader('data_category', 'Dane'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'data_category'),
      cell: (worker) => (
        <AdminEnumBadge
          group="workerDataCategory"
          value={worker.data_category}
        />
      ),
    },
    {
      id: 'kind',
      header: sortHeader('kind', 'Rodzaj'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'kind'),
      cell: (worker) => <WorkerKindBadge workerKind={worker.worker_kind} />,
    },
    {
      id: 'fetchMode',
      header: 'Tryb',
      mobile: 'body',
      cell: (worker) => (
        <WorkerFetchModeBadge fetchMode={worker.fetch_mode} />
      ),
    },
    {
      id: 'status',
      header: sortHeader('status', 'Status'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'status'),
      cell: (worker) => (
        <div className="flex flex-col items-start gap-1">
          <StatusBadge tone={workerStatusTone(worker.status)}>
            {workerStatusLabel(worker.status)}
          </StatusBadge>
          {worker.has_run ? (
            <StatusBadge tone={workerHealthTone(worker.healthy)}>
              {workerHealthLabel(worker.healthy)}
            </StatusBadge>
          ) : null}
        </div>
      ),
    },
    {
      id: 'lastSuccess',
      header: sortHeader('last_success_at', 'Ostatni sukces'),
      mobile: 'body',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'last_success_at'),
      cell: (worker) =>
        worker.has_run && worker.last_success_at ? (
          <div className="flex min-w-0 flex-col">
            <span>{formatWorkerAge(worker.age_seconds)}</span>
            <span className="text-xs text-muted-foreground">
              {formatDateTime(worker.last_success_at)}
            </span>
          </div>
        ) : (
          <span className="text-muted-foreground">
            {worker.has_run ? 'Brak sukcesu' : 'Jeszcze nie uruchomiono'}
          </span>
        ),
    },
    {
      id: 'interval',
      header: sortHeader(
        'expected_interval_secs',
        'Interwał',
      ),
      align: 'right',
      mobile: 'body',
      ariaSort: sortAriaValue(
        sorting.sort,
        sorting.order,
        'expected_interval_secs',
      ),
      cell: (worker) => formatWorkerInterval(worker.expected_interval_secs),
    },
    {
      id: 'itemsSeen',
      header: sortHeader('items_seen', 'Widziane'),
      align: 'right',
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'items_seen'),
      cell: (worker) =>
        worker.has_run ? formatCount(worker.items_seen) : EMPTY_VALUE,
    },
    {
      id: 'itemsChanged',
      header: sortHeader('items_changed', 'Zmienione'),
      align: 'right',
      mobile: 'body',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'items_changed'),
      cell: (worker) =>
        worker.has_run ? formatCount(worker.items_changed) : EMPTY_VALUE,
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (worker) => (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          aria-label={`Szczegóły workera ${worker.worker}`}
          onClick={() => onOpenDetails(worker)}
        >
          Szczegóły
        </Button>
      ),
    },
  ]

  return (
    <div data-testid="workers-table" className="min-w-0">
      <DataTable
        rows={workers}
        columns={columns}
        groups={groups.map((group) => ({
          key: group.category,
          rows: group.workers,
          testId: 'worker-category-group',
          headingTestId: 'worker-category-heading',
          attributes: { 'data-category': group.category },
          label: (
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-base font-semibold">
                {labelOf('workerCategory', group.category)}
              </h2>
              <span className="text-xs font-normal text-muted-foreground">
                {formatCount(group.workers.length)}
              </span>
            </div>
          ),
        }))}
        rowKey={(worker) => worker.worker}
        rowTestId={() => 'worker-row'}
        rowAttributes={(worker) => ({ 'data-worker': worker.worker })}
        ariaLabel="Workery"
      />
    </div>
  )
}

export function WorkersPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseWorkersSearch,
    build: buildWorkersSearch,
  })
  const searchField = useDebouncedAdminField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next }),
    delayMs: WORKERS_SEARCH_DEBOUNCE_MS,
  })
  const [selectedWorker, setSelectedWorker] = useState<string | null>(null)

  const params = useMemo(
    () => ({
      category: value.category === ALL ? undefined : value.category,
      data_category:
        value.data_category === ALL ? undefined : value.data_category,
      kind: value.kind === ALL ? undefined : value.kind,
      status: value.status === ALL ? undefined : value.status,
      enabled:
        value.enabled === ALL ? undefined : value.enabled === 'true',
      q: value.q || undefined,
      sort: value.sort ?? undefined,
      order: value.sort ? value.order : undefined,
    }),
    [
      value.category,
      value.data_category,
      value.enabled,
      value.kind,
      value.order,
      value.q,
      value.sort,
      value.status,
    ],
  )

  const { data, isPending, isError, error, refetch } = useWorkers(params)
  const workers = data?.workers ?? []
  const hasActiveFilters =
    value.category !== ALL ||
    value.data_category !== ALL ||
    value.kind !== ALL ||
    value.status !== ALL ||
    value.enabled !== ALL ||
    value.q !== '' ||
    searchField.value.trim() !== ''

  function changeSort(nextSort: WorkerSort) {
    const nextOrder: SortDirection =
      value.sort === nextSort
        ? value.order === 'asc'
          ? 'desc'
          : 'asc'
        : INITIAL_ORDER[nextSort]

    writeSearch({ ...value, sort: nextSort, order: nextOrder })
  }

  function clearFilters() {
    searchField.reset('')
    writeSearch({
      ...emptyWorkersSearch(),
      sort: value.sort,
      order: value.order,
    })
  }

  const queryPending = isPending && !data
  const queryError = isError && workers.length === 0
  const queryEmpty = !isPending && !isError && workers.length === 0

  return (
    <section
      data-testid="admin-workers-page"
      aria-label="Workery"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Workery"
        description="Katalog workerów i status ostatniego heartbeatu, odświeżany co 15 sekund. Flagę katalogową można zmienić w szczegółach workera."
      />

      <FleetSummary workers={workers} />

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj workera"
          placeholder="np. brandmeister"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="workers-category-filter"
          label="Kategoria"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.category}
              onValueChange={(next) =>
                writeSearch({ ...value, category: next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr kategorii"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie kategorie</SelectItem>
                {WORKER_CATEGORIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('workerCategory', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="workers-data-filter"
          label="Dane"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.data_category}
              onValueChange={(next) =>
                writeSearch({ ...value, data_category: next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr danych"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie dane</SelectItem>
                {WORKER_DATA_CATEGORIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('workerDataCategory', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="workers-kind-filter"
          label="Rodzaj"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.kind}
              onValueChange={(next) => writeSearch({ ...value, kind: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr rodzaju"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie rodzaje</SelectItem>
                {WORKER_KINDS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('workerKind', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="workers-status-filter"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) => writeSearch({ ...value, status: next })}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
                {WORKER_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('workerStatus', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="workers-enabled-filter"
          label="Flaga"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.enabled}
              onValueChange={(next) =>
                writeSearch({ ...value, enabled: next as EnabledFilter })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr flagi"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value="ALL">Wszystkie flagi</SelectItem>
                <SelectItem value="true">Włączone</SelectItem>
                <SelectItem value="false">Wyłączone</SelectItem>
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
        errorFallback="Nie udało się pobrać katalogu workerów."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              hasActiveFilters
                ? 'Brak workerów spełniających wybrane filtry.'
                : 'Katalog workerów jest pusty.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć katalogu workerów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {workers.length > 0 ? (
            <WorkerGroupTable
              workers={workers}
              sorting={{ sort: value.sort, order: value.order }}
              onSort={changeSort}
              onOpenDetails={(worker) => setSelectedWorker(worker.worker)}
            />
          ) : null}
        </div>
      </QueryState>

      {selectedWorker ? (
        <WorkerDetailDrawer
          key={selectedWorker}
          workerName={selectedWorker}
          onClose={() => setSelectedWorker(null)}
        />
      ) : null}
    </section>
  )
}
