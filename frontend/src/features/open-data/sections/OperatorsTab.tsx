import { useMemo } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE } from '@/lib/format'
import type { ExternalOperator } from '@/types/api'

import {
  OpenDataEmptyState,
  OpenDataProvenance,
  OpenDataSectionHeading,
} from '../OpenDataParts'
import {
  formatJsonSummary,
  formatLegalForm,
} from '../openDataFormat'
import {
  buildOperatorsSearch,
  emptyOperatorsSearch,
  OPEN_DATA_ALL,
  parseOperatorsSearch,
} from '../openDataSearch'
import {
  OPEN_DATA_ATTRIBUTION,
  OPEN_DATA_LICENSE,
  OPEN_DATA_PAGE_SIZE,
  OPERATORS_SOURCE_LABEL,
  OPERATOR_STATUSES,
  operatorStatusLabel,
  operatorStatusTone,
  useExternalOperators,
  type ExternalOperatorsParams,
} from '../useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../useOpenDataSearch'

const columns: DataTableColumn<ExternalOperator>[] = [
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'title',
    cell: (operator) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">{operator.name}</span>
        <span className="text-xs break-all text-muted-foreground">
          {operator.external_id}
        </span>
      </div>
    ),
  },
  {
    id: 'nip',
    header: 'NIP',
    mobile: 'meta',
    cell: (operator) => operator.nip ?? EMPTY_VALUE,
  },
  {
    id: 'legalForm',
    header: 'Forma prawna',
    mobile: 'body',
    cell: (operator) => formatLegalForm(operator.legal_form),
  },
  {
    id: 'region',
    header: 'Region',
    mobile: 'meta',
    cell: (operator) => operator.region ?? EMPTY_VALUE,
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (operator) =>
      operator.status ? (
        <StatusBadge tone={operatorStatusTone(operator.status)}>
          {operatorStatusLabel(operator.status)}
        </StatusBadge>
      ) : (
        EMPTY_VALUE
      ),
  },
  {
    id: 'services',
    header: 'Usługi',
    mobile: 'body',
    cell: (operator) => formatJsonSummary(operator.services),
  },
  {
    id: 'networks',
    header: 'Sieci',
    mobile: 'body',
    cell: (operator) => formatJsonSummary(operator.networks),
  },
]

export function OperatorsTab() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseOperatorsSearch,
    build: buildOperatorsSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })

  const params = useMemo<ExternalOperatorsParams>(
    () => ({
      status: value.status === OPEN_DATA_ALL ? undefined : value.status,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.page, value.q, value.status],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useExternalOperators(params)
  const operators = data?.items ?? []
  const hasActiveFilters =
    value.status !== OPEN_DATA_ALL || searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && operators.length === 0))
  const queryEmpty = !isError && !queryPending && operators.length === 0

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyOperatorsSearch())
  }

  return (
    <div
      data-testid="open-data-operators"
      className="flex min-w-0 flex-col gap-4"
    >
      <OpenDataSectionHeading>Operatorzy</OpenDataSectionHeading>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj operatora"
          placeholder="nazwa lub NIP"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-operator-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) =>
                writeSearch({ ...value, status: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu operatora"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie statusy
                </SelectItem>
                {OPERATOR_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {operatorStatusLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataProvenance
        source={OPERATORS_SOURCE_LABEL}
        license={operators[0]?.license ?? OPEN_DATA_LICENSE}
        attribution={operators[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      <QueryState
        isPending={queryPending}
        isError={isError && operators.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać rejestru operatorów."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && operators.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć rejestru operatorów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {operators.length > 0 ? (
            <div data-testid="operators-table" className="min-w-0">
              <DataTable
                rows={operators}
                columns={columns}
                rowKey={(operator) => operator.id}
                ariaLabel="Rejestr operatorów telekomunikacyjnych"
              />
            </div>
          ) : null}

          {data && data.total > 0 && operators.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(1, Math.ceil(data.total / OPEN_DATA_PAGE_SIZE))}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
