import { FilterBar } from '@/components/data/filter-bar'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import type { CoverageResponse } from '@/types/api'

import {
  COVERAGE_BANDS,
  COVERAGE_OPERATOR_UNASSIGNED,
  COVERAGE_REGIONS,
  COVERAGE_REGION_UNASSIGNED,
  COVERAGE_UNASSIGNED_LABEL,
  hasCoverageFilters,
  type CoverageFilters as CoverageFilterState,
} from './analyticsSearch'

/**
 * Internal sentinel for the "all" select option. Real operators or source
 * types may literally be named `all`, so the sentinel must not collide.
 */
const ALL_VALUE = '__all__'

export interface CoverageFiltersProps {
  filters: CoverageFilterState
  /** Unfiltered base coverage snapshot used to populate dynamic options. */
  baseCoverage?: CoverageResponse
  onChange: (filters: CoverageFilterState) => void
  onClear: () => void
}

function withFilter(
  filters: CoverageFilterState,
  key: keyof CoverageFilterState,
  value: string | undefined,
): CoverageFilterState {
  const next: CoverageFilterState = { ...filters }
  if (value) {
    next[key] = value
  } else {
    delete next[key]
  }
  return next
}

function selectedOperatorValue(operator: string | undefined): string {
  if (!operator) {
    return ALL_VALUE
  }
  if (
    operator === COVERAGE_OPERATOR_UNASSIGNED ||
    operator === COVERAGE_UNASSIGNED_LABEL
  ) {
    return COVERAGE_OPERATOR_UNASSIGNED
  }
  return operator
}

/**
 * URL-/state-backed filter selects for the coverage snapshot: band, region
 * (16 TERYT voivodeships plus “Nieprzypisane”), operator (top 20 names from
 * the unfiltered base snapshot plus “Nieprzypisane”), and source. The clear
 * action is provided by the shared `FilterBar` only while filters are active.
 */
export function CoverageFilters({
  filters,
  baseCoverage,
  onChange,
  onClear,
}: CoverageFiltersProps) {
  const operatorOptions = new Map<string, string>()
  for (const row of baseCoverage?.by_operator ?? []) {
    const value =
      row.operator === COVERAGE_UNASSIGNED_LABEL
        ? COVERAGE_OPERATOR_UNASSIGNED
        : row.operator
    if (!operatorOptions.has(value)) {
      operatorOptions.set(value, row.operator)
    }
  }
  operatorOptions.set(
    COVERAGE_OPERATOR_UNASSIGNED,
    COVERAGE_UNASSIGNED_LABEL,
  )
  const currentOperator = filters.operator
  if (
    currentOperator &&
    currentOperator !== COVERAGE_OPERATOR_UNASSIGNED &&
    currentOperator !== COVERAGE_UNASSIGNED_LABEL &&
    !operatorOptions.has(currentOperator)
  ) {
    operatorOptions.set(currentOperator, currentOperator)
  }

  const sourceOptions = (baseCoverage?.by_source ?? []).map(
    (row) => row.source,
  )
  if (filters.source && !sourceOptions.includes(filters.source)) {
    sourceOptions.push(filters.source)
  }

  const regionOptions: { code: string; name: string }[] = [
    ...COVERAGE_REGIONS,
  ]
  if (
    filters.region &&
    filters.region !== COVERAGE_REGION_UNASSIGNED &&
    !regionOptions.some((region) => region.code === filters.region)
  ) {
    regionOptions.push({
      code: filters.region,
      name: /^\d{4}$/.test(filters.region)
        ? `Powiat ${filters.region}`
        : filters.region,
    })
  }

  function handleSelect(
    key: keyof CoverageFilterState,
    nextValue: string,
  ) {
    onChange(
      withFilter(filters, key, nextValue === ALL_VALUE ? undefined : nextValue),
    )
  }

  const active = hasCoverageFilters(filters)

  return (
    <div data-testid="analytics-filters" className="min-w-0">
      <FilterBar onClear={onClear} hasActiveFilters={active}>
        <Field
          id="analytics-filter-band"
          label="Pasmo"
          className="min-w-0 flex-1 basis-36"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={filters.band ?? ALL_VALUE}
              onValueChange={(next) => handleSelect('band', next)}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Pasmo"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszystkie pasma" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie pasma</SelectItem>
                {COVERAGE_BANDS.map((band) => (
                  <SelectItem key={band} value={band}>
                    {band}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="analytics-filter-region"
          label="Region"
          className="min-w-0 flex-1 basis-36"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={filters.region ?? ALL_VALUE}
              onValueChange={(next) => handleSelect('region', next)}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Region"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszystkie regiony" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie regiony</SelectItem>
                {regionOptions.map((region) => (
                  <SelectItem key={region.code} value={region.code}>
                    {region.name}
                  </SelectItem>
                ))}
                <SelectItem value={COVERAGE_REGION_UNASSIGNED}>
                  {COVERAGE_UNASSIGNED_LABEL}
                </SelectItem>
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="analytics-filter-operator"
          label="Operator"
          className="min-w-0 flex-1 basis-36"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={selectedOperatorValue(filters.operator)}
              onValueChange={(next) => handleSelect('operator', next)}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Operator"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszyscy operatorzy" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszyscy operatorzy</SelectItem>
                {[...operatorOptions.entries()].map(([value, label]) => (
                  <SelectItem key={value} value={value}>
                    {label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="analytics-filter-source"
          label="Źródło"
          className="min-w-0 flex-1 basis-36"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={filters.source ?? ALL_VALUE}
              onValueChange={(next) => handleSelect('source', next)}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Źródło"
                className="w-full min-w-0"
              >
                <SelectValue placeholder="Wszystkie źródła" />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie źródła</SelectItem>
                {sourceOptions.map((source) => (
                  <SelectItem key={source} value={source}>
                    {source}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>
    </div>
  )
}
