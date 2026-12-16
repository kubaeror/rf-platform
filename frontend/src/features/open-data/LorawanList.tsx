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
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import {
  formatLorawanAge,
  formatLorawanAltitude,
  formatLorawanEui,
  formatLorawanFrequencyPlanSource,
  formatLorawanOnline,
  formatLorawanPlacement,
  formatLorawanSourceUpdated,
  LORAWAN_ATTRIBUTION,
  LORAWAN_LICENSE,
  LORAWAN_ONLINE_FILTERS,
  LORAWAN_PENDING_MESSAGE,
  LORAWAN_PENDING_TITLE,
  LORAWAN_PLACEMENT_FILTERS,
  LORAWAN_SOURCE_LABEL,
  LORAWAN_SOURCE_PENDING,
} from '@/lib/lorawan'
import type { LorawanGatewayGroup } from '@/types/api'

import {
  OpenDataEmptyState,
  OpenDataNote,
  OpenDataProvenance,
} from './OpenDataParts'
import {
  buildLorawanSearch,
  emptyLorawanSearch,
  OPEN_DATA_ALL,
  parseLorawanSearch,
} from './openDataSearch'
import {
  OPEN_DATA_PAGE_SIZE,
  useLorawanGateways,
  type LorawanGatewaysParams,
} from './useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
} from './useOpenDataSearch'

const ONLINE_LABELS: Record<string, string> = {
  ONLINE: 'Online',
  OFFLINE: 'Offline',
}

const columns: DataTableColumn<LorawanGatewayGroup>[] = [
  {
    id: 'gateway',
    header: 'Bramka',
    mobile: 'title',
    cell: (gateway) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">{gateway.gateway_id}</span>
        <span className="text-xs break-all text-muted-foreground">
          {gateway.external_id}
        </span>
        <span
          className="text-xs break-all text-muted-foreground"
          data-testid="lorawan-registrations"
        >
          {`Rejestracje: ${gateway.registration_count} · ${
            gateway.registration_ids.length > 0
              ? gateway.registration_ids.join(', ')
              : EMPTY_VALUE
          }`}
        </span>
      </div>
    ),
  },
  {
    id: 'network',
    header: 'Sieć',
    mobile: 'meta',
    cell: (gateway) => (
      <span className="break-all">
        {`${gateway.net_id} / ${gateway.tenant_id}`}
      </span>
    ),
  },
  {
    id: 'eui',
    header: 'EUI',
    mobile: 'meta',
    cell: (gateway) => (
      <code className="font-mono text-sm break-all">
        {formatLorawanEui(gateway.eui)}
      </code>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (gateway) => (
      <StatusBadge
        tone={
          gateway.online === true
            ? 'success'
            : gateway.online === false
              ? 'neutral'
              : 'warning'
        }
      >
        {formatLorawanOnline(gateway.online)}
      </StatusBadge>
    ),
  },
  {
    id: 'placement',
    header: 'Antena',
    mobile: 'body',
    cell: (gateway) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="break-words">
          {formatLorawanPlacement(gateway.antenna_placement)}
        </span>
        <span className="text-xs text-muted-foreground">
          {gateway.antenna_count !== null
            ? `${gateway.antenna_count} szt.`
            : EMPTY_VALUE}
        </span>
      </div>
    ),
  },
  {
    id: 'altitude',
    header: 'Wysokość',
    mobile: 'body',
    cell: (gateway) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span>{formatLorawanAltitude(gateway.altitude_m)}</span>
        <span className="text-xs text-muted-foreground">
          {gateway.altitude_known
            ? 'wysokość znana'
            : 'wysokość nieznana'}
        </span>
      </div>
    ),
  },
  {
    id: 'frequencyPlan',
    header: 'Plan częstotliwości',
    mobile: 'body',
    cell: (gateway) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="break-words">
          {gateway.frequency_plan ?? EMPTY_VALUE}
        </span>
        <span className="text-xs text-muted-foreground">
          {formatLorawanFrequencyPlanSource(
            gateway.frequency_plan_source,
          )}
        </span>
      </div>
    ),
  },
  {
    id: 'updated',
    header: 'Aktualizacja źródła',
    mobile: 'body',
    cell: (gateway) => (
      <span
        className="break-words"
        title={formatLorawanSourceUpdated(gateway.source_updated_at)}
      >
        {formatLorawanAge(gateway.source_updated_at)}
      </span>
    ),
  },
]

/**
 * Packet Broker LoRaWAN gateways. The API returns one row per physical
 * gateway (grouped by EUI). The source is disabled/pending in this release, so
 * the permission banner is driven by that known state and stays visible even
 * while filtering or after an empty page.
 */
export function LorawanList() {
  const { value, writeSearch } = useSectionSearch({
    parse: parseLorawanSearch,
    build: buildLorawanSearch,
  })
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const tenantField = useDebouncedUrlField({
    urlValue: value.tenant,
    onCommit: (next) => writeSearch({ ...value, tenant: next, page: 1 }),
  })

  const params = useMemo<LorawanGatewaysParams>(
    () => ({
      q: value.q || undefined,
      online:
        value.online === 'ONLINE'
          ? true
          : value.online === 'OFFLINE'
            ? false
            : undefined,
      tenant: value.tenant || undefined,
      placement:
        value.placement === OPEN_DATA_ALL ? undefined : value.placement,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [
      value.online,
      value.page,
      value.placement,
      value.q,
      value.tenant,
    ],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    error,
    refetch,
  } = useLorawanGateways(params)
  const gateways = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    value.online !== OPEN_DATA_ALL ||
    value.placement !== OPEN_DATA_ALL ||
    searchField.value.trim() !== '' ||
    tenantField.value.trim() !== ''
  const queryPending =
    !isError && (isPending || (isPlaceholderData && gateways.length === 0))
  const queryEmpty = !isError && !queryPending && gateways.length === 0

  function clearFilters() {
    searchField.reset('')
    tenantField.reset('')
    writeSearch(emptyLorawanSearch())
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-lorawan"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj bramki LoRaWAN"
          placeholder="ID bramki, EUI lub identyfikator"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />

        <Field
          id="open-data-lorawan-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.online}
              onValueChange={(next) =>
                writeSearch({ ...value, online: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu bramki LoRaWAN"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie statusy
                </SelectItem>
                {LORAWAN_ONLINE_FILTERS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {ONLINE_LABELS[option] ?? option}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field
          id="open-data-lorawan-tenant"
          label="Najemca"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Input
              id={id}
              {...controlProps}
              type="text"
              aria-label="Filtr najemcy bramki LoRaWAN"
              placeholder="np. ttn"
              value={tenantField.value}
              onChange={(event) => tenantField.onChange(event.target.value)}
              className="w-full min-w-0"
            />
          )}
        </Field>

        <Field
          id="open-data-lorawan-placement"
          label="Umiejscowienie anteny"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.placement}
              onValueChange={(next) =>
                writeSearch({ ...value, placement: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr umiejscowienia anteny LoRaWAN"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>Wszystkie</SelectItem>
                {LORAWAN_PLACEMENT_FILTERS.map((option) => (
                  <SelectItem key={option} value={option}>
                    {labelOf('lorawanPlacement', option)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <OpenDataProvenance
        source={LORAWAN_SOURCE_LABEL}
        license={LORAWAN_LICENSE}
        attribution={LORAWAN_ATTRIBUTION}
        testId="lorawan-provenance"
      />

      {LORAWAN_SOURCE_PENDING ? (
        <OpenDataNote
          tone="warning"
          role="status"
          testId="lorawan-pending-banner"
          className="p-3 text-sm"
        >
          <p className="font-medium">{LORAWAN_PENDING_TITLE}</p>
          <p className="mt-1 text-muted-foreground">
            {LORAWAN_PENDING_MESSAGE}
          </p>
        </OpenDataNote>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={isError && gateways.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać bramek LoRaWAN."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && gateways.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć bramek LoRaWAN. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}

          {gateways.length > 0 ? (
            <div data-testid="lorawan-table" className="min-w-0">
              <DataTable
                rows={gateways}
                columns={columns}
                rowKey={(gateway) => gateway.external_id}
                rowTestId={() => 'lorawan-row'}
                ariaLabel="Bramki LoRaWAN"
              />
            </div>
          ) : null}

          {!isError && data && total > 0 && gateways.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(total / OPEN_DATA_PAGE_SIZE),
              )}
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
