import { lazy, Suspense, useEffect, type ReactNode } from 'react'
import {
  createBrowserRouter,
  Navigate,
  Outlet,
  useMatches,
  type RouteObject,
} from 'react-router-dom'

import { Skeleton } from '@/components/ui/skeleton'
import { RouteErrorPage } from '@/app/RouteErrorPage'
import { AuthProvider } from '@/features/auth/AuthProvider'
import { AlertStreamBridge } from '@/features/events/AlertStreamBridge'
import { LoginPage } from '@/features/auth/LoginPage'
import { RequireAdmin } from '@/features/auth/RequireAdmin'
import { RequireAuth } from '@/features/auth/RequireAuth'
import { ConfigProvider } from '@/features/config/ConfigProvider'
import { useAppConfig } from '@/features/config/useAppConfig'
import { useAuth } from '@/features/auth/useAuth'
import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import {
  OPEN_DATA_DEFAULT_SECTION_ID,
  OPEN_DATA_SECTIONS,
} from '@/features/open-data/sections'
import { NotFound } from '@/routes/NotFound'

export const APP_NAME = 'RF Platform'

export interface RouteHandle {
  title: string
  breadcrumb?: string
}

// Route-level code splitting keeps MapLibre, the analysis panels, and the admin
// screens out of the login bundle.
const AppShell = lazy(() =>
  import('@/components/layout/app-shell').then((module) => ({
    default: module.AppShell,
  })),
)
const MapShell = lazy(() =>
  import('@/components/layout/map-shell').then((module) => ({
    default: module.MapShell,
  })),
)
const MapPage = lazy(() =>
  import('@/routes/MapPage').then((module) => ({ default: module.MapPage })),
)
const DashboardPage = lazy(() =>
  import('@/features/dashboard/DashboardPage').then((module) => ({
    default: module.DashboardPage,
  })),
)
const WatchdogsPage = lazy(() =>
  import('@/features/watchdogs/WatchdogsPage').then((module) => ({
    default: module.WatchdogsPage,
  })),
)
const ToolsPage = lazy(() =>
  import('@/features/tools/ToolsPage').then((module) => ({
    default: module.ToolsPage,
  })),
)
const AboutPage = lazy(() =>
  import('@/features/about/AboutPage').then((module) => ({
    default: module.AboutPage,
  })),
)
const SettingsPage = lazy(() =>
  import('@/features/settings/SettingsPage').then((module) => ({
    default: module.SettingsPage,
  })),
)
const ChangelogPage = lazy(() =>
  import('@/features/changelog/ChangelogPage').then((module) => ({
    default: module.ChangelogPage,
  })),
)
const AnalyticsPage = lazy(() =>
  import('@/features/analytics/AnalyticsPage').then((module) => ({
    default: module.AnalyticsPage,
  })),
)
const ChangesPage = lazy(() =>
  import('@/features/changes/ChangesPage').then((module) => ({
    default: module.ChangesPage,
  })),
)
const FavoritesPage = lazy(() =>
  import('@/features/favorites/FavoritesPage').then((module) => ({
    default: module.FavoritesPage,
  })),
)
const NotificationsPage = lazy(() =>
  import('@/features/notifications/NotificationsPage').then((module) => ({
    default: module.NotificationsPage,
  })),
)
const DataDumpPage = lazy(() =>
  import('@/features/export/DataDumpPage').then((module) => ({
    default: module.DataDumpPage,
  })),
)
const ExportPolicyPage = lazy(() =>
  import('@/features/export/ExportPolicyPage').then((module) => ({
    default: module.ExportPolicyPage,
  })),
)
const NetworkPage = lazy(() =>
  import('@/features/network/NetworkPage').then((module) => ({
    default: module.NetworkPage,
  })),
)
const OpenDataLayout = lazy(() =>
  import('@/features/open-data/OpenDataLayout').then((module) => ({
    default: module.OpenDataLayout,
  })),
)
const BtsPage = lazy(() =>
  import('@/features/bts/BtsPage').then((module) => ({
    default: module.BtsPage,
  })),
)
const StationReportPage = lazy(() =>
  import('@/features/reports/StationReportPage').then((module) => ({
    default: module.StationReportPage,
  })),
)
const BtsReportPage = lazy(() =>
  import('@/features/reports/BtsReportPage').then((module) => ({
    default: module.BtsReportPage,
  })),
)
const PropagationPage = lazy(() =>
  import('@/features/propagation/PropagationPage').then((module) => ({
    default: module.PropagationPage,
  })),
)
const AdminUsersPage = lazy(() =>
  import('@/features/admin/UsersPage').then((module) => ({
    default: module.UsersPage,
  })),
)
const AdminIngestRunsPage = lazy(() =>
  import('@/features/admin/IngestRunsPage').then((module) => ({
    default: module.IngestRunsPage,
  })),
)
const AdminDataStatusPage = lazy(() =>
  import('@/features/admin/data-status/DataStatusPage').then((module) => ({
    default: module.DataStatusPage,
  })),
)
const AdminWorkersPage = lazy(() =>
  import('@/features/admin/workers/WorkersPage').then((module) => ({
    default: module.WorkersPage,
  })),
)
const AdminSourcesPage = lazy(() =>
  import('@/features/admin/sources/SourcesPage').then((module) => ({
    default: module.SourcesPage,
  })),
)
const AdminManualImportsPage = lazy(() =>
  import('@/features/admin/manual-imports/ManualImportsPage').then((module) => ({
    default: module.ManualImportsPage,
  })),
)
const AdminWebSdrsPage = lazy(() =>
  import('@/features/admin/web-sdrs/WebSdrsPage').then((module) => ({
    default: module.WebSdrsPage,
  })),
)
const AdminAlertEventsPage = lazy(() =>
  import('@/features/admin/alerts/AlertEventsPage').then((module) => ({
    default: module.AlertEventsPage,
  })),
)
const AdminAuditLogPage = lazy(() =>
  import('@/features/admin/audit/AuditLogPage').then((module) => ({
    default: module.AuditLogPage,
  })),
)
const AdminRequestLogPage = lazy(() =>
  import('@/features/admin/requests/RequestLogPage').then((module) => ({
    default: module.RequestLogPage,
  })),
)
const AdminSloPage = lazy(() =>
  import('@/features/admin/slo/SloPage').then((module) => ({
    default: module.SloPage,
  })),
)
const AdminFlagsPage = lazy(() =>
  import('@/features/admin/flags/FlagsPage').then((module) => ({
    default: module.FlagsPage,
  })),
)
const AdminNetworkPage = lazy(() =>
  import('@/features/admin/network/NetworkAdminPage').then((module) => ({
    default: module.NetworkAdminPage,
  })),
)
const MaintenanceScreen = lazy(() =>
  import('@/features/config/MaintenanceScreen').then((module) => ({
    default: module.MaintenanceScreen,
  })),
)
const AdminBtsPage = lazy(() =>
  import('@/features/admin/bts/BtsAdminPage').then((module) => ({
    default: module.BtsAdminPage,
  })),
)
const AdminBtsOperatorAliasesPage = lazy(() =>
  import('@/features/admin/bts/OperatorAliasesPage').then((module) => ({
    default: module.OperatorAliasesPage,
  })),
)
const AdminBtsReviewQueuePage = lazy(() =>
  import('@/features/admin/bts/BtsReviewQueuePage').then((module) => ({
    default: module.BtsReviewQueuePage,
  })),
)
const AdminBtsQualityPage = lazy(() =>
  import('@/features/admin/bts/BtsQualityPage').then((module) => ({
    default: module.BtsQualityPage,
  })),
)

export function RouteFallback() {
  return (
    <div
      data-testid="route-loading"
      role="status"
      aria-label="Ładowanie widoku"
      className="flex flex-1 flex-col gap-3 p-6"
    >
      <Skeleton className="h-8 w-56" />
      <Skeleton className="h-4 w-80" />
      <Skeleton className="h-64 w-full" />
    </div>
  )
}

/**
 * A boundary per lazy route keeps the shell mounted while a child route chunk
 * loads; only the route area shows the skeleton.
 */
function lazyRoute(element: ReactNode) {
  return <Suspense fallback={<RouteFallback />}>{element}</Suspense>
}

function pageRoute(
  path: string,
  element: ReactNode,
  handle: RouteHandle,
): RouteObject {
  return {
    path,
    element: lazyRoute(element),
    errorElement: <RouteErrorPage />,
    handle,
  }
}

function DocumentTitle() {
  const matches = useMatches()
  let title: string | undefined

  for (let index = matches.length - 1; index >= 0; index -= 1) {
    const handle = matches[index]?.handle as RouteHandle | undefined

    if (typeof handle?.title === 'string' && handle.title.length > 0) {
      title = handle.title
      break
    }
  }

  useEffect(() => {
    document.title = title ? `${title} — ${APP_NAME}` : APP_NAME
  }, [title])

  return null
}

function AppModeGate() {
  const { config } = useAppConfig()
  const { user } = useAuth()

  if (config.maintenance_mode && user?.role !== 'admin') {
    return (
      <Suspense
        fallback={
          <main
            role="status"
            aria-label="Ładowanie widoku"
            className="flex min-h-dvh items-center justify-center bg-background p-6 text-sm text-muted-foreground"
          >
            Ładowanie…
          </main>
        }
      >
        <MaintenanceScreen />
      </Suspense>
    )
  }

  return (
    <>
      <AlertStreamBridge />
      <Outlet />
    </>
  )
}

function RootLayout() {
  return (
    <ConfigProvider>
      <AuthProvider>
        <PreferencesProvider>
          <DocumentTitle />
          <AppModeGate />
        </PreferencesProvider>
      </AuthProvider>
    </ConfigProvider>
  )
}

const adminRoutes: RouteObject[] = [
  pageRoute('/admin/users', <AdminUsersPage />, {
    title: 'Użytkownicy',
    breadcrumb: 'Użytkownicy',
  }),
  pageRoute('/admin/data-status', <AdminDataStatusPage />, {
    title: 'Status danych',
    breadcrumb: 'Status danych',
  }),
  pageRoute('/admin/ingest-runs', <AdminIngestRunsPage />, {
    title: 'Historia importów',
    breadcrumb: 'Historia importów',
  }),
  pageRoute('/admin/workers', <AdminWorkersPage />, {
    title: 'Workery',
    breadcrumb: 'Workery',
  }),
  pageRoute('/admin/sources', <AdminSourcesPage />, {
    title: 'Źródła',
    breadcrumb: 'Źródła',
  }),
  pageRoute('/admin/manual-imports', <AdminManualImportsPage />, {
    title: 'Importy ręczne',
    breadcrumb: 'Importy ręczne',
  }),
  pageRoute('/admin/web-sdrs', <AdminWebSdrsPage />, {
    title: 'WebSDR',
    breadcrumb: 'WebSDR',
  }),
  pageRoute('/admin/alerts', <AdminAlertEventsPage />, {
    title: 'Alerty',
    breadcrumb: 'Alerty',
  }),
  pageRoute('/admin/audit', <AdminAuditLogPage />, {
    title: 'Dziennik audytu',
    breadcrumb: 'Dziennik audytu',
  }),
  pageRoute('/admin/request-log', <AdminRequestLogPage />, {
    title: 'Log zapytań',
    breadcrumb: 'Log zapytań',
  }),
  pageRoute('/admin/slo', <AdminSloPage />, {
    title: 'SLO i zdrowie',
    breadcrumb: 'SLO i zdrowie',
  }),
  pageRoute('/admin/flags', <AdminFlagsPage />, {
    title: 'Flagi systemu',
    breadcrumb: 'Flagi systemu',
  }),
  pageRoute('/admin/network', <AdminNetworkPage />, {
    title: 'Dane sieci',
    breadcrumb: 'Dane sieci',
  }),
  pageRoute('/admin/bts', <AdminBtsPage />, {
    title: 'Przegląd BTS',
    breadcrumb: 'Przegląd BTS',
  }),
  pageRoute('/admin/bts/operator-aliases', <AdminBtsOperatorAliasesPage />, {
    title: 'Aliasy MNC/operatorów',
    breadcrumb: 'Aliasy BTS',
  }),
  pageRoute('/admin/bts/review-queue', <AdminBtsReviewQueuePage />, {
    title: 'Kolejka BTS',
    breadcrumb: 'Kolejka BTS',
  }),
  pageRoute('/admin/bts/quality', <AdminBtsQualityPage />, {
    title: 'Jakość warstwy BTS',
    breadcrumb: 'Jakość BTS',
  }),
]

export const appRoutes: RouteObject[] = [
  {
    path: '/',
    element: <RootLayout />,
    errorElement: <RouteErrorPage />,
    handle: { title: APP_NAME } satisfies RouteHandle,
    children: [
      {
        path: '/login',
        element: <LoginPage />,
        errorElement: <RouteErrorPage />,
        handle: {
          title: 'Logowanie',
          breadcrumb: 'Logowanie',
        } satisfies RouteHandle,
      },
      {
        element: <RequireAuth />,
        errorElement: <RouteErrorPage />,
        children: [
          pageRoute('/stations/:id/print', <StationReportPage />, {
            title: 'Raport stacji',
          }),
          pageRoute('/bts/:siteKey/print', <BtsReportPage />, {
            title: 'Raport BTS',
          }),
          {
            element: lazyRoute(<MapShell />),
            errorElement: <RouteErrorPage />,
            children: [
              pageRoute('/map', <MapPage />, {
                title: 'Mapa',
                breadcrumb: 'Mapa',
              }),
            ],
          },
          {
            element: lazyRoute(<AppShell />),
            errorElement: <RouteErrorPage />,
            children: [
              pageRoute('', <DashboardPage />, {
                title: 'Pulpit',
                breadcrumb: 'Pulpit',
              }),
              pageRoute('/analytics', <AnalyticsPage />, {
                title: 'Pokrycie',
                breadcrumb: 'Pokrycie',
              }),
              pageRoute('/changes', <ChangesPage />, {
                title: 'Zmiany',
                breadcrumb: 'Zmiany',
              }),
              pageRoute('/favorites', <FavoritesPage />, {
                title: 'Ulubione',
                breadcrumb: 'Ulubione',
              }),
              pageRoute('/notifications', <NotificationsPage />, {
                title: 'Powiadomienia',
                breadcrumb: 'Powiadomienia',
              }),
              pageRoute('/export', <DataDumpPage />, {
                title: 'Zrzut danych',
                breadcrumb: 'Zrzut danych',
              }),
              pageRoute('/export/policy', <ExportPolicyPage />, {
                title: 'Polityka eksportu danych',
                breadcrumb: 'Polityka eksportu',
              }),
              pageRoute('/watchdogs', <WatchdogsPage />, {
                title: 'Watchdogi',
                breadcrumb: 'Watchdogi',
              }),
              pageRoute('/tools', <ToolsPage />, {
                title: 'Narzędzia',
                breadcrumb: 'Narzędzia',
              }),
              pageRoute('/about', <AboutPage />, {
                title: 'O platformie',
                breadcrumb: 'O platformie',
              }),
              pageRoute('/changelog', <ChangelogPage />, {
                title: 'Co nowego',
                breadcrumb: 'Co nowego',
              }),
              pageRoute('/settings', <SettingsPage />, {
                title: 'Ustawienia',
                breadcrumb: 'Ustawienia',
              }),
              {
                path: '/open-data',
                element: lazyRoute(<OpenDataLayout />),
                errorElement: <RouteErrorPage />,
                handle: {
                  title: 'Dane otwarte',
                  breadcrumb: 'Dane otwarte',
                } satisfies RouteHandle,
                children: [
                  {
                    index: true,
                    element: (
                      <Navigate
                        to={`/open-data/${OPEN_DATA_DEFAULT_SECTION_ID}`}
                        replace
                      />
                    ),
                  },
                  ...OPEN_DATA_SECTIONS.map((section) => ({
                    path: section.id,
                    element: lazyRoute(section.element),
                    errorElement: <RouteErrorPage headingLevel={2} />,
                    handle: {
                      title: section.label,
                      breadcrumb: section.label,
                    } satisfies RouteHandle,
                  })),
                  {
                    path: '*',
                    element: <NotFound headingLevel={2} />,
                    errorElement: <RouteErrorPage headingLevel={2} />,
                    handle: {
                      title: 'Nie znaleziono strony',
                      breadcrumb: 'Nie znaleziono strony',
                    } satisfies RouteHandle,
                  },
                ],
              },
              pageRoute('/network', <NetworkPage />, {
                title: 'Sieć i miasta',
                breadcrumb: 'Sieć i miasta',
              }),
              pageRoute('/bts', <BtsPage />, {
                title: 'BTS — stacje bazowe',
                breadcrumb: 'BTS',
              }),
              pageRoute('/propagation', <PropagationPage />, {
                title: 'Propagacja',
                breadcrumb: 'Propagacja',
              }),
              {
                element: <RequireAdmin />,
                errorElement: <RouteErrorPage />,
                children: adminRoutes,
              },
              {
                path: '*',
                element: <NotFound />,
                errorElement: <RouteErrorPage />,
                handle: {
                  title: 'Nie znaleziono strony',
                  breadcrumb: 'Nie znaleziono strony',
                } satisfies RouteHandle,
              },
            ],
          },
        ],
      },
    ],
  },
]

export function createAppRouter() {
  return createBrowserRouter(appRoutes)
}
