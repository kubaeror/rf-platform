import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { formatCount, formatDateTime } from '@/lib/format'
import type {
  BandCoverage,
  CoverageResponse,
  OperatorCoverage,
  RegionCoverage,
  SourceFreshness,
} from '@/types/api'

import { coverageBarPercent, formatCoveragePercent } from './analytics'
import { useCoverage } from './useAnalytics'

function StatCard({
  label,
  value,
  hint,
  testId,
  warn = false,
}: {
  label: string
  value: ReactNode
  hint?: string
  testId: string
  warn?: boolean
}) {
  return (
    <div
      data-testid={testId}
      className="flex flex-col gap-1 rounded-lg border border-border bg-card p-3"
    >
      <span className="text-xs tracking-wide text-muted-foreground uppercase">
        {label}
      </span>
      <span
        className={
          warn
            ? 'text-2xl font-semibold text-destructive'
            : 'text-2xl font-semibold'
        }
      >
        {value}
      </span>
      {hint ? (
        <span className="text-xs text-muted-foreground">{hint}</span>
      ) : null}
    </div>
  )
}

function Bar({ percent }: { percent: number }) {
  return (
    <span
      aria-hidden="true"
      className="block h-1.5 min-w-24 overflow-hidden rounded-full bg-muted"
    >
      <span
        className="block h-full rounded-full bg-primary"
        style={{ width: `${percent}%` }}
      />
    </span>
  )
}

function BandsTable({
  rows,
  maxChannels,
}: {
  rows: BandCoverage[]
  maxChannels: number
}) {
  return (
    <Table data-testid="analytics-bands">
      <TableHeader>
        <TableRow>
          <TableHead>Pasmo</TableHead>
          <TableHead className="text-right">Stacje</TableHead>
          <TableHead className="text-right">Kanały</TableHead>
          <TableHead className="w-40">Udział kanałów</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <TableRow key={row.band} data-testid="analytics-band-row">
            <TableCell className="font-medium">{row.band}</TableCell>
            <TableCell className="text-right">
              {formatCount(row.stations)}
            </TableCell>
            <TableCell className="text-right">
              {formatCount(row.channels)}
            </TableCell>
            <TableCell>
              <div className="flex items-center gap-2">
                <Bar percent={coverageBarPercent(row.channels, maxChannels)} />
                <span className="w-12 text-right text-xs text-muted-foreground">
                  {formatCoveragePercent(row.channels, maxChannels * 100)}
                </span>
              </div>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

function OperatorsTable({ rows }: { rows: OperatorCoverage[] }) {
  return (
    <Table data-testid="analytics-operators">
      <TableHeader>
        <TableRow>
          <TableHead>Operator</TableHead>
          <TableHead className="text-right">Stacje</TableHead>
          <TableHead className="text-right">Kanały</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <TableRow key={row.operator}>
            <TableCell className="font-medium">{row.operator}</TableCell>
            <TableCell className="text-right">
              {formatCount(row.stations)}
            </TableCell>
            <TableCell className="text-right">
              {formatCount(row.channels)}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

function RegionsTable({ rows }: { rows: RegionCoverage[] }) {
  return (
    <Table data-testid="analytics-regions">
      <TableHeader>
        <TableRow>
          <TableHead>TERYT</TableHead>
          <TableHead>Województwo</TableHead>
          <TableHead className="text-right">Stacje</TableHead>
          <TableHead className="text-right">Geolokalizacja</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <TableRow key={row.teryt_code ?? 'unassigned'}>
            <TableCell className="font-mono text-xs">
              {row.teryt_code ?? '—'}
            </TableCell>
            <TableCell className="font-medium">{row.name}</TableCell>
            <TableCell className="text-right">
              {formatCount(row.stations)}
            </TableCell>
            <TableCell className="text-right">
              {formatCoveragePercent(row.geolocated, row.stations)}
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

function FreshnessTable({ rows }: { rows: SourceFreshness[] }) {
  if (rows.length === 0) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        Brak źródeł workerów z zapisanym przebiegiem.
      </p>
    )
  }

  return (
    <Table data-testid="analytics-freshness">
      <TableHeader>
        <TableRow>
          <TableHead>Źródło</TableHead>
          <TableHead>Świeżość</TableHead>
          <TableHead>Ostatni sukces</TableHead>
          <TableHead>Status</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.map((row) => (
          <TableRow key={row.source}>
            <TableCell className="font-medium">{row.source}</TableCell>
            <TableCell>{row.data_freshness}</TableCell>
            <TableCell className="text-muted-foreground">
              {formatDateTime(row.last_success_at)}
            </TableCell>
            <TableCell>
              <Badge variant={row.stale ? 'destructive' : 'secondary'}>
                {row.stale ? 'Nieaktualne' : 'Aktualne'}
              </Badge>
            </TableCell>
          </TableRow>
        ))}
      </TableBody>
    </Table>
  )
}

function Section({
  title,
  description,
  children,
}: {
  title: string
  description?: string
  children: ReactNode
}) {
  return (
    <section className="flex flex-col gap-2">
      <div className="flex flex-col gap-0.5">
        <h3 className="text-sm font-semibold">{title}</h3>
        {description ? (
          <p className="text-xs text-muted-foreground">{description}</p>
        ) : null}
      </div>
      {children}
    </section>
  )
}

function CoverageContent({ coverage }: { coverage: CoverageResponse }) {
  const maxChannels = Math.max(
    1,
    ...coverage.by_band.map((row) => row.channels),
  )

  return (
    <>
      <div className="grid grid-cols-2 gap-3 lg:grid-cols-3 xl:grid-cols-6">
        <StatCard
          testId="analytics-card-stations"
          label="Stacje"
          value={formatCount(coverage.totals.stations)}
          hint="Aktywne stacje UKE"
        />
        <StatCard
          testId="analytics-card-geolocated"
          label="Z geolokalizacją"
          value={formatCoveragePercent(
            coverage.totals.geolocated,
            coverage.totals.stations,
          )}
          hint={`${formatCount(coverage.totals.geolocated)} z ${formatCount(
            coverage.totals.stations,
          )}`}
        />
        <StatCard
          testId="analytics-card-channels"
          label="Kanały"
          value={formatCount(coverage.totals.channels)}
          hint="Aktywne kanały stacji"
        />
        <StatCard
          testId="analytics-card-operators"
          label="Operatorzy"
          value={formatCount(coverage.totals.operators)}
          hint="Unikalni operatorzy"
        />
        <StatCard
          testId="analytics-card-sources"
          label="Źródła UKE"
          value={formatCount(coverage.totals.sources)}
          hint="Typy źródeł stacji"
        />
        <StatCard
          testId="analytics-card-stale-sources"
          label="Nieaktualne źródła"
          value={formatCount(coverage.quality.stale_sources)}
          hint="Workery po progu świeżości"
          warn={coverage.quality.stale_sources > 0}
        />
      </div>

      <div className="grid gap-4 xl:grid-cols-2">
        <Section
          title="Pasma"
          description="Aktywne stacje i kanały według pasma częstotliwości."
        >
          <BandsTable rows={coverage.by_band} maxChannels={maxChannels} />
        </Section>

        <Section
          title="Top operatorzy"
          description="Maksymalnie 20 operatorów, sortowanych po liczbie stacji."
        >
          <OperatorsTable rows={coverage.by_operator} />
        </Section>

        <Section
          title="Regiony"
          description="Statyczne województwa TERYT; nieznany kod trafia do „Nieprzypisane”."
        >
          <RegionsTable rows={coverage.by_region} />
        </Section>

        <Section
          title="Świeżość źródeł"
          description="Tylko włączone i zatwierdzone źródła workerów z zapisanym przebiegiem."
        >
          <FreshnessTable rows={coverage.freshness} />
        </Section>
      </div>

      <p className="text-xs text-muted-foreground">
        Wygenerowano: {formatDateTime(coverage.generated_at)}
      </p>
    </>
  )
}

/**
 * Current-state UKE coverage: aggregates only, no map and no historical
 * snapshot. The empty state follows `totals.stations`, not the fixed region
 * rows, so an empty catalog cannot hide behind sixteen zero rows.
 */
export function AnalyticsPage() {
  const { data, isPending, isError, refetch } = useCoverage()

  return (
    <section
      data-testid="analytics-page"
      aria-labelledby="analytics-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="analytics-title" className="text-lg font-semibold">
          Pokrycie
        </h2>
        <p className="text-sm text-muted-foreground">
          Bieżące pokrycie stacji UKE: pasma, operatorzy, regiony i świeżość
          źródeł workerów. Dane tylko do odczytu, bez warstwy zewnętrznej.
        </p>
      </div>

      {isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie analizy pokrycia…
        </p>
      ) : null}

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać analizy pokrycia.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {data && data.totals.stations === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak danych do analizy
        </p>
      ) : null}

      {data && data.totals.stations > 0 ? (
        <CoverageContent coverage={data} />
      ) : null}
    </section>
  )
}
