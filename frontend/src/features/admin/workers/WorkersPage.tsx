import { ArrowDown, ArrowUp, ArrowUpDown } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { toast } from 'sonner'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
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
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type {
  SortDirection,
  WorkerRunSummary,
  WorkerSort,
  WorkerStatus,
} from '@/types/api'

import {
  formatWorkerAge,
  formatWorkerInterval,
  formatWorkerRetention,
  groupWorkersByCategory,
  useUpdateWorkerEnabled,
  useWorkerDetail,
  useWorkers,
  workerFetchModeLabel,
  workerHealthLabel,
  WorkerCategoryBadge,
  workerHealthVariant,
  workerStatusLabel,
  workerStatusVariant,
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

interface WorkerSorting {
  sort: WorkerSort | null
  order: SortDirection
}

/**
 * Start with the API default (`category asc, priority asc, worker asc`) by not
 * sending an explicit sort. Category group headers still render canonically.
 */
const DEFAULT_SORTING: WorkerSorting = { sort: null, order: 'asc' }

/** The direction a column starts with when it becomes the active sort. */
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

type EnabledFilter = 'ALL' | 'true' | 'false'

const WORKER_COLUMN_COUNT = 11

interface SortableHeadProps {
  field: WorkerSort
  label: string
  sorting: WorkerSorting
  onSort: (sort: WorkerSort) => void
  className?: string
}

/**
 * A column header whose button requests a new sort from the page.
 *
 * Inactive sortable columns expose `aria-sort="none"` so assistive technology
 * can tell them apart from the plain columns.
 */
function SortableHead({
  field,
  label,
  sorting,
  onSort,
  className,
}: SortableHeadProps) {
  const active = sorting.sort === field
  const ariaSort = active
    ? sorting.order === 'asc'
      ? 'ascending'
      : 'descending'
    : 'none'

  return (
    <TableHead aria-sort={ariaSort} className={className}>
      <Button
        type="button"
        variant="ghost"
        size="xs"
        aria-label={`${label} — sortuj`}
        onClick={() => onSort(field)}
      >
        {label}
        {active ? (
          sorting.order === 'asc' ? (
            <ArrowUp aria-hidden="true" />
          ) : (
            <ArrowDown aria-hidden="true" />
          )
        ) : (
          <ArrowUpDown aria-hidden="true" className="text-muted-foreground" />
        )}
      </Button>
    </TableHead>
  )
}

function WorkerTableHeader({
  sorting,
  onSort,
}: {
  sorting: WorkerSorting
  onSort: (sort: WorkerSort) => void
}) {
  return (
    <TableHeader>
      <TableRow>
        <SortableHead
          field="worker"
          label="Worker"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="category"
          label="Kategoria"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="data_category"
          label="Dane"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="kind"
          label="Kind"
          sorting={sorting}
          onSort={onSort}
        />
        <TableHead>Tryb</TableHead>
        <SortableHead
          field="status"
          label="Status"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="last_success_at"
          label="Ostatni sukces"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="expected_interval_secs"
          label="Interwał"
          sorting={sorting}
          onSort={onSort}
          className="text-right"
        />
        <SortableHead
          field="items_seen"
          label="Widziane"
          sorting={sorting}
          onSort={onSort}
          className="text-right"
        />
        <SortableHead
          field="items_changed"
          label="Zmienione"
          sorting={sorting}
          onSort={onSort}
          className="text-right"
        />
        <TableHead className="text-right">Akcje</TableHead>
      </TableRow>
    </TableHeader>
  )
}

function WorkerRow({
  worker,
  onOpenDetails,
}: {
  worker: WorkerStatus
  onOpenDetails: (worker: WorkerStatus) => void
}) {
  return (
    <TableRow data-testid="worker-row" data-worker={worker.worker}>
      <TableCell>
        <div className="flex max-w-72 flex-col gap-1 whitespace-normal">
          <span className="font-medium">{worker.worker}</span>
          <span className="text-xs text-muted-foreground">
            {worker.source_key ?? EMPTY_VALUE}
            {worker.source_name ? ` · ${worker.source_name}` : ''}
          </span>
          <div className="flex flex-wrap gap-1">
            <WorkerEnabledBadge
              enabled={worker.enabled}
              hasCatalog={worker.has_catalog}
            />
            {!worker.has_run ? <WorkerNotRunBadge /> : null}
          </div>
        </div>
      </TableCell>
      <TableCell>
        <WorkerCategoryBadge category={worker.category} />
      </TableCell>
      <TableCell className="text-muted-foreground">
        {worker.data_category}
      </TableCell>
      <TableCell>
        <WorkerKindBadge workerKind={worker.worker_kind} />
      </TableCell>
      <TableCell>
        <WorkerFetchModeBadge fetchMode={worker.fetch_mode} />
      </TableCell>
      <TableCell>
        <div className="flex flex-col items-start gap-1">
          <Badge variant={workerStatusVariant(worker.status)}>
            {workerStatusLabel(worker.status)}
          </Badge>
          {worker.has_run ? (
            <Badge variant={workerHealthVariant(worker.healthy)}>
              {workerHealthLabel(worker.healthy)}
            </Badge>
          ) : null}
        </div>
      </TableCell>
      <TableCell>
        {worker.has_run && worker.last_success_at ? (
          <div className="flex flex-col">
            <span>{formatWorkerAge(worker.age_seconds)}</span>
            <span className="text-xs text-muted-foreground">
              {formatDateTime(worker.last_success_at)}
            </span>
          </div>
        ) : (
          <span className="text-muted-foreground">
            {worker.has_run ? 'Brak sukcesu' : 'Jeszcze nie uruchomiono'}
          </span>
        )}
      </TableCell>
      <TableCell className="text-right">
        {formatWorkerInterval(worker.expected_interval_secs)}
      </TableCell>
      <TableCell className="text-right">
        {worker.has_run ? formatCount(worker.items_seen) : EMPTY_VALUE}
      </TableCell>
      <TableCell className="text-right">
        {worker.has_run ? formatCount(worker.items_changed) : EMPTY_VALUE}
      </TableCell>
      <TableCell className="text-right">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          aria-label={`Szczegóły workera ${worker.worker}`}
          onClick={() => onOpenDetails(worker)}
        >
          Szczegóły
        </Button>
      </TableCell>
    </TableRow>
  )
}

function WorkersTable({
  workers,
  sorting,
  onSort,
  onOpenDetails,
}: {
  workers: WorkerStatus[]
  sorting: WorkerSorting
  onSort: (sort: WorkerSort) => void
  onOpenDetails: (worker: WorkerStatus) => void
}) {
  const groups = useMemo(
    () =>
      groupWorkersByCategory(
        workers,
        sorting.sort === 'category' ? sorting.order : 'asc',
      ),
    [sorting.order, sorting.sort, workers],
  )

  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="workers-table">
        <WorkerTableHeader sorting={sorting} onSort={onSort} />
        {groups.map((group) => (
          <TableBody
            key={group.category}
            data-testid="worker-category-group"
            data-category={group.category}
          >
            <TableRow className="bg-muted/40 hover:bg-muted/40">
              <TableHead
                scope="colgroup"
                colSpan={WORKER_COLUMN_COUNT}
                data-testid="worker-category-heading"
                data-category={group.category}
                className="py-2"
              >
                <div className="flex items-center gap-2">
                  <WorkerCategoryBadge category={group.category} />
                  <span className="text-xs font-normal text-muted-foreground">
                    {formatCount(group.workers.length)}
                  </span>
                </div>
              </TableHead>
            </TableRow>
            {group.workers.map((worker) => (
              <WorkerRow
                key={worker.worker}
                worker={worker}
                onOpenDetails={onOpenDetails}
              />
            ))}
          </TableBody>
        ))}
      </Table>
    </div>
  )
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
    <div className={`flex flex-col gap-0.5 ${className ?? ''}`}>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-sm">{children}</dd>
    </div>
  )
}

function RunsTable({ runs }: { runs: WorkerRunSummary[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="worker-runs-table">
        <TableHeader>
          <TableRow>
            <TableHead>Rozpoczęto</TableHead>
            <TableHead>Zakończono</TableHead>
            <TableHead>Status</TableHead>
            <TableHead className="text-right">Widziane</TableHead>
            <TableHead className="text-right">Zmienione</TableHead>
            <TableHead>Błąd</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {runs.map((run) => (
            <TableRow key={run.id} data-testid="worker-run-row">
              <TableCell className="text-muted-foreground">
                {formatDateTime(run.started_at)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDateTime(run.finished_at)}
              </TableCell>
              <TableCell>
                <Badge variant={workerStatusVariant(run.status)}>
                  {workerStatusLabel(run.status)}
                </Badge>
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.items_seen)}
              </TableCell>
              <TableCell className="text-right">
                {formatCount(run.items_changed)}
              </TableCell>
              <TableCell className="max-w-64 whitespace-normal text-muted-foreground">
                {run.error ?? EMPTY_VALUE}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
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
  const { data, isPending, isError, refetch } = useWorkerDetail(workerName)
  const updateWorker = useUpdateWorkerEnabled()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [confirmError, setConfirmError] = useState<string | null>(null)

  const worker = data?.worker
  const runs = data?.runs ?? []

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
    } catch {
      setConfirmError('Nie udało się zmienić flagi katalogowej workera.')
      toast.error('Nie udało się zmienić flagi katalogowej workera.')
    }
  }

  return (
    <Sheet open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent
        side="right"
        className="w-full overflow-y-auto sm:max-w-xl"
        data-testid="worker-detail-drawer"
      >
        <SheetHeader>
          <SheetTitle>{worker?.worker ?? workerName}</SheetTitle>
          <SheetDescription>
            {worker?.source_name ??
              'Szczegóły workera z katalogu i historia uruchomień.'}
          </SheetDescription>
        </SheetHeader>

        {isPending ? (
          <p role="status" className="px-4 text-sm text-muted-foreground">
            Ładowanie szczegółów workera…
          </p>
        ) : null}

        {isError ? (
          <div
            role="alert"
            className="mx-4 rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
          >
            <p>Nie udało się pobrać szczegółów workera.</p>
            <button
              type="button"
              className="mt-2 min-h-8 underline underline-offset-4"
              onClick={() => void refetch()}
            >
              Spróbuj ponownie
            </button>
          </div>
        ) : null}

        {worker ? (
          <div className="flex flex-col gap-4 px-4 pb-6">
            <div className="flex flex-wrap items-center gap-2">
              <WorkerEnabledBadge
                enabled={worker.enabled}
                hasCatalog={worker.has_catalog}
              />
              <Badge variant={workerStatusVariant(worker.status)}>
                {workerStatusLabel(worker.status)}
              </Badge>
              {worker.has_run ? (
                <Badge variant={workerHealthVariant(worker.healthy)}>
                  {workerHealthLabel(worker.healthy)}
                </Badge>
              ) : (
                <WorkerNotRunBadge />
              )}
            </div>

            <dl className="grid gap-3 sm:grid-cols-2">
              <DetailItem label="Klucz źródła">
                {worker.source_key ?? EMPTY_VALUE}
              </DetailItem>
              <DetailItem label="Nazwa źródła">
                {worker.source_name ?? EMPTY_VALUE}
              </DetailItem>
              <DetailItem label="Kategoria">
                <WorkerCategoryBadge category={worker.category} />
              </DetailItem>
              <DetailItem label="Dane">{worker.data_category}</DetailItem>
              <DetailItem label="Kind">
                <WorkerKindBadge workerKind={worker.worker_kind} />
              </DetailItem>
              <DetailItem label="Tryb pobierania">
                {workerFetchModeLabel(worker.fetch_mode)}
              </DetailItem>
              <DetailItem label="Wdrożenie">
                {worker.deployment_kind}
              </DetailItem>
              <DetailItem label="Tryb zdrowia">
                {worker.health_mode}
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
                label="Endpoint (zredagowany przez API)"
                className="sm:col-span-2"
              >
                <code className="block break-all text-xs">
                  {worker.endpoint ?? EMPTY_VALUE}
                </code>
              </DetailItem>
              <DetailItem
                label="Ostatni błąd"
                className="sm:col-span-2"
              >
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
                className="flex flex-col gap-2 rounded-lg border border-border p-3"
                data-testid="worker-catalog-flag"
              >
                <div className="flex flex-wrap items-start justify-between gap-2">
                  <div className="flex flex-col gap-1">
                    <span className="text-sm font-medium">Flag katalogowy</span>
                    <span className="max-w-96 text-xs text-muted-foreground">
                      Steruje tylko flagą w katalogu. Egzekwowanie flagi przez
                      runtime workera pojawi się wraz z wdrożeniem worker
                      runtime.
                    </span>
                  </div>
                  <Button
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
                </div>
              </div>
            ) : (
              <p
                data-testid="worker-no-catalog-note"
                className="rounded-lg border border-border p-3 text-sm text-muted-foreground"
              >
                Worker nie ma wpisu w katalogu — flagi katalogowej nie można
                zmienić. Dane pochodzą wyłącznie z ostatniego heartbeatu.
              </p>
            )}

            <div className="flex flex-col gap-2">
              <h4 className="text-sm font-semibold">Ostatnie uruchomienia</h4>
              {!worker.has_run && runs.length === 0 ? (
                <p role="status" className="text-sm text-muted-foreground">
                  Worker jeszcze nie był uruchamiany.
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

        <Dialog open={confirmOpen} onOpenChange={setConfirmOpen}>
          <DialogContent data-testid="worker-flag-confirm">
            <DialogHeader>
              <DialogTitle>Zmienić flagę katalogową?</DialogTitle>
              <DialogDescription>
                {worker
                  ? worker.enabled
                    ? `Wyłączyć flagę katalogową workera ${worker.worker}?`
                    : `Włączyć flagę katalogową workera ${worker.worker}?`
                  : 'Zmienić flagę katalogową workera?'}{' '}
                Ta zmiana steruje tylko katalogiem; runtime workera zacznie ją
                egzekwować wraz z wdrożeniem worker runtime.
              </DialogDescription>
            </DialogHeader>

            {confirmError ? (
              <p
                role="alert"
                className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
              >
                {confirmError}
              </p>
            ) : null}

            <DialogFooter>
              <Button
                type="button"
                variant="outline"
                disabled={updateWorker.isPending}
                onClick={() => setConfirmOpen(false)}
              >
                Anuluj
              </Button>
              <Button
                type="button"
                disabled={updateWorker.isPending || !worker}
                onClick={() => void confirmToggle()}
              >
                {updateWorker.isPending ? 'Zapisywanie…' : 'Zapisz flagę'}
              </Button>
            </DialogFooter>
          </DialogContent>
        </Dialog>
      </SheetContent>
    </Sheet>
  )
}

function FilterSelect({
  label,
  ariaLabel,
  value,
  onChange,
  children,
}: {
  label: string
  ariaLabel: string
  value: string
  onChange: (value: string) => void
  children: ReactNode
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">{label}</span>
      <Select value={value} onValueChange={onChange}>
        <SelectTrigger aria-label={ariaLabel} className="w-48">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>{children}</SelectContent>
      </Select>
    </div>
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
    ['total', 'Workerzy', summary.total],
    ['enabled', 'Włączone', summary.enabled],
    ['healthy', 'Zdrowi', summary.healthy],
    ['unhealthy', 'Niesprawne / stale', summary.unhealthy],
    ['notRun', 'Bez uruchomienia', summary.notRun],
    ['disabled', 'Wyłączone', summary.disabled],
  ] as const

  return (
    <dl
      data-testid="worker-fleet-summary"
      aria-label="Podsumowanie floty workerów"
      className="grid grid-cols-2 gap-2 sm:grid-cols-3 xl:grid-cols-6"
    >
      {items.map(([key, label, value]) => (
        <div
          key={key}
          data-testid="worker-fleet-summary-item"
          data-metric={key}
          className="rounded-lg border border-border bg-card px-3 py-2"
        >
          <dt className="text-xs text-muted-foreground">{label}</dt>
          <dd className="text-lg font-semibold">{formatCount(value)}</dd>
        </div>
      ))}
    </dl>
  )
}

export function WorkersPage() {
  const [category, setCategory] = useState<string>(ALL)
  const [dataCategory, setDataCategory] = useState<string>(ALL)
  const [kind, setKind] = useState<string>(ALL)
  const [status, setStatus] = useState<string>(ALL)
  const [enabled, setEnabled] = useState<EnabledFilter>('ALL')
  const [sorting, setSorting] = useState<WorkerSorting>(DEFAULT_SORTING)
  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [selectedWorker, setSelectedWorker] = useState<string | null>(null)

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }

    const timer = setTimeout(() => {
      setDebouncedSearch(search)
    }, WORKERS_SEARCH_DEBOUNCE_MS)

    return () => clearTimeout(timer)
  }, [debouncedSearch, search])

  const query = debouncedSearch.trim()

  const params = useMemo(
    () => ({
      category: category === ALL ? undefined : category,
      data_category: dataCategory === ALL ? undefined : dataCategory,
      kind: kind === ALL ? undefined : kind,
      status: status === ALL ? undefined : status,
      enabled: enabled === ALL ? undefined : enabled === 'true',
      q: query || undefined,
      sort: sorting.sort ?? undefined,
      order: sorting.sort ? sorting.order : undefined,
    }),
    [
      category,
      dataCategory,
      enabled,
      kind,
      query,
      sorting.order,
      sorting.sort,
      status,
    ],
  )

  const { data, isPending, isError, refetch } = useWorkers(params)
  const workers = data?.workers ?? []

  const hasActiveFilters =
    category !== ALL ||
    dataCategory !== ALL ||
    kind !== ALL ||
    status !== ALL ||
    enabled !== ALL ||
    search.trim() !== ''

  function changeSort(nextSort: WorkerSort) {
    setSorting((current) =>
      current.sort === nextSort
        ? {
            sort: current.sort,
            order: current.order === 'asc' ? 'desc' : 'asc',
          }
        : { sort: nextSort, order: INITIAL_ORDER[nextSort] },
    )
  }

  function clearFilters() {
    setCategory(ALL)
    setDataCategory(ALL)
    setKind(ALL)
    setStatus(ALL)
    setEnabled('ALL')
    setSearch('')
    setDebouncedSearch('')
  }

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
          Katalog workerów i status ostatniego heartbeatu, odświeżany co 15
          sekund. Flagę katalogową można zmienić w szczegółach workera.
        </p>
      </div>

      <FleetSummary workers={workers} />

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Szukaj</span>
          <Input
            type="search"
            aria-label="Szukaj workera"
            placeholder="np. brandmeister"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            className="w-56"
          />
        </div>

        <FilterSelect
          label="Kategoria"
          ariaLabel="Filtr kategorii"
          value={category}
          onChange={setCategory}
        >
          <SelectItem value={ALL}>Wszystkie kategorie</SelectItem>
          {WORKER_CATEGORIES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Dane"
          ariaLabel="Filtr danych"
          value={dataCategory}
          onChange={setDataCategory}
        >
          <SelectItem value={ALL}>Wszystkie dane</SelectItem>
          {WORKER_DATA_CATEGORIES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Kind"
          ariaLabel="Filtr rodzaju"
          value={kind}
          onChange={setKind}
        >
          <SelectItem value={ALL}>Wszystkie rodzaje</SelectItem>
          {WORKER_KINDS.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu"
          value={status}
          onChange={setStatus}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {WORKER_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {workerStatusLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Flaga"
          ariaLabel="Filtr flagi"
          value={enabled}
          onChange={(value) => setEnabled(value as EnabledFilter)}
        >
          <SelectItem value="ALL">Wszystkie flagi</SelectItem>
          <SelectItem value="true">Włączone</SelectItem>
          <SelectItem value="false">Wyłączone</SelectItem>
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {workers.length > 0
              ? 'Nie udało się odświeżyć katalogu workerów. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać katalogu workerów.'}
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
          Ładowanie katalogu workerów…
        </p>
      ) : null}

      {!isPending && !isError && workers.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {hasActiveFilters
            ? 'Brak workerów spełniających wybrane filtry.'
            : 'Katalog workerów jest pusty.'}
        </p>
      ) : null}

      {workers.length > 0 ? (
        <WorkersTable
          workers={workers}
          sorting={sorting}
          onSort={changeSort}
          onOpenDetails={(worker) => setSelectedWorker(worker.worker)}
        />
      ) : null}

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
