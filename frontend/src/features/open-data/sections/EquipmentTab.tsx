import { useMemo, useState } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList, type MetricListItem } from '@/components/data/metric-list'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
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
import { EMPTY_VALUE, formatCount, formatDate } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type {
  Equipment,
  EquipmentStation,
} from '@/types/api'

import {
  OpenDataEmptyState,
  OpenDataProvenance,
  OpenDataSectionHeading,
} from '../OpenDataParts'
import {
  formatLegalForm,
  formatNumber,
} from '../useOpenData'
import {
  buildEquipmentSearch,
  emptyEquipmentSearch,
  OPEN_DATA_ALL,
  parseEquipmentSearch,
} from '../openDataSearch'
import {
  EQUIPMENT_LICENSE,
  EQUIPMENT_SOURCE_LABEL,
  EQUIPMENT_STATUSES,
  OPEN_DATA_ATTRIBUTION,
  OPEN_DATA_PAGE_SIZE,
  equipmentStatusLabel,
  equipmentStatusTone,
  useEquipment,
  useEquipmentDetail,
  type EquipmentParams,
} from '../useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from '../useOpenDataSearch'

const stationColumns: DataTableColumn<EquipmentStation>[] = [
  {
    id: 'stationName',
    header: 'Nazwa',
    mobile: 'title',
    cell: (station) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">
          {station.station_name ?? station.station_id ?? EMPTY_VALUE}
        </span>
      </div>
    ),
  },
  {
    id: 'stationId',
    header: 'ID stacji',
    mobile: 'meta',
    cell: (station) => station.station_id ?? EMPTY_VALUE,
  },
  {
    id: 'city',
    header: 'Miasto',
    mobile: 'meta',
    cell: (station) => station.city ?? EMPTY_VALUE,
  },
  {
    id: 'system',
    header: 'System',
    mobile: 'meta',
    cell: (station) => station.system_type ?? EMPTY_VALUE,
  },
  {
    id: 'erp',
    header: 'ERP',
    align: 'right',
    mobile: 'body',
    cell: (station) => formatNumber(station.erp),
  },
  {
    id: 'latitude',
    header: 'Szerokość',
    align: 'right',
    mobile: 'body',
    cell: (station) => formatNumber(station.latitude),
  },
  {
    id: 'longitude',
    header: 'Długość',
    align: 'right',
    mobile: 'body',
    cell: (station) => formatNumber(station.longitude),
  },
]

function EquipmentDetailDrawer({
  equipment,
  onClose,
}: {
  equipment: Equipment
  onClose: () => void
}) {
  const { data, isPending, isError, error, refetch } = useEquipmentDetail(
    equipment.id,
  )
  const detail = data?.equipment ?? equipment
  const stations = data?.stations ?? []
  const facts: MetricListItem[] = [
    { label: 'Podmiot', value: detail.entity_name },
    { label: 'Forma prawna', value: formatLegalForm(detail.legal_form) },
    {
      label: 'Status',
      value: detail.status ? (
        <StatusBadge tone={equipmentStatusTone(detail.status)}>
          {equipmentStatusLabel(detail.status)}
        </StatusBadge>
      ) : (
        EMPTY_VALUE
      ),
    },
    { label: 'Data wpisu', value: formatDate(detail.entry_date) },
    { label: 'Adres', value: detail.entity_address ?? EMPTY_VALUE },
    { label: 'Numer wniosku', value: detail.application_no ?? EMPTY_VALUE },
    {
      label: 'Licencja i atrybucja',
      value: `${detail.license ?? EQUIPMENT_LICENSE} · ${
        detail.attribution ?? OPEN_DATA_ATTRIBUTION
      }`,
    },
  ]

  return (
    <Sheet open onOpenChange={(open) => (!open ? onClose() : undefined)}>
      <SheetContent
        side="right"
        size="xl"
        className="w-full overflow-x-hidden"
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
              <StatusBadge tone={equipmentStatusTone(detail.status)}>
                {equipmentStatusLabel(detail.status)}
              </StatusBadge>
            ) : null}
            <StatusBadge tone="neutral">
              {labelOf('openDataSource', detail.source)}
            </StatusBadge>
            {detail.confidence ? (
              <StatusBadge tone="info">
                {labelOf('dataQuality', detail.confidence)}
              </StatusBadge>
            ) : null}
          </div>

          <MetricList items={facts} columns={2} />

          <div className="flex flex-col gap-0.5">
            <h3 className="text-xs font-medium text-muted-foreground">
              Treść decyzji
            </h3>
            <p className="text-sm break-words whitespace-pre-wrap">
              {detail.decision_text ?? EMPTY_VALUE}
            </p>
          </div>

          <div className="flex flex-col gap-2">
            <h4 className="text-sm font-semibold">
              Stacje ({formatCount(stations.length)})
            </h4>

            <QueryState
              isPending={isPending}
              isError={isError && stations.length === 0}
              error={error}
              onRetry={() => refetch({ throwOnError: true })}
              errorFallback="Nie udało się pobrać stacji urządzenia."
              isEmpty={!isPending && !isError && stations.length === 0}
              loading={<LoadingState variant="table" />}
              empty={<EmptyState title="Brak stacji w tym wpisie." />}
            >
              <div className="flex min-w-0 flex-col gap-3">
                {isError && stations.length > 0 ? (
                  <ErrorState
                    message="Nie udało się odświeżyć listy stacji urządzenia. Pokazuję ostatnie znane dane."
                    onRetry={() => refetch({ throwOnError: true })}
                  />
                ) : null}
                <div data-testid="equipment-stations-table" className="min-w-0">
                  <DataTable
                    rows={stations}
                    columns={stationColumns}
                    rowKey={(station) => station.id}
                    ariaLabel="Stacje urządzenia"
                  />
                </div>
              </div>
            </QueryState>
          </div>
        </div>
      </SheetContent>
    </Sheet>
  )
}

export function EquipmentTab() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseEquipmentSearch,
    build: buildEquipmentSearch,
  })
  const [selectedEquipment, setSelectedEquipment] =
    useState<Equipment | null>(null)
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })

  const params = useMemo<EquipmentParams>(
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
  } = useEquipment(params)
  const equipment = data?.items ?? []
  const hasActiveFilters =
    value.status !== OPEN_DATA_ALL || searchField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && equipment.length === 0))
  const queryEmpty = !isError && !queryPending && equipment.length === 0

  const columns = useMemo<DataTableColumn<Equipment>[]>(
    () => [
      {
        id: 'entity',
        header: 'Podmiot',
        mobile: 'title',
        cell: (entry) => (
          <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
            <span className="font-medium break-words">
              {entry.entity_name}
            </span>
            <span className="text-xs break-words text-muted-foreground">
              {entry.entity_address ?? entry.external_id}
            </span>
          </div>
        ),
      },
      {
        id: 'legalForm',
        header: 'Forma prawna',
        mobile: 'body',
        cell: (entry) => formatLegalForm(entry.legal_form),
      },
      {
        id: 'status',
        header: 'Status',
        mobile: 'meta',
        cell: (entry) =>
          entry.status ? (
            <StatusBadge tone={equipmentStatusTone(entry.status)}>
              {equipmentStatusLabel(entry.status)}
            </StatusBadge>
          ) : (
            EMPTY_VALUE
          ),
      },
      {
        id: 'stationCount',
        header: 'Liczba stacji',
        align: 'right',
        mobile: 'meta',
        cell: (entry) => formatCount(entry.station_count),
      },
      {
        id: 'entryDate',
        header: 'Data wpisu',
        mobile: 'body',
        cell: (entry) => (
          <span className="text-muted-foreground">
            {formatDate(entry.entry_date)}
          </span>
        ),
      },
      {
        id: 'actions',
        header: 'Akcje',
        align: 'right',
        mobile: 'actions',
        cell: (entry) => (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={`Szczegóły urządzenia ${entry.entity_name}`}
            onClick={() => setSelectedEquipment(entry)}
          >
            Szczegóły
          </Button>
        ),
      },
    ],
    [],
  )

  function clearFilters() {
    searchField.reset('')
    writeSearch(emptyEquipmentSearch())
  }

  return (
    <div
      data-testid="open-data-equipment"
      className="flex min-w-0 flex-col gap-4"
    >
      <OpenDataSectionHeading>Urządzenia</OpenDataSectionHeading>

      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj urządzenia"
          placeholder="nazwa podmiotu"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-equipment-status"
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
                aria-label="Filtr statusu urządzenia"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie statusy
                </SelectItem>
                {EQUIPMENT_STATUSES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {equipmentStatusLabel(option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataProvenance
        source={EQUIPMENT_SOURCE_LABEL}
        license={equipment[0]?.license ?? EQUIPMENT_LICENSE}
        attribution={equipment[0]?.attribution ?? OPEN_DATA_ATTRIBUTION}
      />

      <QueryState
        isPending={queryPending}
        isError={isError && equipment.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać rejestru urządzeń."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && equipment.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć rejestru urządzeń. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {equipment.length > 0 ? (
            <div data-testid="equipment-table" className="min-w-0">
              <DataTable
                rows={equipment}
                columns={columns}
                rowKey={(entry) => entry.id}
                ariaLabel="Rejestr urządzeń niezlicencjonowanych"
              />
            </div>
          ) : null}

          {data && data.total > 0 && equipment.length > 0 ? (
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
