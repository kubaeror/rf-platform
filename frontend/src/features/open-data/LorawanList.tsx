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
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatCount } from '@/lib/format'
import {
  formatLorawanAge,
  formatLorawanAltitude,
  formatLorawanEui,
  formatLorawanFrequencyPlanSource,
  formatLorawanSourceUpdated,
  LORAWAN_ATTRIBUTION,
  LORAWAN_LICENSE,
  LORAWAN_PENDING_MESSAGE,
  LORAWAN_PENDING_TITLE,
  LORAWAN_SOURCE_LABEL,
  LORAWAN_SOURCE_PENDING,
} from '@/lib/lorawan'
import type { LorawanGatewayGroup } from '@/types/api'

import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
  useLorawanGateways,
  type LorawanGatewaysParams,
} from './useOpenData'

const ALL = 'ALL'

const STATUS_OPTIONS = [
  { value: 'ONLINE', label: 'Online' },
  { value: 'OFFLINE', label: 'Offline' },
] as const

const PLACEMENT_OPTIONS = ['OUTDOOR', 'INDOOR'] as const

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

function LorawanStatusBadge({ gateway }: { gateway: LorawanGatewayGroup }) {
  if (gateway.online === true) {
    return <Badge variant="success">Online</Badge>
  }

  if (gateway.online === false) {
    return <Badge variant="secondary">Offline</Badge>
  }

  return <Badge variant="outline">Nieznany</Badge>
}

function LorawanTable({ gateways }: { gateways: LorawanGatewayGroup[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="lorawan-table">
        <TableHeader>
          <TableRow>
            <TableHead>Bramka</TableHead>
            <TableHead>Sieć</TableHead>
            <TableHead>EUI</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Antena</TableHead>
            <TableHead>Wysokość</TableHead>
            <TableHead>Plan częstotliwości</TableHead>
            <TableHead>Aktualizacja źródła</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {gateways.map((gateway) => (
            <TableRow key={gateway.external_id} data-testid="lorawan-row">
              <TableCell>
                <div className="flex max-w-72 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{gateway.gateway_id}</span>
                  <span className="text-xs text-muted-foreground">
                    {gateway.external_id}
                  </span>
                  <span
                    className="text-xs text-muted-foreground"
                    data-testid="lorawan-registrations"
                  >
                    {`Rejestracje: ${gateway.registration_count} · ${
                      gateway.registration_ids.length > 0
                        ? gateway.registration_ids.join(', ')
                        : EMPTY_VALUE
                    }`}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                {gateway.net_id} / {gateway.tenant_id}
              </TableCell>
              <TableCell>
                <code className="font-mono text-sm">
                  {formatLorawanEui(gateway.eui)}
                </code>
              </TableCell>
              <TableCell>
                <LorawanStatusBadge gateway={gateway} />
              </TableCell>
              <TableCell>
                <div className="flex flex-col gap-0.5 whitespace-normal">
                  <span>{gateway.antenna_placement ?? EMPTY_VALUE}</span>
                  <span className="text-xs text-muted-foreground">
                    {gateway.antenna_count !== null
                      ? `${gateway.antenna_count} szt.`
                      : EMPTY_VALUE}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                <div className="flex flex-col gap-0.5 whitespace-normal">
                  <span>{formatLorawanAltitude(gateway.altitude_m)}</span>
                  <span className="text-xs text-muted-foreground">
                    {gateway.altitude_known
                      ? 'wysokość znana'
                      : 'wysokość nieznana'}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                <div className="flex flex-col gap-0.5 whitespace-normal">
                  <span>{gateway.frequency_plan ?? EMPTY_VALUE}</span>
                  <span className="text-xs text-muted-foreground">
                    {formatLorawanFrequencyPlanSource(
                      gateway.frequency_plan_source,
                    )}
                  </span>
                </div>
              </TableCell>
              <TableCell
                className="whitespace-normal"
                title={formatLorawanSourceUpdated(gateway.source_updated_at)}
              >
                {formatLorawanAge(gateway.source_updated_at)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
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

/**
 * Packet Broker LoRaWAN gateways. The API returns one row per physical
 * gateway (grouped by EUI). The source is disabled/pending in this release, so
 * the permission banner is driven by that known state and stays visible even
 * while filtering or after an empty page.
 */
export function LorawanList() {
  const [search, setSearch] = useState('')
  const [online, setOnline] = useState(ALL)
  const [tenant, setTenant] = useState('')
  const [placement, setPlacement] = useState(ALL)
  const [offset, setOffset] = useState(0)
  const debouncedSearch = useDebouncedValue(search)
  const debouncedTenant = useDebouncedValue(tenant)
  const query = debouncedSearch.trim()
  const tenantQuery = debouncedTenant.trim()

  const params = useMemo<LorawanGatewaysParams>(
    () => ({
      q: query || undefined,
      online:
        online === 'ONLINE' ? true : online === 'OFFLINE' ? false : undefined,
      tenant: tenantQuery || undefined,
      placement: placement === ALL ? undefined : placement,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [offset, online, placement, query, tenantQuery],
  )

  const { data, isPending, isError, isFetching, refetch } =
    useLorawanGateways(params)
  const gateways = data?.items ?? []
  const total = data?.total ?? 0
  const hasActiveFilters =
    search.trim() !== '' ||
    online !== ALL ||
    tenant.trim() !== '' ||
    placement !== ALL

  function clearFilters() {
    setSearch('')
    setOnline(ALL)
    setTenant('')
    setPlacement(ALL)
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-lorawan">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj bramki LoRaWAN"
          placeholder="ID bramki, EUI lub identyfikator"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />

        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu bramki LoRaWAN"
          value={online}
          onChange={(value) => {
            setOffset(0)
            setOnline(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
          {STATUS_OPTIONS.map((option) => (
            <SelectItem key={option.value} value={option.value}>
              {option.label}
            </SelectItem>
          ))}
        </FilterSelect>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Najemca</span>
          <Input
            type="text"
            aria-label="Filtr najemcy bramki LoRaWAN"
            placeholder="np. ttn"
            value={tenant}
            onChange={(event) => {
              setOffset(0)
              setTenant(event.target.value)
            }}
            className="w-40"
          />
        </div>

        <FilterSelect
          label="Umiejscowienie anteny"
          ariaLabel="Filtr umiejscowienia anteny LoRaWAN"
          value={placement}
          onChange={(value) => {
            setOffset(0)
            setPlacement(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie</SelectItem>
          {PLACEMENT_OPTIONS.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <p
        className="text-xs text-muted-foreground"
        data-testid="lorawan-provenance"
      >
        {`Źródło: ${LORAWAN_SOURCE_LABEL} · Licencja: ${LORAWAN_LICENSE} · Atrybucja: ${LORAWAN_ATTRIBUTION}`}
      </p>

      {LORAWAN_SOURCE_PENDING ? (
        <div
          role="status"
          data-testid="lorawan-pending-banner"
          className="rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-sm"
        >
          <p className="font-medium">{LORAWAN_PENDING_TITLE}</p>
          <p className="mt-1 text-muted-foreground">
            {LORAWAN_PENDING_MESSAGE}
          </p>
        </div>
      ) : null}

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>
            {gateways.length > 0
              ? 'Nie udało się odświeżyć bramek LoRaWAN. Pokazuję ostatnie znane dane.'
              : 'Nie udało się pobrać bramek LoRaWAN.'}
          </p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie bramek LoRaWAN…
        </p>
      ) : null}

      {!isPending && !isError && total === 0 && hasActiveFilters ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak wyników spełniających wybrane filtry.
        </p>
      ) : null}

      {gateways.length > 0 ? <LorawanTable gateways={gateways} /> : null}

      <Pagination
        total={total}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}
