import { ArrowDown, ArrowUp, ArrowUpDown } from 'lucide-react'
import { useEffect, useMemo, useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'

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
import { EMPTY_VALUE, formatDateTime } from '@/lib/format'
import type { SortDirection, SourceSort, SourceStatus } from '@/types/api'

import {
  formatSourceBudget,
  groupSourcesByCategory,
  SourceAcquisitionBadge,
  SourceCategoryBadge,
  SourceEnabledBadge,
  SourceKeyBadge,
  SourceLicenseBadge,
  SourceStaleBadge,
  sourceAuthModeLabel,
  sourceFreshnessLabel,
  sourceFreshnessVariant,
  sourceLicenseLabel,
  useSources,
  sourceAcquisitionModeLabel,
  useUpdateSourceEnabled,
  SOURCE_ACQUISITION_MODES,
  SOURCE_AUTH_MODES,
  SOURCE_CATEGORIES,
  SOURCE_LICENSE_STATUSES,
  type SourcesParams,
} from './useSources'

const ALL = 'ALL'

interface SourceSorting {
  sort: SourceSort | null
  order: SortDirection
}

const DEFAULT_SORTING: SourceSorting = { sort: null, order: 'asc' }

const INITIAL_ORDER: Record<SourceSort, SortDirection> = {
  key: 'asc',
  name: 'asc',
  category: 'asc',
  data_freshness: 'asc',
  last_success_at: 'desc',
  enabled: 'asc',
  updated_at: 'desc',
}

const SOURCE_COLUMN_COUNT = 11

interface SortableHeadProps {
  field: SourceSort
  label: string
  sorting: SourceSorting
  onSort: (sort: SourceSort) => void
}

function SortableHead({ field, label, sorting, onSort }: SortableHeadProps) {
  const active = sorting.sort === field
  const ariaSort = active
    ? sorting.order === 'asc'
      ? 'ascending'
      : 'descending'
    : 'none'

  return (
    <TableHead aria-sort={ariaSort}>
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

function SourceTableHeader({
  sorting,
  onSort,
}: {
  sorting: SourceSorting
  onSort: (sort: SourceSort) => void
}) {
  return (
    <TableHeader>
      <TableRow>
        <SortableHead
          field="key"
          label="Źródło"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="name"
          label="Nazwa"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="category"
          label="Kategoria"
          sorting={sorting}
          onSort={onSort}
        />
        <TableHead>Pozyskiwanie</TableHead>
        <TableHead>Dostęp</TableHead>
        <TableHead>Licencja</TableHead>
        <SortableHead
          field="data_freshness"
          label="Świeżość"
          sorting={sorting}
          onSort={onSort}
        />
        <SortableHead
          field="last_success_at"
          label="Ostatni sukces"
          sorting={sorting}
          onSort={onSort}
        />
        <TableHead>Budżet</TableHead>
        <SortableHead
          field="enabled"
          label="Flaga"
          sorting={sorting}
          onSort={onSort}
        />
        <TableHead className="text-right">Akcje</TableHead>
      </TableRow>
    </TableHeader>
  )
}

function SourceRow({
  source,
  onOpenDetails,
}: {
  source: SourceStatus
  onOpenDetails: (source: SourceStatus) => void
}) {
  return (
    <TableRow data-testid="source-row" data-source={source.key}>
      <TableCell>
        <div className="flex max-w-72 flex-col gap-1 whitespace-normal">
          <span className="font-medium">{source.key}</span>
          <div className="flex flex-wrap gap-1">
            <SourceKeyBadge keyFree={source.key_free} />
            {source.stale ? <SourceStaleBadge /> : null}
          </div>
        </div>
      </TableCell>
      <TableCell className="whitespace-normal">{source.name}</TableCell>
      <TableCell>
        <SourceCategoryBadge category={source.category} />
      </TableCell>
      <TableCell>
        <SourceAcquisitionBadge
          acquisitionMode={source.acquisition_mode}
        />
      </TableCell>
      <TableCell>
        <div className="flex flex-col gap-1">
          <span>{sourceAuthModeLabel(source.auth_mode)}</span>
          <span className="text-xs text-muted-foreground">
            {source.key_free ? 'Bez opłat' : 'Wymaga płatnego klucza'}
          </span>
        </div>
      </TableCell>
      <TableCell>
        <SourceLicenseBadge status={source.license_status} />
      </TableCell>
      <TableCell>
        <Badge variant={sourceFreshnessVariant(source.data_freshness)}>
          {sourceFreshnessLabel(source.data_freshness)}
        </Badge>
      </TableCell>
      <TableCell className="text-muted-foreground">
        {source.last_success_at
          ? formatDateTime(source.last_success_at)
          : 'Brak sukcesu'}
      </TableCell>
      <TableCell className="text-muted-foreground">
        {formatSourceBudget(
          source.budget_used_today,
          source.budget_daily_limit,
        )}
      </TableCell>
      <TableCell>
        <SourceEnabledBadge enabled={source.enabled} />
      </TableCell>
      <TableCell className="text-right">
        <Button
          type="button"
          variant="ghost"
          size="sm"
          aria-label={`Szczegóły źródła ${source.key}`}
          onClick={() => onOpenDetails(source)}
        >
          Szczegóły
        </Button>
      </TableCell>
    </TableRow>
  )
}

function SourcesTable({
  sources,
  sorting,
  onSort,
  onOpenDetails,
}: {
  sources: SourceStatus[]
  sorting: SourceSorting
  onSort: (sort: SourceSort) => void
  onOpenDetails: (source: SourceStatus) => void
}) {
  const groups = useMemo(
    () =>
      groupSourcesByCategory(
        sources,
        sorting.sort === 'category' ? sorting.order : 'asc',
      ),
    [sorting.order, sorting.sort, sources],
  )

  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="sources-table">
        <SourceTableHeader sorting={sorting} onSort={onSort} />
        {groups.map((group) => (
          <TableBody
            key={group.category}
            data-testid="source-category-group"
            data-category={group.category}
          >
            <TableRow className="bg-muted/40 hover:bg-muted/40">
              <TableHead
                scope="colgroup"
                colSpan={SOURCE_COLUMN_COUNT}
                data-testid="source-category-heading"
                data-category={group.category}
                className="py-2"
              >
                <div className="flex items-center gap-2">
                  <SourceCategoryBadge category={group.category} />
                  <span className="text-xs font-normal text-muted-foreground">
                    {group.sources.length}
                  </span>
                </div>
              </TableHead>
            </TableRow>
            {group.sources.map((source) => (
              <SourceRow
                key={source.key}
                source={source}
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
      <dd className="break-words text-sm">{children}</dd>
    </div>
  )
}

function SourceDetailDrawer({
  source,
  onClose,
  onUpdated,
}: {
  source: SourceStatus
  onClose: () => void
  onUpdated: (source: SourceStatus) => void
}) {
  const updateSource = useUpdateSourceEnabled()
  const [confirmOpen, setConfirmOpen] = useState(false)
  const [confirmError, setConfirmError] = useState<string | null>(null)

  async function confirmToggle() {
    setConfirmError(null)

    try {
      const updated = await updateSource.mutateAsync({
        key: source.key,
        enabled: !source.enabled,
      })
      onUpdated(updated)
      setConfirmOpen(false)
    } catch {
      setConfirmError(
        'Źródło nie ma zatwierdzonej licencji lub nie jest darmowe.',
      )
    }
  }

  return (
    <Sheet open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent
        side="right"
        className="w-full overflow-y-auto sm:max-w-xl"
        data-testid="source-detail-drawer"
      >
        <SheetHeader>
          <SheetTitle>{source.key}</SheetTitle>
          <SheetDescription>{source.name}</SheetDescription>
        </SheetHeader>

        <div className="flex flex-col gap-4 px-4 pb-6">
          <div className="flex flex-wrap items-center gap-2">
            <SourceEnabledBadge enabled={source.enabled} />
            <SourceCategoryBadge category={source.category} />
            <SourceKeyBadge keyFree={source.key_free} />
            {source.stale ? <SourceStaleBadge /> : null}
          </div>

          <dl className="grid gap-3 sm:grid-cols-2">
            <DetailItem label="Kategoria">
              {source.category}
            </DetailItem>
            <DetailItem label="Dostęp">
              {sourceAuthModeLabel(source.auth_mode)}
            </DetailItem>
            <DetailItem label="Licencja">
              {source.license ?? EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Status licencji">
              <SourceLicenseBadge status={source.license_status} />
              <span className="ml-2 text-xs text-muted-foreground">
                {sourceLicenseLabel(source.license_status)}
              </span>
            </DetailItem>
            <DetailItem label="Atrybucja">
              {source.attribution ?? EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Świeżość">
              {sourceFreshnessLabel(source.data_freshness)}
            </DetailItem>
            <DetailItem label="Zmienna klucza (nazwa)">
              <code className="break-all text-xs">
                {source.api_key_env ?? EMPTY_VALUE}
              </code>
            </DetailItem>
            <DetailItem label="Interwał odświeżania">
              {source.refresh_interval_secs
                ? `${source.refresh_interval_secs} s`
                : EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Budżet dzienny">
              {formatSourceBudget(
                source.budget_used_today,
                source.budget_daily_limit,
              )}
            </DetailItem>
            <DetailItem label="Następne dozwolone">
              {source.budget_next_allowed_at
                ? formatDateTime(source.budget_next_allowed_at)
                : EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Ostatni sukces">
              {source.last_success_at
                ? formatDateTime(source.last_success_at)
                : 'Brak sukcesu'}
            </DetailItem>
            <DetailItem label="Ostatnia próba">
              {source.last_attempt_at
                ? formatDateTime(source.last_attempt_at)
                : EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Ostatni snapshot" className="sm:col-span-2">
              <code className="break-all text-xs">
                {source.last_snapshot_key ?? EMPTY_VALUE}
              </code>
            </DetailItem>
            <DetailItem label="Zasady / licencja (URL)" className="sm:col-span-2">
              {source.terms_url ? (
                <a
                  className="break-all underline underline-offset-4"
                  href={source.terms_url}
                  target="_blank"
                  rel="noreferrer"
                >
                  {source.terms_url}
                </a>
              ) : (
                EMPTY_VALUE
              )}
            </DetailItem>
            <DetailItem label="Ostatni błąd" className="sm:col-span-2">
              {source.last_error ? (
                <span role="alert" className="text-destructive">
                  {source.last_error}
                </span>
              ) : (
                <span className="text-muted-foreground">{EMPTY_VALUE}</span>
              )}
            </DetailItem>
          </dl>

          <div className="flex flex-col gap-2 rounded-lg border border-border p-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="flex flex-col gap-1">
                <span className="text-sm font-medium">Flaga katalogowa</span>
                <span className="max-w-96 text-xs text-muted-foreground">
                  Włączenie wymaga zatwierdzonej licencji i darmowego dostępu.
                </span>
              </div>
              <Button
                type="button"
                variant="outline"
                size="sm"
                disabled={updateSource.isPending}
                onClick={() => {
                  setConfirmError(null)
                  setConfirmOpen(true)
                }}
              >
                Zmień flagę
              </Button>
            </div>
          </div>
        </div>

        <Dialog open={confirmOpen} onOpenChange={setConfirmOpen}>
          <DialogContent data-testid="source-flag-confirm">
            <DialogHeader>
              <DialogTitle>Zmienić flagę źródła?</DialogTitle>
              <DialogDescription>
                {source.enabled
                  ? `Wyłączyć źródło ${source.key}?`
                  : `Włączyć źródło ${source.key}?`}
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
                disabled={updateSource.isPending}
                onClick={() => setConfirmOpen(false)}
              >
                Anuluj
              </Button>
              <Button
                type="button"
                disabled={updateSource.isPending}
                onClick={() => void confirmToggle()}
              >
                {updateSource.isPending ? 'Zapisywanie…' : 'Zapisz flagę'}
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

export function SourcesPage() {
  const [category, setCategory] = useState<string>(ALL)
  const [authMode, setAuthMode] = useState<string>(ALL)
  const [acquisitionMode, setAcquisitionMode] = useState<string>(ALL)
  const [keyFree, setKeyFree] = useState<string>(ALL)
  const [licenseStatus, setLicenseStatus] = useState<string>(ALL)
  const [enabled, setEnabled] = useState<string>(ALL)
  const [stale, setStale] = useState<string>(ALL)
  const [sorting, setSorting] = useState<SourceSorting>(DEFAULT_SORTING)
  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [selectedSource, setSelectedSource] = useState<SourceStatus | null>(null)

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }

    const timer = setTimeout(() => {
      setDebouncedSearch(search)
    }, 250)

    return () => clearTimeout(timer)
  }, [debouncedSearch, search])

  const query = debouncedSearch.trim()

  const params = useMemo<SourcesParams>(
    () => ({
      category: category === ALL ? undefined : category,
      auth_mode: authMode === ALL ? undefined : authMode,
      acquisition_mode:
        acquisitionMode === ALL ? undefined : acquisitionMode,
      key_free: keyFree === ALL ? undefined : keyFree === 'true',
      license_status: licenseStatus === ALL ? undefined : licenseStatus,
      enabled: enabled === ALL ? undefined : enabled === 'true',
      stale: stale === ALL ? undefined : stale === 'true',
      q: query || undefined,
      sort: sorting.sort ?? undefined,
      order: sorting.sort ? sorting.order : undefined,
    }),
    [
      acquisitionMode,
      authMode,
      category,
      enabled,
      keyFree,
      licenseStatus,
      query,
      sorting.order,
      sorting.sort,
      stale,
    ],
  )

  const { data, isPending, isError, refetch } = useSources(params)
  const sources = data?.sources ?? []

  const hasActiveFilters =
    category !== ALL ||
    authMode !== ALL ||
    acquisitionMode !== ALL ||
    keyFree !== ALL ||
    licenseStatus !== ALL ||
    enabled !== ALL ||
    stale !== ALL ||
    search.trim() !== ''

  function changeSort(nextSort: SourceSort) {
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
    setAuthMode(ALL)
    setAcquisitionMode(ALL)
    setKeyFree(ALL)
    setLicenseStatus(ALL)
    setEnabled(ALL)
    setStale(ALL)
    setSearch('')
    setDebouncedSearch('')
  }

  return (
    <section
      data-testid="admin-sources-page"
      aria-labelledby="admin-sources-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-sources-title" className="text-lg font-semibold">
            Źródła
          </h2>
          <p className="text-sm text-muted-foreground">
            Katalog źródeł, licencje, świeżość i budżety pobierania. Widok
            odświeża się co 30 sekund.
          </p>
        </div>
        <Link
          to="/admin/manual-imports"
          className="inline-flex h-8 items-center rounded-lg border border-border px-3 text-sm underline-offset-4 hover:underline"
        >
          Importy ręczne
        </Link>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Szukaj</span>
          <Input
            type="search"
            aria-label="Szukaj źródła"
            placeholder="np. RRL"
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
          {SOURCE_CATEGORIES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Dostęp"
          ariaLabel="Filtr dostępu"
          value={authMode}
          onChange={setAuthMode}
        >
          <SelectItem value={ALL}>Wszystkie tryby</SelectItem>
          {SOURCE_AUTH_MODES.map((option) => (
            <SelectItem key={option} value={option}>
              {sourceAuthModeLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Pozyskiwanie"
          ariaLabel="Filtr pozyskiwania"
          value={acquisitionMode}
          onChange={setAcquisitionMode}
        >
          <SelectItem value={ALL}>Wszystkie tryby</SelectItem>
          {SOURCE_ACQUISITION_MODES.map((option) => (
            <SelectItem key={option} value={option}>
              {sourceAcquisitionModeLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Klucz"
          ariaLabel="Filtr klucza"
          value={keyFree}
          onChange={setKeyFree}
        >
          <SelectItem value={ALL}>Wszystkie</SelectItem>
          <SelectItem value="true">Darmowy</SelectItem>
          <SelectItem value="false">Płatny</SelectItem>
        </FilterSelect>

        <FilterSelect
          label="Licencja"
          ariaLabel="Filtr licencji"
          value={licenseStatus}
          onChange={setLicenseStatus}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {SOURCE_LICENSE_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Flaga"
          ariaLabel="Filtr flagi"
          value={enabled}
          onChange={setEnabled}
        >
          <SelectItem value={ALL}>Wszystkie flagi</SelectItem>
          <SelectItem value="true">Włączone</SelectItem>
          <SelectItem value="false">Wyłączone</SelectItem>
        </FilterSelect>

        <FilterSelect
          label="Świeżość"
          ariaLabel="Filtr świeżości"
          value={stale}
          onChange={setStale}
        >
          <SelectItem value={ALL}>Wszystkie</SelectItem>
          <SelectItem value="true">Nieświeże</SelectItem>
          <SelectItem value="false">Świeże</SelectItem>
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
            {sources.length > 0
              ? 'Nie udało się odświeżyć katalogu źródeł. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać katalogu źródeł.'}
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
          Ładowanie katalogu źródeł…
        </p>
      ) : null}

      {!isPending && !isError && sources.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          {hasActiveFilters
            ? 'Brak źródeł spełniających wybrane filtry.'
            : 'Katalog źródeł jest pusty.'}
        </p>
      ) : null}

      {sources.length > 0 ? (
        <SourcesTable
          sources={sources}
          sorting={sorting}
          onSort={changeSort}
          onOpenDetails={setSelectedSource}
        />
      ) : null}

      {selectedSource ? (
        <SourceDetailDrawer
          key={selectedSource.key}
          source={selectedSource}
          onClose={() => setSelectedSource(null)}
          onUpdated={setSelectedSource}
        />
      ) : null}
    </section>
  )
}
