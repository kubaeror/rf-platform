import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  workerStatusLabel,
  workerStatusVariant,
} from '@/features/admin/workers/useWorkers'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
  formatPercent,
} from '@/lib/format'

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
    <Card data-testid={testId}>
      <CardHeader className="gap-1">
        <CardTitle className="text-sm font-medium text-muted-foreground">
          {title}
        </CardTitle>
      </CardHeader>
      <CardContent className="flex flex-col gap-1.5 text-sm">
        <p className="text-2xl font-semibold">{value}</p>
        {detail}
      </CardContent>
    </Card>
  )
}

export function BtsQualityPage() {
  const { data, isPending, isError, refetch } = useBtsQuality()

  const totals = data?.totals
  const ratios = data?.ratios
  const freshness = data?.freshness
  const isEmpty = totals !== undefined && totals.canonical_sites === 0
  const isSourceGated =
    data !== undefined &&
    (!data.source.enabled || data.source.license_status !== 'approved')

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

  return (
    <section
      data-testid="admin-bts-quality-page"
      aria-labelledby="admin-bts-quality-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="admin-bts-quality-title" className="text-lg font-semibold">
          Jakość warstwy BTS
        </h2>
        <p className="max-w-2xl text-sm text-muted-foreground">
          Bieżący obraz warstwy pochodnej BTS: dopasowania, pewność, różnice
          położenia i świeżość danych. Widok nie zawiera surowych danych
          źródłowych.
        </p>
      </div>

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać jakości BTS.</p>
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
          Ładowanie jakości BTS…
        </p>
      ) : null}

      {isSourceGated ? (
        <p
          role="status"
          className="rounded-lg border border-border bg-muted/40 p-3 text-sm text-muted-foreground"
        >
          Źródło BTS_MATCH jest wyłączone lub niezatwierdzone — widok pokazuje
          ostatnią warstwę pochodną.
        </p>
      ) : null}

      {isEmpty ? (
        <p
          role="status"
          data-testid="bts-quality-empty"
          className="text-sm text-muted-foreground"
        >
          Brak danych o jakości BTS — matcher nie ma jeszcze danych.
        </p>
      ) : null}

      {data && totals && ratios && freshness ? (
        <>
          <div
            data-testid="bts-quality-totals"
            className="grid gap-3 sm:grid-cols-2 xl:grid-cols-5"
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

          <Card data-testid="bts-quality-freshness">
            <CardContent className="grid gap-4 sm:grid-cols-2">
              <div className="flex flex-col gap-1">
                <p className="text-sm text-muted-foreground">
                  Warstwa BTS odświeżona
                </p>
                <p className="text-lg font-semibold">
                  {formatDateTime(freshness.bts_refreshed_at)}
                </p>
                <p>
                  <Badge variant={freshness.bts_stale ? 'destructive' : 'success'}>
                    {freshness.bts_stale ? 'Nieaktualna' : 'Aktualna'}
                  </Badge>
                </p>
              </div>
              <div className="flex flex-col gap-1">
                <p className="text-sm text-muted-foreground">
                  OpenCelliD — ostatni sukces
                </p>
                <p className="text-lg font-semibold">
                  {formatDateTime(freshness.opencellid_last_success_at)}
                </p>
                <p>
                  <Badge
                    variant={
                      freshness.opencellid_stale ? 'destructive' : 'success'
                    }
                  >
                    {freshness.opencellid_stale
                      ? 'Nieaktualny'
                      : 'Aktualny'}
                  </Badge>
                </p>
              </div>
            </CardContent>
          </Card>

          <section
            data-testid="bts-quality-confidence"
            className="flex flex-col gap-2"
          >
            <h3 className="text-sm font-semibold">
              Rozkład pewności dopasowań
            </h3>
            <div className="overflow-x-auto">
              <div className="rounded-lg border border-border">
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Przedział</TableHead>
                      <TableHead className="text-right">Liczba</TableHead>
                      <TableHead>Udział</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {confidenceBuckets.map((bucket) => (
                      <TableRow key={bucket.label}>
                        <TableCell>{bucket.label}</TableCell>
                        <TableCell className="text-right">
                          {formatCount(bucket.count)}
                        </TableCell>
                        <TableCell className="min-w-48">
                          <div className="h-2 w-full rounded-full bg-muted">
                            <div
                              data-testid="bts-confidence-bar"
                              className="h-2 rounded-full bg-primary"
                              style={{
                                width: `${(bucket.count / Math.max(matchedSites, 1)) * 100}%`,
                              }}
                            />
                          </div>
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </div>
            </div>
          </section>

          <section
            data-testid="bts-quality-location"
            className="flex flex-col gap-2"
          >
            <h3 className="text-sm font-semibold">
              Różnice położenia UKE–OpenCelliD
            </h3>
            <div className="overflow-x-auto">
              <div className="rounded-lg border border-border">
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Przedział</TableHead>
                      <TableHead className="text-right">Liczba</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {locationBuckets.map((bucket) => (
                      <TableRow key={bucket.label}>
                        <TableCell>{bucket.label}</TableCell>
                        <TableCell className="text-right">
                          {formatCount(bucket.count)}
                        </TableCell>
                      </TableRow>
                    ))}
                  </TableBody>
                </Table>
              </div>
            </div>
          </section>

          <section
            data-testid="bts-quality-runs"
            className="flex flex-col gap-2"
          >
            <h3 className="text-sm font-semibold">
              Ostatnie uruchomienia matchera
            </h3>
            <div className="overflow-x-auto">
              <div className="rounded-lg border border-border">
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Status</TableHead>
                      <TableHead>Start</TableHead>
                      <TableHead>Czas</TableHead>
                      <TableHead className="text-right">Widziane</TableHead>
                      <TableHead className="text-right">Zmienione</TableHead>
                      <TableHead>Błąd</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {data.recent_runs.length === 0 ? (
                      <TableRow>
                        <TableCell
                          colSpan={6}
                          className="text-muted-foreground"
                        >
                          Brak uruchomień matchera.
                        </TableCell>
                      </TableRow>
                    ) : (
                      data.recent_runs.map((run, index) => (
                        <TableRow
                          key={`${run.started_at}-${index}`}
                          data-testid="bts-quality-run-row"
                        >
                          <TableCell>
                            <Badge variant={workerStatusVariant(run.status)}>
                              {workerStatusLabel(run.status)}
                            </Badge>
                          </TableCell>
                          <TableCell className="text-muted-foreground">
                            {formatDateTime(run.started_at)}
                          </TableCell>
                          <TableCell className="text-muted-foreground">
                            {formatDuration(run.duration_ms)}
                          </TableCell>
                          <TableCell className="text-right">
                            {formatCount(run.items_seen)}
                          </TableCell>
                          <TableCell className="text-right">
                            {formatCount(run.items_changed)}
                          </TableCell>
                          <TableCell className="max-w-64 whitespace-normal text-muted-foreground">
                            {run.error ?? EMPTY_VALUE}
                          </TableCell>
                        </TableRow>
                      ))
                    )}
                  </TableBody>
                </Table>
              </div>
            </div>
          </section>
        </>
      ) : null}
    </section>
  )
}
