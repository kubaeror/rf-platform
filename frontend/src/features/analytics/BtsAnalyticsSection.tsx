import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Card, CardContent, CardHeader, CardTitle } from '@/components/ui/card'
import {
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
  btsLocationPrecisionLabel,
  btsMatchLabel,
  btsOperatorLabel,
} from '@/features/bts/bts'
import { formatCount, formatDateTime } from '@/lib/format'
import { UNKNOWN_LABEL, labelOf } from '@/lib/labels'
import { cn } from '@/lib/utils'
import type {
  BtsAnalyticsResponse,
  BtsLocationPrecisionAnalytics,
  BtsMatchStateAnalytics,
  BtsMemberSourceAnalytics,
  BtsOperatorAnalytics,
} from '@/types/api'

import { useBtsAnalytics } from './useAnalytics'

function SummaryCard({
  label,
  value,
  hint,
  testId,
}: {
  label: string
  value: string
  hint: string
  testId: string
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-1 px-4">
        <p className="text-2xl font-semibold break-words tabular-nums">
          {value}
        </p>
        <p className="text-xs break-words text-muted-foreground">{hint}</p>
      </CardContent>
    </Card>
  )
}

function operatorLabel(row: BtsOperatorAnalytics): string {
  const label = btsOperatorLabel(row.operator_key, row.operator_name)
  return label === UNKNOWN_LABEL ? row.operator_key : label
}

function memberSourceLabel(sourceKey: string): string {
  if (sourceKey === 'UKE') {
    return 'Pozwolenia UKE'
  }
  if (sourceKey === 'OPENCELLID') {
    return 'OpenCelliD'
  }
  return labelOf('freshnessSource', sourceKey)
}

function freshnessLevelLabel(value: string): string {
  const direct = labelOf('dataFreshness', value)
  return direct === UNKNOWN_LABEL
    ? labelOf('dataFreshness', value.trim().toUpperCase())
    : direct
}

const operatorColumns: DataTableColumn<BtsOperatorAnalytics>[] = [
  {
    id: 'operator',
    header: 'Operator',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">{operatorLabel(row)}</span>
    ),
  },
  {
    id: 'sites',
    header: 'Strony BTS',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.sites),
  },
  {
    id: 'matched',
    header: 'Dopasowane',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.matched),
  },
]

function OperatorsTable({ rows }: { rows: BtsOperatorAnalytics[] }) {
  return (
    <div data-testid="bts-analytics-operators" className="min-w-0">
      <DataTable
        rows={rows}
        columns={operatorColumns}
        rowKey={(row) => row.operator_key}
        rowTestId={() => 'bts-analytics-operator-row'}
        ariaLabel="Top operatorów warstwy BTS"
      />
    </div>
  )
}

const matchStateColumns: DataTableColumn<BtsMatchStateAnalytics>[] = [
  {
    id: 'match-state',
    header: 'Stan dopasowania',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">
        {btsMatchLabel(row.match_state)}
      </span>
    ),
  },
  {
    id: 'sites',
    header: 'Strony BTS',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.sites),
  },
]

function MatchStatesTable({ rows }: { rows: BtsMatchStateAnalytics[] }) {
  return (
    <div data-testid="bts-analytics-match-states" className="min-w-0">
      <DataTable
        rows={rows}
        columns={matchStateColumns}
        rowKey={(row) => row.match_state}
        ariaLabel="Stany dopasowania warstwy BTS"
      />
    </div>
  )
}

const memberSourceColumns: DataTableColumn<BtsMemberSourceAnalytics>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">
        {memberSourceLabel(row.source_key)}
      </span>
    ),
  },
  {
    id: 'members',
    header: 'Powiązania',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.members),
  },
]

function MemberSourcesTable({ rows }: { rows: BtsMemberSourceAnalytics[] }) {
  return (
    <div data-testid="bts-analytics-sources" className="min-w-0">
      <DataTable
        rows={rows}
        columns={memberSourceColumns}
        rowKey={(row) => row.source_key}
        ariaLabel="Źródła członków warstwy BTS"
      />
    </div>
  )
}

const precisionColumns: DataTableColumn<BtsLocationPrecisionAnalytics>[] = [
  {
    id: 'precision',
    header: 'Precyzja lokalizacji',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">
        {btsLocationPrecisionLabel(row.location_precision)}
      </span>
    ),
  },
  {
    id: 'sites',
    header: 'Strony BTS',
    align: 'right',
    mobile: 'meta',
    cell: (row) => formatCount(row.sites),
  },
]

function PrecisionTable({ rows }: { rows: BtsLocationPrecisionAnalytics[] }) {
  return (
    <div data-testid="bts-analytics-precision" className="min-w-0">
      <DataTable
        rows={rows}
        columns={precisionColumns}
        rowKey={(row) => row.location_precision}
        ariaLabel="Precyzja lokalizacji warstwy BTS"
      />
    </div>
  )
}

function AnalyticsContent({ data }: { data: BtsAnalyticsResponse }) {
  const freshness = data.freshness
  const freshnessSource = freshness
    ? labelOf('freshnessSource', freshness.source)
    : ''

  return (
    <div className="flex min-w-0 flex-col gap-4">
      <div className="grid min-w-0 grid-cols-2 gap-3 @2xl:grid-cols-4 @6xl:grid-cols-7">
        <SummaryCard
          testId="bts-card-sites"
          label="Strony BTS"
          value={formatCount(data.totals.sites)}
          hint="Wszystkie strony warstwy pochodnej"
        />
        <SummaryCard
          testId="bts-card-matched"
          label="Dopasowane"
          value={formatCount(data.totals.matched)}
          hint="Pozwolenie UKE i obserwacja OpenCelliD"
        />
        <SummaryCard
          testId="bts-card-uke-only"
          label="Tylko UKE"
          value={formatCount(data.totals.uke_only)}
          hint="Tylko pozwolenie UKE"
        />
        <SummaryCard
          testId="bts-card-opencellid-only"
          label="Tylko OpenCelliD"
          value={formatCount(data.totals.opencellid_only)}
          hint="Tylko obserwacja OpenCelliD"
        />
        <SummaryCard
          testId="bts-card-ambiguous"
          label="Niejednoznaczne"
          value={formatCount(data.totals.ambiguous)}
          hint="Wymagają weryfikacji"
        />
        <SummaryCard
          testId="bts-card-uke-permits"
          label="Pozwolenia UKE"
          value={formatCount(data.totals.uke_permits)}
          hint="Powiązania z pozwoleniami UKE"
        />
        <SummaryCard
          testId="bts-card-opencellid-cells"
          label="Komórki OpenCelliD"
          value={formatCount(data.totals.opencellid_cells)}
          hint="Powiązania z obserwacjami OpenCelliD"
        />
      </div>

      <div
        data-testid="bts-analytics-freshness"
        className="flex min-w-0 flex-wrap items-center gap-2 text-xs text-muted-foreground"
      >
        {freshness ? (
          <>
            <span className="break-words">
              {`Świeżość źródła: ${freshnessSource} · ${freshnessLevelLabel(
                freshness.data_freshness,
              )} · ostatni sukces: ${formatDateTime(freshness.last_success_at)}`}
            </span>
            <StatusBadge tone={freshness.stale ? 'danger' : 'success'}>
              {freshness.stale ? 'Nieaktualne' : 'Aktualne'}
            </StatusBadge>
          </>
        ) : (
          <span>Brak zapisanego przebiegu źródła warstwy pochodnej.</span>
        )}
      </div>

      <div className="grid min-w-0 gap-4 @5xl:grid-cols-2">
        <div className="min-w-0">
          <p className="mb-1 text-xs font-medium text-muted-foreground">
            Top operatorzy (maks. 20)
          </p>
          <OperatorsTable rows={data.by_operator} />
        </div>
        <div className="min-w-0">
          <p className="mb-1 text-xs font-medium text-muted-foreground">
            Stany dopasowania
          </p>
          <MatchStatesTable rows={data.by_match_state} />
        </div>
        <div className="min-w-0">
          <p className="mb-1 text-xs font-medium text-muted-foreground">
            Źródła członków
          </p>
          <MemberSourcesTable rows={data.by_member_source} />
        </div>
        <div className="min-w-0">
          <p className="mb-1 text-xs font-medium text-muted-foreground">
            Precyzja lokalizacji
          </p>
          <PrecisionTable rows={data.by_location_precision} />
        </div>
      </div>

      <p className="text-xs text-muted-foreground">
        Wygenerowano: {formatDateTime(data.generated_at)}
      </p>
    </div>
  )
}

/**
 * Derived BTS analytics section. The snapshot is global (not narrowed by the
 * coverage filters) and gated by `BTS_MATCH`; a disabled/unapproved source
 * renders an explicit empty state instead of an error. Licensing attribution
 * stays visible whenever the derived layer is presented.
 */
export function BtsAnalyticsSection() {
  const { data, isPending, isError, error, refetch } = useBtsAnalytics()

  return (
    <Card
      data-testid="bts-analytics-section"
      className="min-w-0 gap-3 py-4"
    >
      <CardHeader className="gap-1 px-4">
        <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
          <CardTitle as="h2" className="text-sm font-semibold">
            BTS (warstwa pochodna)
          </CardTitle>
          <Link
            to="/bts"
            data-testid="bts-analytics-link"
            className="text-xs font-medium underline underline-offset-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
          >
            Przejdź do katalogu BTS
          </Link>
        </div>
        <p className="text-xs text-muted-foreground">
          Agregaty warstwy pochodnej zbudowanej z pozwoleń UKE i obserwacji
          OpenCelliD. Dane tylko do odczytu, niezależne od filtrów pokrycia.
        </p>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-3 px-4">
        <QueryState
          isPending={isPending && !data}
          isError={isError && !data}
          error={error}
          onRetry={() => refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać analityki BTS."
          loading={<LoadingState variant="cards" />}
        >
          {data ? (
            <>
              {isError ? (
                <ErrorState
                  message="Nie udało się odświeżyć analityki BTS. Pokazuję ostatnie znane dane."
                  onRetry={() => refetch({ throwOnError: true })}
                />
              ) : null}
              {data.gated ? (
                <div data-testid="bts-analytics-gated">
                  <EmptyState
                    title="Analityka BTS jest wyłączona"
                    description="Źródło warstwy pochodnej (BTS_MATCH) jest wyłączone lub oczekuje na zatwierdzenie — agregaty nie są udostępniane."
                  />
                </div>
              ) : (
                <AnalyticsContent data={data} />
              )}
            </>
          ) : null}
        </QueryState>

        <div
          data-testid="bts-analytics-attribution"
          className={cn(
            'flex min-w-0 flex-col gap-0.5 text-xs break-words text-muted-foreground',
          )}
        >
          <p>
            Warstwa pochodna, szacowane pozycje OpenCelliD; współrzędne UKE
            pochodzą z pozwoleń i nie są pomiarem anteny.
          </p>
          <p>
            {`UKE — pozwolenia: ${BTS_UKE_ATTRIBUTION} (${BTS_UKE_LICENSE}) · OpenCelliD — obserwacje (${BTS_OPENCELLID_LICENSE}).`}
          </p>
          <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
          <p>
            Warstwa pochodna jest udostępniana na licencji CC BY-SA 4.0; źródła
            zachowują własne warunki: UKE — CC BY 4.0, OpenCelliD — CC BY-SA
            4.0.
          </p>
          <p>
            <a
              href="https://opencellid.org/"
              target="_blank"
              rel="noopener noreferrer"
              className="underline underline-offset-4"
            >
              OpenCelliD
            </a>
            {' · '}
            <a
              href="https://creativecommons.org/licenses/by-sa/4.0/"
              target="_blank"
              rel="noopener noreferrer"
              className="underline underline-offset-4"
            >
              CC BY-SA 4.0
            </a>
            {' · '}
            <a
              href="https://www.uke.gov.pl/"
              target="_blank"
              rel="noopener noreferrer"
              className="underline underline-offset-4"
            >
              UKE
            </a>
          </p>
        </div>
      </CardContent>
    </Card>
  )
}
