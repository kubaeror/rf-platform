import { useMemo, useState } from 'react'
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
import { SearchField } from '@/components/data/search-field'
import { PageHeader } from '@/components/layout/page-header'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from '@/components/ui/alert-dialog'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { apiErrorMessage } from '@/lib/apiErrors'
import { formatDateTime } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { ManualImportSummary, SourceStatus } from '@/types/api'

import {
  RawCode,
  SourceIdentifier,
  isKnownSourceIdentifier,
  sourceIdentifierLabel,
} from '../adminLabels'
import {
  useAdminSearchState,
  useDebouncedAdminField,
  useOutOfRangePageRecovery,
} from '../adminUrlState'
import { useSources } from '../sources/useSources'
import { UploadImportDialog } from './UploadImportDialog'
import {
  buildManualImportsSearch,
  emptyManualImportsSearch,
  parseManualImportsSearch,
} from './manualImportsSearch'
import {
  downloadManualImport,
  formatImportBytes,
  MANUAL_IMPORTS_PAGE_SIZE,
  MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS,
  MANUAL_IMPORT_STATUSES,
  ManualImportStatusBadge,
  shortSha,
  useDeleteManualImport,
  useManualImports,
  useRetryManualImport,
} from './useManualImports'

const ALL = 'ALL'

function manualSourceOptionLabel(source: SourceStatus): string {
  if (isKnownSourceIdentifier(source.key)) {
    return sourceIdentifierLabel(source.key)
  }

  return source.name.trim() || sourceIdentifierLabel(source.key)
}

function SourceOptionLabel({
  value,
  label,
}: {
  value: string
  label: string
}) {
  return (
    <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
      <span className="min-w-0 break-words">{label}</span>
      {!isKnownSourceIdentifier(value) ? <RawCode>{value}</RawCode> : null}
    </span>
  )
}

export function ManualImportsPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseManualImportsSearch,
    build: buildManualImportsSearch,
  })
  const searchField = useDebouncedAdminField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
    delayMs: MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS,
  })
  const [uploadOpen, setUploadOpen] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<ManualImportSummary | null>(
    null,
  )
  const [deleteError, setDeleteError] = useState<string | null>(null)

  const params = useMemo(
    () => ({
      source: value.source || undefined,
      status: value.status || undefined,
      q: value.q || undefined,
      limit: MANUAL_IMPORTS_PAGE_SIZE,
      offset: (value.page - 1) * MANUAL_IMPORTS_PAGE_SIZE,
    }),
    [value.page, value.q, value.source, value.status],
  )

  const sources = useSources()
  const imports = useManualImports(params)
  const retry = useRetryManualImport()
  const remove = useDeleteManualImport()

  const manualSources = (sources.data?.sources ?? []).filter(
    (candidate) =>
      candidate.acquisition_mode === 'SEMI_MANUAL' ||
      candidate.acquisition_mode === 'MANUAL_ONLY',
  )
  const hasSelectedSourceOption = manualSources.some(
    (source) => source.key === value.source,
  )

  const rows = imports.data?.imports ?? []
  const total = imports.data?.total ?? 0
  const pageCount = Math.max(
    1,
    Math.ceil(total / MANUAL_IMPORTS_PAGE_SIZE),
  )
  const hasActiveFilters =
    value.source !== '' ||
    value.status !== '' ||
    value.q !== '' ||
    searchField.value.trim() !== ''
  const recoveringPage = useOutOfRangePageRecovery({
    page: value.page,
    pageSize: MANUAL_IMPORTS_PAGE_SIZE,
    total,
    itemCount: rows.length,
    isError: imports.isError,
    onRecover: (page) => writeSearch({ ...value, page }, { replace: true }),
  })

  async function handleRetry(row: ManualImportSummary) {
    try {
      await retry.mutateAsync(row.id)
      toast.success('Import wrócił do kolejki.')
    } catch (caught) {
      toast.error(
        apiErrorMessage(caught, 'Nie udało się ponowić importu.'),
      )
    }
  }

  async function handleDelete() {
    if (!deleteTarget) {
      return
    }
    setDeleteError(null)
    try {
      await remove.mutateAsync(deleteTarget.id)
      toast.success('Import usunięty.')
      setDeleteTarget(null)
    } catch (caught) {
      setDeleteError(
        apiErrorMessage(caught, 'Nie udało się usunąć importu.'),
      )
    }
  }

  async function handleDownload(row: ManualImportSummary) {
    try {
      const { blob, filename } = await downloadManualImport(row.id)
      const url = URL.createObjectURL(blob)
      const anchor = document.createElement('a')
      anchor.href = url
      anchor.download = filename
      anchor.click()
      URL.revokeObjectURL(url)
    } catch (caught) {
      toast.error(
        apiErrorMessage(caught, 'Nie udało się pobrać importu.'),
      )
    }
  }

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyManualImportsSearch())
  }

  const columns: DataTableColumn<ManualImportSummary>[] = [
    {
      id: 'filename',
      header: 'Plik',
      mobile: 'title',
      cell: (row) => (
        <span className="font-medium break-words">{row.filename}</span>
      ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (row) => (
        <div className="flex min-w-0 flex-col gap-1">
          <ManualImportStatusBadge status={row.status} />
          {row.error ? (
            <p className="max-w-full min-w-0 text-xs break-words text-destructive">
              {row.error}
            </p>
          ) : null}
        </div>
      ),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'meta',
      cell: (row) => <SourceIdentifier value={row.source_key} />,
    },
    {
      id: 'size',
      header: 'Rozmiar',
      align: 'right',
      mobile: 'meta',
      cell: (row) => formatImportBytes(row.bytes),
    },
    {
      id: 'sha',
      header: 'Suma kontrolna SHA-256',
      mobile: 'body',
      cell: (row) => (
        <code
          className="font-mono text-xs break-all text-muted-foreground select-all"
          title={row.content_sha256}
        >
          {shortSha(row.content_sha256)}
        </code>
      ),
    },
    {
      id: 'uploadedBy',
      header: 'Wgrane przez',
      mobile: 'body',
      cell: (row) => row.uploaded_by_username,
    },
    {
      id: 'uploadedAt',
      header: 'Data',
      mobile: 'meta',
      cell: (row) => (
        <span className="text-muted-foreground">
          {formatDateTime(row.uploaded_at)}
        </span>
      ),
    },
    {
      id: 'actions',
      header: 'Akcje',
      align: 'right',
      mobile: 'actions',
      cell: (row) => (
        <div className="flex min-w-0 flex-wrap justify-end gap-1">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={`Pobierz import ${row.id}`}
            onClick={() => void handleDownload(row)}
          >
            Pobierz
          </Button>
          {row.status === 'FAILED' ? (
            <>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={`Ponów import ${row.id}`}
                disabled={retry.isPending}
                onClick={() => void handleRetry(row)}
              >
                Ponów
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={`Usuń import ${row.id}`}
                onClick={() => {
                  setDeleteError(null)
                  setDeleteTarget(row)
                }}
              >
                Usuń
              </Button>
            </>
          ) : null}
        </div>
      ),
    },
  ]

  const queryPending =
    (imports.isPending && !imports.data) || recoveringPage
  const queryError = imports.isError && rows.length === 0
  const queryEmpty =
    !imports.isPending &&
    !imports.isError &&
    !recoveringPage &&
    rows.length === 0

  return (
    <section
      data-testid="admin-manual-imports-page"
      aria-label="Importy ręczne"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Importy ręczne"
        description="Pliki oczekujące na przetworzenie przez źródła manualne i archiwalne."
        actions={
          <Button type="button" onClick={() => setUploadOpen(true)}>
            Wgraj plik
          </Button>
        }
      />

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj pliku importu"
          placeholder="np. repeaters"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="manual-source-filter"
          label="Źródło"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.source || ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  source: next === ALL ? '' : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr źródła"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie źródła</SelectItem>
                {value.source && !hasSelectedSourceOption ? (
                  <SelectItem value={value.source}>
                    <SourceOptionLabel
                      value={value.source}
                      label={sourceIdentifierLabel(value.source)}
                    />
                  </SelectItem>
                ) : null}
                {manualSources.map((candidate) => (
                  <SelectItem key={candidate.key} value={candidate.key}>
                    <SourceOptionLabel
                      value={candidate.key}
                      label={manualSourceOptionLabel(candidate)}
                    />
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="manual-status-filter"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status || ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  status: next === ALL ? '' : next,
                  page: 1,
                })
              }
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
                {MANUAL_IMPORT_STATUSES.map((candidate) => (
                  <SelectItem key={candidate} value={candidate}>
                    {labelOf('manualImportStatus', candidate)}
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
        error={imports.error}
        onRetry={() => imports.refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać importów ręcznych."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState title="Brak plików w kolejce. Dodaj pierwszy plik przez „Wgraj plik”." />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {imports.isError ? (
            <ErrorState
              message="Nie udało się odświeżyć importów ręcznych. Pokazuję ostatnie znane dane."
              onRetry={() => imports.refetch({ throwOnError: true })}
            />
          ) : null}

          {rows.length > 0 ? (
            <div data-testid="manual-imports-table" className="min-w-0">
              <DataTable
                rows={rows}
                columns={columns}
                rowKey={(row) => row.id}
                rowTestId={() => 'manual-import-row'}
                rowAttributes={(row) => ({ 'data-import-id': String(row.id) })}
                ariaLabel="Importy ręczne"
              />
            </div>
          ) : null}

          {!imports.isError && imports.data && imports.data.total > 0 ? (
            <Pagination
              page={value.page}
              pageCount={pageCount}
              total={imports.data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={imports.isFetching}
            />
          ) : null}
        </div>
      </QueryState>

      <UploadImportDialog
        open={uploadOpen}
        sources={sources.data?.sources ?? []}
        onOpenChange={setUploadOpen}
      />

      <AlertDialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <AlertDialogContent data-testid="manual-delete-confirm">
          <AlertDialogHeader>
            <AlertDialogTitle>Usunąć import?</AlertDialogTitle>
            <AlertDialogDescription>
              {deleteTarget
                ? `Plik ${deleteTarget.filename} i jego archiwum zostaną trwale usunięte.`
                : 'Tej operacji nie można cofnąć.'}
            </AlertDialogDescription>
          </AlertDialogHeader>
          {deleteError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive"
            >
              {deleteError}
            </p>
          ) : null}
          <AlertDialogFooter>
            <AlertDialogCancel
              disabled={remove.isPending}
              onClick={() => {
                setDeleteTarget(null)
                setDeleteError(null)
              }}
            >
              Anuluj
            </AlertDialogCancel>
            <AlertDialogAction
              variant="destructive"
              disabled={remove.isPending}
              onClick={(event) => {
                event.preventDefault()
                void handleDelete()
              }}
            >
              {remove.isPending ? 'Usuwanie…' : 'Usuń import'}
            </AlertDialogAction>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  )
}
