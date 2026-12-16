import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react'
import { Link } from 'react-router-dom'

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
import { EMPTY_VALUE, formatDateTime, safeExternalUrl } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { SortDirection, SourceSort, SourceStatus } from '@/types/api'

import { RawCode, SourceIdentifier } from '../adminLabels'
import {
  useAdminSearchState,
  useDebouncedAdminField,
} from '../adminUrlState'
import { SortableHeader, sortAriaValue } from '../adminTable'
import {
  buildSourcesSearch,
  emptySourcesSearch,
  parseSourcesSearch,
} from './sourcesSearch'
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
  sourceFreshnessTone,
  useSources,
  sourceAcquisitionModeLabel,
  useUpdateSourceEnabled,
  SOURCE_ACQUISITION_MODES,
  SOURCE_AUTH_MODES,
  SOURCE_CATEGORIES,
  SOURCE_LICENSE_STATUSES,
  SOURCES_SEARCH_DEBOUNCE_MS,
  type SourcesParams,
} from './useSources'

const ALL = 'ALL'

interface SourcesTableProps {
  sources: SourceStatus[]
  sorting: { sort: SourceSort | null; order: SortDirection }
  onSort: (sort: SourceSort) => void
  onOpenDetails: (source: SourceStatus) => void
}

function SourceGroupTable({
  sources,
  sorting,
  onSort,
  onOpenDetails,
}: SourcesTableProps) {
  const groups = useMemo(
    () =>
      groupSourcesByCategory(
        sources,
        sorting.sort === 'category' ? sorting.order : 'asc',
      ),
    [sorting.order, sorting.sort, sources],
  )

  const sortHeader = (field: SourceSort, label: string) => (
    <SortableHeader
      field={field}
      label={label}
      activeField={sorting.sort}
      order={sorting.order}
      onSort={(next) => onSort(next as SourceSort)}
    />
  )

  const columns: DataTableColumn<SourceStatus>[] = [
    {
      id: 'key',
      header: sortHeader('key', 'Źródło'),
      mobile: 'title',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'key'),
      cell: (source) => (
        <div className="flex min-w-0 flex-col gap-1">
          <SourceIdentifier value={source.key} />
          <div className="flex flex-wrap gap-1">
            <SourceKeyBadge keyFree={source.key_free} />
            {source.stale ? <SourceStaleBadge /> : null}
          </div>
        </div>
      ),
    },
    {
      id: 'name',
      header: sortHeader('name', 'Nazwa'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'name'),
      cell: (source) => (
        <span className="min-w-0 break-words">{source.name}</span>
      ),
    },
    {
      id: 'category',
      header: sortHeader('category', 'Kategoria'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'category'),
      cell: (source) => <SourceCategoryBadge category={source.category} />,
    },
    {
      id: 'acquisition',
      header: 'Pozyskiwanie',
      mobile: 'body',
      cell: (source) => (
        <SourceAcquisitionBadge acquisitionMode={source.acquisition_mode} />
      ),
    },
    {
      id: 'authMode',
      header: 'Dostęp',
      mobile: 'body',
      cell: (source) => (
        <div className="flex min-w-0 flex-col gap-1">
          <span className="break-words">
            {sourceAuthModeLabel(source.auth_mode)}
          </span>
          <span className="text-xs text-muted-foreground">
            {source.key_free ? 'Bez opłat' : 'Wymaga płatnego klucza'}
          </span>
        </div>
      ),
    },
    {
      id: 'license',
      header: 'Licencja',
      mobile: 'body',
      cell: (source) => (
        <SourceLicenseBadge status={source.license_status} />
      ),
    },
    {
      id: 'freshness',
      header: sortHeader('data_freshness', 'Świeżość'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'data_freshness'),
      cell: (source) => (
        <StatusBadge tone={sourceFreshnessTone(source.data_freshness)}>
          {sourceFreshnessLabel(source.data_freshness)}
        </StatusBadge>
      ),
    },
    {
      id: 'lastSuccess',
      header: sortHeader('last_success_at', 'Ostatni sukces'),
      mobile: 'body',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'last_success_at'),
      cell: (source) => (
        <span className="text-muted-foreground">
          {source.last_success_at
            ? formatDateTime(source.last_success_at)
            : 'Brak sukcesu'}
        </span>
      ),
    },
    {
      id: 'budget',
      header: 'Budżet',
      mobile: 'body',
      cell: (source) => (
        <span className="text-muted-foreground">
          {formatSourceBudget(
            source.budget_used_today,
            source.budget_daily_limit,
          )}
        </span>
      ),
    },
    {
      id: 'enabled',
      header: sortHeader('enabled', 'Flaga'),
      mobile: 'meta',
      ariaSort: sortAriaValue(sorting.sort, sorting.order, 'enabled'),
      cell: (source) => <SourceEnabledBadge enabled={source.enabled} />,
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (source) => (
        <Button
          type="button"
          variant="ghost"
          size="sm"
          aria-label={`Szczegóły źródła ${source.key}`}
          onClick={() => onOpenDetails(source)}
        >
          Szczegóły
        </Button>
      ),
    },
  ]

  return (
    <div data-testid="sources-table" className="min-w-0">
      <DataTable
        rows={sources}
        columns={columns}
        groups={groups.map((group) => ({
          key: group.category,
          rows: group.sources,
          testId: 'source-category-group',
          headingTestId: 'source-category-heading',
          attributes: { 'data-category': group.category },
          label: (
            <div className="flex flex-wrap items-center gap-2">
              <h2 className="text-base font-semibold">
                {labelOf('sourceCategory', group.category)}
              </h2>
              <span className="text-xs font-normal text-muted-foreground">
                {group.sources.length}
              </span>
            </div>
          ),
        }))}
        rowKey={(source) => source.key}
        rowTestId={() => 'source-row'}
        rowAttributes={(source) => ({ 'data-source': source.key })}
        ariaLabel="Źródła"
      />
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
    <div className={`flex min-w-0 flex-col gap-0.5 ${className ?? ''}`}>
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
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
  const triggerRef = useRef<HTMLButtonElement>(null)
  const cancelRef = useRef<HTMLButtonElement>(null)
  const wasConfirmingRef = useRef(false)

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
    setConfirmError(null)

    try {
      const updated = await updateSource.mutateAsync({
        key: source.key,
        enabled: !source.enabled,
      })
      onUpdated(updated)
      setConfirmOpen(false)
    } catch (error) {
      setConfirmError(
        apiErrorMessage(error, 'Nie udało się zmienić flagi źródła.'),
      )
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
        data-testid="source-detail-drawer"
      >
        <SheetHeader>
          <SheetTitle>{source.name || source.key}</SheetTitle>
          <SheetDescription>
            <SourceIdentifier value={source.key} />
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-w-0 flex-col gap-4 px-4 pb-6">
          <div className="flex flex-wrap items-center gap-2">
            <SourceEnabledBadge enabled={source.enabled} />
            <SourceCategoryBadge category={source.category} />
            <SourceKeyBadge keyFree={source.key_free} />
            {source.stale ? <SourceStaleBadge /> : null}
          </div>

          <dl className="grid min-w-0 gap-3 sm:grid-cols-2">
            <DetailItem label="Kategoria">
              <SourceCategoryBadge category={source.category} />
            </DetailItem>
            <DetailItem label="Dostęp">
              {sourceAuthModeLabel(source.auth_mode)}
            </DetailItem>
            <DetailItem label="Licencja">
              {source.license ?? EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Status licencji">
              <SourceLicenseBadge status={source.license_status} />
            </DetailItem>
            <DetailItem label="Atrybucja">
              {source.attribution ?? EMPTY_VALUE}
            </DetailItem>
            <DetailItem label="Świeżość">
              <StatusBadge tone={sourceFreshnessTone(source.data_freshness)}>
                {sourceFreshnessLabel(source.data_freshness)}
              </StatusBadge>
            </DetailItem>
            <DetailItem label="Zmienna klucza (nazwa)">
              {source.api_key_env ? (
                <RawCode>{source.api_key_env}</RawCode>
              ) : (
                EMPTY_VALUE
              )}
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
            <DetailItem label="Ostatnia migawka" className="sm:col-span-2">
              {source.last_snapshot_key ? (
                <RawCode>{source.last_snapshot_key}</RawCode>
              ) : (
                EMPTY_VALUE
              )}
            </DetailItem>
            <DetailItem label="Zasady / licencja (URL)" className="sm:col-span-2">
              {source.terms_url ? (
                safeExternalUrl(source.terms_url) ? (
                  <a
                    className="break-all underline underline-offset-4"
                    href={safeExternalUrl(source.terms_url) ?? undefined}
                    target="_blank"
                    rel="noopener noreferrer"
                  >
                    {source.terms_url}
                  </a>
                ) : (
                  <span className="break-all">{source.terms_url}</span>
                )
              ) : (
                EMPTY_VALUE
              )}
            </DetailItem>
            <DetailItem label="Ostatni błąd" className="sm:col-span-2">
              {source.last_error ? (
                <span
                  role="alert"
                  className="block max-w-full break-words text-destructive"
                >
                  {source.last_error}
                </span>
              ) : (
                <span className="text-muted-foreground">{EMPTY_VALUE}</span>
              )}
            </DetailItem>
          </dl>

          <div className="flex min-w-0 flex-col gap-3 rounded-lg border border-border p-3">
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div className="flex min-w-0 flex-col gap-1">
                <span className="text-sm font-medium">Flaga katalogowa</span>
                <span className="max-w-96 text-xs text-muted-foreground">
                  Włączenie wymaga zatwierdzonej licencji i darmowego dostępu.
                </span>
              </div>
              {!confirmOpen ? (
                <Button
                  ref={triggerRef}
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
              ) : null}
            </div>

            {confirmOpen ? (
              <div
                data-testid="source-flag-confirm"
                role="group"
                aria-label="Potwierdzenie zmiany flagi źródła"
                className="flex min-w-0 flex-col gap-2 rounded-lg border border-border bg-muted/30 p-3"
              >
                <h3 className="text-sm font-medium">Zmienić flagę źródła?</h3>
                <p className="text-sm break-words text-muted-foreground">
                  {source.enabled
                    ? `Wyłączyć źródło ${source.key}?`
                    : `Włączyć źródło ${source.key}?`}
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
                    disabled={updateSource.isPending}
                    onClick={cancelConfirm}
                  >
                    Anuluj
                  </Button>
                  <Button
                    type="button"
                    size="sm"
                    disabled={updateSource.isPending}
                    onClick={() => void confirmToggle()}
                  >
                    {updateSource.isPending ? 'Zapisywanie…' : 'Zapisz flagę'}
                  </Button>
                </div>
              </div>
            ) : null}
          </div>
        </div>
      </SheetContent>
    </Sheet>
  )
}

export function SourcesPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseSourcesSearch,
    build: buildSourcesSearch,
  })
  const searchField = useDebouncedAdminField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next }),
    delayMs: SOURCES_SEARCH_DEBOUNCE_MS,
  })
  const [selectedSource, setSelectedSource] = useState<SourceStatus | null>(
    null,
  )

  const params = useMemo<SourcesParams>(
    () => ({
      category: value.category === ALL ? undefined : value.category,
      auth_mode: value.auth_mode === ALL ? undefined : value.auth_mode,
      acquisition_mode:
        value.acquisition_mode === ALL ? undefined : value.acquisition_mode,
      key_free:
        value.key_free === ALL ? undefined : value.key_free === 'true',
      license_status:
        value.license_status === ALL ? undefined : value.license_status,
      enabled: value.enabled === ALL ? undefined : value.enabled === 'true',
      stale: value.stale === ALL ? undefined : value.stale === 'true',
      q: value.q || undefined,
      sort: value.sort ?? undefined,
      order: value.sort ? value.order : undefined,
    }),
    [
      value.acquisition_mode,
      value.auth_mode,
      value.category,
      value.enabled,
      value.key_free,
      value.license_status,
      value.order,
      value.q,
      value.sort,
      value.stale,
    ],
  )

  const { data, isPending, isError, error, refetch } = useSources(params)
  const sources = data?.sources ?? []
  const hasActiveFilters =
    value.category !== ALL ||
    value.auth_mode !== ALL ||
    value.acquisition_mode !== ALL ||
    value.key_free !== ALL ||
    value.license_status !== ALL ||
    value.enabled !== ALL ||
    value.stale !== ALL ||
    value.q !== '' ||
    searchField.value.trim() !== ''

  function changeSort(nextSort: SourceSort) {
    const nextOrder: SortDirection =
      value.sort === nextSort
        ? value.order === 'asc'
          ? 'desc'
          : 'asc'
        : nextSort === 'last_success_at' || nextSort === 'updated_at'
          ? 'desc'
          : 'asc'

    writeSearch({ ...value, sort: nextSort, order: nextOrder })
  }

  function clearFilters() {
    searchField.reset('')
    writeSearch({
      ...emptySourcesSearch(),
      sort: value.sort,
      order: value.order,
    })
  }

  const queryPending = isPending && !data
  const queryError = isError && sources.length === 0
  const queryEmpty = !isPending && !isError && sources.length === 0

  return (
    <section
      data-testid="admin-sources-page"
      aria-label="Źródła"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Źródła"
        description="Katalog źródeł, licencje, świeżość i budżety pobierania. Widok odświeża się co 30 sekund."
        actions={
          <Button asChild variant="outline">
            <Link to="/admin/manual-imports">Importy ręczne</Link>
          </Button>
        }
      />

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj źródła"
          placeholder="np. RRL"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="sources-category-filter"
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
                {SOURCE_CATEGORIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('sourceCategory', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-auth-filter"
          label="Dostęp"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.auth_mode}
              onValueChange={(next) =>
                writeSearch({ ...value, auth_mode: next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr dostępu"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie tryby</SelectItem>
                {SOURCE_AUTH_MODES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {sourceAuthModeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-acquisition-filter"
          label="Pozyskiwanie"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.acquisition_mode}
              onValueChange={(next) =>
                writeSearch({ ...value, acquisition_mode: next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr pozyskiwania"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie tryby</SelectItem>
                {SOURCE_ACQUISITION_MODES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {sourceAcquisitionModeLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-key-filter"
          label="Klucz"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.key_free}
              onValueChange={(next) =>
                writeSearch({ ...value, key_free: next as typeof value.key_free })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr klucza"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie</SelectItem>
                <SelectItem value="true">Darmowy</SelectItem>
                <SelectItem value="false">Płatny</SelectItem>
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-license-filter"
          label="Licencja"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.license_status}
              onValueChange={(next) =>
                writeSearch({ ...value, license_status: next })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr licencji"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
                {SOURCE_LICENSE_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('licenseStatus', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-enabled-filter"
          label="Flaga"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.enabled}
              onValueChange={(next) =>
                writeSearch({ ...value, enabled: next as typeof value.enabled })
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
                <SelectItem value={ALL}>Wszystkie flagi</SelectItem>
                <SelectItem value="true">Włączone</SelectItem>
                <SelectItem value="false">Wyłączone</SelectItem>
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="sources-stale-filter"
          label="Świeżość"
          className="min-w-0 flex-1 basis-full sm:basis-40"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.stale}
              onValueChange={(next) =>
                writeSearch({ ...value, stale: next as typeof value.stale })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr świeżości"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie</SelectItem>
                <SelectItem value="true">Nieświeże</SelectItem>
                <SelectItem value="false">Świeże</SelectItem>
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
        errorFallback="Nie udało się pobrać katalogu źródeł."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              hasActiveFilters
                ? 'Brak źródeł spełniających wybrane filtry.'
                : 'Katalog źródeł jest pusty.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć katalogu źródeł. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {sources.length > 0 ? (
            <SourceGroupTable
              sources={sources}
              sorting={{ sort: value.sort, order: value.order }}
              onSort={changeSort}
              onOpenDetails={setSelectedSource}
            />
          ) : null}
        </div>
      </QueryState>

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
