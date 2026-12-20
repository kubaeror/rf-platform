import { useState, type ReactNode } from 'react'
import { useParams } from 'react-router-dom'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import {
  BTS_ESTIMATED_NOTE,
  BTS_OPENCELLID_ATTRIBUTION,
  BTS_OPENCELLID_LICENSE,
  BTS_UKE_ATTRIBUTION,
  BTS_UKE_LICENSE,
  btsCellsTruncatedMessage,
  btsLicenseFor,
  btsLocationPrecisionLabel,
  btsMatchLabel,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  formatBtsBand,
  formatBtsConfidence,
  formatBtsCoordinates,
  formatBtsValidity,
} from '@/features/bts/bts'
import { useBtsDetail } from '@/features/bts/useBts'
import { cellRadioLabel, formatCellNumber } from '@/features/cells/cells'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatCount,
  formatDateTime,
} from '@/lib/format'
import type {
  BtsCellMember,
  BtsSiteDetail,
  BtsUkeMember,
} from '@/types/api'

import { PrintControls } from './PrintControls'

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs tracking-wide text-muted-foreground uppercase">
        {label}
      </dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

function UkeReportTable({ members }: { members: BtsUkeMember[] }) {
  return (
    <div
      role="region"
      aria-label="Pozwolenia UKE — obszar przewijania tabeli"
      tabIndex={0}
      className="rf-report-table-wrapper mt-2 min-w-0 max-w-full overflow-x-auto rounded-lg border border-border"
    >
      <table className="rf-report-table w-full min-w-[42rem] border-collapse text-left text-sm">
        <caption className="sr-only">Pozwolenia UKE</caption>
        <thead>
          <tr className="border-b border-border bg-muted/40">
            <th scope="col" className="px-2 py-1.5 font-medium">
              Pozwolenie
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Operator
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Technologia
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Pasma
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Status
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Ważność
            </th>
          </tr>
        </thead>
        <tbody>
          {members.map((member) => (
            <tr
              key={member.network_site_id}
              className="border-b border-border/60 align-top last:border-b-0"
            >
              <td className="px-2 py-1.5">
                <span className="font-medium break-words">
                  {member.permit_number ?? EMPTY_VALUE}
                </span>
                {member.site_ref ? (
                  <span className="block text-xs break-words text-muted-foreground">
                    Oznaczenie w pozwoleniu: {member.site_ref}
                  </span>
                ) : null}
              </td>
              <td className="px-2 py-1.5 break-words">
                {member.operator_name ?? EMPTY_VALUE}
              </td>
              <td className="px-2 py-1.5 break-words">
                {btsNetworkTypeLabel(member.network_type)}
              </td>
              <td className="px-2 py-1.5 break-words">
                {formatBtsBand(
                  member.band_min_hz,
                  member.band_max_hz,
                  member.center_hz,
                )}
              </td>
              <td className="px-2 py-1.5 break-words">
                {btsStatusLabel(member.status)}
              </td>
              <td className="px-2 py-1.5 break-words">
                {formatBtsValidity(member.valid_from, member.valid_to)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function OpenCellIdReportTable({ cells }: { cells: BtsCellMember[] }) {
  return (
    <div
      role="region"
      aria-label="Komórki OpenCelliD — obszar przewijania tabeli"
      tabIndex={0}
      className="rf-report-table-wrapper mt-2 min-w-0 max-w-full overflow-x-auto rounded-lg border border-border"
    >
      <table className="rf-report-table w-full min-w-[42rem] border-collapse text-left text-sm">
        <caption className="sr-only">Komórki OpenCelliD</caption>
        <thead>
          <tr className="border-b border-border bg-muted/40">
            <th scope="col" className="px-2 py-1.5 font-medium">
              Radio
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Identyfikator komórki
            </th>
            <th scope="col" className="px-2 py-1.5 font-medium">
              Pozycja (szacowana)
            </th>
            <th
              scope="col"
              className="px-2 py-1.5 text-right font-medium"
            >
              Zasięg
            </th>
            <th
              scope="col"
              className="px-2 py-1.5 text-right font-medium"
            >
              Próbki
            </th>
          </tr>
        </thead>
        <tbody>
          {cells.map((cell) => (
            <tr
              key={cell.cell_site_id}
              className="border-b border-border/60 align-top last:border-b-0"
            >
              <td className="px-2 py-1.5">
                <span className="block">{cellRadioLabel(cell.radio)}</span>
                <code className="font-mono text-xs break-all text-muted-foreground">
                  {cell.external_id}
                </code>
              </td>
              <td className="px-2 py-1.5">
                <code className="font-mono text-xs break-all">
                  {`${formatCellNumber(cell.mcc)}/${formatCellNumber(
                    cell.mnc,
                  )}/${formatCellNumber(cell.lac)}/${formatCellNumber(
                    cell.cid,
                  )}`}
                </code>
              </td>
              <td className="px-2 py-1.5">
                <span className="block font-mono text-xs break-all">
                  {formatBtsCoordinates(cell.location)}
                </span>
                {cell.precision === 'estimated' ? (
                  <span className="block text-xs text-muted-foreground">
                    Pozycja szacowana
                  </span>
                ) : null}
              </td>
              <td className="px-2 py-1.5 text-right">
                {cell.range_m === null ? EMPTY_VALUE : `${cell.range_m} m`}
              </td>
              <td className="px-2 py-1.5 text-right">
                {formatCount(cell.samples)}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  )
}

function BtsReportBody({ detail }: { detail: BtsSiteDetail }) {
  const { site } = detail
  const ukeLicense = btsLicenseFor(site, 'UKE')
  const openCellIdLicense = btsLicenseFor(site, 'OPENCELLID')
  const sourceBadges = btsSourceBadges(site)

  return (
    <>
      <header className="flex min-w-0 flex-col gap-1">
        <h2 className="text-xl font-semibold break-words">
          {btsOperatorLabel(site.operator_key, site.operator_name)}
        </h2>
        <p className="flex flex-wrap items-center gap-1.5 text-xs text-muted-foreground">
          {sourceBadges.map((badge) => (
            <span
              key={badge}
              className="rounded-md border border-border px-1.5 py-0.5 break-words"
            >
              {badge}
            </span>
          ))}
        </p>
      </header>

      <section aria-labelledby="bts-report-data">
        <h3
          id="bts-report-data"
          className="text-base font-semibold break-words"
        >
          Dane stacji bazowej
        </h3>
        <dl className="mt-2 grid min-w-0 grid-cols-1 gap-x-4 gap-y-2 rounded-lg border border-border p-3 sm:grid-cols-2">
          <Fact label="Operator">
            {btsOperatorLabel(site.operator_key, site.operator_name)}
          </Fact>
          <Fact label="Identyfikator stacji">
            <code className="font-mono text-xs break-all">
              {site.site_key}
            </code>
          </Fact>
          <Fact label="Status">{btsStatusLabel(site.status)}</Fact>
          <Fact label="Dopasowanie">{btsMatchLabel(site.match_state)}</Fact>
          <Fact label="Pewność dopasowania">
            {formatBtsConfidence(site.confidence)}
          </Fact>
          <Fact label="Technologie">
            <span className="flex flex-wrap gap-1">
              {site.network_types.length > 0
                ? site.network_types.map((networkType) => (
                    <span key={networkType}>
                      {btsNetworkTypeLabel(networkType)}
                    </span>
                  ))
                : EMPTY_VALUE}
            </span>
          </Fact>
          <Fact label="Lokalizacja">
            {site.location_name ?? EMPTY_VALUE}
          </Fact>
          <Fact label="Precyzja lokalizacji">
            {btsLocationPrecisionLabel(site.location_precision)}
          </Fact>
          <Fact label="Współrzędne">
            <span className="font-mono text-xs break-all">
              {formatBtsCoordinates(site.location)}
            </span>
          </Fact>
          <Fact label="Ostatnio widziana">
            {formatDateTime(site.last_seen_at)}
          </Fact>
          <Fact label="Pozwolenia UKE">
            {formatCount(site.permit_count)}
          </Fact>
          <Fact label="Komórki OpenCelliD">
            {formatCount(site.cell_count)}
          </Fact>
        </dl>
      </section>

      <section aria-labelledby="bts-report-uke">
        <h3
          id="bts-report-uke"
          className="text-base font-semibold break-words"
        >
          Pozwolenia UKE
        </h3>
        {detail.uke.length === 0 ? (
          <p className="mt-2 text-sm text-muted-foreground">
            Brak pozwoleń UKE dla tej stacji.
          </p>
        ) : (
          <UkeReportTable members={detail.uke} />
        )}
      </section>

      <section aria-labelledby="bts-report-opencellid">
        <h3
          id="bts-report-opencellid"
          className="text-base font-semibold break-words"
        >
          Komórki OpenCelliD
        </h3>
        {detail.opencellid.length === 0 ? (
          <p className="mt-2 text-sm text-muted-foreground">
            Brak komórek OpenCelliD dla tej stacji.
          </p>
        ) : (
          <>
            {detail.cells_truncated ? (
              <p
                data-testid="bts-report-cells-truncated"
                className="mt-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
              >
                {btsCellsTruncatedMessage(detail.cell_count)}
              </p>
            ) : null}
            <OpenCellIdReportTable cells={detail.opencellid} />
            <p
              data-testid="bts-report-estimated-note"
              className="mt-2 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
            >
              {BTS_ESTIMATED_NOTE}
            </p>
          </>
        )}
      </section>

      <section
        aria-labelledby="bts-report-attribution"
        className="rf-print-break-avoid flex min-w-0 flex-col gap-2 rounded-lg border border-border p-3 text-sm"
      >
        <h3
          id="bts-report-attribution"
          className="text-base font-semibold break-words"
        >
          Atrybucja i licencje
        </h3>
        <div className="grid min-w-0 gap-2 sm:grid-cols-2">
          <div className="flex min-w-0 flex-col gap-1">
            <p
              data-testid="bts-report-uke-license"
              className="font-medium break-words"
            >
              UKE: {ukeLicense?.license ?? BTS_UKE_LICENSE}
            </p>
            <p
              data-testid="bts-report-uke-attribution"
              className="text-xs break-words text-muted-foreground"
            >
              {BTS_UKE_ATTRIBUTION}
            </p>
          </div>
          <div className="flex min-w-0 flex-col gap-1">
            <p
              data-testid="bts-report-opencellid-license"
              className="font-medium break-words"
            >
              OpenCelliD:{' '}
              {openCellIdLicense?.license ?? BTS_OPENCELLID_LICENSE}
            </p>
            <p
              data-testid="bts-report-opencellid-attribution"
              className="text-xs break-words text-muted-foreground [overflow-wrap:anywhere]"
            >
              {BTS_OPENCELLID_ATTRIBUTION}
            </p>
          </div>
        </div>
        <p className="text-xs break-words text-muted-foreground">
          Katalog połączony jest udostępniany na licencji CC BY-SA 4.0; źródła
          zachowują własne warunki: UKE — CC BY 4.0, OpenCelliD — CC BY-SA 4.0.
        </p>
        <p className="text-xs break-words text-muted-foreground">
          Dane referencyjne — nie do nawigacji.
        </p>
      </section>
    </>
  )
}

export function BtsReportPage() {
  const { siteKey } = useParams<{ siteKey: string }>()
  const resolvedSiteKey = siteKey ?? null
  const [generatedAt] = useState(() => new Date().toISOString())

  const {
    data: detail,
    isPending,
    isError,
    error,
    refetch,
  } = useBtsDetail(resolvedSiteKey)

  const detailMatches = detail?.site.site_key === resolvedSiteKey
  const notFound = error instanceof ApiError && error.status === 404
  const fallbackTo = `/bts?site=${encodeURIComponent(resolvedSiteKey ?? '')}`

  let content: ReactNode

  if (!resolvedSiteKey) {
    content = <EmptyState title="Nie znaleziono BTS" />
  } else if (isError) {
    content = notFound ? (
      <EmptyState
        title="Nie znaleziono BTS"
        description="Stacja o tym identyfikatorze mogła zostać usunięta albo katalog jest wyłączony."
      />
    ) : (
      <ErrorState
        message={apiErrorMessage(
          error,
          'Nie udało się pobrać szczegółów BTS.',
        )}
        onRetry={() => refetch({ throwOnError: true })}
      />
    )
  } else if (isPending || !detail || !detailMatches) {
    content = <LoadingState variant="detail" />
  } else {
    content = <BtsReportBody detail={detail} />
  }

  return (
    <main
      data-testid="bts-report-page"
      className="rf-print-page mx-auto flex min-h-dvh w-full max-w-4xl min-w-0 flex-col gap-4 bg-background px-4 py-6 text-foreground sm:px-6"
    >
      <PrintControls fallbackTo={fallbackTo} />

      <header className="flex min-w-0 flex-col gap-1 border-b border-border pb-4">
        <h1 className="text-2xl font-semibold tracking-tight break-words">
          Raport BTS
        </h1>
        <p className="text-xs text-muted-foreground">
          Data wygenerowania:{' '}
          <time data-testid="report-generated-at" dateTime={generatedAt}>
            {formatDateTime(generatedAt)}
          </time>
        </p>
        <p className="text-xs break-words text-muted-foreground">
          Raport do użytku wewnętrznego. Brak eksportu plikowego BTS —
          pojedynczy widok z pełną atrybucją źródeł.
        </p>
      </header>

      {content}

      <footer
        data-testid="report-footer"
        className="mt-auto border-t border-border pt-3 text-xs text-muted-foreground"
      >
        <p>Brak eksportu plikowego BTS — raport do użytku wewnętrznego</p>
      </footer>
    </main>
  )
}
