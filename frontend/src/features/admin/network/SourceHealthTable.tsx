import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
  safeExternalUrl,
} from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { NetworkSourceHealth } from '@/types/api'

import { formatElapsedSeconds } from '../data-status/useDataStatus'
import { sourceFreshnessLabel } from '../sources/useSources'
import { useNetworkAdminOverview } from './useNetworkAdmin'

const FRESHNESS_LABELS: Record<string, string> = {
  FRESH: 'Świeże',
  STALE: 'Nieaktualne',
  UNKNOWN: 'Nieznana',
}

const FRESHNESS_TONES: Record<string, StatusTone> = {
  FRESH: 'success',
  STALE: 'warning',
  UNKNOWN: 'neutral',
}

function freshnessLabel(status: string): string {
  // Polish "świeżość" is feminine; keep UNKNOWN and the fallback identical.
  return FRESHNESS_LABELS[status] ?? 'Nieznana'
}

function freshnessTone(status: string): StatusTone {
  return FRESHNESS_TONES[status] ?? 'neutral'
}

function freshnessProgress(source: NetworkSourceHealth): number {
  if (source.freshness_status !== 'FRESH') {
    return 0
  }
  if (
    source.age_seconds === null ||
    source.stale_after_secs === null ||
    source.stale_after_secs <= 0
  ) {
    return 0
  }
  const remaining = 100 - (source.age_seconds / source.stale_after_secs) * 100
  return Math.max(0, Math.min(100, Math.round(remaining)))
}

function enabledLabel(enabled: boolean): string {
  return enabled ? 'Włączone' : 'Wyłączone'
}

function licenseStatusLabel(status: string): string {
  switch (status.toLowerCase()) {
    case 'approved':
      return 'Zatwierdzona'
    case 'pending':
      return 'Oczekuje'
    case 'rejected':
      return 'Odrzucona'
    default:
      return 'Nieznana'
  }
}

function licenseStatusTone(status: string): StatusTone {
  switch (status.toLowerCase()) {
    case 'approved':
      return 'success'
    case 'pending':
      return 'warning'
    case 'rejected':
      return 'danger'
    default:
      return 'neutral'
  }
}

function SummaryCard({
  label,
  value,
  testId,
}: {
  label: string
  value: string
  testId: string
}) {
  return (
    <Card className="min-w-0 gap-1 py-4">
      <CardHeader className="px-4">
        <CardTitle className="text-xs font-medium break-words text-muted-foreground">
          {label}
        </CardTitle>
      </CardHeader>
      <CardContent className="px-4">
        <p
          data-testid={testId}
          className="text-2xl font-semibold break-words tabular-nums"
        >
          {value}
        </p>
      </CardContent>
    </Card>
  )
}

const columns: DataTableColumn<NetworkSourceHealth>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium break-words">{source.name}</span>
        <code className="text-xs break-all text-muted-foreground">
          {source.key}
        </code>
        <Badge variant="outline" className="w-fit break-words">
          {labelOf('sourceCategory', source.category)}
        </Badge>
      </div>
    ),
  },
  {
    id: 'state',
    header: 'Stan i licencja',
    mobile: 'meta',
    cell: (source) => (
      <div className="flex min-w-0 flex-wrap items-center gap-1">
        <StatusBadge tone={source.enabled ? 'success' : 'neutral'}>
          {enabledLabel(source.enabled)}
        </StatusBadge>
        <StatusBadge tone={licenseStatusTone(source.license_status)}>
          {`Licencja: ${licenseStatusLabel(source.license_status)}`}
        </StatusBadge>
        {source.consent_required ? (
          <StatusBadge tone="warning">Wymagana zgoda</StatusBadge>
        ) : null}
        <StatusBadge tone={source.data_available ? 'success' : 'neutral'}>
          {source.data_available ? 'Dane dostępne' : 'Brak danych'}
        </StatusBadge>
      </div>
    ),
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'body',
    cell: (source) => {
      const percent = freshnessProgress(source)
      return (
        <div className="flex min-w-0 w-full max-w-48 flex-col gap-1.5">
          <StatusBadge
            tone={freshnessTone(source.freshness_status)}
            className="w-fit"
            data-freshness-status={source.freshness_status}
          >
            {freshnessLabel(source.freshness_status)}
          </StatusBadge>
          <div
            role="progressbar"
            aria-label={`Świeżość ${source.name}`}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={percent}
            data-testid={`freshness-progress-${source.key}`}
            className="h-2 w-full min-w-16 overflow-hidden rounded-full bg-muted"
          >
            <div
              className="h-2 rounded-full bg-primary"
              style={{ width: `${percent}%` }}
            />
          </div>
        </div>
      )
    },
  },
  {
    id: 'lastSuccess',
    header: 'Ostatni sukces',
    mobile: 'meta',
    cell: (source) => (
      <div className="flex min-w-0 flex-col gap-0.5 text-xs text-muted-foreground">
        <span className="break-words">
          {formatDateTime(source.last_success_at)}
        </span>
        <span>
          {`Wiek: ${formatElapsedSeconds(source.age_seconds)} · odświeżanie: ${sourceFreshnessLabel(source.data_freshness)}`}
        </span>
      </div>
    ),
  },
  {
    id: 'records',
    header: 'Rekordy',
    mobile: 'meta',
    align: 'right',
    cell: (source) => (
      <span className="tabular-nums">{formatCount(source.record_count)}</span>
    ),
  },
  {
    id: 'license',
    header: 'Licencja, atrybucja i warunki',
    mobile: 'body',
    cell: (source) => {
      const termsHref = safeExternalUrl(source.terms_url)
      const notes = source.notes?.trim()
      return (
        <div className="flex min-w-0 flex-col gap-1 text-xs text-muted-foreground">
          <span className="break-words">
            {`Licencja: ${source.license?.trim() || EMPTY_VALUE}`}
          </span>
          <span className="break-words [overflow-wrap:anywhere]">
            {`Atrybucja: ${source.attribution?.trim() || EMPTY_VALUE}`}
          </span>
          {termsHref ? (
            <a
              href={termsHref}
              target="_blank"
              rel="noopener noreferrer"
              aria-label={`Warunki użycia: ${source.name}`}
              className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex w-fit max-w-full items-center rounded-sm font-medium break-words text-primary underline underline-offset-4 outline-none hover:text-primary/80 focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              Warunki użycia
            </a>
          ) : null}
          {notes ? (
            <span className="break-words [overflow-wrap:anywhere]">
              {notes}
            </span>
          ) : null}
        </div>
      )
    },
  },
]

export function SourceHealthTable() {
  const { data, isPending, isError, error, refetch } =
    useNetworkAdminOverview()
  const sources = data?.sources ?? []
  const queryPending = isPending && !data
  const queryError = isError && !data

  return (
    <section
      data-testid="network-admin-sources"
      aria-labelledby="network-admin-sources-heading"
      className="flex min-w-0 flex-col gap-4"
    >
      <h2
        id="network-admin-sources-heading"
        className="text-lg font-semibold tracking-tight text-foreground break-words"
      >
        Źródła i świeżość
      </h2>

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać stanu źródeł sieciowych."
        isEmpty={!queryPending && !queryError && sources.length === 0}
        loading={<LoadingState variant="table" />}
        empty={
          <EmptyState
            title="Brak źródeł sieciowych"
            description="Katalog źródeł sieciowych jest pusty lub nie zawiera jeszcze wpisów."
          />
        }
      >
        {data ? (
          <div className="flex min-w-0 flex-col gap-4">
            {isError ? (
              <ErrorState
                message={apiErrorMessage(
                  error,
                  'Nie udało się odświeżyć stanu źródeł. Pokazuję ostatnie znane dane.',
                )}
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            <p className="text-xs break-words text-muted-foreground">
              {`Stan wygenerowano: ${formatDateTime(data.generated_at)}. `}
              Widok zawiera wyłącznie bezpieczne metadane jakości, licencji i
              świeżości — bez surowych danych, zgód i sekretów.
            </p>

            <div className="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-3">
              <SummaryCard
                label="Konflikty do przeglądu"
                value={formatCount(data.conflicts_count)}
                testId="network-admin-conflicts-count"
              />
              <SummaryCard
                label="Aktywne reguły korekty"
                value={formatCount(data.rules_count)}
                testId="network-admin-rules-count"
              />
              <SummaryCard
                label="Źródła w katalogu"
                value={formatCount(data.sources.length)}
                testId="network-admin-sources-count"
              />
            </div>

            <div data-testid="network-source-health-table" className="min-w-0">
              <DataTable
                rows={data.sources}
                columns={columns}
                rowKey={(source) => source.key}
                rowTestId={(source) => `network-source-health-${source.key}`}
                ariaLabel="Źródła sieciowe i świeżość"
              />
            </div>
          </div>
        ) : null}
      </QueryState>
    </section>
  )
}
