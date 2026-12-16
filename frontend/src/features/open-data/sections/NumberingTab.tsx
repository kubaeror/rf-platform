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
import { Badge } from '@/components/ui/badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { NumberingPlan } from '@/types/api'

import {
  OpenDataEmptyState,
  OpenDataProvenance,
  OpenDataSectionHeading,
} from '../OpenDataParts'
import {
  formatNumberingService,
  formatNumberingZone,
} from '../openDataFormat'
import {
  buildNumberingSearch,
  emptyNumberingSearch,
  OPEN_DATA_ALL,
  parseNumberingSearch,
} from '../openDataSearch'
import {
  NUMBERING_CATEGORIES,
  NUMBERING_SOURCE_LABEL,
  OPEN_DATA_ATTRIBUTION,
  OPEN_DATA_LICENSE,
  OPEN_DATA_PAGE_SIZE,
  useNumberingPlans,
  type NumberingPlansParams,
} from '../useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../useOpenDataSearch'

function numberingCategoryLabel(category: string): string {
  return labelOf('numberingCategory', category)
}

const columns: DataTableColumn<NumberingPlan>[] = [
  {
    id: 'category',
    header: 'Kategoria',
    mobile: 'meta',
    cell: (plan) => (
      <Badge variant="outline">{numberingCategoryLabel(plan.category)}</Badge>
    ),
  },
  {
    id: 'number',
    header: 'Numer',
    mobile: 'title',
    cell: (plan) => (
      <code className="font-mono text-sm break-all">{plan.number_raw}</code>
    ),
  },
  {
    id: 'provider',
    header: 'Dostawca',
    mobile: 'body',
    cell: (plan) => plan.provider_name ?? plan.provider_id ?? EMPTY_VALUE,
  },
  {
    id: 'zone',
    header: 'Strefa',
    mobile: 'body',
    cell: (plan) => formatNumberingZone(plan),
  },
  {
    id: 'service',
    header: 'Usługa',
    mobile: 'body',
    cell: (plan) => formatNumberingService(plan),
  },
]

export function NumberingTab() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseNumberingSearch,
    build: buildNumberingSearch,
  })
  const providerField = useDebouncedUrlField({
    urlValue: value.provider,
    onCommit: (next) => writeSearch({ ...value, provider: next, page: 1 }),
  })
  const zoneField = useDebouncedUrlField({
    urlValue: value.zone,
    onCommit: (next) => writeSearch({ ...value, zone: next, page: 1 }),
  })

  const params = useMemo<NumberingPlansParams>(
    () => ({
      category: value.category === OPEN_DATA_ALL ? undefined : value.category,
      provider: value.provider || undefined,
      zone: value.zone || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.category, value.page, value.provider, value.zone],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useNumberingPlans(params)
  const plans = data?.items ?? []
  const hasActiveFilters =
    value.category !== OPEN_DATA_ALL ||
    providerField.value.trim() !== '' ||
    zoneField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && plans.length === 0))
  const queryEmpty = !isError && !queryPending && plans.length === 0

  function clearFilters() {
    providerField.reset('')
    zoneField.reset('')
    writeSearch(emptyNumberingSearch())
  }

  return (
    <div
      data-testid="open-data-numbering"
      className="flex min-w-0 flex-col gap-4"
    >
      <OpenDataSectionHeading>Numeracja</OpenDataSectionHeading>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <Field
          id="open-data-numbering-category"
          label="Kategoria"
          className="min-w-0 flex-1 basis-full sm:basis-56"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.category}
              onValueChange={(next) =>
                writeSearch({ ...value, category: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr kategorii numeracji"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie kategorie
                </SelectItem>
                {NUMBERING_CATEGORIES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {numberingCategoryLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <SearchField
          label="Dostawca"
          ariaLabel="Szukaj dostawcy numeracji"
          placeholder="nazwa lub ID dostawcy"
          value={providerField.value}
          onChange={providerField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <SearchField
          label="Strefa"
          ariaLabel="Szukaj strefy numeracji"
          placeholder="nazwa lub symbol strefy"
          value={zoneField.value}
          onChange={zoneField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-56"
        />
      </FilterBar>

      <OpenDataProvenance
        source={NUMBERING_SOURCE_LABEL}
        license={plans[0]?.license ?? OPEN_DATA_LICENSE}
        attribution={plans[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      <QueryState
        isPending={queryPending}
        isError={isError && plans.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać tablic numeracji."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && plans.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć tablic numeracji. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {plans.length > 0 ? (
            <div data-testid="numbering-table" className="min-w-0">
              <DataTable
                rows={plans}
                columns={columns}
                rowKey={(plan) => plan.id}
                ariaLabel="Tablice zagospodarowania numeracji"
              />
            </div>
          ) : null}

          {data && data.total > 0 && plans.length > 0 ? (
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
