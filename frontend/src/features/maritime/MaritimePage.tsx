import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import type {
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
} from '@/types/api'
import {
  FilterSelect,
  Pagination,
  SearchField,
} from '@/features/broadcast/BroadcastListParts'
import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
} from '@/features/open-data/useOpenData'

import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_WARNING,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HABITATS_MODELLED,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_INFRASTRUCTURE_TYPES,
  MARITIME_PENDING_NOTE,
  MARITIME_SAFETY_TYPES,
  MARITIME_SECTIONS,
  MARITIME_SIPAM_ATTRIBUTION,
  formatMaritimeNumber,
  maritimeDimensionsSummary,
  maritimeFeatureTypeLabel,
  type MaritimeSection,
} from './maritime'
import {
  useMaritimeBathymetry,
  useMaritimeFeatureGroups,
  useMaritimeHabitats,
  useMaritimeHumanActivities,
  useMaritimePorts,
  useMaritimeZones,
  type MaritimeFeatureQueryType,
} from './useMaritime'

const ALL = 'ALL'

function metricCell(value: unknown, unit: string): string {
  const formatted = formatMaritimeNumber(value)

  return formatted === EMPTY_VALUE ? EMPTY_VALUE : `${formatted} ${unit}`
}

function SectionSwitch({
  section,
  onChange,
}: {
  section: MaritimeSection
  onChange: (section: MaritimeSection) => void
}) {
  return (
    <div
      role="group"
      aria-label="Rodzaj danych morskich"
      className="grid w-fit grid-cols-5 gap-1 rounded-lg bg-muted p-1 max-lg:grid-cols-2"
    >
      {MARITIME_SECTIONS.map(({ key, label }) => (
        <button
          key={key}
          type="button"
          aria-pressed={section === key}
          onClick={() => onChange(key)}
          className={`rounded-md px-3 py-1 text-sm transition-colors max-lg:min-h-11 ${
            section === key
              ? 'bg-background font-medium text-foreground shadow-sm'
              : 'text-muted-foreground hover:text-foreground'
          }`}
        >
          {label}
        </button>
      ))}
    </div>
  )
}

function SectionAttribution({ section }: { section: MaritimeSection }) {
  const lines =
    section === 'seabed'
      ? [MARITIME_BATHYMETRY_ATTRIBUTION, MARITIME_HABITATS_ATTRIBUTION]
      : section === 'human-activity'
        ? [MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION]
        : [MARITIME_SIPAM_ATTRIBUTION]

  return (
    <div
      data-testid="maritime-attribution"
      className="flex flex-col gap-0.5 text-xs text-muted-foreground"
    >
      {lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  )
}

function PanelFeedback({
  label,
  isPending,
  isError,
  isFetching,
  hasRows,
  hasActiveFilters,
  onRetry,
}: {
  label: string
  isPending: boolean
  isError: boolean
  isFetching: boolean
  hasRows: boolean
  hasActiveFilters: boolean
  onRetry: () => void
}) {
  if (isError) {
    return (
      <div
        role="alert"
        className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
      >
        <p>
          {hasRows
            ? `Nie udało się odświeżyć ${label}. Pokazuję ostatnie znane dane.`
            : `Nie udało się pobrać ${label}.`}
        </p>
        <button
          type="button"
          className="mt-2 min-h-8 underline underline-offset-4"
          onClick={onRetry}
        >
          Spróbuj ponownie
        </button>
      </div>
    )
  }

  if (isPending) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {`Ładowanie ${label}…`}
      </p>
    )
  }

  if (!isFetching && !hasRows) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {hasActiveFilters
          ? 'Brak wyników spełniających wybrane filtry.'
          : 'Brak danych — worker nie uruchomił się jeszcze.'}
      </p>
    )
  }

  return null
}

function ZonesTable({ zones }: { zones: MaritimeFeature[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-zones-table">
        <TableHeader>
          <TableRow>
            <TableHead>Strefa</TableHead>
            <TableHead>Typ</TableHead>
            <TableHead>Status</TableHead>
            <TableHead className="text-right">Powierzchnia</TableHead>
            <TableHead>Źródło</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {zones.map((zone) => (
            <TableRow key={zone.id} data-testid="maritime-zone-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">
                    {zone.name ?? zone.name_short ?? EMPTY_VALUE}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {zone.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{maritimeFeatureTypeLabel(zone.feature_type)}</TableCell>
              <TableCell>{zone.status ?? EMPTY_VALUE}</TableCell>
              <TableCell className="text-right">
                {metricCell(zone.properties.area_official, 'km²')}
              </TableCell>
              <TableCell>{zone.source}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function PortsTable({ ports }: { ports: MaritimeFeature[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-ports-table">
        <TableHeader>
          <TableRow>
            <TableHead>Nazwa</TableHead>
            <TableHead>Typ</TableHead>
            <TableHead>Kod</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Źródło</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {ports.map((port) => (
            <TableRow key={port.id} data-testid="maritime-port-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">
                    {port.name ?? port.name_short ?? EMPTY_VALUE}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {port.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{maritimeFeatureTypeLabel(port.feature_type)}</TableCell>
              <TableCell>
                {String(port.properties.port_type_code ?? EMPTY_VALUE)}
              </TableCell>
              <TableCell>{port.status ?? EMPTY_VALUE}</TableCell>
              <TableCell>{port.source}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function ZonesPortsPanel() {
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const zonesQuery = useMaritimeZones({ limit: OPEN_DATA_PAGE_SIZE })
  const portsQuery = useMaritimePorts({
    q: query || undefined,
    limit: OPEN_DATA_PAGE_SIZE,
    offset,
  })
  const zones = zonesQuery.data?.items ?? []
  const ports = portsQuery.data?.items ?? []
  const hasPortFilters = search.trim() !== ''

  return (
    <div className="flex flex-col gap-4" data-testid="maritime-zones-ports">
      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Strefy morskie</h3>
        <PanelFeedback
          label="stref morskich"
          isPending={zonesQuery.isPending}
          isError={zonesQuery.isError}
          isFetching={zonesQuery.isFetching}
          hasRows={zones.length > 0}
          hasActiveFilters={false}
          onRetry={() => void zonesQuery.refetch()}
        />
        {zones.length > 0 ? <ZonesTable zones={zones} /> : null}
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Porty, redy i mariny</h3>
        <div className="flex flex-wrap items-end gap-3">
          <SearchField
            ariaLabel="Szukaj portu"
            placeholder="nazwa portu"
            value={search}
            onChange={(value) => {
              setOffset(0)
              setSearch(value)
            }}
          />
          {hasPortFilters ? (
            <Button
              type="button"
              variant="ghost"
              size="sm"
              onClick={() => {
                setSearch('')
                setOffset(0)
              }}
            >
              Wyczyść filtry
            </Button>
          ) : null}
        </div>
        <PanelFeedback
          label="portów"
          isPending={portsQuery.isPending}
          isError={portsQuery.isError}
          isFetching={portsQuery.isFetching}
          hasRows={ports.length > 0}
          hasActiveFilters={hasPortFilters}
          onRetry={() => void portsQuery.refetch()}
        />
        {ports.length > 0 ? <PortsTable ports={ports} /> : null}
        <Pagination
          total={portsQuery.data?.total ?? 0}
          offset={offset}
          isFetching={portsQuery.isFetching}
          onOffsetChange={setOffset}
        />
      </section>
    </div>
  )
}

const FEATURE_QUERY_VALUES: Record<string, string> = {
  WRECK: 'wreck',
  RESTRICTED_ZONE: 'restricted_zone',
  TRAFFIC_ROUTE: 'traffic_route',
  SAFETY_ZONE: 'safety_zone',
  CABLE_PIPELINE: 'cable_pipeline',
  WIND_FARM: 'wind_farm',
}

const FEATURE_QUERY_TYPES: MaritimeFeatureQueryType[] = Object.entries(
  FEATURE_QUERY_VALUES,
).map(([stored, query]) => ({ stored, query }))

function featureQueryTypes(
  allowedTypes: readonly string[],
): MaritimeFeatureQueryType[] {
  return FEATURE_QUERY_TYPES.filter((type) =>
    allowedTypes.includes(type.stored),
  )
}

function FeaturesTable({ features }: { features: MaritimeFeature[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-features-table">
        <TableHeader>
          <TableRow>
            <TableHead>Nazwa</TableHead>
            <TableHead>Typ</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Wymiary</TableHead>
            <TableHead>Źródło</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {features.map((feature) => (
            <TableRow key={feature.id} data-testid="maritime-feature-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">
                    {feature.name ?? feature.name_short ?? EMPTY_VALUE}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {feature.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                {maritimeFeatureTypeLabel(feature.feature_type)}
              </TableCell>
              <TableCell>{feature.status ?? EMPTY_VALUE}</TableCell>
              <TableCell className="whitespace-normal">
                {maritimeDimensionsSummary(feature.properties)}
              </TableCell>
              <TableCell>{feature.source}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function FeaturePanel({
  allowedTypes,
  typeAriaLabel,
  label,
  testId,
}: {
  allowedTypes: readonly string[]
  typeAriaLabel: string
  label: string
  testId: string
}) {
  const [type, setType] = useState(ALL)
  const [search, setSearch] = useState('')
  const [page, setPage] = useState(0)
  const query = useDebouncedValue(search).trim()
  const groups = useMaritimeFeatureGroups(featureQueryTypes(allowedTypes), {
    selectedType: type === ALL ? undefined : type,
    q: query || undefined,
    page,
  })

  // Deduplicate by id in case a page boundary overlaps while offset paging is
  // running; the server total is taken only from each type's first page.
  const items = Array.from(
    new Map(
      groups
        .flatMap((group) => group.pages.flatMap((result) => result.data?.items ?? []))
        .map((item) => [item.id, item]),
    ).values(),
  )
  const total = groups.reduce(
    (sum, group) => sum + (group.pages[0]?.data?.total ?? 0),
    0,
  )
  const isPending =
    groups.length > 0 &&
    groups.every((group) => group.pages.every((result) => result.isPending))
  const isError = groups.some((group) =>
    group.pages.some((result) => result.isError),
  )
  const isFetching = groups.some((group) =>
    group.pages.some((result) => result.isFetching),
  )
  const hasActiveFilters = type !== ALL || search.trim() !== ''
  const hasMore = items.length < total

  function clearFilters() {
    setType(ALL)
    setSearch('')
    setPage(0)
  }

  function refetch() {
    void Promise.all(
      groups.flatMap((group) =>
        group.pages.map((result) => result.refetch()),
      ),
    )
  }

  return (
    <div className="flex flex-col gap-4" data-testid={testId}>
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel={`Szukaj: ${label}`}
          placeholder="nazwa obiektu"
          value={search}
          onChange={(value) => {
            setPage(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Typ"
          ariaLabel={typeAriaLabel}
          value={type}
          onChange={(value) => {
            setPage(0)
            setType(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie typy</SelectItem>
          {allowedTypes.map((featureType) => (
            <SelectItem key={featureType} value={featureType}>
              {maritimeFeatureTypeLabel(featureType)}
            </SelectItem>
          ))}
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label={label}
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={items.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={refetch}
      />

      {items.length > 0 ? <FeaturesTable features={items} /> : null}

      <div className="flex flex-wrap items-center gap-3 text-xs text-muted-foreground">
        <span>{`Wyświetlono ${formatCount(items.length)} z ${formatCount(total)}`}</span>
        {hasMore ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={isFetching}
            onClick={() => setPage((current) => current + 1)}
          >
            {isFetching ? 'Ładowanie…' : 'Pokaż więcej'}
          </Button>
        ) : null}
      </div>
    </div>
  )
}

function SafetyPanel() {
  return (
    <FeaturePanel
      allowedTypes={MARITIME_SAFETY_TYPES}
      typeAriaLabel="Filtr typu danych morskich"
      label="obiektów bezpieczeństwa"
      testId="maritime-safety"
    />
  )
}

function InfrastructurePanel() {
  return (
    <FeaturePanel
      allowedTypes={MARITIME_INFRASTRUCTURE_TYPES}
      typeAriaLabel="Filtr typu danych morskich"
      label="obiektów infrastruktury"
      testId="maritime-infrastructure"
    />
  )
}

function BathymetryTable({ contours }: { contours: MaritimeContour[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-bathymetry-table">
        <TableHeader>
          <TableRow>
            <TableHead>Kontur</TableHead>
            <TableHead className="text-right">Wysokość</TableHead>
            <TableHead>Źródło</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {contours.map((contour) => (
            <TableRow key={contour.id} data-testid="maritime-bathymetry-row">
              <TableCell>
                <code className="font-mono text-sm">{contour.external_id}</code>
              </TableCell>
              <TableCell className="text-right">
                {`${formatMaritimeNumber(contour.elevation_m, 0)} m`}
              </TableCell>
              <TableCell>{contour.source}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function HabitatsTable({ habitats }: { habitats: MaritimeHabitat[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-habitats-table">
        <TableHeader>
          <TableRow>
            <TableHead>Kod EUNIS</TableHead>
            <TableHead>Poziom 2</TableHead>
            <TableHead>Substrat</TableHead>
            <TableHead>Biozona</TableHead>
            <TableHead>Pewność</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {habitats.map((habitat) => (
            <TableRow key={habitat.id} data-testid="maritime-habitat-row">
              <TableCell>
                <Badge variant="outline">
                  {habitat.eunis2019_code ?? EMPTY_VALUE}
                </Badge>
              </TableCell>
              <TableCell className="max-w-80 whitespace-normal">
                {habitat.eunis_level2 ?? EMPTY_VALUE}
              </TableCell>
              <TableCell>{habitat.substrate ?? EMPTY_VALUE}</TableCell>
              <TableCell>{habitat.biozone ?? EMPTY_VALUE}</TableCell>
              <TableCell>{habitat.confidence}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function SeabedPanel() {
  const [minElevation, setMinElevation] = useState('')
  const [maxElevation, setMaxElevation] = useState('')
  const [eunis, setEunis] = useState('')
  const [substrate, setSubstrate] = useState('')
  const [bathymetryOffset, setBathymetryOffset] = useState(0)
  const [habitatOffset, setHabitatOffset] = useState(0)
  const query = useDebouncedValue(eunis).trim()
  const substrateQuery = useDebouncedValue(substrate).trim()

  const minValue =
    minElevation.trim() === '' ? undefined : Number(minElevation)
  const maxValue =
    maxElevation.trim() === '' ? undefined : Number(maxElevation)

  const bathymetryParams = useMemo(
    () => ({
      min_elevation_m:
        minValue !== undefined && Number.isFinite(minValue)
          ? Math.trunc(minValue)
          : undefined,
      max_elevation_m:
        maxValue !== undefined && Number.isFinite(maxValue)
          ? Math.trunc(maxValue)
          : undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: bathymetryOffset,
    }),
    [bathymetryOffset, maxValue, minValue],
  )
  const habitatParams = useMemo(
    () => ({
      eunis2019: query || undefined,
      substrate: substrateQuery || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: habitatOffset,
    }),
    [habitatOffset, query, substrateQuery],
  )

  const bathymetryQuery = useMaritimeBathymetry(bathymetryParams)
  const habitatsQuery = useMaritimeHabitats(habitatParams)
  const contours = bathymetryQuery.data?.items ?? []
  const habitats = habitatsQuery.data?.items ?? []

  return (
    <div className="flex flex-col gap-4" data-testid="maritime-seabed">
      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Batymetria</h3>
        <p
          data-testid="maritime-bathymetry-warning"
          className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
        >
          {`${MARITIME_BATHYMETRY_WARNING} ${
            bathymetryQuery.data?.notice ??
            'Dane EMODnet DTM 2024 nie są przeznaczone do nawigacji.'
          }`}
        </p>
        <div className="flex flex-wrap items-end gap-3">
          <div className="flex flex-col gap-1">
            <span className="text-xs text-muted-foreground">
              Minimalna wysokość
            </span>
            <Input
              type="number"
              aria-label="Minimalna wysokość konturu"
              placeholder="np. -100"
              value={minElevation}
              onChange={(event) => {
                setBathymetryOffset(0)
                setMinElevation(event.target.value)
              }}
              className="w-40"
            />
          </div>
          <div className="flex flex-col gap-1">
            <span className="text-xs text-muted-foreground">
              Maksymalna wysokość
            </span>
            <Input
              type="number"
              aria-label="Maksymalna wysokość konturu"
              placeholder="np. 0"
              value={maxElevation}
              onChange={(event) => {
                setBathymetryOffset(0)
                setMaxElevation(event.target.value)
              }}
              className="w-40"
            />
          </div>
        </div>

        <PanelFeedback
          label="konturów batymetrycznych"
          isPending={bathymetryQuery.isPending}
          isError={bathymetryQuery.isError}
          isFetching={bathymetryQuery.isFetching}
          hasRows={contours.length > 0}
          hasActiveFilters={
            minElevation.trim() !== '' || maxElevation.trim() !== ''
          }
          onRetry={() => void bathymetryQuery.refetch()}
        />
        {contours.length > 0 ? (
          <BathymetryTable contours={contours} />
        ) : null}
        <p
          data-testid="maritime-bathymetry-attribution"
          className="text-xs text-muted-foreground"
        >
          {MARITIME_BATHYMETRY_ATTRIBUTION}
        </p>
        <Pagination
          total={bathymetryQuery.data?.total ?? 0}
          offset={bathymetryOffset}
          isFetching={bathymetryQuery.isFetching}
          onOffsetChange={setBathymetryOffset}
        />
      </section>

      <section className="flex flex-col gap-2">
        <h3 className="text-sm font-semibold">Siedliska denne</h3>
        <p
          data-testid="maritime-habitats-modelled"
          className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
        >
          {MARITIME_HABITATS_MODELLED}
        </p>
        <div className="flex flex-wrap items-end gap-3">
          <SearchField
            ariaLabel="Filtr kodu EUNIS"
            placeholder="np. MB33"
            value={eunis}
            onChange={(value) => {
              setHabitatOffset(0)
              setEunis(value)
            }}
          />
          <SearchField
            ariaLabel="Filtr substratu"
            placeholder="np. Coarse substrate"
            value={substrate}
            onChange={(value) => {
              setHabitatOffset(0)
              setSubstrate(value)
            }}
          />
        </div>

        <PanelFeedback
          label="siedlisk dennych"
          isPending={habitatsQuery.isPending}
          isError={habitatsQuery.isError}
          isFetching={habitatsQuery.isFetching}
          hasRows={habitats.length > 0}
          hasActiveFilters={
            eunis.trim() !== '' || substrate.trim() !== ''
          }
          onRetry={() => void habitatsQuery.refetch()}
        />
        {habitats.length > 0 ? <HabitatsTable habitats={habitats} /> : null}
        <p
          data-testid="maritime-habitats-attribution"
          className="text-xs text-muted-foreground"
        >
          {MARITIME_HABITATS_ATTRIBUTION}
        </p>
        <Pagination
          total={habitatsQuery.data?.total ?? 0}
          offset={habitatOffset}
          isFetching={habitatsQuery.isFetching}
          onOffsetChange={setHabitatOffset}
        />
      </section>
    </div>
  )
}

const HUMAN_ACTIVITY_FILTERS = [
  { value: 'wind_farm', label: 'Farma wiatrowa' },
  { value: 'pipeline', label: 'Rurociąg' },
  { value: 'port', label: 'Port' },
] as const

function HumanActivitiesTable({
  activities,
}: {
  activities: MaritimeFeature[]
}) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="maritime-human-activities-table">
        <TableHeader>
          <TableRow>
            <TableHead>Nazwa</TableHead>
            <TableHead>Typ</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Wymiary</TableHead>
            <TableHead>Źródło</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {activities.map((activity) => (
            <TableRow key={activity.id} data-testid="maritime-activity-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">
                    {activity.name ?? activity.name_short ?? EMPTY_VALUE}
                  </span>
                  <span className="text-xs text-muted-foreground">
                    {activity.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                {maritimeFeatureTypeLabel(activity.feature_type)}
              </TableCell>
              <TableCell>{activity.status ?? EMPTY_VALUE}</TableCell>
              <TableCell className="whitespace-normal">
                {maritimeDimensionsSummary(activity.properties)}
              </TableCell>
              <TableCell>{activity.source}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function HumanActivityPanel() {
  const [type, setType] = useState(ALL)
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const params = useMemo(
    () => ({
      type: type === ALL ? undefined : type,
      status: status === ALL ? undefined : status,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [offset, query, status, type],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useMaritimeHumanActivities(params)
  const activities = data?.items ?? []
  const hasActiveFilters =
    type !== ALL || status !== ALL || search.trim() !== ''

  function clearFilters() {
    setType(ALL)
    setStatus(ALL)
    setSearch('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="maritime-human-activity">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj aktywności człowieka"
          placeholder="nazwa farmy, rurociągu lub portu"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Typ"
          ariaLabel="Filtr typu aktywności człowieka"
          value={type}
          onChange={(value) => {
            setOffset(0)
            setType(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie typy</SelectItem>
          {HUMAN_ACTIVITY_FILTERS.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </FilterSelect>
        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu aktywności człowieka"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          <SelectItem value="Operational">Eksploatowana</SelectItem>
          <SelectItem value="Construction">W budowie</SelectItem>
          <SelectItem value="Planned">Planowana</SelectItem>
          <SelectItem value="Approved">Zatwierdzona</SelectItem>
          <SelectItem value="Active">Aktywna</SelectItem>
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label="aktywności człowieka"
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={activities.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={() => void refetch()}
      />

      {activities.length > 0 ? (
        <HumanActivitiesTable activities={activities} />
      ) : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

/**
 * Phase C12a “Morze” tab. Every section is current-only and read-only. SIPAM,
 * EMODnet Bathymetry, Seabed Habitats and Human Activities keep separate
 * tables and provenance strings; EFIS and GFW appear only as pending notes.
 */
export function MaritimePage() {
  const [section, setSection] = useState<MaritimeSection>('zones-ports')

  return (
    <div data-testid="open-data-maritime" className="flex flex-col gap-4">
      <SectionSwitch section={section} onChange={setSection} />
      <SectionAttribution section={section} />

      <p
        data-testid="maritime-pending-sources"
        className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
      >
        {MARITIME_PENDING_NOTE}
      </p>

      {section === 'zones-ports' ? (
        <ZonesPortsPanel />
      ) : section === 'safety' ? (
        <SafetyPanel />
      ) : section === 'infrastructure' ? (
        <InfrastructurePanel />
      ) : section === 'seabed' ? (
        <SeabedPanel />
      ) : (
        <HumanActivityPanel />
      )}
    </div>
  )
}
