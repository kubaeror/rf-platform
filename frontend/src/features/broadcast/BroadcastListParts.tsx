import { Search } from 'lucide-react'
import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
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
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BroadcastSite, BroadcastSummary } from '@/types/api'

import { OPEN_DATA_PAGE_SIZE } from '../open-data/useOpenData'

/**
 * Presentational building blocks shared by the UKE DAB+ and DVB-T lists.
 * The data hooks stay in each list; these components only format the current
 * broadcast API response so both services keep an identical layout.
 */
export function FilterSelect({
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
        <SelectTrigger aria-label={ariaLabel} className="w-56">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>{children}</SelectContent>
      </Select>
    </div>
  )
}

export function SearchField({
  ariaLabel,
  value,
  onChange,
  placeholder = 'nazwa, miasto, adres lub UKE ID',
}: {
  ariaLabel: string
  value: string
  onChange: (value: string) => void
  placeholder?: string
}) {
  return (
    <div className="flex flex-col gap-1">
      <span className="text-xs text-muted-foreground">Szukaj</span>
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
          className="w-72 pl-8"
        />
      </div>
    </div>
  )
}

export function SitesTable({
  sites,
  tableTestId,
  rowTestId,
}: {
  sites: BroadcastSite[]
  tableTestId: string
  rowTestId: string
}) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid={tableTestId}>
        <TableHeader>
          <TableRow>
            <TableHead>Stacja</TableHead>
            <TableHead>Województwo</TableHead>
            <TableHead>Sieci</TableHead>
            <TableHead>Bloki</TableHead>
            <TableHead className="text-right">Nadajniki</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {sites.map((site) => (
            <TableRow key={site.id} data-testid={rowTestId}>
              <TableCell>
                <div className="flex max-w-96 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{site.name}</span>
                  <span className="text-xs text-muted-foreground">
                    {site.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>{site.voivodeship ?? EMPTY_VALUE}</TableCell>
              <TableCell>
                <div className="flex max-w-72 flex-wrap gap-1">
                  {site.networks.length > 0
                    ? site.networks.map((network) => (
                        <Badge key={network} variant="outline">
                          {network}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell>
                <div className="flex flex-wrap gap-1">
                  {site.blocks.length > 0
                    ? site.blocks.map((block) => (
                        <Badge key={block} variant="secondary">
                          {block}
                        </Badge>
                      ))
                    : EMPTY_VALUE}
                </div>
              </TableCell>
              <TableCell className="text-right">
                {formatCount(site.transmitter_count)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

export function Summary({
  summary,
  testId,
}: {
  summary: BroadcastSummary | null | undefined
  testId: string
}) {
  if (!summary) {
    return null
  }

  const stale = summary.stale || summary.source?.stale === true

  return (
    <div
      data-testid={testId}
      className="flex flex-wrap items-center gap-x-4 gap-y-2 rounded-lg border border-border bg-card/60 px-3 py-2 text-sm"
    >
      <span>{`Sieci: ${formatCount(summary.network_count)}`}</span>
      <span>{`Stacje: ${formatCount(summary.site_count)}`}</span>
      <span>{`Nadajniki: ${formatCount(summary.transmitter_count)}`}</span>
      <span className="text-muted-foreground">
        {`Pobrano: ${formatDateTime(summary.as_of)}`}
      </span>
      {stale ? (
        <Badge variant="destructive">Dane nieaktualne</Badge>
      ) : (
        <Badge variant="success">Dane aktualne</Badge>
      )}
    </div>
  )
}

export function Pagination({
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
