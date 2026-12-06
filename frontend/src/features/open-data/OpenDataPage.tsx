import { Search } from 'lucide-react'
import { useMemo, useState, type ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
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
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs'
import { EMPTY_VALUE, formatCount, formatDate } from '@/lib/format'
import { AirQualityList } from '@/features/environment/AirQualityList'
import { AmateurPage } from '@/features/amateur/AmateurPage'
import { AtlasPage } from '@/features/atlas/AtlasPage'
import { CellsPage } from '@/features/cells/CellsPage'
import { ExternalSourcesPage } from '@/features/external/ExternalSourcesPage'
import { DabList } from '@/features/broadcast/DabList'
import { DvbList } from '@/features/broadcast/DvbList'
import { MaritimePage } from '@/features/maritime/MaritimePage'
import type {
  Equipment,
  EquipmentStation,
  ExternalOperator,
  NumberingPlan,
  SatelliteSummary,
} from '@/types/api'

import { LorawanList } from './LorawanList'

import {
  EQUIPMENT_LICENSE,
  EQUIPMENT_SOURCE_LABEL,
  EQUIPMENT_STATUSES,
  equipmentStatusLabel,
  equipmentStatusVariant,
  formatJsonSummary,
  formatNumber,
  NUMBERING_CATEGORIES,
  NUMBERING_SOURCE_LABEL,
  OPEN_DATA_ATTRIBUTION,
  OPEN_DATA_LICENSE,
  OPEN_DATA_PAGE_SIZE,
  OPERATORS_SOURCE_LABEL,
  OPERATOR_STATUSES,
  operatorStatusLabel,
  operatorStatusVariant,
  SATELLITE_ATTRIBUTION,
  SATELLITE_CATEGORIES,
  SATELLITE_LICENSE,
  SATELLITE_SOURCE_LABEL,
  SATELLITE_STATUSES,
  satelliteStatusLabel,
  satelliteStatusVariant,
  useDebouncedValue,
  useEquipment,
  useEquipmentDetail,
  useExternalOperators,
  useNumberingPlans,
  useSatellites,
  type EquipmentParams,
  type ExternalOperatorsParams,
  type NumberingPlansParams,
  type SatellitesParams,
} from './useOpenData'

const ALL = 'ALL'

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
        <SelectTrigger aria-label={ariaLabel} className="w-52">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>{children}</SelectContent>
      </Select>
    </div>
  )
}

function SearchField({
  label,
  ariaLabel,
  placeholder,
  value,
  onChange,
}: {
  label: string
  ariaLabel: string
  placeholder: string
  value: string
  onChange: (value: string) => void
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">{label}</span>
      <div className="relative">
        <Search
          aria-hidden="true"
          className="pointer-events-none absolute top-1/2 left-2 size-4 -translate-y-1/2 text-muted-foreground"
        />
        <Input
          type="search"
          aria-label={ariaLabel}
          placeholder={placeholder}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className="w-64 pl-8"
        />
      </div>
    </div>
  )
}

function Provenance({
  source,
  license,
  attribution,
}: {
  source: string
  license: string
  attribution: string
}) {
  return (
    <p className="text-xs text-muted-foreground" data-testid="open-data-provenance">
      Źródło: {source} · Licencja: {license} · Atrybucja: {attribution}
    </p>
  )
}

function EmptyState({ hasActiveFilters }: { hasActiveFilters: boolean }) {
  return (
    <p role="status" className="text-sm text-muted-foreground">
      {hasActiveFilters
        ? 'Brak wyników spełniających wybrane filtry.'
        : 'Brak danych — worker nie uruchomił się jeszcze.'}
    </p>
  )
}

function QueryError({
  label,
  hasData,
  onRetry,
}: {
  label: string
  hasData: boolean
  onRetry: () => void
}) {
  return (
    <div
      role="alert"
      className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
    >
      <p>
        {hasData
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

function Pagination({
  total,
  offset,
  isFetching,
  onOffsetChange,
}: {
  total: number
  offset: number
  isFetching: boolean
  onOffsetChange: (offset: number) => void
}) {
  const pageCount = Math.max(1, Math.ceil(total / OPEN_DATA_PAGE_SIZE))
  const page = Math.floor(offset / OPEN_DATA_PAGE_SIZE) + 1
  const canGoPrevious = offset > 0
  const canGoNext = offset + OPEN_DATA_PAGE_SIZE < total

  return (
    <div className="flex flex-wrap items-center justify-between gap-3">
      <span className="text-xs text-muted-foreground">
        {isFetching ? 'Ładowanie…' : `Łącznie: ${formatCount(total)}`}
      </span>
      <div className="flex items-center gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canGoPrevious || isFetching}
          onClick={() =>
            onOffsetChange(Math.max(0, offset - OPEN_DATA_PAGE_SIZE))
          }
        >
          Poprzednia strona
        </Button>
        <span className="text-xs text-muted-foreground">
          Strona {page} z {pageCount}
        </span>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={!canGoNext || isFetching}
          onClick={() => onOffsetChange(offset + OPEN_DATA_PAGE_SIZE)}
        >
          Następna strona
        </Button>
      </div>
    </div>
  )
}

function OperatorsTable({ operators }: { operators: ExternalOperator[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="operators-table">
        <TableHeader>
          <TableRow>
            <TableHead>Nazwa</TableHead>
            <TableHead>NIP</TableHead>
            <TableHead>Forma prawna</TableHead>
            <TableHead>Region</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Usługi</TableHead>
            <TableHead>Sieci</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {operators.map((operator) => (
            <TableRow key={operator.id} data-testid="operator-row">
              <TableCell>
                <div className="flex max-w-72 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{operator.name}</span>
                  <span className="text-xs text-muted-foreground">
                    {operator.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{operator.nip ?? EMPTY_VALUE}</TableCell>
              <TableCell>{operator.legal_form ?? EMPTY_VALUE}</TableCell>
              <TableCell>{operator.region ?? EMPTY_VALUE}</TableCell>
              <TableCell>
                {operator.status ? (
                  <Badge variant={operatorStatusVariant(operator.status)}>
                    {operatorStatusLabel(operator.status)}
                  </Badge>
                ) : (
                  EMPTY_VALUE
                )}
              </TableCell>
              <TableCell className="max-w-64 whitespace-normal">
                {formatJsonSummary(operator.services)}
              </TableCell>
              <TableCell className="max-w-64 whitespace-normal">
                {formatJsonSummary(operator.networks)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function OperatorsTab() {
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()

  const params = useMemo<ExternalOperatorsParams>(
    () => ({
      status: status === ALL ? undefined : status,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [offset, query, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useExternalOperators(params)
  const operators = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters = status !== ALL || search.trim() !== ''

  function clearFilters() {
    setStatus(ALL)
    setSearch('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-operators">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj operatora"
          placeholder="nazwa lub NIP"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu operatora"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {OPERATOR_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {operatorStatusLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <Provenance
        source={OPERATORS_SOURCE_LABEL}
        license={operators[0]?.license ?? OPEN_DATA_LICENSE}
        attribution={operators[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      {isError ? (
        <QueryError
          label="rejestru operatorów"
          hasData={operators.length > 0}
          onRetry={() => void refetch()}
        />
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie operatorów…
        </p>
      ) : null}

      {!isPending && !isError && operators.length === 0 ? (
        <EmptyState hasActiveFilters={hasActiveFilters} />
      ) : null}

      {operators.length > 0 ? (
        <OperatorsTable operators={operators} />
      ) : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

function EquipmentTable({
  equipment,
  onOpenDetails,
}: {
  equipment: Equipment[]
  onOpenDetails: (equipment: Equipment) => void
}) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="equipment-table">
        <TableHeader>
          <TableRow>
            <TableHead>Podmiot</TableHead>
            <TableHead>Forma prawna</TableHead>
            <TableHead>Status</TableHead>
            <TableHead className="text-right">Liczba stacji</TableHead>
            <TableHead>Data wpisu</TableHead>
            <TableHead className="text-right">Akcje</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {equipment.map((entry) => (
            <TableRow key={entry.id} data-testid="equipment-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{entry.entity_name}</span>
                  <span className="text-xs text-muted-foreground">
                    {entry.entity_address ?? entry.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{entry.legal_form ?? EMPTY_VALUE}</TableCell>
              <TableCell>
                {entry.status ? (
                  <Badge variant={equipmentStatusVariant(entry.status)}>
                    {equipmentStatusLabel(entry.status)}
                  </Badge>
                ) : (
                  EMPTY_VALUE
                )}
              </TableCell>
              <TableCell className="text-right">
                {formatCount(entry.station_count)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDate(entry.entry_date)}
              </TableCell>
              <TableCell className="text-right">
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  aria-label={`Szczegóły urządzenia ${entry.entity_name}`}
                  onClick={() => onOpenDetails(entry)}
                >
                  Szczegóły
                </Button>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function StationTable({ stations }: { stations: EquipmentStation[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="equipment-stations-table">
        <TableHeader>
          <TableRow>
            <TableHead>ID stacji</TableHead>
            <TableHead>Nazwa</TableHead>
            <TableHead>Miasto</TableHead>
            <TableHead>System</TableHead>
            <TableHead className="text-right">ERP</TableHead>
            <TableHead className="text-right">Szerokość</TableHead>
            <TableHead className="text-right">Długość</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {stations.map((station) => (
            <TableRow key={station.id} data-testid="equipment-station-row">
              <TableCell>{station.station_id ?? EMPTY_VALUE}</TableCell>
              <TableCell className="whitespace-normal">
                {station.station_name ?? EMPTY_VALUE}
              </TableCell>
              <TableCell>{station.city ?? EMPTY_VALUE}</TableCell>
              <TableCell>{station.system_type ?? EMPTY_VALUE}</TableCell>
              <TableCell className="text-right">
                {formatNumber(station.erp)}
              </TableCell>
              <TableCell className="text-right">
                {formatNumber(station.latitude)}
              </TableCell>
              <TableCell className="text-right">
                {formatNumber(station.longitude)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function EquipmentDetailDrawer({
  equipment,
  onClose,
}: {
  equipment: Equipment
  onClose: () => void
}) {
  const { data, isPending, isError, refetch } = useEquipmentDetail(equipment.id)
  const detail = data?.equipment ?? equipment
  const stations = data?.stations ?? []

  return (
    <Sheet open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent
        side="right"
        className="w-full overflow-y-auto sm:max-w-4xl"
        data-testid="equipment-detail-drawer"
      >
        <SheetHeader>
          <SheetTitle>{detail.entity_name}</SheetTitle>
          <SheetDescription>
            Warunki wykorzystania stacji (maksymalnie 500 wierszy).
          </SheetDescription>
        </SheetHeader>

        <div className="flex flex-col gap-4 px-4 pb-6">
          <div className="flex flex-wrap items-center gap-2">
            {detail.status ? (
              <Badge variant={equipmentStatusVariant(detail.status)}>
                {equipmentStatusLabel(detail.status)}
              </Badge>
            ) : null}
            <Badge variant="outline">{detail.source}</Badge>
            {detail.confidence ? (
              <Badge variant="outline">{detail.confidence}</Badge>
            ) : null}
          </div>

          <dl className="grid gap-3 sm:grid-cols-2">
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">Podmiot</dt>
              <dd className="text-sm">{detail.entity_name}</dd>
            </div>
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">Forma prawna</dt>
              <dd className="text-sm">{detail.legal_form ?? EMPTY_VALUE}</dd>
            </div>
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">Status</dt>
              <dd className="text-sm">
                {equipmentStatusLabel(detail.status)}
              </dd>
            </div>
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">Data wpisu</dt>
              <dd className="text-sm">{formatDate(detail.entry_date)}</dd>
            </div>
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">Adres</dt>
              <dd className="text-sm">{detail.entity_address ?? EMPTY_VALUE}</dd>
            </div>
            <div className="flex flex-col gap-0.5">
              <dt className="text-xs text-muted-foreground">
                Numer wniosku
              </dt>
              <dd className="text-sm">
                {detail.application_no ?? EMPTY_VALUE}
              </dd>
            </div>
            <div className="flex flex-col gap-0.5 sm:col-span-2">
              <dt className="text-xs text-muted-foreground">
                Treść decyzji
              </dt>
              <dd className="text-sm whitespace-pre-wrap">
                {detail.decision_text ?? EMPTY_VALUE}
              </dd>
            </div>
            <div className="flex flex-col gap-0.5 sm:col-span-2">
              <dt className="text-xs text-muted-foreground">
                Licencja i atrybucja
              </dt>
              <dd className="text-sm">
                {detail.license ?? EQUIPMENT_LICENSE} ·{' '}
                {detail.attribution ?? OPEN_DATA_ATTRIBUTION}
              </dd>
            </div>
          </dl>

          <div className="flex flex-col gap-2">
            <h4 className="text-sm font-semibold">
              Stacje ({formatCount(stations.length)})
            </h4>

            {isPending ? (
              <p role="status" className="text-sm text-muted-foreground">
                Ładowanie stacji…
              </p>
            ) : null}

            {isError ? (
              <div
                role="alert"
                className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
              >
                <p>Nie udało się pobrać stacji urządzenia.</p>
                <button
                  type="button"
                  className="mt-2 min-h-8 underline underline-offset-4"
                  onClick={() => void refetch()}
                >
                  Spróbuj ponownie
                </button>
              </div>
            ) : null}

            {!isPending && !isError && stations.length === 0 ? (
              <p role="status" className="text-sm text-muted-foreground">
                Brak stacji w tym wpisie.
              </p>
            ) : null}

            {stations.length > 0 ? (
              <StationTable stations={stations} />
            ) : null}
          </div>
        </div>
      </SheetContent>
    </Sheet>
  )
}

function EquipmentTab() {
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const [selectedEquipment, setSelectedEquipment] =
    useState<Equipment | null>(null)
  const debouncedSearch = useDebouncedValue(search)
  const query = debouncedSearch.trim()

  const params = useMemo<EquipmentParams>(
    () => ({
      status: status === ALL ? undefined : status,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [offset, query, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useEquipment(params)
  const equipment = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters = status !== ALL || search.trim() !== ''

  function clearFilters() {
    setStatus(ALL)
    setSearch('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-equipment">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj urządzenia"
          placeholder="nazwa podmiotu"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu urządzenia"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {EQUIPMENT_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {equipmentStatusLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <Provenance
        source={EQUIPMENT_SOURCE_LABEL}
        license={equipment[0]?.license ?? EQUIPMENT_LICENSE}
        attribution={equipment[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      {isError ? (
        <QueryError
          label="rejestru urządzeń"
          hasData={equipment.length > 0}
          onRetry={() => void refetch()}
        />
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie urządzeń…
        </p>
      ) : null}

      {!isPending && !isError && equipment.length === 0 ? (
        <EmptyState hasActiveFilters={hasActiveFilters} />
      ) : null}

      {equipment.length > 0 ? (
        <EquipmentTable
          equipment={equipment}
          onOpenDetails={setSelectedEquipment}
        />
      ) : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />

      {selectedEquipment ? (
        <EquipmentDetailDrawer
          key={selectedEquipment.id}
          equipment={selectedEquipment}
          onClose={() => setSelectedEquipment(null)}
        />
      ) : null}
    </div>
  )
}

function SatellitesTable({ satellites }: { satellites: SatelliteSummary[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="satellites-table">
        <TableHeader>
          <TableRow>
            <TableHead>Nazwa</TableHead>
            <TableHead>NORAD</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Kategorie</TableHead>
            <TableHead className="text-right">Transpondery</TableHead>
            <TableHead>Epoka TLE</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {satellites.map((satellite) => (
            <TableRow key={satellite.id} data-testid="satellite-row">
              <TableCell>
                <div className="flex max-w-80 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{satellite.name}</span>
                  {satellite.alt_names ? (
                    <span className="text-xs text-muted-foreground">
                      {satellite.alt_names}
                    </span>
                  ) : null}
                </div>
              </TableCell>
              <TableCell>
                <code className="font-mono text-sm">
                  {satellite.norad_cat_id}
                </code>
              </TableCell>
              <TableCell>
                <Badge variant={satelliteStatusVariant(satellite.status)}>
                  {satelliteStatusLabel(satellite.status)}
                </Badge>
              </TableCell>
              <TableCell>
                <div className="flex flex-wrap gap-1">
                  {satellite.categories.length > 0
                    ? satellite.categories.map((category) => (
                        <Badge key={category} variant="outline">
                          {category}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell className="text-right">
                {formatCount(satellite.active_transponder_count)}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatDate(satellite.tle_epoch)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function SatellitesTab() {
  const [category, setCategory] = useState(ALL)
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [frequency, setFrequency] = useState('')
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const debouncedFrequency = useDebouncedValue(frequency)
  const query = debouncedSearch.trim()
  const parsedFrequency = Number(debouncedFrequency.trim())
  const frequencyHz =
    Number.isFinite(parsedFrequency) && parsedFrequency > 0
      ? Math.trunc(parsedFrequency)
      : undefined

  const params = useMemo<SatellitesParams>(
    () => ({
      q: query || undefined,
      category: category === ALL ? undefined : category,
      status: status === ALL ? undefined : status,
      freq_hz: frequencyHz,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [category, frequencyHz, offset, query, status],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useSatellites(params)
  const satellites = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    category !== ALL ||
    status !== ALL ||
    search.trim() !== '' ||
    frequency.trim() !== ''

  function clearFilters() {
    setCategory(ALL)
    setStatus(ALL)
    setSearch('')
    setFrequency('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-satellites">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj satelity"
          placeholder="nazwa lub NORAD"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Kategoria"
          ariaLabel="Filtr kategorii satelitów"
          value={category}
          onChange={(value) => {
            setOffset(0)
            setCategory(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie kategorie</SelectItem>
          {SATELLITE_CATEGORIES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu satelitów"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {SATELLITE_STATUSES.map((option) => (
            <SelectItem key={option} value={option}>
              {satelliteStatusLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Częstotliwość</span>
          <Input
            type="number"
            min={1}
            step={1}
            inputMode="numeric"
            aria-label="Filtr częstotliwości satelitów"
            placeholder="Hz, np. 145825000"
            value={frequency}
            onChange={(event) => {
              setOffset(0)
              setFrequency(event.target.value)
            }}
            className="w-52"
          />
        </div>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <Provenance
        source={SATELLITE_SOURCE_LABEL}
        license={SATELLITE_LICENSE}
        attribution={SATELLITE_ATTRIBUTION}
      />

      {isError ? (
        <QueryError
          label="katalogu satelitów"
          hasData={satellites.length > 0}
          onRetry={() => void refetch()}
        />
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie satelitów…
        </p>
      ) : null}

      {!isPending && !isError && satellites.length === 0 ? (
        <EmptyState hasActiveFilters={hasActiveFilters} />
      ) : null}

      {satellites.length > 0 ? (
        <SatellitesTable satellites={satellites} />
      ) : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

function NumberingTable({ plans }: { plans: NumberingPlan[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="numbering-table">
        <TableHeader>
          <TableRow>
            <TableHead>Kategoria</TableHead>
            <TableHead>Numer</TableHead>
            <TableHead>Dostawca</TableHead>
            <TableHead>Strefa</TableHead>
            <TableHead>Usługa</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {plans.map((plan) => (
            <TableRow key={plan.id} data-testid="numbering-row">
              <TableCell>
                <Badge variant="outline">{plan.category}</Badge>
              </TableCell>
              <TableCell>
                <code className="font-mono text-sm">{plan.number_raw}</code>
              </TableCell>
              <TableCell className="max-w-64 whitespace-normal">
                {plan.provider_name ?? plan.provider_id ?? EMPTY_VALUE}
              </TableCell>
              <TableCell>
                {plan.zone_name ??
                  plan.zone_ab ??
                  plan.zone_symbol ??
                  EMPTY_VALUE}
              </TableCell>
              <TableCell className="max-w-72 whitespace-normal">
                {plan.service_description ??
                  plan.service_code ??
                  plan.service_entity ??
                  EMPTY_VALUE}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function NumberingTab() {
  const [category, setCategory] = useState(ALL)
  const [provider, setProvider] = useState('')
  const [zone, setZone] = useState('')
  const [offset, setOffset] = useState(0)
  const debouncedProvider = useDebouncedValue(provider)
  const debouncedZone = useDebouncedValue(zone)
  const providerQuery = debouncedProvider.trim()
  const zoneQuery = debouncedZone.trim()

  const params = useMemo<NumberingPlansParams>(
    () => ({
      category: category === ALL ? undefined : category,
      provider: providerQuery || undefined,
      zone: zoneQuery || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [category, offset, providerQuery, zoneQuery],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useNumberingPlans(params)
  const plans = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    category !== ALL || provider.trim() !== '' || zone.trim() !== ''

  function clearFilters() {
    setCategory(ALL)
    setProvider('')
    setZone('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-numbering">
      <div className="flex flex-wrap items-end gap-3">
        <FilterSelect
          label="Kategoria"
          ariaLabel="Filtr kategorii numeracji"
          value={category}
          onChange={(value) => {
            setOffset(0)
            setCategory(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie kategorie</SelectItem>
          {NUMBERING_CATEGORIES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        <SearchField
          label="Dostawca"
          ariaLabel="Szukaj dostawcy numeracji"
          placeholder="nazwa lub ID dostawcy"
          value={provider}
          onChange={(value) => {
            setOffset(0)
            setProvider(value)
          }}
        />

        <SearchField
          label="Strefa"
          ariaLabel="Szukaj strefy numeracji"
          placeholder="nazwa lub symbol strefy"
          value={zone}
          onChange={(value) => {
            setOffset(0)
            setZone(value)
          }}
        />

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <Provenance
        source={NUMBERING_SOURCE_LABEL}
        license={plans[0]?.license ?? OPEN_DATA_LICENSE}
        attribution={plans[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      {isError ? (
        <QueryError
          label="tablic numeracji"
          hasData={plans.length > 0}
          onRetry={() => void refetch()}
        />
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie numeracji…
        </p>
      ) : null}

      {!isPending && !isError && plans.length === 0 ? (
        <EmptyState hasActiveFilters={hasActiveFilters} />
      ) : null}

      {plans.length > 0 ? <NumberingTable plans={plans} /> : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

/**
 * One authenticated page with the read-only UKE open-data registers and the
 * satellite/transponder catalog. Every tab keeps the original source strings;
 * numbering values are never formatted, and satellites have no map positions.
 */
export function OpenDataPage() {
  return (
    <section
      data-testid="open-data-page"
      aria-labelledby="open-data-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="open-data-title" className="text-lg font-semibold">
          Dane otwarte
        </h2>
        <p className="text-sm text-muted-foreground">
          Rejestry UKE: operatorzy telekomunikacyjni, urządzenia
          niezlicencjonowane i tablice zagospodarowania numeracji, katalog
          satelitów i transponderów, bramki LoRaWAN (źródło oczekuje na zgodę
          na ponowne wykorzystanie danych) oraz jakość powietrza GIOŚ,
          pozwolenia radiowe DAB+ i DVB-T/T2 UKE, sieci amatorskie:
          repeatery PZK i węzły AllStar, talkgrupy BrandMeister oraz reflektory
          M17, a także dane morskie SIPAM i EMODnet (strefy, porty,
          bezpieczeństwo, batymetria, siedliska i aktywność człowieka) oraz
          próbniki RIPE Atlas z przybliżoną lokalizacją i stacje bazowe
          OpenCelliD dla MCC 260 (pozycje szacowane).
        </p>
      </div>

      <Tabs defaultValue="operators" className="flex flex-col gap-4">
        <TabsList className="w-fit max-lg:h-auto! max-lg:min-h-11">
          <TabsTrigger value="operators" className="max-lg:min-h-11">
            Operatorzy
          </TabsTrigger>
          <TabsTrigger value="equipment" className="max-lg:min-h-11">
            Urządzenia
          </TabsTrigger>
          <TabsTrigger value="numbering" className="max-lg:min-h-11">
            Numeracja
          </TabsTrigger>
          <TabsTrigger value="satellites" className="max-lg:min-h-11">
            Satelity
          </TabsTrigger>
          <TabsTrigger value="lorawan" className="max-lg:min-h-11">
            LoRaWAN
          </TabsTrigger>
          <TabsTrigger value="air-quality" className="max-lg:min-h-11">
            Jakość powietrza
          </TabsTrigger>
          <TabsTrigger value="dab" className="max-lg:min-h-11">
            Radiofonia DAB+
          </TabsTrigger>
          <TabsTrigger value="dvb" className="max-lg:min-h-11">
            Telewizja DVB-T
          </TabsTrigger>
          <TabsTrigger value="amateur" className="max-lg:min-h-11">
            Sieci amatorskie
          </TabsTrigger>
          <TabsTrigger value="maritime" className="max-lg:min-h-11">
            Morze
          </TabsTrigger>
          <TabsTrigger value="atlas" className="max-lg:min-h-11">
            Infrastruktura sieci
          </TabsTrigger>
          <TabsTrigger value="cells" className="max-lg:min-h-11">
            Sieć komórkowa
          </TabsTrigger>
          <TabsTrigger value="external" className="max-lg:min-h-11">
            Link-outy
          </TabsTrigger>
        </TabsList>

        <TabsContent value="operators">
          <OperatorsTab />
        </TabsContent>
        <TabsContent value="equipment">
          <EquipmentTab />
        </TabsContent>
        <TabsContent value="numbering">
          <NumberingTab />
        </TabsContent>
        <TabsContent value="satellites">
          <SatellitesTab />
        </TabsContent>
        <TabsContent value="lorawan">
          <LorawanList />
        </TabsContent>
        <TabsContent value="air-quality">
          <AirQualityList />
        </TabsContent>
        <TabsContent value="dab">
          <DabList />
        </TabsContent>
        <TabsContent value="dvb">
          <DvbList />
        </TabsContent>
        <TabsContent value="amateur">
          <AmateurPage />
        </TabsContent>
        <TabsContent value="maritime">
          <MaritimePage />
        </TabsContent>
        <TabsContent value="atlas">
          <AtlasPage />
        </TabsContent>
        <TabsContent value="cells">
          <CellsPage />
        </TabsContent>
        <TabsContent value="external">
          <ExternalSourcesPage />
        </TabsContent>
      </Tabs>
    </section>
  )
}
