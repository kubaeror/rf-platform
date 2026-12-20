import { useMemo, useState } from 'react'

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
import { StatusBadge } from '@/components/data/status-badge'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { FavoriteToggleButton } from '@/features/favorites/FavoriteToggleButton'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type { NetworkLandingPointSummary } from '@/types/api'

import {
  CountryFilterField,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  LANDING_PRECISION_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  landingPrecisionLabel,
  networkStatusTone,
  routeStatusLabel,
} from './network'
import {
  ALL_NETWORK_STATUSES,
  networkSearchCodec,
} from './networkSearch'
import { NETWORK_PAGE_SIZE, useNetworkLandings } from './useNetwork'

const ALL = 'all'

type LandingScope = 'EUROPE' | 'EXTERNAL' | 'ALL'

const SCOPE_OPTIONS: readonly { value: LandingScope; label: string }[] = [
  { value: 'EUROPE', label: 'Europa' },
  { value: 'EXTERNAL', label: 'Poza Europą' },
  { value: 'ALL', label: 'Wszystkie' },
]

const EXTERNAL_LANDING_LABEL = 'Punkt zewnętrzny — poza Europą'

const TRANSCONTINENTAL_NOTE =
  'Kable transkontynentalne mogą mieć punkty lądowania poza Europą; punkty zewnętrzne są widoczne w zakresie „Poza Europą” lub „Wszystkie”.'

function countryCell(landing: NetworkLandingPointSummary) {
  if (landing.scope === 'EXTERNAL') {
    return (
      <div className="flex min-w-0 flex-col items-start gap-1">
        <span className="break-words">
          {landing.external_country_name ??
            landing.external_country_code ??
            'Brak danych'}
        </span>
        <StatusBadge tone="info">{EXTERNAL_LANDING_LABEL}</StatusBadge>
      </div>
    )
  }

  return landing.country_code ?? 'Brak danych'
}

export function LandingsList() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const [scope, setScope] = useState<LandingScope>('EUROPE')
  const searchField = useDebouncedUrlField({
    urlValue: value.q ?? '',
    onCommit: (next) =>
      writeSearch({ ...value, q: next.trim() ? next : null, page: 1 }),
    normalize: (next) => next.trim().slice(0, 120),
  })

  const params = useMemo(() => {
    // The API filters Europe rows by `country_code` (`country`) and external
    // rows by `external_country_code` (`external_country`). External rows have
    // `country_code = NULL`, so non-Europe scopes route the country input to
    // `external_country`; sending both would AND two mutually exclusive codes.
    const usesExternalCountry = scope === 'EXTERNAL' || scope === 'ALL'
    return {
      scope,
      country: usesExternalCountry ? undefined : (value.country ?? undefined),
      external_country: usesExternalCountry
        ? (value.country ?? undefined)
        : undefined,
      status: value.status ?? undefined,
      q: value.q ?? undefined,
      limit: NETWORK_PAGE_SIZE,
      offset: (value.page - 1) * NETWORK_PAGE_SIZE,
    }
  }, [scope, value.country, value.page, value.q, value.status])

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useNetworkLandings(params)

  const landings = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    scope !== 'EUROPE' ||
    value.country !== null ||
    value.status !== null ||
    searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && landings.length === 0))
  const queryEmpty = !isError && !queryPending && landings.length === 0

  function clearFilters() {
    searchField.reset('')
    setScope('EUROPE')
    writeSearch({
      ...value,
      country: null,
      q: null,
      status: null,
      page: 1,
    })
  }

  const columns: DataTableColumn<NetworkLandingPointSummary>[] = [
    {
      id: 'name',
      header: 'Nazwa',
      mobile: 'title',
      cell: (landing) => (
        <span className="font-medium break-words">{landing.name}</span>
      ),
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: countryCell,
    },
    {
      id: 'city',
      header: 'Miasto',
      mobile: 'meta',
      cell: (landing) => landing.city_name ?? 'Brak danych',
    },
    {
      id: 'precision',
      header: 'Precyzja',
      mobile: 'meta',
      cell: (landing) =>
        landingPrecisionLabel(landing.location_precision),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (landing) => (
        <StatusBadge tone={networkStatusTone(landing.status)}>
          {routeStatusLabel(landing.status)}
        </StatusBadge>
      ),
    },
    {
      id: 'source',
      header: 'Źródło',
      mobile: 'meta',
      cell: (landing) => landing.source_key,
    },
    {
      id: 'actions',
      header: 'Akcje',
      mobile: 'actions',
      cell: (landing) => (
        <FavoriteToggleButton
          entityType="NETWORK_LANDING"
          entityKey={String(landing.id)}
          label={landing.name}
          ariaLabelSuffix={landing.name}
        />
      ),
    },
  ]

  return (
    <div data-testid="network-landings" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Punkty lądowania</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote>{LANDING_PRECISION_NOTE}</NetworkNote>
        <NetworkNote>{TRANSCONTINENTAL_NOTE}</NetworkNote>
        <NetworkNote>{NETWORK_ROUTES_ATTRIBUTION}</NetworkNote>
      </div>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <Field
          id="network-landing-scope"
          label="Zakres"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={scope}
              onValueChange={(next) => {
                setScope(next as LandingScope)
                if (value.page > 1) {
                  writeSearch({ ...value, page: 1 })
                }
              }}
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr zakresu punktów lądowania"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {SCOPE_OPTIONS.map((option) => (
                  <SelectItem key={option.value} value={option.value}>
                    {option.label}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj punktu lądowania"
          placeholder="nazwa punktu"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-56"
        />
        <CountryFilterField
          value={value.country}
          onChange={(country) => writeSearch({ ...value, country, page: 1 })}
        />
        <Field
          id="network-landing-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-44"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status ?? ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  status: next === ALL ? null : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu punktu lądowania"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
                {ALL_NETWORK_STATUSES.map((status) => (
                  <SelectItem key={status} value={status}>
                    {routeStatusLabel(status)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={queryPending}
        isError={isError && landings.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy punktów lądowania."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title={
              hasActiveFilters
                ? 'Brak punktów lądowania w wybranych filtrach'
                : 'Brak danych'
            }
            description={
              hasActiveFilters
                ? 'Zmień lub wyczyść filtry, aby zobaczyć więcej wyników.'
                : 'Dane pojawią się po pierwszym udanym imporcie źródła.'
            }
          />
        }
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && landings.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć listy punktów lądowania. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {landings.length > 0 ? (
            <div data-testid="network-landings-table" className="min-w-0">
              <DataTable
                rows={landings}
                columns={columns}
                rowKey={(landing) => landing.id}
                rowTestId={() => 'network-landing-row'}
                ariaLabel="Punkty lądowania kabli podmorskich"
              />
            </div>
          ) : null}

          {data && total > 0 && landings.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(1, Math.ceil(total / NETWORK_PAGE_SIZE))}
              total={total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}
