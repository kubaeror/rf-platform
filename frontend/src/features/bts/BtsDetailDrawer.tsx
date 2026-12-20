import { useState, type ReactNode } from 'react'
import { BellPlus, Printer } from 'lucide-react'
import { Link } from 'react-router-dom'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { StatusBadge } from '@/components/data/status-badge'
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
  cellRadioLabel,
  formatCellNumber,
} from '@/features/cells/cells'
import { FavoriteToggleButton } from '@/features/favorites/FavoriteToggleButton'
import { WatchdogDialog } from '@/features/watchdogs/WatchdogDialog'
import { formatWatchdogBtsTargetLabel } from '@/lib/watchdogLabels'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import { EMPTY_VALUE, formatCount, formatDateTime } from '@/lib/format'
import type { BtsCellMember, BtsSiteDetail, BtsUkeMember } from '@/types/api'

import { BtsSiteKey } from './BtsTable'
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
  btsMatchTone,
  btsNetworkTypeLabel,
  btsOperatorLabel,
  btsSourceBadges,
  btsStatusLabel,
  btsStatusTone,
  formatBtsBand,
  formatBtsConfidence,
  formatBtsCoordinates,
  formatBtsValidity,
} from './bts'

function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <dt className="text-xs text-muted-foreground">{label}</dt>
      <dd className="min-w-0 text-sm break-words">{children}</dd>
    </div>
  )
}

const UKE_COLUMNS: DataTableColumn<BtsUkeMember>[] = [
  {
    id: 'permit',
    header: 'Pozwolenie',
    mobile: 'title',
    cell: (member) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium">
          {member.permit_number ?? EMPTY_VALUE}
        </span>
        {member.site_ref ? (
          <span className="text-xs break-words text-muted-foreground">
            {`Oznaczenie w pozwoleniu: ${member.site_ref}`}
          </span>
        ) : null}
      </div>
    ),
  },
  {
    id: 'band',
    header: 'Pasma',
    mobile: 'body',
    cell: (member) =>
      formatBtsBand(
        member.band_min_hz,
        member.band_max_hz,
        member.center_hz,
      ),
  },
  {
    id: 'network',
    header: 'Technologia',
    mobile: 'meta',
    cell: (member) => btsNetworkTypeLabel(member.network_type),
  },
  {
    id: 'validity',
    header: 'Ważność',
    mobile: 'body',
    cell: (member) => formatBtsValidity(member.valid_from, member.valid_to),
  },
  {
    id: 'location',
    header: 'Lokalizacja',
    mobile: 'body',
    cell: (member) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span>{member.location_name ?? EMPTY_VALUE}</span>
        <span className="text-xs text-muted-foreground">
          {formatBtsCoordinates(member.location)}
        </span>
      </div>
    ),
  },
]

function UkeTable({ members }: { members: BtsUkeMember[] }) {
  return (
    <div data-testid="bts-uke-table" className="min-w-0">
      <DataTable
        rows={members}
        columns={UKE_COLUMNS}
        rowKey={(member) => member.network_site_id}
        ariaLabel="Pozwolenia UKE"
      />
    </div>
  )
}

const CELL_COLUMNS: DataTableColumn<BtsCellMember>[] = [
  {
    id: 'radio',
    header: 'Radio',
    mobile: 'title',
    cell: (cell) => (
      <div className="flex min-w-0 flex-col items-start gap-0.5">
        <Badge variant="outline">{cellRadioLabel(cell.radio)}</Badge>
        <code className="min-w-0 font-mono text-xs break-all text-muted-foreground">
          {cell.external_id}
        </code>
      </div>
    ),
  },
  {
    id: 'identity',
    header: 'Identyfikator komórki',
    mobile: 'meta',
    cell: (cell) => (
      <code className="font-mono text-xs">
        {`${formatCellNumber(cell.mcc)}/${formatCellNumber(
          cell.mnc,
        )}/${formatCellNumber(cell.lac)}/${formatCellNumber(cell.cid)}`}
      </code>
    ),
  },
  {
    id: 'range',
    header: 'Zasięg',
    align: 'right',
    mobile: 'body',
    cell: (cell) =>
      cell.range_m === null ? EMPTY_VALUE : `${cell.range_m} m`,
  },
  {
    id: 'samples',
    header: 'Próbki',
    align: 'right',
    mobile: 'body',
    cell: (cell) => formatCellNumber(cell.samples),
  },
  {
    id: 'firstSeen',
    header: 'Pierwsza obserwacja',
    mobile: 'body',
    cell: (cell) => formatDateTime(cell.first_seen_at),
  },
  {
    id: 'updated',
    header: 'Aktualizacja',
    mobile: 'body',
    cell: (cell) => formatDateTime(cell.updated_at),
  },
  {
    id: 'fetched',
    header: 'Pobrano',
    mobile: 'body',
    cell: (cell) => formatDateTime(cell.fetched_at),
  },
  {
    id: 'position',
    header: 'Pozycja (szacowana)',
    mobile: 'body',
    cell: (cell) => formatBtsCoordinates(cell.location),
  },
]

function CellTable({ cells }: { cells: BtsCellMember[] }) {
  return (
    <div data-testid="bts-cells-table" className="min-w-0">
      <DataTable
        rows={cells}
        columns={CELL_COLUMNS}
        rowKey={(cell) => cell.cell_site_id}
        ariaLabel="Komórki OpenCelliD"
      />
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
    <div className="flex min-w-0 flex-col gap-1 text-xs text-muted-foreground">
      <Badge
        variant="outline"
        className="w-fit"
        data-testid={`${testIdPrefix}-license`}
      >
        {`${source}: ${license}`}
      </Badge>
      <p data-testid={`${testIdPrefix}-attribution`} className="break-words">
        {attribution}
      </p>
    </div>
  )
}

function DetailBody({
  detail,
  onClose,
}: {
  detail: BtsSiteDetail
  onClose: () => void
}) {
  const { site } = detail
  const ukeLicense = btsLicenseFor(site, 'UKE')
  const openCellIdLicense = btsLicenseFor(site, 'OPENCELLID')
  const sourceBadges = btsSourceBadges(site)
  const [watchdogOpen, setWatchdogOpen] = useState(false)

  return (
    <div className="flex min-w-0 flex-col gap-5 px-4 pb-6">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex flex-wrap items-center gap-2">
          <StatusBadge tone={btsMatchTone(site.match_state)}>
            {btsMatchLabel(site.match_state)}
          </StatusBadge>
          <StatusBadge tone={btsStatusTone(site.status)}>
            {btsStatusLabel(site.status)}
          </StatusBadge>
          {sourceBadges.map((badge) => (
            <Badge key={badge} variant="secondary">
              {badge}
            </Badge>
          ))}
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <FavoriteToggleButton
            entityType="BTS_SITE"
            entityKey={site.site_key}
            label={site.site_key}
          />
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => setWatchdogOpen(true)}
          >
            <BellPlus aria-hidden="true" />
            Obserwuj BTS
          </Button>
          <Button asChild variant="outline" size="sm">
            <Link to={`/bts/${encodeURIComponent(site.site_key)}/print`}>
              <Printer aria-hidden="true" />
              Raport BTS do druku
            </Link>
          </Button>
        </div>
      </div>

      <dl className="grid gap-3 sm:grid-cols-2">
        <Fact label="Operator">
          {btsOperatorLabel(site.operator_key, site.operator_name)}
        </Fact>
        <Fact label="Identyfikator stacji">
          <BtsSiteKey siteKey={site.site_key} />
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
        <Fact label="Pozwolenia UKE">{formatCount(site.permit_count)}</Fact>
        <Fact label="Komórki OpenCelliD">
          {formatCount(site.cell_count)}
        </Fact>
      </dl>

      <section
        aria-labelledby="bts-uke-title"
        className="flex min-w-0 flex-col gap-2"
      >
        <h3 id="bts-uke-title" className="text-sm font-semibold">
          Pozwolenia UKE
        </h3>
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
        className="flex min-w-0 flex-col gap-2"
      >
        <h3 id="bts-opencellid-title" className="text-sm font-semibold">
          Komórki OpenCelliD
        </h3>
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
                className="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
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
              className="rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
            >
              {BTS_ESTIMATED_NOTE}
            </p>
          </>
        )}
      </section>

      <WatchdogDialog
        open={watchdogOpen}
        onOpenChange={setWatchdogOpen}
        onCreated={onClose}
        initialBts={{
          siteKey: site.site_key,
          label: formatWatchdogBtsTargetLabel(
            site.operator_key,
            site.site_key,
            site.operator_name,
          ),
        }}
      />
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
  onRetry: () => void | Promise<unknown>
  onClose: () => void
}) {
  const notFound = error instanceof ApiError && error.status === 404

  // The detail query uses `keepPreviousData`: while a newly selected site is
  // loading, `detail` still holds the previous site's body. Never paint it —
  // compare the cached body's key with the selected key and show the loading
  // placeholder instead.
  const detailMatches = detail?.site.site_key === siteKey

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
        size="xl"
        className="w-full overflow-x-hidden"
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
                  : 'Stacja bazowa BTS'}
              </SheetTitle>
              <SheetDescription>
                Szczegóły połączonej stacji bazowej (UKE / OpenCelliD).
              </SheetDescription>
            </SheetHeader>

            {isError && notFound ? (
              <div
                data-testid="bts-detail-not-found"
                className="min-w-0 px-4 pb-6"
              >
                <EmptyState
                  title="Nie znaleziono BTS"
                  description="Stacja o tym identyfikatorze mogła zostać usunięta albo katalog jest wyłączony."
                />
              </div>
            ) : isError ? (
              <div
                data-testid="bts-detail-error"
                className="min-w-0 px-4 pb-6"
              >
                <ErrorState
                  message={apiErrorMessage(
                    error,
                    'Nie udało się pobrać szczegółów BTS.',
                  )}
                  onRetry={onRetry}
                />
              </div>
            ) : isPending || !detailMatches ? (
              <div className="min-w-0 px-4 pb-6">
                <LoadingState variant="detail" />
              </div>
            ) : (
              <DetailBody detail={detail} onClose={onClose} />
            )}
          </>
        ) : null}
      </SheetContent>
    </Sheet>
  )
}
