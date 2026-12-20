import type { ReactNode } from 'react'
import { Link } from 'react-router-dom'
import {
  Bell,
  Compass,
  Crosshair,
  Database,
  Gauge,
  RadioTower,
  ScanSearch,
  Sun,
  Activity,
} from 'lucide-react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { MetricList, type MetricListItem } from '@/components/data/metric-list'
import { QueryState } from '@/components/data/query-state'
import { StatusBadge } from '@/components/data/status-badge'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { useAuth } from '@/features/auth/useAuth'
import {
  favoriteDisplayLabel,
  favoriteHref,
  favoriteSubtitle,
} from '@/features/favorites/useFavorites'
import { formatKp, formatSpeed } from '@/features/propagation/format'
import { formatCount, formatDateTime } from '@/lib/format'
import {
  alertStatusLabel,
  alertStatusTone,
  freshnessLevelLabel,
  freshnessSourceLabel,
  freshnessStatusLabel,
  freshnessStatusTone,
} from '@/lib/freshnessLabels'
import { labelOf } from '@/lib/labels'
import { cn } from '@/lib/utils'
import type {
  AlertEventSummary,
  FavoriteItem,
  SourceFreshness,
} from '@/types/api'

import { useDashboardSummary } from './useDashboard'

interface Shortcut {
  to: string
  label: string
  icon: typeof Bell
}

const SHORTCUTS: readonly Shortcut[] = [
  { to: '/bts', label: 'BTS', icon: RadioTower },
  { to: '/map?panel=scanner', label: 'Skaner', icon: ScanSearch },
  { to: '/map?panel=los', label: 'LOS', icon: Crosshair },
  { to: '/propagation', label: 'Propagacja', icon: Sun },
  { to: '/watchdogs', label: 'Watchdogi', icon: Bell },
  { to: '/open-data', label: 'Dane otwarte', icon: Database },
  { to: '/tools', label: 'Narzędzia', icon: Compass },
]

const DASHBOARD_FAVORITES_LIMIT = 5

const SHORTCUT_LINK_CLASS =
  'inline-flex min-w-0 items-center gap-2 rounded-lg border border-border bg-background px-3 py-2 text-sm font-medium text-foreground outline-none transition-colors hover:bg-muted focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 pointer-coarse:min-w-11'

const CARD_LINK_CLASS =
  'inline-flex min-h-8 items-center rounded-md px-1 text-sm font-medium text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11'

function DashboardCard({
  title,
  description,
  action,
  testId,
  children,
}: {
  title: string
  description?: string
  action?: ReactNode
  testId: string
  children: ReactNode
}) {
  const titleId = `${testId}-title`

  return (
    <Card
      data-testid={testId}
      aria-labelledby={titleId}
      className="min-w-0 gap-3 py-4"
    >
      <CardHeader className="gap-1 px-4">
        <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
          <div className="flex min-w-0 flex-col gap-1">
            <CardTitle as="h2" id={titleId} className="text-sm font-semibold">
              {title}
            </CardTitle>
            {description ? (
              <p className="text-xs break-words text-muted-foreground">
                {description}
              </p>
            ) : null}
          </div>
          {action ? <div className="shrink-0">{action}</div> : null}
        </div>
      </CardHeader>
      <CardContent className="min-w-0 px-4">{children}</CardContent>
    </Card>
  )
}

function KpiCard({
  label,
  value,
  hint,
  testId,
  warn = false,
}: {
  label: string
  value: ReactNode
  hint: string
  testId: string
  warn?: boolean
}) {
  return (
    <Card data-testid={testId} className="min-w-0 gap-2 py-4">
      <CardHeader className="px-4">
        <p className="text-xs font-medium tracking-wide text-muted-foreground uppercase break-words">
          {label}
        </p>
      </CardHeader>
      <CardContent className="flex min-w-0 flex-col gap-1 px-4">
        <p
          className={cn(
            'text-2xl font-semibold break-words tabular-nums',
            warn ? 'text-destructive' : '',
          )}
        >
          {value}
        </p>
        <p className="text-xs break-words text-muted-foreground">{hint}</p>
      </CardContent>
    </Card>
  )
}

const freshnessColumns: DataTableColumn<SourceFreshness>[] = [
  {
    id: 'source',
    header: 'Źródło',
    mobile: 'title',
    cell: (row) => (
      <span className="font-medium break-words">
        {freshnessSourceLabel(row.source)}
      </span>
    ),
  },
  {
    id: 'freshness',
    header: 'Świeżość',
    mobile: 'meta',
    cell: (row) => freshnessLevelLabel(row.data_freshness),
  },
  {
    id: 'last-success',
    header: 'Ostatni sukces',
    mobile: 'body',
    cell: (row) => (
      <span className="text-muted-foreground">
        {formatDateTime(row.last_success_at)}
      </span>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'actions',
    cell: (row) => (
      <StatusBadge tone={freshnessStatusTone(row.stale)}>
        {freshnessStatusLabel(row.stale)}
      </StatusBadge>
    ),
  },
]

function AlertItem({ event }: { event: AlertEventSummary }) {
  return (
    <li className="flex min-w-0 flex-col gap-1 rounded-lg border border-border p-3">
      <div className="flex min-w-0 flex-wrap items-start justify-between gap-2">
        <span className="min-w-0 text-sm font-medium break-words">
          {event.title || 'Zdarzenie watchdog'}
        </span>
        <StatusBadge tone={alertStatusTone(event.status)}>
          {alertStatusLabel(event.status)}
        </StatusBadge>
      </div>
      <p className="text-xs break-words text-muted-foreground">
        {labelOf('watchdogEvent', event.event_type)} ·{' '}
        {formatDateTime(event.created_at)}
      </p>
    </li>
  )
}

function DashboardFavoriteRow({ item }: { item: FavoriteItem }) {
  const label = favoriteDisplayLabel(item)
  const href = favoriteHref(item)
  const subtitle = favoriteSubtitle(item)

  return (
    <li
      data-testid="dashboard-favorite-row"
      className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-border p-2.5"
    >
      <div className="flex min-w-0 flex-1 flex-col gap-0.5">
        {href ? (
          <Link
            className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center w-fit max-w-full rounded-md text-sm font-medium break-words text-primary underline-offset-4 outline-none hover:underline focus-visible:ring-3 focus-visible:ring-ring/50"
            to={href}
          >
            {label}
          </Link>
        ) : (
          <span className="text-sm font-medium break-words">{label}</span>
        )}
        {subtitle ? (
          <span className="text-xs break-words text-muted-foreground">
            {subtitle}
          </span>
        ) : null}
      </div>
      {!item.available ? (
        <StatusBadge tone="warning">Niedostępne</StatusBadge>
      ) : null}
    </li>
  )
}

export function DashboardPage() {
  const { user } = useAuth()
  const { coverage, propagation, liveSummary, watchdogEvents, favorites } =
    useDashboardSummary()
  const isAdmin = user?.role === 'admin'

  const coverageData = coverage.data
  const live = liveSummary.data
  const propagationData = propagation.data
  const events = watchdogEvents.data?.items ?? []
  const favoriteItems = (favorites.data?.items ?? []).slice(
    0,
    DASHBOARD_FAVORITES_LIMIT,
  )

  const freshSources =
    coverageData?.freshness.filter((source) => !source.stale).length ?? 0
  const staleSources =
    coverageData?.freshness.filter((source) => source.stale).length ?? 0

  const liveItems: MetricListItem[] = live
    ? [
        {
          label: 'Przemienniki',
          value: formatCount(live.repeaters),
          hint: `Aktualizacja: ${formatDateTime(live.last_repeater_update)}`,
        },
        {
          label: 'Sondy',
          value: formatCount(live.sondes),
          hint: `Aktualizacja: ${formatDateTime(live.last_sonde_update)}`,
        },
        {
          label: 'WebSDR',
          value: formatCount(live.web_sdrs),
          hint: `Sprawdzenie: ${formatDateTime(live.last_web_sdr_check)}`,
        },
        {
          label: 'Węzły mesh',
          value: formatCount(live.mesh_nodes.total),
          hint: `Meshtastic: ${formatCount(
            live.mesh_nodes.meshtastic,
          )} · MeshCore: ${formatCount(live.mesh_nodes.meshcore)}`,
        },
      ]
    : []

  const kpValue =
    propagationData?.geomagnetic.kp_3h ??
    propagationData?.geomagnetic.kp_estimated ??
    null
  const solarWindSpeed = propagationData?.solar_wind.speed_kms ?? null
  const spaceAlerts = propagationData?.alerts.alerts ?? []
  const hasPropagationData =
    propagationData !== undefined &&
    (kpValue !== null || solarWindSpeed !== null || spaceAlerts.length > 0)

  const propagationItems: MetricListItem[] = propagationData
    ? [
        {
          label: 'Kp',
          value: formatKp(kpValue),
          hint: 'Indeks geomagnetyczny',
        },
        {
          label: 'Wiatr słoneczny',
          value: formatSpeed(solarWindSpeed),
          hint: 'Prędkość wiatru słonecznego',
        },
        {
          label: 'Alerty kosmiczne',
          value: formatCount(spaceAlerts.length),
          hint: spaceAlerts[0]?.message || 'Brak aktywnych alertów',
        },
      ]
    : []

  const liveIsEmpty =
    live !== undefined &&
    live.repeaters + live.sondes + live.web_sdrs + live.mesh_nodes.total === 0

  return (
    <section
      data-testid="dashboard-page"
      aria-label="Pulpit"
      className="@container flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Pulpit"
        description="Szybki start: kluczowe wskaźniki, warunki propagacji, ostatnie alerty i świeżość źródeł."
        actions={
          <Button asChild>
            <Link to="/map">Otwórz mapę</Link>
          </Button>
        }
      />

      <Card className="min-w-0 gap-3 py-4">
        <CardHeader className="gap-1 px-4">
          <CardTitle as="h2" className="text-sm font-semibold">
            Skróty
          </CardTitle>
          <p className="text-xs text-muted-foreground">
            Najczęściej używane widoki i narzędzia.
          </p>
        </CardHeader>
        <CardContent className="min-w-0 px-4">
          <ul
            data-testid="dashboard-shortcuts"
            className="grid min-w-0 grid-cols-2 gap-2 sm:grid-cols-3 lg:grid-cols-4"
          >
            {SHORTCUTS.map((shortcut) => {
              const Icon = shortcut.icon

              return (
                <li key={shortcut.to} className="min-w-0">
                  <Link to={shortcut.to} className={SHORTCUT_LINK_CLASS}>
                    <Icon
                      aria-hidden="true"
                      className="size-4 shrink-0 text-muted-foreground"
                    />
                    <span className="truncate">{shortcut.label}</span>
                  </Link>
                </li>
              )
            })}
          </ul>
        </CardContent>
      </Card>

      <section
        aria-labelledby="dashboard-kpi-title"
        className="flex min-w-0 flex-col gap-3"
      >
        <div className="flex flex-col gap-1">
          <h2 id="dashboard-kpi-title" className="text-base font-semibold">
            Kluczowe wskaźniki
          </h2>
          <p className="text-sm text-muted-foreground">
            Bieżące podsumowanie katalogu stacji UKE i świeżości źródeł.
          </p>
        </div>
        <QueryState
          isPending={coverage.isPending && !coverageData}
          isError={coverage.isError && !coverageData}
          error={coverage.error}
          onRetry={() => coverage.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać wskaźników pokrycia."
          isEmpty={
            !coverage.isError &&
            coverageData !== undefined &&
            coverageData.totals.stations === 0 &&
            coverageData.freshness.length === 0
          }
          loading={<LoadingState variant="cards" />}
          empty={
            <EmptyState
              title="Brak danych o pokryciu"
              description="Brak aktywnych stacji UKE w bieżącym katalogu."
            />
          }
        >
          {coverageData ? (
            <div className="flex min-w-0 flex-col gap-3">
              {coverage.isError ? (
                <ErrorState
                  message="Nie udało się odświeżyć wskaźników pokrycia. Pokazuję ostatnie znane dane."
                  onRetry={() => coverage.refetch({ throwOnError: true })}
                />
              ) : null}
              <div className="grid min-w-0 grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-5">
                <KpiCard
                  testId="dashboard-kpi-stations"
                  label="Aktywne stacje"
                  value={formatCount(coverageData.totals.stations)}
                  hint="Aktywne stacje UKE"
                />
                <KpiCard
                  testId="dashboard-kpi-channels"
                  label="Kanały"
                  value={formatCount(coverageData.totals.channels)}
                  hint="Aktywne kanały stacji"
                />
                <KpiCard
                  testId="dashboard-kpi-operators"
                  label="Operatorzy"
                  value={formatCount(coverageData.totals.operators)}
                  hint="Unikalni operatorzy"
                />
                <KpiCard
                  testId="dashboard-kpi-fresh"
                  label="Źródła w normie"
                  value={formatCount(freshSources)}
                  hint="Źródła z aktualnym sukcesem"
                />
                <KpiCard
                  testId="dashboard-kpi-stale"
                  label="Przestarzałe źródła"
                  value={formatCount(staleSources)}
                  hint="Źródła po progu świeżości"
                  warn={staleSources > 0}
                />
              </div>
            </div>
          ) : null}
        </QueryState>
      </section>

      <div className="grid min-w-0 gap-4 @5xl:grid-cols-2">
        <DashboardCard
          testId="dashboard-live"
          title="Dane na żywo"
          description="Bieżące liczniki feedów live: przemienniki, sondy, WebSDR i węzły mesh."
          action={
            <Link className={CARD_LINK_CLASS} to="/map?panel=live">
              Panel na żywo
            </Link>
          }
        >
          <QueryState
            isPending={liveSummary.isPending && !live}
            isError={liveSummary.isError && !live}
            error={liveSummary.error}
            onRetry={() => liveSummary.refetch({ throwOnError: true })}
            errorFallback="Nie udało się pobrać danych na żywo."
            isEmpty={!liveSummary.isError && liveIsEmpty}
            loading={<LoadingState variant="cards" />}
            empty={
              <EmptyState
                title="Brak danych na żywo"
                description="Żaden z feedów live nie zwrócił aktualnie danych."
              />
            }
          >
            {live ? (
              <div className="flex min-w-0 flex-col gap-3">
                {liveSummary.isError ? (
                  <ErrorState
                    message="Nie udało się odświeżyć danych na żywo. Pokazuję ostatnie znane dane."
                    onRetry={() => liveSummary.refetch({ throwOnError: true })}
                  />
                ) : null}
                <MetricList columns={2} items={liveItems} />
              </div>
            ) : null}
          </QueryState>
        </DashboardCard>

        <DashboardCard
          testId="dashboard-propagation"
          title="Propagacja"
          description="Warunki jonosferyczne i aktywność słoneczna z NOAA SWPC."
          action={
            <Link className={CARD_LINK_CLASS} to="/propagation">
              Szczegóły propagacji
            </Link>
          }
        >
          <QueryState
            isPending={propagation.isPending && !propagationData}
            isError={propagation.isError && !propagationData}
            error={propagation.error}
            onRetry={() => propagation.refetch({ throwOnError: true })}
            errorFallback="Nie udało się pobrać danych propagacji."
            isEmpty={!propagation.isError && propagationData !== undefined && !hasPropagationData}
            loading={<LoadingState variant="cards" />}
            empty={<EmptyState title="Brak danych propagacji." />}
          >
            {propagationData ? (
              <div className="flex min-w-0 flex-col gap-3">
                {propagation.isError ? (
                  <ErrorState
                    message="Nie udało się odświeżyć danych propagacji. Pokazuję ostatnie znane dane."
                    onRetry={() => propagation.refetch({ throwOnError: true })}
                  />
                ) : null}
                <MetricList columns={3} items={propagationItems} />
                <p className="text-xs text-muted-foreground">
                  Stan na: {formatDateTime(propagationData.generated_at)}
                </p>
              </div>
            ) : null}
          </QueryState>
        </DashboardCard>
      </div>

      <DashboardCard
        testId="dashboard-alerts"
        title="Ostatnie alerty"
        description="Ostatnie zdarzenia zakolejkowane dla Twoich watchdogów."
        action={
          <Link className={CARD_LINK_CLASS} to="/watchdogs">
            Wszystkie watchdogi
          </Link>
        }
      >
        <QueryState
          isPending={watchdogEvents.isPending && !watchdogEvents.data}
          isError={watchdogEvents.isError && !watchdogEvents.data}
          error={watchdogEvents.error}
          onRetry={() => watchdogEvents.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać ostatnich alertów."
          isEmpty={
            !watchdogEvents.isError &&
            watchdogEvents.data !== undefined &&
            events.length === 0
          }
          loading={<LoadingState variant="table" />}
          empty={
            <EmptyState
              title="Brak alertów"
              description="Nie masz jeszcze żadnych zdarzeń watchdogów."
            />
          }
        >
          {watchdogEvents.data ? (
            <div className="flex min-w-0 flex-col gap-3">
              {watchdogEvents.isError ? (
                <ErrorState
                  message="Nie udało się odświeżyć ostatnich alertów. Pokazuję ostatnie znane dane."
                  onRetry={() =>
                    watchdogEvents.refetch({ throwOnError: true })
                  }
                />
              ) : null}
              {events.length > 0 ? (
                <ul
                  data-testid="dashboard-alerts-list"
                  className="flex min-w-0 flex-col gap-2"
                >
                  {events.map((event) => (
                    <AlertItem key={event.id} event={event} />
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}
        </QueryState>
      </DashboardCard>

      <DashboardCard
        testId="dashboard-favorites"
        title="Ulubione"
        description="Szybkie linki do zapisanych stacji, BTS i przemienników."
        action={
          <Link className={CARD_LINK_CLASS} to="/favorites">
            Wszystkie ulubione
          </Link>
        }
      >
        <QueryState
          isPending={favorites.isPending && !favorites.data}
          isError={favorites.isError && !favorites.data}
          error={favorites.error}
          onRetry={() => favorites.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać ulubionych."
          isEmpty={
            !favorites.isError &&
            favorites.data !== undefined &&
            favoriteItems.length === 0
          }
          loading={<LoadingState variant="table" />}
          empty={
            <EmptyState title="Brak ulubionych — dodaj stację z karty stacji" />
          }
        >
          {favorites.data ? (
            <div className="flex min-w-0 flex-col gap-3">
              {favorites.isError ? (
                <ErrorState
                  message="Nie udało się odświeżyć ulubionych. Pokazuję ostatnie znane dane."
                  onRetry={() => favorites.refetch({ throwOnError: true })}
                />
              ) : null}
              {favoriteItems.length > 0 ? (
                <ul
                  data-testid="dashboard-favorites-list"
                  className="flex min-w-0 flex-col gap-2"
                >
                  {favoriteItems.map((item) => (
                    <DashboardFavoriteRow
                      key={`${item.entity_type}:${item.entity_key}`}
                      item={item}
                    />
                  ))}
                </ul>
              ) : null}
            </div>
          ) : null}
        </QueryState>
      </DashboardCard>

      <DashboardCard
        testId="dashboard-freshness"
        title="Świeżość źródeł"
        description="Ostatnie udane aktualizacje źródeł workerów."
        action={
          <Link className={CARD_LINK_CLASS} to="/analytics">
            Pełna analiza
          </Link>
        }
      >
        <QueryState
          isPending={coverage.isPending && !coverageData}
          isError={coverage.isError && !coverageData}
          error={coverage.error}
          onRetry={() => coverage.refetch({ throwOnError: true })}
          errorFallback="Nie udało się pobrać świeżości źródeł."
          isEmpty={
            !coverage.isError &&
            coverageData !== undefined &&
            coverageData.freshness.length === 0
          }
          loading={<LoadingState variant="table" />}
          empty={<EmptyState title="Brak danych o świeżości źródeł." />}
        >
          {coverageData ? (
            <div className="flex min-w-0 flex-col gap-3">
              {coverage.isError ? (
                <ErrorState
                  message="Nie udało się odświeżyć świeżości źródeł. Pokazuję ostatnie znane dane."
                  onRetry={() => coverage.refetch({ throwOnError: true })}
                />
              ) : null}
              {coverageData.freshness.length > 0 ? (
                <div data-testid="dashboard-freshness-table" className="min-w-0">
                  <DataTable
                    rows={coverageData.freshness}
                    columns={freshnessColumns}
                    rowKey={(row) => row.source}
                    rowTestId={() => 'dashboard-freshness-row'}
                    ariaLabel="Świeżość źródeł workerów"
                  />
                </div>
              ) : null}
            </div>
          ) : null}
        </QueryState>
      </DashboardCard>

      {isAdmin ? (
        <DashboardCard
          testId="dashboard-admin"
          title="Administracja"
          description="Skróty do paneli administracyjnych."
        >
          <ul
            data-testid="dashboard-admin-links"
            className="grid min-w-0 gap-2 sm:grid-cols-2"
          >
            <li className="min-w-0">
              <Button asChild variant="outline" className="w-full justify-start">
                <Link to="/admin/data-status">
                  <Gauge aria-hidden="true" />
                  Status danych
                </Link>
              </Button>
            </li>
            <li className="min-w-0">
              <Button asChild variant="outline" className="w-full justify-start">
                <Link to="/admin/workers">
                  <Activity aria-hidden="true" />
                  Workery
                </Link>
              </Button>
            </li>
          </ul>
        </DashboardCard>
      ) : null}
    </section>
  )
}
