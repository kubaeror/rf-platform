import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import { useQuery } from '@tanstack/react-query'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { workerStatusLabel } from '@/features/admin/workers/useWorkers'
import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BtsOverviewResponse } from '@/types/api'

export const BTS_OVERVIEW_QUERY_KEY = ['admin-bts-overview'] as const

const OVERVIEW_URI = '/api/v1/admin/bts/overview'

const LICENSE_LABELS: Record<string, string> = {
  approved: 'Zatwierdzona',
  pending: 'Oczekująca',
  rejected: 'Odrzucona',
}

function licenseLabel(status: string | null): string {
  if (!status) {
    return EMPTY_VALUE
  }
  return LICENSE_LABELS[status] ?? status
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
  if (!enabled) {
    return 'Wyłączone'
  }
  if (licenseStatus === 'approved') {
    return 'Włączone'
  }
  if (licenseStatus === 'pending') {
    return 'Włączone, oczekuje na licencję'
  }
  if (licenseStatus === 'rejected') {
    return 'Włączone, licencja odrzucona'
  }
  return 'Włączone, licencja niezatwierdzona'
}

/** The read-only D19 overview snapshot for the admin BTS page. */
export function useBtsOverview() {
  return useQuery<BtsOverviewResponse>({
    queryKey: BTS_OVERVIEW_QUERY_KEY,
    queryFn: ({ signal }) =>
      apiFetch<BtsOverviewResponse>(OVERVIEW_URI, { signal }),
  })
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
    <Card data-testid={testId}>
      <CardHeader className="gap-1">
        <CardTitle className="text-sm font-medium text-muted-foreground">
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-1.5 text-sm">
        {children}
      </CardContent>
    </Card>
  )
}

function DetailLine({ label, value }: { label: string; value: string }) {
  return (
    <p>
      <span className="text-muted-foreground">{label}: </span>
      <span>{value}</span>
    </p>
  )
}

export function BtsAdminPage() {
  const { data, isPending, isError, refetch } = useBtsOverview()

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

  return (
    <section
      data-testid="admin-bts-overview-page"
      aria-labelledby="admin-bts-overview-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-bts-overview-title" className="text-lg font-semibold">
          Przegląd BTS
        </h2>
        <p className="max-w-2xl text-sm text-muted-foreground">
          Źródło BTS_MATCH, worker matchera BTS oraz liczba zweryfikowanych
          zespołów BTS. Strona pokazuje wyłącznie podsumowanie — bez surowych
          danych źródłowych.
        </p>
      </div>

      <div className="flex flex-wrap gap-2">
        <Button asChild variant="outline" size="sm">
          <Link to="/admin/bts/operator-aliases">Aliasy operatorów</Link>
        </Button>
        <Button asChild variant="outline" size="sm">
          <Link to="/admin/bts/review-queue">Kolejka przeglądu</Link>
        </Button>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać przeglądu BTS.</p>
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
          Ładowanie przeglądu BTS…
        </p>
      ) : null}

      {isEmpty ? (
        <p
          role="status"
          data-testid="bts-overview-empty"
          className="text-sm text-muted-foreground"
        >
          Matcher BTS jeszcze nie wykonał żadnego uruchomienia — warstwa BTS
          jest pusta. Pierwsze dane pojawią się po pierwszym przebiegu
          matchera.
        </p>
      ) : null}

      {data ? (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3">
          <OverviewCard testId="bts-overview-source-card" title="Źródło BTS_MATCH">
            <p>
              <Badge
                variant={
                  data.source.enabled &&
                  data.source.license_status === 'approved'
                    ? 'secondary'
                    : 'outline'
                }
              >
                {sourceBadgeLabel(
                  data.source.enabled,
                  data.source.license_status,
                )}
              </Badge>
            </p>
            <DetailLine
              label="Licencja"
              value={licenseLabel(data.source.license_status)}
            />
          </OverviewCard>

          <OverviewCard
            testId="bts-overview-worker-card"
            title="Matcher BTS (bts-matcher)"
          >
            <p>
              <Badge
                variant={worker?.status === 'FAILED' ? 'destructive' : 'secondary'}
              >
                {worker ? workerStatusLabel(worker.status) : EMPTY_VALUE}
              </Badge>
            </p>
            <DetailLine
              label="Worker"
              value={worker?.enabled ? 'Włączony' : 'Wyłączony'}
            />
          </OverviewCard>

          <OverviewCard
            testId="bts-overview-runs-card"
            title="Uruchomienia matchera"
          >
            <DetailLine
              label="Ostatnie uruchomienie"
              value={formatDateTime(
                worker?.last_finished_at ?? worker?.last_started_at,
              )}
            />
            <DetailLine
              label="Ostatni sukces matchera"
              value={formatDateTime(data.last_matcher_success_at)}
            />
            <DetailLine
              label="Ostatnia awaria matchera"
              value={formatDateTime(data.last_matcher_failure_at)}
            />
            <DetailLine
              label="Ostatni błąd matchera"
              value={worker?.last_error ?? EMPTY_VALUE}
            />
          </OverviewCard>

          <OverviewCard testId="bts-overview-counts-card" title="Warstwa BTS">
            <p className="text-2xl font-semibold">
              {formatCount(counts?.bts_canonical_sites)}
            </p>
            <DetailLine
              label="Dopasowane"
              value={formatCount(counts?.bts_matched_sites)}
            />
            <DetailLine
              label="Wymagają weryfikacji"
              value={formatCount(counts?.bts_ambiguous_sites)}
            />
            <DetailLine
              label="Komórki OpenCelliD"
              value={formatCount(counts?.opencellid_cells)}
            />
          </OverviewCard>

          <OverviewCard
            testId="bts-overview-admin-card"
            title="Decyzje administratora"
          >
            <DetailLine
              label="Aktywne nadpisania"
              value={formatCount(data.active_overrides)}
            />
            <DetailLine
              label="Aktywne aliasy operatorów"
              value={formatCount(data.active_operator_aliases)}
            />
            <div className="mt-1 flex flex-wrap gap-2">
              <Button asChild variant="ghost" size="sm">
                <Link to="/admin/bts/review-queue">Kolejka przeglądu</Link>
              </Button>
              <Button asChild variant="ghost" size="sm">
                <Link to="/admin/bts/operator-aliases">Aliasy operatorów</Link>
              </Button>
            </div>
          </OverviewCard>
        </div>
      ) : null}
    </section>
  )
}
