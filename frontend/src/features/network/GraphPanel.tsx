import { useMemo, useState, type FormEvent } from 'react'
import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { Card, CardContent, CardHeader } from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { ApiError } from '@/lib/api'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatCount } from '@/lib/format'
import type {
  NetworkIsolatedCity,
  NetworkPath,
  NetworkResilienceRoute,
} from '@/types/api'

import {
  NetworkClearButton,
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  GRAPH_GATED_NOTE,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  PATH_APPROXIMATE_WARNING,
  PATH_ATTRIBUTION,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  PATH_LOGICAL_NOTICE,
  RESILIENCE_GATED_NOTE,
  RESILIENCE_KIND_LABELS,
  RESILIENCE_LOGICAL_NOTICE,
  formatCapacityGbps,
  formatKnownLengthKm,
  pathMapHref,
  pathSegmentFromLabel,
  pathSegmentGeometryLabel,
  pathSegmentToLabel,
  pathSourceLabel,
  resilienceKindLabel,
  resilienceReasonLabel,
  routeTypeLabel,
} from './network'
import {
  DEFAULT_GRAPH_MAX_HOPS,
  GRAPH_MAX_HOPS_VALUES,
  MAX_AVOID_COUNTRIES,
  MAX_AVOID_LANDINGS,
  MAX_AVOID_ROUTES,
  networkSearchCodec,
  type NetworkSearch,
} from './networkSearch'
import {
  NETWORK_PAGE_SIZE,
  useNetworkCities,
  useNetworkGraphPaths,
  useNetworkResilience,
  type NetworkGraphPathsParams,
  type NetworkResilienceParams,
} from './useNetwork'

type ResilienceKind = keyof typeof RESILIENCE_KIND_LABELS

const RESILIENCE_KINDS = Object.keys(
  RESILIENCE_KIND_LABELS,
) as ResilienceKind[]

const GRAPH_HOPS_LABELS: Record<number, string> = {
  1: '1 przeskok',
  2: '2 przeskoki',
  3: '3 przeskoki',
  4: '4 przeskoki',
  5: '5 przeskoków',
  6: '6 przeskoków',
}

const COUNTRIES_ERROR =
  'Kody krajów muszą być dwuliterowymi kodami ISO2 oddzielonymi przecinkiem (maks. 20).'
const IDS_ERROR =
  'Identyfikatory muszą być dodatnimi liczbami całkowitymi oddzielonymi przecinkiem (maks. 20).'
const ID_TARGET_ERROR = 'Podaj dodatni identyfikator liczbowy.'
const COUNTRY_TARGET_ERROR = 'Podaj dwuliterowy kod kraju ISO2.'

const RESILIENCE_TARGET_LABELS: Record<ResilienceKind, string> = {
  CITY: 'ID miasta',
  LANDING: 'ID punktu lądowania',
  ROUTE: 'ID trasy',
  COUNTRY: 'Kod kraju (ISO2)',
}

function parseCountryListDraft(raw: string): string[] | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return []
  }
  const tokens = trimmed.split(',').map((token) => token.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    return null
  }
  const values: string[] = []
  for (const token of tokens) {
    const canonical = token.toUpperCase()
    if (!/^[A-Z]{2}$/.test(canonical)) {
      return null
    }
    if (!values.includes(canonical)) {
      values.push(canonical)
    }
  }
  if (values.length > MAX_AVOID_COUNTRIES) {
    return null
  }
  return values
}

function parseIdListDraft(raw: string, max: number): number[] | null {
  const trimmed = raw.trim()
  if (trimmed === '') {
    return []
  }
  const tokens = trimmed.split(',').map((token) => token.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    return null
  }
  const values: number[] = []
  for (const token of tokens) {
    if (!/^\d+$/.test(token)) {
      return null
    }
    const parsed = Number(token)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      return null
    }
    if (!values.includes(parsed)) {
      values.push(parsed)
    }
  }
  if (values.length > max) {
    return null
  }
  return values
}

function targetFieldForKind(kind: ResilienceKind): keyof NetworkResilienceParams {
  switch (kind) {
    case 'CITY':
      return 'fail_city_id'
    case 'LANDING':
      return 'fail_landing_id'
    case 'ROUTE':
      return 'fail_route_id'
    case 'COUNTRY':
      return 'fail_country'
  }
}

function PathCard({
  path,
  index,
  fromCityId,
  toCityId,
  maxHops,
}: {
  path: NetworkPath
  index: number
  fromCityId: number
  toCityId: number
  maxHops: number
}) {
  const sources =
    path.source_keys.length > 0
      ? path.source_keys.map((source) => pathSourceLabel(source)).join(', ')
      : 'Brak danych'
  return (
    <li className="min-w-0 list-none">
      <article
        data-testid="network-graph-path-card"
        aria-label={`Ścieżka ${index + 1}`}
        className="flex min-w-0 flex-col gap-3 rounded-xl border border-border bg-card p-4 text-sm"
      >
        <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
          <h4 className="min-w-0 text-base font-semibold break-words">
            {`Ścieżka ${index + 1}`}
          </h4>
          <span className="text-xs text-muted-foreground">
            {`Liczba przeskoków: ${formatCount(path.hops)}`}
          </span>
        </div>

        <dl className="grid min-w-0 grid-cols-1 gap-2 sm:grid-cols-2">
          <div className="min-w-0">
            <dt className="text-xs text-muted-foreground">Długość całkowita</dt>
            <dd className="min-w-0 font-medium break-words">
              {formatKnownLengthKm(path.total_length_km)}
            </dd>
          </div>
          <div className="min-w-0">
            <dt className="text-xs text-muted-foreground">
              Wąskie gardło (bottleneck)
            </dt>
            <dd className="min-w-0 font-medium break-words">
              {formatCapacityGbps(path.bottleneck_capacity_gbps)}
            </dd>
          </div>
        </dl>

        <NetworkNote testId="network-graph-capacity-note">
          {path.complete_capacity
            ? PATH_COMPLETE_CAPACITY_NOTE
            : PATH_INCOMPLETE_CAPACITY_NOTE}
        </NetworkNote>

        {path.has_approximate_segment ? (
          <NetworkNote
            tone="warning"
            testId="network-graph-approximate-warning"
          >
            {PATH_APPROXIMATE_WARNING}
          </NetworkNote>
        ) : null}

        <p className="min-w-0 text-xs break-words text-muted-foreground [overflow-wrap:anywhere]">
          {`Źródła: ${sources}`}
        </p>

        <div className="min-w-0">
          <p className="text-xs font-medium text-muted-foreground">Odcinki</p>
          <ol className="mt-2 flex min-w-0 flex-col gap-2">
            {path.segments.map((segment) => (
              <li
                key={segment.segment_id}
                data-testid="network-graph-segment"
                className="flex min-w-0 flex-col gap-1 rounded-lg border border-border/70 bg-muted/20 p-3"
              >
                <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-2">
                  <p className="min-w-0 font-medium break-words">
                    {segment.route_name}
                  </p>
                  <p className="text-xs text-muted-foreground">
                    {routeTypeLabel(segment.route_type)}
                  </p>
                </div>
                <p className="min-w-0 break-words">
                  {`${pathSegmentFromLabel(segment)} → ${pathSegmentToLabel(segment)}`}
                </p>
                <p className="min-w-0 text-xs text-muted-foreground break-words">
                  {pathSegmentGeometryLabel(segment)}
                </p>
                {segment.is_approximate ? (
                  <p className="text-xs font-medium text-warning">
                    Odcinek przybliżony
                  </p>
                ) : null}
                <dl className="grid min-w-0 grid-cols-1 gap-1 text-xs sm:grid-cols-3">
                  <div className="min-w-0">
                    <dt className="text-muted-foreground">Długość</dt>
                    <dd className="break-words">
                      {formatKnownLengthKm(segment.length_km)}
                    </dd>
                  </div>
                  <div className="min-w-0">
                    <dt className="text-muted-foreground">Pojemność</dt>
                    <dd className="break-words">
                      {formatCapacityGbps(segment.capacity_gbps)}
                    </dd>
                  </div>
                  <div className="min-w-0">
                    <dt className="text-muted-foreground">
                      Pary światłowodowe
                    </dt>
                    <dd className="break-words">
                      {segment.fiber_pairs !== null
                        ? formatCount(segment.fiber_pairs)
                        : 'Brak danych'}
                    </dd>
                  </div>
                </dl>
              </li>
            ))}
          </ol>
        </div>

        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <Link
            to={pathMapHref({
              fromCityId,
              toCityId,
              maxHops,
              pathIndex: index,
            })}
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11 inline-flex min-h-8 items-center rounded-md border border-border bg-background px-3 text-xs font-medium text-foreground outline-none hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Pokaż na mapie
          </Link>
        </div>
      </article>
    </li>
  )
}

function CountCard({
  label,
  value,
  testId,
}: {
  label: string
  value: number
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-3">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {formatCount(value)}
        </p>
      </CardContent>
    </Card>
  )
}

function resilienceErrorMessage(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 404) {
      return 'Nie znaleziono celu symulacji — obiekt nie istnieje, jest nieaktywny lub ukryty przez bramkę źródeł.'
    }
    if (error.status === 400) {
      return 'Nieprawidłowe parametry symulacji uszkodzenia.'
    }
  }
  return 'Nie udało się wykonać symulacji uszkodzenia.'
}

export function GraphPanel() {
  const { value, writeSearch } = useSectionSearch(networkSearchCodec)
  const citiesQuery = useNetworkCities({
    limit: NETWORK_PAGE_SIZE,
    offset: 0,
  })
  const cities = citiesQuery.data?.items ?? []
  const citiesUnavailable =
    citiesQuery.isError ||
    (!citiesQuery.isPending && cities.length === 0)

  const [countryDraft, setCountryDraft] = useState(
    value.avoidCountries.join(', '),
  )
  const [routesDraft, setRoutesDraft] = useState(
    value.avoidRoutes.join(', '),
  )
  const [landingsDraft, setLandingsDraft] = useState(
    value.avoidLandings.join(', '),
  )
  const [filterErrors, setFilterErrors] = useState<{
    countries?: string
    routes?: string
    landings?: string
  }>({})

  const canonicalCountries = value.avoidCountries.join(',')
  const canonicalRoutes = value.avoidRoutes.join(',')
  const canonicalLandings = value.avoidLandings.join(',')

  const draftKey = `${canonicalCountries}|${canonicalRoutes}|${canonicalLandings}`
  const [syncedDraftKey, setSyncedDraftKey] = useState(draftKey)
  if (draftKey !== syncedDraftKey) {
    setSyncedDraftKey(draftKey)
    setCountryDraft(
      canonicalCountries === ''
        ? ''
        : canonicalCountries.split(',').join(', '),
    )
    setRoutesDraft(
      canonicalRoutes === '' ? '' : canonicalRoutes.split(',').join(', '),
    )
    setLandingsDraft(
      canonicalLandings === '' ? '' : canonicalLandings.split(',').join(', '),
    )
  }

  const sameCity =
    value.graphFrom !== null &&
    value.graphTo !== null &&
    value.graphFrom === value.graphTo
  const hasCityPair =
    value.graphFrom !== null && value.graphTo !== null && !sameCity

  const pathParams = useMemo<NetworkGraphPathsParams>(
    () => ({
      from_city_id: value.graphFrom ?? 0,
      to_city_id: value.graphTo ?? 0,
      max_hops: value.graphMaxHops,
      avoid_country: value.avoidCountries,
      avoid_route_id: value.avoidRoutes,
      avoid_landing_id: value.avoidLandings,
    }),
    [
      value.avoidCountries,
      value.avoidLandings,
      value.avoidRoutes,
      value.graphFrom,
      value.graphMaxHops,
      value.graphTo,
    ],
  )
  const pathsQuery = useNetworkGraphPaths(pathParams)
  const pathsData = pathsQuery.data
  const paths = pathsData?.paths ?? []

  const [failureKind, setFailureKind] = useState<ResilienceKind>('CITY')
  const [failureTarget, setFailureTarget] = useState('')
  const [failureError, setFailureError] = useState<string | null>(null)
  const [submittedFailure, setSubmittedFailure] =
    useState<NetworkResilienceParams | null>(null)
  const resilienceQuery = useNetworkResilience(submittedFailure ?? {})
  const resilienceData = resilienceQuery.data

  const affectedRouteColumns: DataTableColumn<NetworkResilienceRoute>[] = [
    {
      id: 'name',
      header: 'Nazwa trasy',
      mobile: 'title',
      cell: (row) => <span className="break-words">{row.name}</span>,
    },
    {
      id: 'routeId',
      header: 'ID',
      mobile: 'meta',
      cell: (row) => String(row.route_id),
    },
    {
      id: 'reason',
      header: 'Powód',
      mobile: 'body',
      cell: (row) => resilienceReasonLabel(row.reason),
    },
  ]

  const isolatedCityColumns: DataTableColumn<NetworkIsolatedCity>[] = [
    {
      id: 'name',
      header: 'Miasto',
      mobile: 'title',
      cell: (row) => <span className="break-words">{row.city_name}</span>,
    },
    {
      id: 'country',
      header: 'Kraj',
      mobile: 'meta',
      cell: (row) => row.country_code,
    },
    {
      id: 'cityId',
      header: 'ID',
      mobile: 'meta',
      cell: (row) => String(row.city_id),
    },
  ]

  function updateGraphSearch(patch: Partial<NetworkSearch>) {
    writeSearch({ ...value, ...patch, page: 1 })
  }

  function applyAvoidFilters(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const countries = parseCountryListDraft(countryDraft)
    const routes = parseIdListDraft(routesDraft, MAX_AVOID_ROUTES)
    const landings = parseIdListDraft(
      landingsDraft,
      MAX_AVOID_LANDINGS,
    )
    const errors: typeof filterErrors = {}
    if (countries === null) {
      errors.countries = COUNTRIES_ERROR
    }
    if (routes === null) {
      errors.routes = IDS_ERROR
    }
    if (landings === null) {
      errors.landings = IDS_ERROR
    }
    setFilterErrors(errors)
    if (countries === null || routes === null || landings === null) {
      return
    }
    updateGraphSearch({
      avoidCountries: countries,
      avoidRoutes: routes,
      avoidLandings: landings,
    })
  }

  function clearGraphFilters() {
    setCountryDraft('')
    setRoutesDraft('')
    setLandingsDraft('')
    setFilterErrors({})
    updateGraphSearch({
      graphFrom: null,
      graphTo: null,
      graphMaxHops: DEFAULT_GRAPH_MAX_HOPS,
      avoidCountries: [],
      avoidRoutes: [],
      avoidLandings: [],
    })
  }

  function chooseCity(field: 'graphFrom' | 'graphTo', next: string) {
    if (!/^\d+$/.test(next)) {
      return
    }
    const parsed = Number(next)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      return
    }
    updateGraphSearch({ [field]: parsed })
  }

  function submitResilience(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    const trimmed = failureTarget.trim()
    if (failureKind === 'COUNTRY') {
      const canonical = trimmed.toUpperCase()
      if (!/^[A-Z]{2}$/.test(canonical)) {
        setFailureError(COUNTRY_TARGET_ERROR)
        return
      }
      setFailureError(null)
      setFailureTarget(canonical)
      setSubmittedFailure({ fail_country: canonical })
      return
    }
    if (!/^\d+$/.test(trimmed)) {
      setFailureError(ID_TARGET_ERROR)
      return
    }
    const parsed = Number(trimmed)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      setFailureError(ID_TARGET_ERROR)
      return
    }
    setFailureError(null)
    const key = targetFieldForKind(failureKind)
    setSubmittedFailure({ [key]: parsed })
  }

  function renderCityControl(field: 'graphFrom' | 'graphTo') {
    const label = field === 'graphFrom' ? 'Miasto początkowe' : 'Miasto końcowe'
    const id = `network-graph-${field}`
    const current = value[field]
    return (
      <Field id={id} label={label} className="min-w-0 flex-1 basis-full sm:basis-56">
        {({ id: controlId, ...controlProps }) =>
          citiesUnavailable ? (
            <Input
              id={controlId}
              {...controlProps}
              type="number"
              min={1}
              inputMode="numeric"
              value={current !== null ? String(current) : ''}
              placeholder="ID miasta"
              autoComplete="off"
              onChange={(event) =>
                chooseCity(field, event.target.value.trim())
              }
            />
          ) : (
            <Select
              value={current !== null ? String(current) : undefined}
              disabled={citiesQuery.isPending}
              onValueChange={(next) => chooseCity(field, next)}
            >
              <SelectTrigger
                id={controlId}
                {...controlProps}
                aria-label={label}
                className="w-full min-w-0"
              >
                <SelectValue
                  placeholder={
                    citiesQuery.isPending
                      ? 'Ładowanie miast…'
                      : 'Wybierz miasto'
                  }
                />
              </SelectTrigger>
              <SelectContent>
                {cities.map((city) => (
                  <SelectItem key={city.id} value={String(city.id)}>
                    {`${city.name} (${city.country_code})`}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )
        }
      </Field>
    )
  }

  return (
    <section
      data-testid="network-graph-panel"
      aria-label="Ścieżki i odporność"
      className="flex min-w-0 flex-col gap-4"
    >
      <NetworkSectionHeading>Ścieżki i odporność</NetworkSectionHeading>
      <NetworkNote testId="network-graph-logical-notice">
        {PATH_LOGICAL_NOTICE}
      </NetworkNote>

      <section
        aria-label="Wyszukiwanie ścieżek"
        className="flex min-w-0 flex-col gap-3"
      >
        <h3 className="text-base font-semibold tracking-tight break-words">
          Wyszukiwanie ścieżek
        </h3>
        <form
          data-testid="network-graph-filters"
          onSubmit={applyAvoidFilters}
          className="flex min-w-0 flex-col gap-3"
        >
          <div className="flex min-w-0 flex-wrap gap-3">
            {renderCityControl('graphFrom')}
            {renderCityControl('graphTo')}
            <Field
              id="network-graph-max-hops"
              label="Maksymalna liczba przeskoków"
              className="min-w-0 flex-1 basis-full sm:basis-48"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={String(value.graphMaxHops)}
                  onValueChange={(next) => {
                    const parsed = Number(next)
                    if (
                      Number.isInteger(parsed) &&
                      parsed >= 1 &&
                      parsed <= 6
                    ) {
                      updateGraphSearch({ graphMaxHops: parsed })
                    }
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    aria-label="Maksymalna liczba przeskoków"
                    className="w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {GRAPH_MAX_HOPS_VALUES.map((hops) => (
                      <SelectItem key={hops} value={String(hops)}>
                        {GRAPH_HOPS_LABELS[hops]}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </Field>
          </div>

          <div className="flex min-w-0 flex-wrap gap-3">
            <Field
              id="network-graph-avoid-countries"
              label="Unikane kraje (ISO2)"
              hint={`Kody dwuliterowe oddzielone przecinkiem, maks. ${MAX_AVOID_COUNTRIES} (np. DE, FR).`}
              error={filterErrors.countries}
              className="min-w-0 flex-1 basis-full sm:basis-48"
            >
              {({ id, ...controlProps }) => (
                <Input
                  id={id}
                  {...controlProps}
                  value={countryDraft}
                  placeholder="np. DE, FR"
                  autoComplete="off"
                  onChange={(event) => setCountryDraft(event.target.value)}
                />
              )}
            </Field>
            <Field
              id="network-graph-avoid-routes"
              label="Unikane trasy (ID)"
              hint={`Identyfikatory liczbowe oddzielone przecinkiem, maks. ${MAX_AVOID_ROUTES}.`}
              error={filterErrors.routes}
              className="min-w-0 flex-1 basis-full sm:basis-48"
            >
              {({ id, ...controlProps }) => (
                <Input
                  id={id}
                  {...controlProps}
                  value={routesDraft}
                  placeholder="np. 31, 33"
                  inputMode="numeric"
                  autoComplete="off"
                  onChange={(event) => setRoutesDraft(event.target.value)}
                />
              )}
            </Field>
            <Field
              id="network-graph-avoid-landings"
              label="Unikane punkty lądowania (ID)"
              hint={`Identyfikatory liczbowe oddzielone przecinkiem, maks. ${MAX_AVOID_LANDINGS}.`}
              error={filterErrors.landings}
              className="min-w-0 flex-1 basis-full sm:basis-48"
            >
              {({ id, ...controlProps }) => (
                <Input
                  id={id}
                  {...controlProps}
                  value={landingsDraft}
                  placeholder="np. 41"
                  inputMode="numeric"
                  autoComplete="off"
                  onChange={(event) => setLandingsDraft(event.target.value)}
                />
              )}
            </Field>
          </div>

          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Button type="submit" size="sm">
              Zastosuj filtry
            </Button>
            <NetworkClearButton
              onClick={clearGraphFilters}
              label="Wyczyść filtry ścieżek"
            />
          </div>
        </form>
      </section>

      <section
        aria-label="Wyniki ścieżek"
        className="flex min-w-0 flex-col gap-3"
      >
        <h3 className="text-base font-semibold tracking-tight break-words">
          Wyniki ścieżek
        </h3>

        {sameCity ? (
          <NetworkNote
            tone="warning"
            testId="network-graph-same-city-error"
          >
            Miasto początkowe i końcowe muszą być różne.
          </NetworkNote>
        ) : null}

        {value.graphFrom === null || value.graphTo === null ? (
          <NetworkNote testId="network-graph-select-prompt">
            Wybierz miasto początkowe i końcowe, aby wyszukać ścieżki.
          </NetworkNote>
        ) : sameCity ? null : (
          <QueryState
            isPending={pathsQuery.isPending}
            isError={pathsQuery.isError}
            error={pathsQuery.error}
            onRetry={() => pathsQuery.refetch({ throwOnError: true })}
            errorFallback="Nie udało się pobrać ścieżek."
            isEmpty={
              !pathsQuery.isPending &&
              !pathsQuery.isError &&
              (pathsData?.gated === true || paths.length === 0)
            }
            loading={<LoadingState variant="cards" />}
            empty={
              pathsData?.gated === true ? (
                <NetworkNote tone="warning" testId="network-graph-gated">
                  {GRAPH_GATED_NOTE}
                </NetworkNote>
              ) : (
                <EmptyState
                  title="Brak ścieżek"
                  description="Nie znaleziono ścieżki między wybranymi miastami dla wybranego limitu przeskoków i wykluczeń."
                />
              )
            }
          >
            {hasCityPair && pathsData ? (
              <ol
                data-testid="network-graph-path-list"
                className="grid min-w-0 gap-3 lg:grid-cols-2"
              >
                {paths.map((path, index) => (
                  <PathCard
                    key={`${path.hops}-${path.segments.map((segment) => segment.segment_id).join('-')}-${index}`}
                    path={path}
                    index={index}
                    fromCityId={pathsData.from_city_id}
                    toCityId={pathsData.to_city_id}
                    maxHops={pathsData.max_hops}
                  />
                ))}
              </ol>
            ) : null}
          </QueryState>
        )}
      </section>

      <section
        aria-label="Symulacja uszkodzenia"
        className="flex min-w-0 flex-col gap-3"
      >
        <h3 className="text-base font-semibold tracking-tight break-words">
          Symulacja uszkodzenia
        </h3>
        <NetworkNote testId="network-resilience-logical-notice">
          {RESILIENCE_LOGICAL_NOTICE}
        </NetworkNote>

        <form
          onSubmit={submitResilience}
          className="flex min-w-0 flex-col gap-3"
        >
          <div className="flex min-w-0 flex-wrap gap-3">
            <Field
              id="network-resilience-kind"
              label="Rodzaj uszkodzenia"
              className="min-w-0 flex-1 basis-full sm:basis-56"
            >
              {({ id, ...controlProps }) => (
                <Select
                  value={failureKind}
                  onValueChange={(next) => {
                    const kind = next as ResilienceKind
                    setFailureKind(kind)
                    setFailureTarget('')
                    setFailureError(null)
                    setSubmittedFailure(null)
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    aria-label="Rodzaj uszkodzenia"
                    className="w-full min-w-0"
                  >
                    <SelectValue />
                  </SelectTrigger>
                  <SelectContent>
                    {RESILIENCE_KINDS.map((kind) => (
                      <SelectItem key={kind} value={kind}>
                        {RESILIENCE_KIND_LABELS[kind]}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              )}
            </Field>
            <Field
              id="network-resilience-target"
              label={RESILIENCE_TARGET_LABELS[failureKind]}
              hint={
                failureKind === 'COUNTRY'
                  ? 'Kod dwuliterowy ISO2, np. PL'
                  : 'Dodatni identyfikator liczbowy'
              }
              error={failureError ?? undefined}
              className="min-w-0 flex-1 basis-full sm:basis-56"
            >
              {({ id, ...controlProps }) => (
                <Input
                  id={id}
                  {...controlProps}
                  type="text"
                  inputMode={
                    failureKind === 'COUNTRY' ? 'text' : 'numeric'
                  }
                  value={failureTarget}
                  placeholder={
                    failureKind === 'COUNTRY' ? 'np. PL' : 'np. 1'
                  }
                  autoComplete="off"
                  onChange={(event) => setFailureTarget(event.target.value)}
                />
              )}
            </Field>
          </div>
          <div className="flex min-w-0 flex-wrap items-center gap-2">
            <Button type="submit" size="sm">
              Symuluj uszkodzenie
            </Button>
          </div>
        </form>

        {submittedFailure === null ? (
          <NetworkNote testId="network-resilience-prompt">
            Wybierz rodzaj uszkodzenia i podaj cel, aby uruchomić symulację
            logiczną.
          </NetworkNote>
        ) : (
          resilienceQuery.isPending ? (
            <div data-slot="query-state" data-state="loading">
              <LoadingState variant="cards" />
            </div>
          ) : resilienceQuery.isError ? (
            <div data-slot="query-state" data-state="error">
              <ErrorState
                message={resilienceErrorMessage(resilienceQuery.error)}
                onRetry={() =>
                  resilienceQuery.refetch({ throwOnError: true })
                }
              />
            </div>
          ) : resilienceData ? (
            <div
              data-testid="network-resilience-result"
              className="flex min-w-0 flex-col gap-3"
            >
                {resilienceData.gated ? (
                  <NetworkNote
                    tone="warning"
                    testId="network-resilience-gated"
                  >
                    {RESILIENCE_GATED_NOTE}
                  </NetworkNote>
                ) : null}
                <p
                  data-testid="network-resilience-removed"
                  className="min-w-0 rounded-lg border border-border bg-muted/30 px-3 py-2 text-sm break-words [overflow-wrap:anywhere]"
                >
                  {`Usunięty cel: ${resilienceKindLabel(resilienceData.removed.kind)} — ${resilienceData.removed.name} (ID: ${resilienceData.removed.id_code})`}
                </p>

                <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-4">
                  <CountCard
                    label="Trasy przed uszkodzeniem"
                    value={resilienceData.before.routes}
                    testId="network-resilience-before-routes"
                  />
                  <CountCard
                    label="Punkty lądowania przed uszkodzeniem"
                    value={resilienceData.before.landings}
                    testId="network-resilience-before-landings"
                  />
                  <CountCard
                    label="Połączone pary miast przed uszkodzeniem"
                    value={resilienceData.before.connected_pairs}
                    testId="network-resilience-before-connected-pairs"
                  />
                  <CountCard
                    label="Trasy po uszkodzeniu (niezmienione)"
                    value={resilienceData.after.routes}
                    testId="network-resilience-after-routes"
                  />
                  <CountCard
                    label="Punkty lądowania po uszkodzeniu (niezmienione)"
                    value={resilienceData.after.landings}
                    testId="network-resilience-after-landings"
                  />
                  <CountCard
                    label="Trasy dotknięte uszkodzeniem"
                    value={resilienceData.after.affected_routes}
                    testId="network-resilience-after-affected-routes"
                  />
                  <CountCard
                    label="Punkty lądowania dotknięte uszkodzeniem"
                    value={resilienceData.after.affected_landings}
                    testId="network-resilience-after-affected-landings"
                  />
                </div>

                <div className="flex min-w-0 flex-col gap-2">
                  <h4 className="text-sm font-semibold break-words">
                    Trasy dotknięte uszkodzeniem
                  </h4>
                  <DataTable
                    rows={resilienceData.affected_routes}
                    columns={affectedRouteColumns}
                    rowKey={(row) => row.route_id}
                    rowTestId={() => 'network-resilience-affected-route-row'}
                    ariaLabel="Trasy dotknięte symulowanym uszkodzeniem"
                    empty={
                      <p className="text-sm text-muted-foreground">
                        Brak tras dotkniętych uszkodzeniem.
                      </p>
                    }
                  />
                </div>

                <div className="flex min-w-0 flex-col gap-2">
                  <h4 className="text-sm font-semibold break-words">
                    Nowo odizolowane miasta
                  </h4>
                  <DataTable
                    rows={resilienceData.isolated_cities}
                    columns={isolatedCityColumns}
                    rowKey={(row) => row.city_id}
                    rowTestId={() => 'network-resilience-isolated-city-row'}
                    ariaLabel="Miasta nowo odizolowane przez symulowane uszkodzenie"
                    empty={
                      <p className="text-sm text-muted-foreground">
                        Brak nowo odizolowanych miast.
                      </p>
                    }
                  />
                </div>
              </div>
          ) : null
        )}
      </section>

      <NetworkNote testId="network-graph-attribution">
        <span className="block">{PATH_ATTRIBUTION}</span>
        <span className="block">{NETWORK_ROUTING_NONCOMMERCIAL_NOTE}</span>
      </NetworkNote>
    </section>
  )
}
