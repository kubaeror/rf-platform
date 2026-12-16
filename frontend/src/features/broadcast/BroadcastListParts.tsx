import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BroadcastSite, BroadcastSummary } from '@/types/api'

import { OpenDataSummary } from '../open-data/OpenDataParts'

/**
 * Presentational building blocks shared by the UKE DAB+ and DVB-T lists.
 * The data hooks stay in each list; these components only format the current
 * broadcast API response so both services keep an identical layout.
 */
const siteColumns: DataTableColumn<BroadcastSite>[] = [
  {
    id: 'site',
    header: 'Stacja',
    mobile: 'title',
    cell: (site) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">{site.name}</span>
        <span className="text-xs break-all text-muted-foreground">
          {site.external_id}
        </span>
      </div>
    ),
  },
  {
    id: 'voivodeship',
    header: 'Województwo',
    mobile: 'meta',
    cell: (site) => site.voivodeship ?? EMPTY_VALUE,
  },
  {
    id: 'networks',
    header: 'Sieci',
    mobile: 'body',
    cell: (site) => (
      <div className="flex min-w-0 flex-wrap gap-1">
        {site.networks.length > 0
          ? site.networks.map((network) => (
              <Badge key={network} variant="outline" className="break-all">
                {network}
              </Badge>
            ))
          : EMPTY_VALUE}
      </div>
    ),
  },
  {
    id: 'blocks',
    header: 'Bloki',
    mobile: 'body',
    cell: (site) => (
      <div className="flex min-w-0 flex-wrap gap-1">
        {site.blocks.length > 0
          ? site.blocks.map((block) => (
              <Badge key={block} variant="secondary">
                {block}
              </Badge>
            ))
          : EMPTY_VALUE}
      </div>
    ),
  },
  {
    id: 'transmitters',
    header: 'Nadajniki',
    align: 'right',
    mobile: 'meta',
    cell: (site) => formatCount(site.transmitter_count),
  },
]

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
    <div data-testid={tableTestId} className="min-w-0">
      <DataTable
        rows={sites}
        columns={siteColumns}
        rowKey={(site) => site.id}
        rowTestId={() => rowTestId}
        ariaLabel="Stacje radiofoniczne i telewizyjne"
      />
    </div>
  )
}

export function Summary({
  summary,
  testId,
  isPending = false,
  isError = false,
  onRetry,
}: {
  summary: BroadcastSummary | null | undefined
  testId: string
  isPending?: boolean
  isError?: boolean
  onRetry?: () => void | Promise<unknown>
}) {
  if (isError) {
    return (
      <ErrorState
        message="Nie udało się pobrać podsumowania danych radiofonicznych."
        onRetry={onRetry}
      />
    )
  }

  if (isPending) {
    return (
      <div data-testid={`${testId}-loading`}>
        <LoadingState variant="inline" />
      </div>
    )
  }

  if (!summary) {
    return null
  }

  const stale = summary.stale || summary.source?.stale === true

  return (
    <OpenDataSummary testId={testId}>
      <span>{`Sieci: ${formatCount(summary.network_count)}`}</span>
      <span>{`Stacje: ${formatCount(summary.site_count)}`}</span>
      <span>{`Nadajniki: ${formatCount(summary.transmitter_count)}`}</span>
      <span className="text-muted-foreground">
        {`Pobrano: ${formatDateTime(summary.as_of)}`}
      </span>
      {stale ? (
        <StatusBadge tone="danger">Dane nieaktualne</StatusBadge>
      ) : (
        <StatusBadge tone="success">Dane aktualne</StatusBadge>
      )}
    </OpenDataSummary>
  )
}
