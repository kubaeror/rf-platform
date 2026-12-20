import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList, type MetricListItem } from '@/components/data/metric-list'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { ApiError } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import {
  EMPTY_VALUE,
  formatCount,
  formatDate,
  formatDateTime,
  safeExternalUrl,
} from '@/lib/format'
import { useFormat } from '@/lib/useFormat'
import type {
  FrequencyUnit,
  SatelliteDetail,
  SatelliteTransponder,
} from '@/types/api'

import { OpenDataNote } from '../OpenDataParts'
import {
  SATELLITE_TLE_STALE_WARNING,
  formatTleAgeHours,
  formatTransponderFrequency,
  isStaleTle,
  satelliteTransponderStatusLabel,
  satelliteTransponderStatusTone,
} from '../satelliteSearch'
import {
  satelliteCategoryLabel,
  satelliteStatusLabel,
  satelliteStatusTone,
  useSatelliteDetail,
} from '../useOpenData'
import { SatellitePassesPanel } from './SatellitePassesPanel'

function transponderColumns(
  frequencyUnit: FrequencyUnit,
): DataTableColumn<SatelliteTransponder>[] {
  return [
    {
      id: 'mode',
      header: 'Tryb',
      mobile: 'title',
      cell: (transponder) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span className="font-medium">{transponder.mode ?? EMPTY_VALUE}</span>
          {transponder.description ? (
            <span className="text-xs break-words text-muted-foreground">
              {transponder.description}
            </span>
          ) : null}
        </div>
      ),
    },
    {
      id: 'uplink',
      header: 'Uplink',
      mobile: 'body',
      cell: (transponder) =>
        formatTransponderFrequency(
          transponder.uplink_low_hz,
          transponder.uplink_high_hz,
          frequencyUnit,
        ),
    },
    {
      id: 'downlink',
      header: 'Downlink',
      mobile: 'body',
      cell: (transponder) =>
        formatTransponderFrequency(
          transponder.downlink_low_hz,
          transponder.downlink_high_hz,
          frequencyUnit,
        ),
    },
    {
      id: 'status',
      header: 'Status',
      mobile: 'meta',
      cell: (transponder) => (
        <div className="flex flex-wrap items-center gap-1">
          <StatusBadge
            tone={satelliteTransponderStatusTone(transponder.status)}
          >
            {satelliteTransponderStatusLabel(transponder.status)}
          </StatusBadge>
          {transponder.unconfirmed ? (
            <Badge variant="warning">Niepotwierdzony</Badge>
          ) : null}
          {transponder.frequency_violation ? (
            <Badge variant="destructive">Naruszenie częstotliwości</Badge>
          ) : null}
        </div>
      ),
    },
    {
      id: 'license',
      header: 'Licencja i atrybucja',
      mobile: 'body',
      cell: (transponder) => (
        <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
          <span>{transponder.license}</span>
          <span className="text-xs break-words text-muted-foreground">
            {transponder.attribution}
          </span>
        </div>
      ),
    },
  ]
}

function DetailBody({
  detail,
  onReminderCreated,
}: {
  detail: SatelliteDetail
  onReminderCreated?: () => void
}) {
  const { frequencyUnit } = useFormat()
  const columns = transponderColumns(frequencyUnit)
  const website = safeExternalUrl(detail.website)
  const items: MetricListItem[] = [
    {
      label: 'Kategorie',
      value:
        detail.categories.length > 0 ? (
          <span className="flex flex-wrap gap-1">
            {detail.categories.map((category) => (
              <Badge key={category} variant="outline">
                {satelliteCategoryLabel(category)}
              </Badge>
            ))}
          </span>
        ) : (
          EMPTY_VALUE
        ),
    },
    { label: 'Operator', value: detail.operator ?? EMPTY_VALUE },
    { label: 'Kraje', value: detail.countries ?? EMPTY_VALUE },
    {
      label: 'Strona internetowa',
      value: website ? (
        <a
          href={website}
          target="_blank"
          rel="noopener noreferrer"
          className="max-w-full break-all underline underline-offset-4 hover:text-foreground"
        >
          {website}
        </a>
      ) : (
        EMPTY_VALUE
      ),
    },
    { label: 'Data startu', value: formatDate(detail.launched) },
    {
      label: 'Data wejścia w atmosferę',
      value: formatDate(detail.decayed),
    },
    { label: 'Epoka TLE', value: formatDateTime(detail.tle_epoch) },
    { label: 'Wiek TLE', value: formatTleAgeHours(detail.tle_age_hours) },
  ]

  const hasTleProvenance = detail.tle_license || detail.tle_attribution
  const hasMetadataProvenance =
    detail.metadata_license || detail.metadata_attribution

  return (
    <div className="flex min-w-0 flex-col gap-4 px-4 pb-6">
      <MetricList items={items} columns={2} />

      {isStaleTle(detail.tle_age_hours) ? (
        <OpenDataNote
          tone="warning"
          role="status"
          testId="satellite-tle-age-warning"
        >
          {SATELLITE_TLE_STALE_WARNING}
        </OpenDataNote>
      ) : null}

      {hasTleProvenance || hasMetadataProvenance ? (
        <div
          data-testid="satellite-provenance"
          className="flex min-w-0 flex-col gap-1 text-xs break-words text-muted-foreground"
        >
          {hasTleProvenance ? (
            <p>
              <span className="font-medium">TLE:</span>{' '}
              {detail.tle_license ? <span>{detail.tle_license}</span> : null}
              {detail.tle_license && detail.tle_attribution ? ' · ' : null}
              {detail.tle_attribution ? (
                <span>{detail.tle_attribution}</span>
              ) : null}
            </p>
          ) : null}
          {hasMetadataProvenance ? (
            <p>
              <span className="font-medium">Metadane:</span>{' '}
              {detail.metadata_license ? (
                <span>{detail.metadata_license}</span>
              ) : null}
              {detail.metadata_license && detail.metadata_attribution
                ? ' · '
                : null}
              {detail.metadata_attribution ? (
                <span>{detail.metadata_attribution}</span>
              ) : null}
            </p>
          ) : null}
        </div>
      ) : null}

      <section
        aria-labelledby="satellite-transponders-title"
        className="flex min-w-0 flex-col gap-2"
      >
        <h3 id="satellite-transponders-title" className="text-sm font-semibold">
          {`Transpondery (${formatCount(detail.transponders.length)})`}
        </h3>
        {detail.transponders.length === 0 ? (
          <p
            role="status"
            data-testid="satellite-transponders-empty"
            className="text-sm text-muted-foreground"
          >
            Brak transponderów dla tego satelity.
          </p>
        ) : (
          <div data-testid="satellite-transponders-table" className="min-w-0">
            <DataTable
              rows={detail.transponders}
              columns={columns}
              rowKey={(transponder) => transponder.id}
              ariaLabel="Transpondery satelity"
            />
          </div>
        )}
      </section>

      <SatellitePassesPanel
        key={detail.norad_cat_id}
        noradId={detail.norad_cat_id}
        satelliteName={detail.name}
        onReminderCreated={onReminderCreated}
      />
    </div>
  )
}

/** Satellite detail drawer driven by the `sat` query parameter. */
export function SatelliteDetailDrawer({
  noradId,
  onClose,
}: {
  noradId: number | null
  onClose: () => void
}) {
  const { data, isPending, isError, error, refetch } =
    useSatelliteDetail(noradId)
  const notFound = error instanceof ApiError && error.status === 404
  const detailMatches = data?.norad_cat_id === noradId

  return (
    <Sheet
      open={noradId !== null}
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
        data-testid="satellite-detail-drawer"
      >
        {noradId !== null ? (
          <>
            <SheetHeader>
              <SheetTitle>
                {detailMatches ? data.name : 'Szczegóły satelity'}
              </SheetTitle>
              <SheetDescription>
                {detailMatches
                  ? `NORAD ${data.norad_cat_id}${
                      data.alt_names ? ` · ${data.alt_names}` : ''
                    }`
                  : 'Metadane, transpondery i przeloty SGP4.'}
              </SheetDescription>
              {detailMatches ? (
                <div className="mt-2 flex flex-wrap items-center gap-1">
                  <StatusBadge tone={satelliteStatusTone(data.status)}>
                    {satelliteStatusLabel(data.status)}
                  </StatusBadge>
                </div>
              ) : null}
            </SheetHeader>

            {isError && notFound ? (
              <div
                data-testid="satellite-detail-not-found"
                className="min-w-0 px-4 pb-6"
              >
                <EmptyState
                  title="Nie znaleziono satelity"
                  description="Satelita o tym numerze NORAD nie istnieje w katalogu."
                />
              </div>
            ) : isError ? (
              <div
                data-testid="satellite-detail-error"
                className="min-w-0 px-4 pb-6"
              >
                <ErrorState
                  message={apiErrorMessage(
                    error,
                    'Nie udało się pobrać szczegółów satelity.',
                  )}
                  onRetry={() => refetch({ throwOnError: true })}
                />
              </div>
            ) : isPending || !detailMatches ? (
              <div className="min-w-0 px-4 pb-6">
                <LoadingState variant="detail" />
              </div>
            ) : (
              <DetailBody detail={data} onReminderCreated={onClose} />
            )}
          </>
        ) : null}
      </SheetContent>
    </Sheet>
  )
}
