import { useMemo } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { PageHeader } from '@/components/layout/page-header'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { labelOf } from '@/lib/labels'
import type { IngestRunSort } from '@/types/api'

import {
  useAdminSearchState,
  useDebouncedAdminField,
  useOutOfRangePageRecovery,
} from './adminUrlState'
import { IngestRunsTable } from './IngestRunsTable'
import {
  buildIngestRunsSearch,
  INGEST_STATUS_VALUES,
  initialIngestRunOrder,
  parseIngestRunsSearch,
} from './ingestRunsSearch'
import {
  useIngestRuns,
  type IngestRunsParams,
} from './useIngestRuns'

export const INGEST_RUNS_PAGE_SIZE = 20
export const INGEST_RUNS_SEARCH_DEBOUNCE_MS = 250

const ALL_STATUSES = 'ALL'

export function IngestRunsPage() {
  const { value, writeSearch } = useAdminSearchState({
    parse: parseIngestRunsSearch,
    build: buildIngestRunsSearch,
  })
  const searchField = useDebouncedAdminField({
    urlValue: value.source_type,
    onCommit: (next) =>
      writeSearch({ ...value, source_type: next, page: 1 }),
    delayMs: INGEST_RUNS_SEARCH_DEBOUNCE_MS,
  })

  const params = useMemo<IngestRunsParams>(
    () => ({
      status: value.status || undefined,
      source_type: value.source_type || undefined,
      sort: value.sort,
      order: value.order,
      limit: INGEST_RUNS_PAGE_SIZE,
      offset: (value.page - 1) * INGEST_RUNS_PAGE_SIZE,
    }),
    [value.order, value.page, value.sort, value.source_type, value.status],
  )

  const { data, isPending, isError, isFetching, error, refetch } =
    useIngestRuns(params)

  const runs = data?.items ?? []
  const total = data?.total ?? 0
  const pageCount = Math.max(1, Math.ceil(total / INGEST_RUNS_PAGE_SIZE))
  const hasActiveFilters =
    value.status !== '' ||
    value.source_type !== '' ||
    searchField.value.trim() !== ''
  const recoveringPage = useOutOfRangePageRecovery({
    page: value.page,
    pageSize: INGEST_RUNS_PAGE_SIZE,
    total,
    itemCount: runs.length,
    isError,
    onRecover: (page) => writeSearch({ ...value, page }, { replace: true }),
  })
  const queryPending = (isPending && !data) || recoveringPage
  const queryError = isError && runs.length === 0
  const queryEmpty =
    !isPending && !isError && !recoveringPage && runs.length === 0

  function changeSort(nextSort: IngestRunSort) {
    const nextOrder =
      value.sort === nextSort
        ? value.order === 'asc'
          ? 'desc'
          : 'asc'
        : initialIngestRunOrder(nextSort)

    writeSearch({ ...value, sort: nextSort, order: nextOrder, page: 1 })
  }

  function clearFilters() {
    searchField.reset('')
    writeSearch({
      ...value,
      status: '',
      source_type: '',
      page: 1,
    })
  }

  return (
    <section
      data-testid="admin-ingest-runs-page"
      aria-label="Historia importów"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Historia importów"
        description="Historia importów jest tylko do odczytu."
      />

      <FilterBar
        onClear={clearFilters}
        hasActiveFilters={hasActiveFilters}
      >
        <Field
          id="ingest-status-filter"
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
                {INGEST_STATUS_VALUES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('ingestStatus', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <SearchField
          label="Źródło danych"
          ariaLabel="Źródło danych"
          placeholder="np. wykaz"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać historii importów."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak importów do wyświetlenia."
            description={
              hasActiveFilters
                ? 'Zmień filtry lub wyczyść wyszukiwanie.'
                : 'Historia importów pojawi się po pierwszym uruchomieniu.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError ? (
            <ErrorState
              message="Nie udało się odświeżyć historii importów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {runs.length > 0 ? (
            <IngestRunsTable
              runs={runs}
              sort={value.sort}
              order={value.order}
              onSort={changeSort}
            />
          ) : null}

          {!isError && data && data.total > 0 && runs.length > 0 ? (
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
