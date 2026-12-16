import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList } from '@/components/data/metric-list'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge, type StatusTone } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  workerStatusTone,
} from '@/features/admin/workers/useWorkers'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'

import { AdminEnumBadge, RawCode, SourceIdentifier } from '../adminLabels'
import { useBtsOverview } from './btsOverview'

function normalizeLicenseStatus(status: string | null): string | null {
  return status ? status.toLowerCase() : null
}

function licenseTone(status: string | null): StatusTone {
  const normalized = normalizeLicenseStatus(status)
  if (normalized === 'approved') {
    return 'success'
  }
  if (normalized === 'pending') {
    return 'warning'
  }
  if (normalized === 'rejected') {
    return 'danger'
  }
  return 'neutral'
}

function sourceTone(
  enabled: boolean,
  licenseStatus: string | null,
): StatusTone {
  if (!enabled) {
    return 'neutral'
  }
  if (normalizeLicenseStatus(licenseStatus) === 'approved') {
    return 'success'
  }
  if (normalizeLicenseStatus(licenseStatus) === 'rejected') {
    return 'danger'
  }
  return 'warning'
}

/**
 * The source is only visibly "enabled" when gated on: enabled in the catalog
 * AND with an approved licence. An enabled source whose licence is still
 * pending or rejected must not read as plain "Włączone".
 */
function sourceBadgeLabel(
  enabled: boolean,
  licenseStatus: string | null,
): string {
  const normalized = normalizeLicenseStatus(licenseStatus)
  if (!enabled) {
    return 'Wyłączone'
  }
  if (normalized === 'approved') {
    return 'Włączone'
  }
  if (normalized === 'pending') {
    return 'Włączone, oczekuje na licencję'
  }
  if (normalized === 'rejected') {
    return 'Włączone, licencja odrzucona'
  }
  return 'Włączone, licencja niezatwierdzona'
}

function OverviewCard({
  testId,
  title,
  children,
}: {
  testId: string
  title: string
  children: ReactNode
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-3 py-4">
      <CardHeader className="px-4">
        <CardTitle
          as="h2"
          className="text-sm font-medium break-words text-muted-foreground"
        >
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-3 px-4 text-sm">
        {children}
      </CardContent>
    </Card>
  )
}

export function BtsAdminPage() {
  const { data, isPending, isError, error, refetch } = useBtsOverview()

  const counts = data?.counts
  const worker = data?.worker
  const isEmpty =
    data !== undefined &&
    worker !== undefined &&
    counts !== undefined &&
    !worker.has_run &&
    counts.bts_canonical_sites === 0 &&
    counts.bts_matched_sites === 0 &&
    counts.bts_ambiguous_sites === 0 &&
    counts.opencellid_cells === 0

  const queryPending = isPending && !data
  const queryError = isError && !data

  return (
    <section
      data-testid="admin-bts-overview-page"
      aria-label="Przegląd BTS"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Przegląd BTS"
        description="Źródło dopasowania BTS, usługa dopasowywania BTS oraz liczba zweryfikowanych zespołów BTS. Strona pokazuje wyłącznie podsumowanie — bez surowych danych źródłowych."
        actions={
          <>
            <Button asChild variant="outline">
              <Link to="/admin/bts/operator-aliases">Aliasy operatorów</Link>
            </Button>
            <Button asChild variant="outline">
              <Link to="/admin/bts/review-queue">Kolejka przeglądu</Link>
            </Button>
            <Button asChild variant="outline">
              <Link to="/admin/bts/quality">Jakość dopasowań</Link>
            </Button>
          </>
        }
      />

      <QueryState
        isPending={queryPending}
        isError={queryError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać przeglądu BTS."
        isEmpty={!isPending && !isError && isEmpty}
        loading={<LoadingState variant="cards" />}
        empty={
          <div data-testid="bts-overview-empty">
            <EmptyState
              title="Dopasowywanie BTS nie wykonało jeszcze żadnego przebiegu"
              description="Warstwa BTS jest pusta. Pierwsze dane pojawią się po pierwszym uruchomieniu dopasowywania BTS."
            />
          </div>
        }
      >
        {data && worker && counts ? (
          <div className="flex min-w-0 flex-col gap-3">
            {isError ? (
              <ErrorState
                message={apiErrorMessage(
                  error,
                  'Nie udało się odświeżyć przeglądu BTS. Pokazuję ostatnie znane dane.',
                )}
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            <div className="grid min-w-0 gap-3 sm:grid-cols-2 xl:grid-cols-3">
              <OverviewCard
                testId="bts-overview-source-card"
                title="Źródło dopasowania BTS"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <StatusBadge
                    tone={sourceTone(
                      data.source.enabled,
                      data.source.license_status,
                    )}
                  >
                    {sourceBadgeLabel(
                      data.source.enabled,
                      data.source.license_status,
                    )}
                  </StatusBadge>
                </div>
                <MetricList
                  columns={1}
                  items={[
                    {
                      label: 'Klucz źródła',
                      value: <SourceIdentifier value={data.source.key} />,
                    },
                    {
                      label: 'Licencja',
                      value: (
                        <AdminEnumBadge
                          group="licenseStatus"
                          value={data.source.license_status}
                          tone={licenseTone(data.source.license_status)}
                        />
                      ),
                    },
                  ]}
                />
              </OverviewCard>

              <OverviewCard
                testId="bts-overview-worker-card"
                title="Dopasowywanie BTS"
              >
                <div className="flex flex-wrap items-center gap-2">
                  <AdminEnumBadge
                    group="workerStatus"
                    value={worker.status}
                    tone={workerStatusTone(worker.status)}
                  />
                </div>
                <MetricList
                  columns={1}
                  items={[
                    {
                      label: 'Proces',
                      value: worker.enabled ? 'Włączony' : 'Wyłączony',
                      hint: (
                        <span className="inline-flex min-w-0 flex-wrap items-center gap-1">
                          Identyfikator techniczny:
                          <RawCode>{worker.worker}</RawCode>
                        </span>
                      ),
                    },
                  ]}
                />
              </OverviewCard>

              <OverviewCard
                testId="bts-overview-runs-card"
                title="Uruchomienia dopasowywania BTS"
              >
                <MetricList
                  columns={1}
                  items={[
                    {
                      label: 'Ostatnie uruchomienie',
                      value: formatDateTime(
                        worker.last_finished_at ?? worker.last_started_at,
                      ),
                    },
                    {
                      label: 'Ostatni sukces dopasowywania BTS',
                      value: formatDateTime(data.last_matcher_success_at),
                    },
                    {
                      label: 'Ostatnia awaria dopasowywania BTS',
                      value: formatDateTime(data.last_matcher_failure_at),
                    },
                  ]}
                />
                {worker.last_error ? (
                  <details
                    data-testid="bts-overview-last-error"
                    className="min-w-0 rounded-lg border border-destructive/30 bg-destructive/5 p-3"
                  >
                    <summary className="pointer-coarse:min-h-11 cursor-pointer text-sm font-medium text-destructive">
                      Ostatni błąd dopasowywania BTS (szczegóły)
                    </summary>
                    <p className="mt-2 min-w-0 text-xs break-words text-muted-foreground">
                      {worker.last_error}
                    </p>
                  </details>
                ) : (
                  <p className="text-xs text-muted-foreground">
                    Brak ostatniego błędu dopasowywania BTS.
                  </p>
                )}
              </OverviewCard>

              <OverviewCard testId="bts-overview-counts-card" title="Warstwa BTS">
                <p className="text-2xl font-semibold">
                  {formatCount(counts.bts_canonical_sites)}
                </p>
                <MetricList
                  columns={1}
                  items={[
                    {
                      label: 'Dopasowane',
                      value: formatCount(counts.bts_matched_sites),
                    },
                    {
                      label: 'Wymagają weryfikacji',
                      value: formatCount(counts.bts_ambiguous_sites),
                    },
                    {
                      label: 'Komórki OpenCelliD',
                      value: formatCount(counts.opencellid_cells),
                    },
                  ]}
                />
              </OverviewCard>

              <OverviewCard
                testId="bts-overview-admin-card"
                title="Decyzje administratora"
              >
                <MetricList
                  columns={1}
                  items={[
                    {
                      label: 'Aktywne nadpisania',
                      value: formatCount(data.active_overrides),
                    },
                    {
                      label: 'Aktywne aliasy (MCC 260)',
                      value: formatCount(data.active_operator_aliases),
                    },
                  ]}
                />
                <div className="flex min-w-0 flex-wrap gap-2">
                  <Button asChild variant="ghost" size="sm">
                    <Link to="/admin/bts/review-queue">Kolejka przeglądu</Link>
                  </Button>
                  <Button asChild variant="ghost" size="sm">
                    <Link to="/admin/bts/operator-aliases">
                      Aliasy operatorów
                    </Link>
                  </Button>
                </div>
              </OverviewCard>
            </div>
          </div>
        ) : (
          <p className="text-sm text-muted-foreground">{EMPTY_VALUE}</p>
        )}
      </QueryState>
    </section>
  )
}
