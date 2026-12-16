import type { ReactNode } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList } from '@/components/data/metric-list'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { workerStatusTone } from '@/features/admin/workers/useWorkers'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
  formatPercent,
} from '@/lib/format'
import type { BtsQualityRun } from '@/types/api'

import { AdminEnumBadge } from '../adminLabels'
import { isApprovedLicenseStatus } from './btsOverview'
import { useBtsQuality } from './btsQuality'

function formatDuration(durationMs: number | null): string {
  if (durationMs === null || !Number.isFinite(durationMs)) {
    return EMPTY_VALUE
  }

  if (durationMs < 1000) {
    return `${formatCount(durationMs)} ms`
  }

  return `${formatCount(durationMs / 1000)} s`
}

function QualityCard({
  testId,
  title,
  value,
  detail,
}: {
  testId: string
  title: string
  value: string
  detail?: ReactNode
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <CardTitle
          as="h2"
          className="text-sm font-medium break-words text-muted-foreground"
        >
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-1.5 px-4 text-sm">
        <p className="text-2xl font-semibold">{value}</p>
        {detail}
      </CardContent>
    </Card>
  )
}

function QualitySection({
  testId,
  title,
  children,
}: {
  testId: string
  title: string
  children: ReactNode
}) {
  return (
    <section data-testid={testId} className="min-w-0">
      <Card className="gap-3 py-4">
        <CardHeader className="px-4">
          <CardTitle as="h2" className="text-base font-semibold">
            {title}
          </CardTitle>
        </CardHeader>
        <CardContent className="min-w-0 px-4">{children}</CardContent>
      </Card>
    </section>
  )
}

export function BtsQualityPage() {
  const { data, isPending, isError, error, refetch } = useBtsQuality()

  const totals = data?.totals
  const ratios = data?.ratios
  const freshness = data?.freshness
  const isEmpty = totals !== undefined && totals.canonical_sites === 0
  const isSourceGated =
    data !== undefined &&
    (!data.source.enabled ||
      !isApprovedLicenseStatus(data.source.license_status))

  const confidenceBuckets =
    data !== undefined
      ? [
          { label: '0–19', count: data.confidence.under_20 },
          { label: '20–39', count: data.confidence.from_20_to_39 },
          { label: '40–59', count: data.confidence.from_40_to_59 },
          { label: '60–79', count: data.confidence.from_60_to_79 },
          { label: '80–100', count: data.confidence.from_80_to_100 },
        ]
      : []
  const matchedSites = totals?.matched_sites ?? 0

  const locationBuckets =
    data !== undefined
      ? [
          { label: 'poniżej 100 m', count: data.location_delta.under_100_m },
          { label: '100–499 m', count: data.location_delta.from_100_to_499_m },
          { label: '500–999 m', count: data.location_delta.from_500_to_999_m },
          {
            label: '1000 m i więcej',
            count: data.location_delta.at_least_1000_m,
          },
          { label: 'brak punktu', count: data.location_delta.unknown },
        ]
      : []

  const confidenceColumns: DataTableColumn<{ label: string; count: number }>[] = [
    {
      id: 'range',
      header: 'Przedział',
      mobile: 'title',
      cell: (bucket) => (
        <span className="font-medium break-words">{bucket.label}</span>
      ),
    },
    {
      id: 'count',
      header: 'Liczba',
      align: 'right',
      mobile: 'meta',
      cell: (bucket) => formatCount(bucket.count),
    },
    {
      id: 'share',
      header: 'Udział',
      mobile: 'body',
      cell: (bucket) => (
        <div className="h-2 w-full rounded-full bg-muted">
          <div
            data-testid="bts-confidence-bar"
            className="h-2 rounded-full bg-primary"
            style={{
              width: `${(bucket.count / Math.max(matchedSites, 1)) * 100}%`,
            }}
          />
        </div>
      ),
    },
  ]

  const locationColumns: DataTableColumn<{ label: string; count: number }>[] = [
    {
      id: 'range',
      header: 'Przedział',
      mobile: 'title',
      cell: (bucket) => (
        <span className="font-medium break-words">{bucket.label}</span>
      ),
    },
    {
      id: 'count',
      header: 'Liczba',
      align: 'right',
      mobile: 'meta',
      cell: (bucket) => formatCount(bucket.count),
    },
  ]

  const runColumns: DataTableColumn<BtsQualityRun>[] = [
    {
      id: 'status',
      header: 'Status',
      mobile: 'title',
      cell: (run) => (
        <AdminEnumBadge
          group="workerStatus"
          value={run.status}
          tone={workerStatusTone(run.status)}
        />
      ),
    },
    {
      id: 'startedAt',
      header: 'Start',
      mobile: 'meta',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDateTime(run.started_at)}
        </span>
      ),
    },
    {
      id: 'duration',
      header: 'Czas',
      mobile: 'meta',
      cell: (run) => (
        <span className="text-muted-foreground">
          {formatDuration(run.duration_ms)}
        </span>
      ),
    },
    {
      id: 'seen',
      header: 'Widziane',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.items_seen),
    },
    {
      id: 'changed',
      header: 'Zmienione',
      align: 'right',
      mobile: 'body',
      cell: (run) => formatCount(run.items_changed),
    },
    {
      id: 'error',
      header: 'Błąd',
      mobile: 'body',
      cell: (run) =>
        run.error ? (
          <details className="min-w-0">
            <summary className="pointer-coarse:min-h-11 cursor-pointer text-xs text-destructive">
              Pokaż szczegóły błędu
            </summary>
            <p className="mt-1 min-w-0 text-xs break-words text-muted-foreground">
              {run.error}
            </p>
          </details>
        ) : (
          <span className="text-muted-foreground">{EMPTY_VALUE}</span>
        ),
    },
  ]

  const queryPending = isPending && !data
  const queryError = isError && !data
  const queryEmpty = !isPending && !isError && isEmpty

  return (
    <section
      data-testid="admin-bts-quality-page"
      aria-label="Jakość warstwy BTS"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Jakość warstwy BTS"
        description="Bieżący obraz warstwy pochodnej BTS: dopasowania, pewność, różnice położenia i świeżość danych. Widok nie zawiera surowych danych źródłowych."
      />

      {isSourceGated ? (
        <p
          role="status"
          className="max-w-3xl rounded-xl border border-border bg-muted/40 p-3 text-sm break-words text-muted-foreground"
        >
          Źródło dopasowania BTS jest wyłączone lub niezatwierdzone — widok
          pokazuje ostatnią warstwę pochodną.
        </p>
      ) : null}

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać jakości BTS."
        isEmpty={queryEmpty}
        loading={<LoadingState variant="cards" />}
        empty={
          <div data-testid="bts-quality-empty">
            <EmptyState
              title="Brak danych o jakości BTS"
              description="Dopasowywanie BTS nie ma jeszcze danych do pokazania."
            />
          </div>
        }
      >
        {data && totals && ratios && freshness ? (
          <div className="flex min-w-0 flex-col gap-4">
            {isError ? (
              <ErrorState
                message={apiErrorMessage(
                  error,
                  'Nie udało się odświeżyć jakości BTS. Pokazuję ostatnie znane dane.',
                )}
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            <div
              data-testid="bts-quality-totals"
              className="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-5"
            >
              <QualityCard
                testId="bts-quality-card-canonical"
                title="Zespoły BTS"
                value={formatCount(totals.canonical_sites)}
              />
              <QualityCard
                testId="bts-quality-card-matched"
                title="Dopasowane"
                value={formatCount(totals.matched_sites)}
                detail={
                  <p className="text-sm text-muted-foreground">
                    {formatPercent(ratios.matched_pct)}
                  </p>
                }
              />
              <QualityCard
                testId="bts-quality-card-ambiguous"
                title="Niejednoznaczne"
                value={formatCount(totals.ambiguous_sites)}
                detail={
                  <p className="text-sm text-muted-foreground">
                    {formatPercent(ratios.ambiguous_pct)}
                  </p>
                }
              />
              <QualityCard
                testId="bts-quality-card-unmatched"
                title="Niedopasowane"
                value={formatCount(
                  totals.uke_only_sites + totals.opencellid_only_sites,
                )}
                detail={
                  <p className="text-sm text-muted-foreground">
                    {formatPercent(ratios.unmatched_pct)}
                  </p>
                }
              />
              <QualityCard
                testId="bts-quality-card-opencellid"
                title="Komórki OpenCelliD"
                value={formatCount(totals.opencellid_cells_active)}
                detail={
                  <p className="text-sm text-muted-foreground">
                    Nieaktualne komórki:{' '}
                    {formatCount(freshness.opencellid_stale_cells)}
                  </p>
                }
              />
            </div>

            <Card
              data-testid="bts-quality-freshness"
              className="min-w-0 gap-3 py-4"
            >
              <CardHeader className="px-4">
                <CardTitle as="h2" className="text-base font-semibold">
                  Świeżość danych
                </CardTitle>
              </CardHeader>
              <CardContent className="min-w-0 px-4">
                <MetricList
                  columns={2}
                  items={[
                    {
                      label: 'Warstwa BTS odświeżona',
                      value: formatDateTime(freshness.bts_refreshed_at),
                      hint: (
                        <StatusBadge
                          tone={freshness.bts_stale ? 'danger' : 'success'}
                        >
                          {freshness.bts_stale ? 'Nieaktualna' : 'Aktualna'}
                        </StatusBadge>
                      ),
                    },
                    {
                      label: 'OpenCelliD — ostatni sukces',
                      value: formatDateTime(freshness.opencellid_last_success_at),
                      hint: (
                        <StatusBadge
                          tone={freshness.opencellid_stale ? 'danger' : 'success'}
                        >
                          {freshness.opencellid_stale
                            ? 'Nieaktualny'
                            : 'Aktualny'}
                        </StatusBadge>
                      ),
                    },
                  ]}
                />
              </CardContent>
            </Card>

            <QualitySection
              testId="bts-quality-confidence"
              title="Rozkład pewności dopasowań"
            >
              <DataTable
                rows={confidenceBuckets}
                columns={confidenceColumns}
                rowKey={(bucket) => bucket.label}
                ariaLabel="Rozkład pewności dopasowań"
              />
            </QualitySection>

            <QualitySection
              testId="bts-quality-location"
              title="Różnice położenia UKE–OpenCelliD"
            >
              <DataTable
                rows={locationBuckets}
                columns={locationColumns}
                rowKey={(bucket) => bucket.label}
                ariaLabel="Różnice położenia UKE–OpenCelliD"
              />
            </QualitySection>

            <QualitySection
              testId="bts-quality-runs"
              title="Ostatnie uruchomienia dopasowywania BTS"
            >
              <DataTable
                rows={data.recent_runs}
                columns={runColumns}
                rowKey={(run, index) => `${run.started_at}-${index}`}
                rowTestId={() => 'bts-quality-run-row'}
                ariaLabel="Ostatnie uruchomienia dopasowywania BTS"
                empty={
                  <EmptyState title="Brak uruchomień dopasowywania BTS." />
                }
              />
            </QualitySection>
          </div>
        ) : null}
      </QueryState>
    </section>
  )
}
