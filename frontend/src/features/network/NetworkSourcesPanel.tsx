import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { labelOf } from '@/lib/labels'
import { EMPTY_VALUE, formatCount, formatDateTime, safeExternalUrl } from '@/lib/format'
import type { NetworkSource } from '@/types/api'

import {
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import {
  DECLARED_IXP_CAPACITY_NOTE,
  EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION,
  NETWORK_ATTRIBUTION,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
  PEERINGDB_ATTRIBUTION_NOTE,
  isNetworkSourcePending,
  networkSourceStatusLabel,
  networkSourceStatusTone,
} from './network'
import { useNetworkSources } from './useNetwork'

function AttributionCell({ source }: { source: NetworkSource }) {
  const attribution = source.attribution?.trim() ?? ''

  if (source.key === 'PEERINGDB') {
    const extra =
      attribution && attribution !== 'PeeringDB' && !attribution.includes('AUP')
        ? attribution
        : null
    return (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="break-words [overflow-wrap:anywhere]">
          {PEERINGDB_ATTRIBUTION_NOTE}
        </span>
        {extra ? (
          <span className="text-xs break-words text-muted-foreground">
            {extra}
          </span>
        ) : null}
      </div>
    )
  }

  if (source.key === 'EUROSTAT_GISCO') {
    const hasBoundaryAttribution = attribution.includes(
      EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION,
    )
    return (
      <div className="flex min-w-0 flex-col gap-0.5">
        {attribution ? (
          <span className="break-words [overflow-wrap:anywhere]">
            {attribution}
          </span>
        ) : null}
        {!hasBoundaryAttribution ? (
          <span className="break-words [overflow-wrap:anywhere]">
            {EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION}
          </span>
        ) : null}
      </div>
    )
  }

  return (
    <span className="break-words [overflow-wrap:anywhere]">
      {attribution || EMPTY_VALUE}
    </span>
  )
}

const sourceColumns: DataTableColumn<NetworkSource>[] = [
  {
    id: 'name',
    header: 'Źródło',
    mobile: 'title',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{source.name}</span>
        <code className="text-xs break-all text-muted-foreground">
          {source.key}
        </code>
      </div>
    ),
  },
  {
    id: 'category',
    header: 'Kategoria',
    mobile: 'meta',
    cell: (source) => labelOf('sourceCategory', source.category),
  },
  {
    id: 'license',
    header: 'Licencja',
    mobile: 'body',
    cell: (source) => (
      <span className="break-words [overflow-wrap:anywhere]">
        {source.license || EMPTY_VALUE}
      </span>
    ),
  },
  {
    id: 'attribution',
    header: 'Atrybucja',
    mobile: 'body',
    cell: (source) => <AttributionCell source={source} />,
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (source) => (
      <div className="flex min-w-0 flex-col items-start gap-1">
        <StatusBadge tone={networkSourceStatusTone(source)}>
          {networkSourceStatusLabel(source)}
        </StatusBadge>
        {source.consent_required ? (
          <span className="text-xs break-words text-muted-foreground">
            Wymagana pisemna zgoda
          </span>
        ) : null}
      </div>
    ),
  },
  {
    id: 'availability',
    header: 'Dane',
    mobile: 'meta',
    cell: (source) =>
      source.data_available ? (
        <StatusBadge tone="success">Dane dostępne</StatusBadge>
      ) : (
        <StatusBadge tone="warning">Brak danych</StatusBadge>
      ),
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'meta',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-0.5 text-xs">
        <span className="break-words">
          {labelOf('dataFreshness', source.data_freshness)}
        </span>
        <span className="break-words text-muted-foreground">
          {`Rekordy: ${formatCount(source.record_count)}`}
        </span>
        <span className="break-words text-muted-foreground">
          {`Ostatnia synchronizacja: ${formatDateTime(source.last_success_at)}`}
        </span>
      </div>
    ),
  },
  {
    id: 'terms',
    header: 'Regulamin',
    mobile: 'body',
    cell: (source) => {
      const href = safeExternalUrl(source.terms_url)
      if (!href) {
        return EMPTY_VALUE
      }

      return (
        <a
          href={href}
          target="_blank"
          rel="noopener noreferrer"
          aria-label={`Regulamin źródła: ${source.name}`}
          className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center inline-flex max-w-full items-center rounded-sm text-sm font-medium text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50 break-words [overflow-wrap:anywhere]"
        >
          Regulamin
        </a>
      )
    },
  },
]

export function NetworkSourcesPanel() {
  const { data, isPending, isError, error, refetch } = useNetworkSources()
  const sources = data?.sources ?? []
  const hasPending = sources.some(isNetworkSourcePending)
  const pendingNoteId = 'network-pending-note'

  return (
    <div data-testid="network-sources" className="flex min-w-0 flex-col gap-4">
      <NetworkSectionHeading>Źródła danych</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote testId="network-noncommercial-note">
          {NETWORK_NONCOMMERCIAL_NOTE}
        </NetworkNote>
        <NetworkNote testId="network-capacity-note">
          {DECLARED_IXP_CAPACITY_NOTE}
        </NetworkNote>
        {hasPending ? (
          <NetworkNote tone="warning" testId={pendingNoteId}>
            {NETWORK_PENDING_NOTE}
          </NetworkNote>
        ) : null}
        <NetworkNote testId="network-attribution">
          {NETWORK_ATTRIBUTION}
        </NetworkNote>
      </div>

      <QueryState
        isPending={isPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać katalogu źródeł sieciowych."
        isEmpty={!isPending && !isError && sources.length === 0}
        loading={<LoadingState variant="table" />}
        empty={<EmptyState title="Brak źródeł danych." />}
      >
        <div data-testid="network-sources-table" className="min-w-0">
          <DataTable
            rows={sources}
            columns={sourceColumns}
            rowKey={(source) => source.key}
            rowTestId={() => 'network-source-row'}
            rowAttributes={(source) => ({ 'data-source-key': source.key })}
            ariaLabel="Źródła danych sieciowych"
          />
        </div>
      </QueryState>
    </div>
  )
}
