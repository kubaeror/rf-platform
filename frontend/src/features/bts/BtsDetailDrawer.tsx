import type { ReactNode } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  cellRadioLabel,
  formatCellNumber,
} from '@/features/cells/cells'
import { ApiError } from '@/lib/api'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BtsCellMember, BtsSiteDetail, BtsUkeMember } from '@/types/api'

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
  btsMatchVariant,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusVariant,
  formatBtsBand,
  formatBtsConfidence,
  formatBtsCoordinates,
  formatBtsValidity,
} from './bts'

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="text-sm">{children}</dd>
    </div>
  )
}

function UkeTable({ members }: { members: BtsUkeMember[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="bts-uke-table" aria-label="Pozwolenia UKE">
        <TableHeader>
          <TableRow>
            <TableHead>Pozwolenie</TableHead>
            <TableHead>Pasma</TableHead>
            <TableHead>Technologia</TableHead>
            <TableHead>Ważność</TableHead>
            <TableHead>Lokalizacja</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {members.map((member) => (
            <TableRow
              key={member.network_site_id}
              data-testid="bts-uke-row"
            >
              <TableCell>
                <div className="flex flex-col gap-0.5 whitespace-normal">
                  <span>{member.permit_number ?? EMPTY_VALUE}</span>
                  {member.site_ref ? (
                    <span className="text-xs text-muted-foreground">
                      {member.site_ref}
                    </span>
                  ) : null}
                </div>
              </TableCell>
              <TableCell>
                {formatBtsBand(
                  member.band_min_hz,
                  member.band_max_hz,
                  member.center_hz,
                )}
              </TableCell>
              <TableCell>
                {btsNetworkTypeLabel(member.network_type)}
              </TableCell>
              <TableCell>
                {formatBtsValidity(member.valid_from, member.valid_to)}
              </TableCell>
              <TableCell>
                <div className="flex flex-col gap-0.5 whitespace-normal">
                  <span>{member.location_name ?? EMPTY_VALUE}</span>
                  <span className="text-xs text-muted-foreground">
                    {formatBtsCoordinates(member.location)}
                  </span>
                </div>
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function CellTable({ cells }: { cells: BtsCellMember[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="bts-cells-table" aria-label="Komórki OpenCelliD">
        <TableHeader>
          <TableRow>
            <TableHead>Radio</TableHead>
            <TableHead>MCC/MNC/LAC/CID</TableHead>
            <TableHead className="text-right">Zasięg</TableHead>
            <TableHead className="text-right">Próbki</TableHead>
            <TableHead>Pierwsza obserwacja</TableHead>
            <TableHead>Aktualizacja</TableHead>
            <TableHead>Pobrano</TableHead>
            <TableHead>Pozycja (szacowana)</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {cells.map((cell) => (
            <TableRow key={cell.cell_site_id} data-testid="bts-cell-row">
              <TableCell>
                <div className="flex flex-col items-start gap-0.5">
                  <Badge variant="outline">{cellRadioLabel(cell.radio)}</Badge>
                  <span className="font-mono text-xs text-muted-foreground">
                    {cell.external_id}
                  </span>
                </div>
              </TableCell>
              <TableCell>
                <code className="font-mono text-xs">
                  {`${formatCellNumber(cell.mcc)}/${formatCellNumber(
                    cell.mnc,
                  )}/${formatCellNumber(cell.lac)}/${formatCellNumber(
                    cell.cid,
                  )}`}
                </code>
              </TableCell>
              <TableCell className="text-right">
                {cell.range_m === null ? EMPTY_VALUE : `${cell.range_m} m`}
              </TableCell>
              <TableCell className="text-right">
                {formatCellNumber(cell.samples)}
              </TableCell>
              <TableCell>{formatDateTime(cell.first_seen_at)}</TableCell>
              <TableCell>{formatDateTime(cell.updated_at)}</TableCell>
              <TableCell>{formatDateTime(cell.fetched_at)}</TableCell>
              <TableCell>{formatBtsCoordinates(cell.location)}</TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function SourceLicense({
  testIdPrefix,
  source,
  license,
  attribution,
}: {
  testIdPrefix: string
  source: string
  license: string
  attribution: string
}) {
  return (
    <div className="flex flex-col gap-1 text-xs text-muted-foreground">
      <Badge
        variant="outline"
        className="w-fit"
        data-testid={`${testIdPrefix}-license`}
      >
        {`${source}: ${license}`}
      </Badge>
      <p data-testid={`${testIdPrefix}-attribution`}>{attribution}</p>
    </div>
  )
}

function DetailBody({ detail }: { detail: BtsSiteDetail }) {
  const { site } = detail
  const ukeLicense = btsLicenseFor(site, 'UKE')
  const openCellIdLicense = btsLicenseFor(site, 'OPENCELLID')
  const sourceBadges = btsSourceBadges(site)

  return (
    <div className="flex flex-col gap-5 px-4 pb-6">
      <div className="flex flex-wrap items-center gap-2">
        <Badge variant={btsMatchVariant(site.match_state)}>
          {btsMatchLabel(site.match_state)}
        </Badge>
        <Badge variant={btsStatusVariant(site.status)}>
          {btsStatusLabel(site.status)}
        </Badge>
        {sourceBadges.map((badge) => (
          <Badge key={badge} variant="secondary">
            {badge}
          </Badge>
        ))}
      </div>

      <dl className="grid gap-3 sm:grid-cols-2">
        <Fact label="Operator">
          {btsOperatorLabel(site.operator_key, site.operator_name)}
        </Fact>
        <Fact label="Status">{btsStatusLabel(site.status)}</Fact>
        <Fact label="Dopasowanie">{btsMatchLabel(site.match_state)}</Fact>
        <Fact label="Pewność dopasowania">
          {formatBtsConfidence(site.confidence)}
        </Fact>
        <Fact label="Lokalizacja">
          {site.location_name ?? EMPTY_VALUE}
        </Fact>
        <Fact label="Precyzja lokalizacji">
          {btsLocationPrecisionLabel(site.location_precision)}
        </Fact>
        <Fact label="Współrzędne">
          {formatBtsCoordinates(site.location)}
        </Fact>
        <Fact label="Ostatnio widziana">
          {formatDateTime(site.last_seen_at)}
        </Fact>
        <Fact label="Pozwolenia UKE">{site.permit_count}</Fact>
        <Fact label="Komórki OpenCelliD">
          {formatCount(site.cell_count)}
        </Fact>
      </dl>

      <section
        aria-labelledby="bts-uke-title"
        className="flex flex-col gap-2"
      >
        <h4 id="bts-uke-title" className="text-sm font-semibold">
          Pozwolenia UKE
        </h4>
        {detail.uke.length === 0 ? (
          <p
            role="status"
            data-testid="bts-uke-empty"
            className="text-sm text-muted-foreground"
          >
            Brak pozwoleń UKE dla tej stacji.
          </p>
        ) : (
          <>
            <UkeTable members={detail.uke} />
            <SourceLicense
              testIdPrefix="bts-uke"
              source="UKE"
              license={ukeLicense?.license ?? BTS_UKE_LICENSE}
              attribution={ukeLicense?.attribution ?? BTS_UKE_ATTRIBUTION}
            />
          </>
        )}
      </section>

      <section
        aria-labelledby="bts-opencellid-title"
        className="flex flex-col gap-2"
      >
        <h4 id="bts-opencellid-title" className="text-sm font-semibold">
          Komórki OpenCelliD
        </h4>
        {detail.opencellid.length === 0 ? (
          <p
            role="status"
            data-testid="bts-opencellid-empty"
            className="text-sm text-muted-foreground"
          >
            Brak komórek OpenCelliD dla tej stacji.
          </p>
        ) : (
          <>
            {detail.cells_truncated ? (
              <p
                role="status"
                data-testid="bts-cells-truncated"
                className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
              >
                {btsCellsTruncatedMessage(detail.cell_count)}
              </p>
            ) : null}
            <CellTable cells={detail.opencellid} />
            <SourceLicense
              testIdPrefix="bts-opencellid"
              source="OpenCelliD"
              license={
                openCellIdLicense?.license ?? BTS_OPENCELLID_LICENSE
              }
              attribution={
                openCellIdLicense?.attribution ??
                BTS_OPENCELLID_ATTRIBUTION
              }
            />
            <p
              data-testid="bts-estimated-note"
              className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
            >
              {BTS_ESTIMATED_NOTE}
            </p>
          </>
        )}
      </section>
    </div>
  )
}

/** Current-only BTS detail drawer, driven by the `site` query parameter. */
export function BtsDetailDrawer({
  siteKey,
  detail,
  isPending,
  isError,
  error,
  onRetry,
  onClose,
}: {
  siteKey: string | null
  detail: BtsSiteDetail | undefined
  isPending: boolean
  isError: boolean
  error: unknown
  onRetry: () => void
  onClose: () => void
}) {
  const notFound = error instanceof ApiError && error.status === 404

  // The detail query uses `keepPreviousData`: while a newly selected site is
  // loading, `detail` still holds the previous site's body. Never paint it —
  // compare the cached body's key with the selected key and show the loading
  // placeholder instead.
  const detailMatches = detail?.site.site_key === siteKey
  const staleBody = detail !== undefined && !detailMatches

  return (
    <Sheet
      open={siteKey !== null}
      onOpenChange={(open) => {
        if (!open) {
          onClose()
        }
      }}
    >
      <SheetContent
        side="right"
        className="w-full overflow-y-auto sm:max-w-5xl"
        data-testid="bts-detail-drawer"
      >
        {siteKey !== null ? (
          <>
            <SheetHeader>
              <SheetTitle>
                {detailMatches
                  ? btsOperatorLabel(
                      detail.site.operator_key,
                      detail.site.operator_name,
                    )
                  : 'BTS'}
              </SheetTitle>
              <SheetDescription className="font-mono">
                {siteKey}
              </SheetDescription>
            </SheetHeader>

            {isPending || staleBody ? (
              <p
                role="status"
                className="px-4 text-sm text-muted-foreground"
              >
                Ładowanie szczegółów BTS…
              </p>
            ) : null}

            {isError && notFound ? (
              <div
                role="alert"
                data-testid="bts-detail-not-found"
                className="mx-4 rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
              >
                <p>
                  Nie znaleziono BTS o tym identyfikatorze. Wpis mógł zostać
                  usunięty albo źródło jest wyłączone.
                </p>
              </div>
            ) : null}

            {isError && !notFound ? (
              <div
                role="alert"
                data-testid="bts-detail-error"
                className="mx-4 rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
              >
                <p>Nie udało się pobrać szczegółów BTS.</p>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  className="mt-2 underline underline-offset-4"
                  onClick={onRetry}
                >
                  Spróbuj ponownie
                </Button>
              </div>
            ) : null}

            {detail && detailMatches && !isPending && !isError ? (
              <DetailBody detail={detail} />
            ) : null}
          </>
        ) : null}
      </SheetContent>
    </Sheet>
  )
}
