import { useEffect, useMemo, useRef, useState } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import { SegmentedControl } from '@/components/ui/segmented-control'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useSectionSearch } from '@/features/open-data/useOpenDataSearch'
import { formatDate } from '@/lib/format'
import { useDebouncedUrlField } from '@/lib/useDebouncedUrlField'
import type {
  NetworkChangeEventSummary,
  NetworkTrendSeries,
} from '@/types/api'

import {
  NetworkNote,
  NetworkSectionHeading,
} from './CountryFilterField'
import { TrendChart } from './TrendChart'
import { WatchlistPanel } from './WatchlistPanel'
import {
  CHANGE_ENTITY_TYPE_LABELS,
  HISTORY_ATTRIBUTION,
  HISTORY_GATED_NOTE,
  HISTORY_NOTICE,
  HISTORY_RANGE_LABELS,
  TREND_METRIC_LABELS,
  changeEntityTypeLabel,
  changeKindLabel,
  changeKindTone,
  hasControlCharacters,
  summarizeChangeState,
  trendEntityTypeLabel,
} from './network'
import {
  HISTORY_ENTITY_TYPES,
  HISTORY_METRICS,
  HISTORY_RANGES,
  isValidHistoryDateRange,
  isValidIsoDate,
  networkSearchCodec,
  resolveHistoryDateRange,
  type HistoryRange,
} from './networkSearch'
import {
  NETWORK_PAGE_SIZE,
  useNetworkChanges,
  useNetworkTrends,
} from './useNetwork'

const ALL = 'ALL'
const MAX_TREND_CHARTS = 5
const HISTORY_DATE_RANGE_ERROR =
  'Zakres dat jest nieprawidłowy — data „Od” nie może być późniejsza niż „Do”, a zakres nie może przekraczać 730 dni.'
const ENTITY_KEY_ERROR =
  'Podaj klucz encji (1–128 znaków, bez @ i znaków sterujących).'

const CHANGE_ENTITY_TYPES = Object.keys(
  CHANGE_ENTITY_TYPE_LABELS,
) as readonly string[]

function isValidEntityKeyDraft(raw: string): boolean {
  const trimmed = raw.trim()
  return (
    trimmed.length >= 1 &&
    trimmed.length <= 128 &&
    !trimmed.includes('@') &&
    !hasControlCharacters(trimmed)
  )
}

function SectionHeading({ children }: { children: string }) {
  return (
    <h3 className="text-base font-semibold tracking-tight break-words">
      {children}
    </h3>
  )
}

function safeChangedFields(fields: unknown): string {
  if (!Array.isArray(fields)) {
    return 'Brak danych'
  }
  const safe = fields
    .filter(
      (field): field is string =>
        typeof field === 'string' &&
        field.trim() !== '' &&
        field.length <= 64 &&
        !field.includes('@') &&
        !hasControlCharacters(field),
    )
    .slice(0, 6)
  return safe.length > 0 ? safe.join(', ') : 'Brak danych'
}

function ChangeStateList({
  label,
  value,
}: {
  label: string
  value: unknown
}) {
  const entries = summarizeChangeState(value)
  return (
    <div className="flex min-w-0 flex-col gap-0.5">
      <p className="font-medium text-foreground">{label}</p>
      {entries.length === 0 ? (
        <p className="text-muted-foreground">Brak pól do wyświetlenia.</p>
      ) : (
        <ul className="flex min-w-0 flex-col gap-0.5">
          {entries.map((entry) => (
            <li
              key={entry.field}
              className="break-words text-muted-foreground [overflow-wrap:anywhere]"
            >
              {`${entry.field}: ${entry.value}`}
            </li>
          ))}
        </ul>
      )}
    </div>
  )
}

function ChangeDetails({ event }: { event: NetworkChangeEventSummary }) {
  return (
    <details className="min-w-0 text-xs">
      <summary className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:items-center inline-flex min-h-7 cursor-pointer items-center rounded-sm font-medium text-primary underline underline-offset-4 outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
        Pokaż szczegóły
      </summary>
      <div className="mt-2 flex min-w-0 flex-col gap-2 rounded-md border border-border bg-muted/20 p-2">
        <ChangeStateList label="Przed" value={event.before} />
        <ChangeStateList label="Po" value={event.after} />
      </div>
    </details>
  )
}

function seriesKey(series: NetworkTrendSeries, index: number): string {
  return `${series.metric}-${series.entity_type}-${series.entity_key}-${series.unit}-${index}`
}

export function HistorySection() {
  const { value, invalidKeys, writeSearch } = useSectionSearch(
    networkSearchCodec,
  )
  const [renderNow] = useState(() => new Date())

  const [dateDraft, setDateDraft] = useState<{
    from: string
    to: string
  } | null>(null)
  const hasInvalidHistoryDates = invalidKeys.some(
    (key) => key === 'history_from' || key === 'history_to',
  )
  const [dateError, setDateError] = useState<string | null>(() =>
    hasInvalidHistoryDates ? HISTORY_DATE_RANGE_ERROR : null,
  )
  const [previousInvalidDates, setPreviousInvalidDates] = useState(
    hasInvalidHistoryDates,
  )
  const [seenInvalidKeys, setSeenInvalidKeys] = useState(invalidKeys)
  const previousDatesRef = useRef({
    from: value.historyFrom,
    to: value.historyTo,
  })

  // Re-sync URL date validation whenever the parsed search changes (initial
  // mount, history/back navigation). The one transition invalid -> valid is
  // the canonical URL rewrite; keep the error visible for that rewrite.
  if (seenInvalidKeys !== invalidKeys) {
    setSeenInvalidKeys(invalidKeys)
    setPreviousInvalidDates(hasInvalidHistoryDates)
    if (hasInvalidHistoryDates) {
      setDateError(HISTORY_DATE_RANGE_ERROR)
    } else if (!previousInvalidDates) {
      setDateError(null)
    }
  }

  useEffect(() => {
    const previous = previousDatesRef.current
    if (
      previous.from !== value.historyFrom ||
      previous.to !== value.historyTo
    ) {
      previousDatesRef.current = {
        from: value.historyFrom,
        to: value.historyTo,
      }
      setDateDraft(null)
      setDateError(null)
    }
  }, [value.historyFrom, value.historyTo])

  const effectiveRange = useMemo(
    () =>
      resolveHistoryDateRange({
        range: value.historyRange,
        from: value.historyFrom,
        to: value.historyTo,
        now: renderNow,
      }),
    [value.historyRange, value.historyFrom, value.historyTo, renderNow],
  )

  const entityKeyField = useDebouncedUrlField({
    urlValue: value.historyEntityKey ?? '',
    onCommit: (next) => {
      const trimmed = next.trim()
      writeSearch({
        ...value,
        historyEntityKey: trimmed === '' ? null : trimmed,
      })
    },
    normalize: (next) => {
      const trimmed = next.trim()
      if (trimmed === '') {
        return ''
      }
      return isValidEntityKeyDraft(trimmed) ? trimmed : null
    },
  })
  const entityKeyError =
    entityKeyField.value.trim() !== '' &&
    !isValidEntityKeyDraft(entityKeyField.value)
      ? ENTITY_KEY_ERROR
      : undefined

  const [changeType, setChangeType] = useState<string>(ALL)
  const [changeKey, setChangeKey] = useState('')
  const changeKeyTrimmed = changeKey.trim()
  const changeKeyValid =
    changeKeyTrimmed === '' || isValidEntityKeyDraft(changeKeyTrimmed)
  const changeKeyError =
    changeKeyTrimmed !== '' && !changeKeyValid ? ENTITY_KEY_ERROR : undefined

  const displayedFrom = dateDraft ? dateDraft.from : (value.historyFrom ?? '')
  const displayedTo = dateDraft ? dateDraft.to : (value.historyTo ?? '')

  function selectRange(next: HistoryRange) {
    setDateDraft(null)
    setDateError(null)
    writeSearch({
      ...value,
      historyRange: next,
      historyFrom: null,
      historyTo: null,
      page: 1,
    })
  }

  function updateDate(
    field: 'historyFrom' | 'historyTo',
    next: string,
  ) {
    const trimmed = next.trim()
    if (trimmed !== '' && !isValidIsoDate(trimmed)) {
      return
    }
    const baseFrom = dateDraft ? dateDraft.from : (value.historyFrom ?? '')
    const baseTo = dateDraft ? dateDraft.to : (value.historyTo ?? '')
    const nextFrom = field === 'historyFrom' ? trimmed : baseFrom
    const nextTo = field === 'historyTo' ? trimmed : baseTo
    const candidateFrom = nextFrom === '' ? null : nextFrom
    const candidateTo = nextTo === '' ? null : nextTo
    const effectiveCandidate = resolveHistoryDateRange({
      range: value.historyRange,
      from: candidateFrom,
      to: candidateTo,
      now: renderNow,
    })
    if (
      !isValidHistoryDateRange(
        effectiveCandidate.from,
        effectiveCandidate.to,
      )
    ) {
      setDateDraft({ from: nextFrom, to: nextTo })
      setDateError(HISTORY_DATE_RANGE_ERROR)
      return
    }
    setDateDraft(null)
    setDateError(null)
    writeSearch({
      ...value,
      historyFrom: nextFrom === '' ? null : nextFrom,
      historyTo: nextTo === '' ? null : nextTo,
      page: 1,
    })
  }

  function resetPageIfNeeded() {
    if (value.page !== 1) {
      writeSearch({ ...value, page: 1 })
    }
  }

  function clearChangeFilters() {
    setChangeType(ALL)
    setChangeKey('')
    resetPageIfNeeded()
  }

  const trendsParams = useMemo(
    () => ({
      metric: value.historyMetric ?? undefined,
      entity_type: value.historyEntityType ?? undefined,
      entity_key: value.historyEntityKey ?? undefined,
      from: effectiveRange.from,
      to: effectiveRange.to,
    }),
    [
      value.historyMetric,
      value.historyEntityType,
      value.historyEntityKey,
      effectiveRange.from,
      effectiveRange.to,
    ],
  )

  const changesParams = useMemo(
    () => ({
      entity_type: changeType === ALL ? undefined : changeType,
      entity_key:
        changeKeyValid && changeKeyTrimmed !== ''
          ? changeKeyTrimmed
          : undefined,
      from: effectiveRange.from,
      to: effectiveRange.to,
      limit: NETWORK_PAGE_SIZE,
      offset: (Math.max(1, value.page) - 1) * NETWORK_PAGE_SIZE,
    }),
    [
      changeType,
      changeKeyValid,
      changeKeyTrimmed,
      effectiveRange.from,
      effectiveRange.to,
      value.page,
    ],
  )

  const trendsQuery = useNetworkTrends(trendsParams)
  const changesQuery = useNetworkChanges(changesParams)

  const trends = trendsQuery.data
  const rawSeries = trends?.metrics ?? []
  const charts = rawSeries.filter(
    (series) => Array.isArray(series.points) && series.points.length > 0,
  )
  const visibleSeries = charts.slice(0, MAX_TREND_CHARTS)
  const hiddenSeriesCount = charts.length - visibleSeries.length

  const extraNotices = Array.from(
    new Set(
      (trends?.notices ?? [])
        .filter(
          (notice): notice is string =>
            typeof notice === 'string' &&
            notice.trim() !== '' &&
            notice !== HISTORY_NOTICE,
        ),
    ),
  )

  const changes = changesQuery.data?.items ?? []
  const changeTotal = changesQuery.data?.total ?? 0
  const changeLimit = changesQuery.data?.limit ?? NETWORK_PAGE_SIZE
  const changePageCount = Math.max(
    1,
    Math.ceil(changeTotal / Math.max(1, changeLimit)),
  )

  const changeColumns: DataTableColumn<NetworkChangeEventSummary>[] = [
    {
      id: 'date',
      header: 'Data snapshotu',
      mobile: 'title',
      cell: (row) => formatDate(row.snapshot_date),
    },
    {
      id: 'entityType',
      header: 'Typ encji',
      mobile: 'meta',
      cell: (row) => changeEntityTypeLabel(row.entity_type),
    },
    {
      id: 'entityKey',
      header: 'Klucz encji',
      mobile: 'meta',
      cell: (row) => (
        <span className="break-words">{row.entity_key ?? 'Brak danych'}</span>
      ),
    },
    {
      id: 'kind',
      header: 'Rodzaj zmiany',
      mobile: 'body',
      cell: (row) => (
        <StatusBadge tone={changeKindTone(row.change_kind)}>
          {changeKindLabel(row.change_kind)}
        </StatusBadge>
      ),
    },
    {
      id: 'fields',
      header: 'Zmienione pola',
      mobile: 'body',
      cell: (row) => (
        <span className="break-words">
          {safeChangedFields(row.changed_fields)}
        </span>
      ),
    },
    {
      id: 'details',
      header: 'Szczegóły',
      mobile: 'body',
      cell: (row) => <ChangeDetails event={row} />,
    },
  ]

  return (
    <div
      data-testid="network-history"
      className="flex min-w-0 flex-col gap-4"
    >
      <NetworkSectionHeading>Historia i trendy</NetworkSectionHeading>

      <div className="flex min-w-0 flex-col gap-2">
        <NetworkNote testId="network-history-notice">
          {HISTORY_NOTICE}
        </NetworkNote>
        <NetworkNote testId="network-history-attribution">
          {HISTORY_ATTRIBUTION}
        </NetworkNote>
      </div>

      <section
        aria-label="Sterowanie zakresem i trendami historii"
        className="flex min-w-0 flex-col gap-3 rounded-lg border border-border bg-card p-3"
      >
        <div className="flex min-w-0 flex-col gap-2">
          <span className="text-xs font-medium tracking-wide text-muted-foreground uppercase">
            Zakres czasu
          </span>
          <SegmentedControl
            ariaLabel="Zakres czasu historii"
            value={value.historyRange}
            onValueChange={(next) => selectRange(next as HistoryRange)}
            options={HISTORY_RANGES.map((range) => ({
              value: range,
              label: HISTORY_RANGE_LABELS[range],
            }))}
          />
        </div>

        <div className="flex min-w-0 flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-end">
          <Field
            id="network-history-from"
            label="Data od"
            className="min-w-0 flex-1 basis-full sm:basis-44"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="date"
                value={displayedFrom}
                autoComplete="off"
                aria-invalid={dateError ? true : undefined}
                aria-describedby={
                  dateError ? 'network-history-date-error' : undefined
                }
                onChange={(event) =>
                  updateDate('historyFrom', event.target.value)
                }
              />
            )}
          </Field>
          <Field
            id="network-history-to"
            label="Data do"
            className="min-w-0 flex-1 basis-full sm:basis-44"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                type="date"
                value={displayedTo}
                autoComplete="off"
                aria-invalid={dateError ? true : undefined}
                aria-describedby={
                  dateError ? 'network-history-date-error' : undefined
                }
                onChange={(event) =>
                  updateDate('historyTo', event.target.value)
                }
              />
            )}
          </Field>
          <p
            data-testid="network-history-effective-range"
            className="min-w-0 pb-2 text-xs break-words text-muted-foreground"
          >
            {`${effectiveRange.custom ? 'Zakres własny' : 'Okres'}: ${formatDate(effectiveRange.from)} – ${formatDate(effectiveRange.to)}`}
          </p>
        </div>

        {dateError ? (
          <div id="network-history-date-error">
            <NetworkNote
              tone="danger"
              testId="network-history-date-error"
              role="alert"
            >
              {dateError}
            </NetworkNote>
          </div>
        ) : null}

        <div className="grid min-w-0 gap-3 sm:grid-cols-2 lg:grid-cols-3">
          <Field
            id="network-history-metric"
            label="Metryka"
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={value.historyMetric ?? ALL}
                onValueChange={(next) => {
                  writeSearch({
                    ...value,
                    historyMetric:
                      next === ALL
                        ? null
                        : (next as typeof value.historyMetric),
                  })
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Metryka trendu"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL}>Wszystkie metryki</SelectItem>
                  {HISTORY_METRICS.map((metric) => (
                    <SelectItem key={metric} value={metric}>
                      {TREND_METRIC_LABELS[metric]}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>

          <Field
            id="network-history-entity-type"
            label="Typ encji"
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={value.historyEntityType ?? ALL}
                onValueChange={(next) => {
                  writeSearch({
                    ...value,
                    historyEntityType:
                      next === ALL
                        ? null
                        : (next as typeof value.historyEntityType),
                  })
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Typ encji trendu"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL}>Wszystkie typy</SelectItem>
                  {HISTORY_ENTITY_TYPES.map((entityType) => (
                    <SelectItem key={entityType} value={entityType}>
                      {trendEntityTypeLabel(entityType)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>

          <Field
            id="network-history-entity-key"
            label="Klucz encji trendu"
            error={entityKeyError}
            hint="Kraj: kod ISO2; źródło: klucz; IXP/miasto/trasa: identyfikator."
            className="min-w-0"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={entityKeyField.value}
                placeholder="np. PL, 10, ROUTEVIEWS"
                autoComplete="off"
                onChange={(event) => entityKeyField.onChange(event.target.value)}
              />
            )}
          </Field>
        </div>
      </section>

      <section
        data-testid="network-history-trends"
        aria-label="Trendy sieci"
        className="flex min-w-0 flex-col gap-3"
      >
        <SectionHeading>Trendy</SectionHeading>

        {extraNotices.map((notice) => (
          <NetworkNote
            key={notice}
            testId="network-history-trend-notice"
          >
            {notice}
          </NetworkNote>
        ))}

        <QueryState
          isPending={trendsQuery.isPending}
          isError={trendsQuery.isError}
          error={trendsQuery.error}
          onRetry={() => trendsQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać trendów sieci."
          isEmpty={
            !trendsQuery.isPending &&
            !trendsQuery.isError &&
            (trends?.gated === true ||
              trends?.available === false ||
              charts.length === 0)
          }
          loading={<LoadingState variant="cards" />}
          empty={
            trends?.gated === true ? (
              <EmptyState
                title="Dane historii są niedostępne"
                description={HISTORY_GATED_NOTE}
              />
            ) : (
              <EmptyState
                title="Brak serii trendów w wybranych filtrach"
                description="Zmień okres, metrykę lub encję — brak danych nie oznacza braku zmian."
              />
            )
          }
        >
          {visibleSeries.length > 0 ? (
            <div className="grid min-w-0 gap-3 lg:grid-cols-2">
              {visibleSeries.map((series, index) => (
                <TrendChart
                  key={seriesKey(series, index)}
                  series={series}
                  from={effectiveRange.from}
                  to={effectiveRange.to}
                />
              ))}
            </div>
          ) : null}
          {hiddenSeriesCount > 0 ? (
            <NetworkNote testId="network-history-more-series">
              {`Wyświetlono pierwsze ${MAX_TREND_CHARTS} z ${charts.length} serii — zawęź metrykę lub typ encji, aby zobaczyć pozostałe.`}
            </NetworkNote>
          ) : null}
        </QueryState>
      </section>

      <section
        data-testid="network-history-changes"
        aria-label="Zmiany w sieci"
        className="flex min-w-0 flex-col gap-3"
      >
        <SectionHeading>Zmiany w sieci</SectionHeading>

        <FilterBar
          onClear={clearChangeFilters}
          hasActiveFilters={changeType !== ALL || changeKey !== ''}
        >
          <Field
            id="network-history-change-type"
            label="Typ encji zmian"
            className="min-w-0 flex-1 basis-full sm:basis-48"
          >
            {({ id, ...controlProps }) => (
              <Select
                value={changeType}
                onValueChange={(next) => {
                  setChangeType(next)
                  resetPageIfNeeded()
                }}
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Typ encji zmian"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  <SelectItem value={ALL}>Wszystkie typy</SelectItem>
                  {CHANGE_ENTITY_TYPES.map((entityType) => (
                    <SelectItem key={entityType} value={entityType}>
                      {changeEntityTypeLabel(entityType)}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>
          <Field
            id="network-history-change-key"
            label="Klucz encji zmian"
            error={changeKeyError}
            className="min-w-0 flex-1 basis-full sm:basis-48"
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={changeKey}
                placeholder="np. 32, 1, 101"
                autoComplete="off"
                onChange={(event) => {
                  setChangeKey(event.target.value)
                  resetPageIfNeeded()
                }}
              />
            )}
          </Field>
        </FilterBar>

        <QueryState
          isPending={changesQuery.isPending}
          isError={changesQuery.isError}
          error={changesQuery.error}
          onRetry={() => changesQuery.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać historii zmian sieci."
          isEmpty={
            !changesQuery.isPending &&
            !changesQuery.isError &&
            changes.length === 0
          }
          loading={<LoadingState variant="table" />}
          empty={
            <EmptyState title="Brak zmian w wybranych filtrach." />
          }
        >
          <div className="min-w-0">
            <DataTable
              rows={changes}
              columns={changeColumns}
              rowKey={(row) => row.id}
              rowTestId={() => 'network-history-change-row'}
              ariaLabel="Historia zmian sieci"
            />
          </div>
          <Pagination
            page={value.page}
            pageCount={changePageCount}
            total={changeTotal}
            onPageChange={(next) => writeSearch({ ...value, page: next })}
          />
        </QueryState>
      </section>

      <WatchlistPanel />
    </div>
  )
}
