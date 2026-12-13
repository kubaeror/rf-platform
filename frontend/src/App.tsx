import { lazy, Suspense, type ReactNode } from 'react'
import { Navigate, Route, Routes } from 'react-router-dom'

import { Skeleton } from '@/components/ui/skeleton'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'
import { LoginPage } from '@/features/auth/LoginPage'
import { NotFound } from '@/routes/NotFound'

// Route-level code splitting keeps MapLibre, the analysis panels, and the admin
// screens out of the login bundle.
const AppShell = lazy(() =>
  import('@/features/shell/AppShell').then((module) => ({
    default: module.AppShell,
  })),
)
const MapPage = lazy(() =>
  import('@/routes/MapPage').then((module) => ({ default: module.MapPage })),
)
const WatchdogsPage = lazy(() =>
  import('@/routes/WatchdogsPage').then((module) => ({
    default: module.WatchdogsPage,
  })),
)
const AnalyticsPage = lazy(() =>
  import('@/routes/AnalyticsPage').then((module) => ({
    default: module.AnalyticsPage,
  })),
)
const OpenDataPage = lazy(() =>
  import('@/routes/OpenDataPage').then((module) => ({
    default: module.OpenDataPage,
  })),
)
const BtsPage = lazy(() =>
  import('@/routes/BtsPage').then((module) => ({
    default: module.BtsPage,
  })),
)
const PropagationPage = lazy(() =>
  import('@/routes/PropagationPage').then((module) => ({
    default: module.PropagationPage,
  })),
)
const AdminUsersPage = lazy(() =>
  import('@/routes/AdminUsersPage').then((module) => ({
    default: module.AdminUsersPage,
  })),
)
const AdminIngestRunsPage = lazy(() =>
  import('@/routes/AdminIngestRunsPage').then((module) => ({
    default: module.AdminIngestRunsPage,
  })),
)
const AdminDataStatusPage = lazy(() =>
  import('@/routes/AdminDataStatusPage').then((module) => ({
    default: module.AdminDataStatusPage,
  })),
)
const AdminWorkersPage = lazy(() =>
  import('@/routes/AdminWorkersPage').then((module) => ({
    default: module.AdminWorkersPage,
  })),
)
const AdminSourcesPage = lazy(() =>
  import('@/routes/AdminSourcesPage').then((module) => ({
    default: module.AdminSourcesPage,
  })),
)
const AdminManualImportsPage = lazy(() =>
  import('@/routes/AdminManualImportsPage').then((module) => ({
    default: module.AdminManualImportsPage,
  })),
)
const AdminWebSdrsPage = lazy(() =>
  import('@/routes/AdminWebSdrsPage').then((module) => ({
    default: module.AdminWebSdrsPage,
  })),
)
const AdminAlertEventsPage = lazy(() =>
  import('@/routes/AdminAlertEventsPage').then((module) => ({
    default: module.AdminAlertEventsPage,
  })),
)
const AdminBtsPage = lazy(() =>
  import('@/routes/AdminBtsPage').then((module) => ({
    default: module.AdminBtsPage,
  })),
)
const AdminBtsOperatorAliasesPage = lazy(() =>
  import('@/routes/AdminBtsOperatorAliasesPage').then((module) => ({
    default: module.AdminBtsOperatorAliasesPage,
  })),
)
const AdminBtsReviewQueuePage = lazy(() =>
  import('@/routes/AdminBtsReviewQueuePage').then((module) => ({
    default: module.AdminBtsReviewQueuePage,
  })),
)
const AdminBtsQualityPage = lazy(() =>
  import('@/routes/AdminBtsQualityPage').then((module) => ({
    default: module.AdminBtsQualityPage,
  })),
)

function RouteFallback() {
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

function App() {
  return (
    <Routes>
      <Route path="/login" element={<LoginPage />} />

      <Route element={<ProtectedRoute />}>
        <Route element={lazyRoute(<AppShell />)}>
          <Route index element={<Navigate to="/map" replace />} />
          <Route path="/map" element={lazyRoute(<MapPage />)} />
          <Route path="/analytics" element={lazyRoute(<AnalyticsPage />)} />
          <Route path="/watchdogs" element={lazyRoute(<WatchdogsPage />)} />
          <Route path="/open-data" element={lazyRoute(<OpenDataPage />)} />
          <Route path="/bts" element={lazyRoute(<BtsPage />)} />
          <Route
            path="/propagation"
            element={lazyRoute(<PropagationPage />)}
          />

          <Route element={<ProtectedRoute adminOnly />}>
            <Route path="/admin/users" element={lazyRoute(<AdminUsersPage />)} />
            <Route
              path="/admin/data-status"
              element={lazyRoute(<AdminDataStatusPage />)}
            />
            <Route
              path="/admin/ingest-runs"
              element={lazyRoute(<AdminIngestRunsPage />)}
            />
            <Route
              path="/admin/workers"
              element={lazyRoute(<AdminWorkersPage />)}
            />
            <Route
              path="/admin/sources"
              element={lazyRoute(<AdminSourcesPage />)}
            />
            <Route
              path="/admin/manual-imports"
              element={lazyRoute(<AdminManualImportsPage />)}
            />
            <Route
              path="/admin/web-sdrs"
              element={lazyRoute(<AdminWebSdrsPage />)}
            />
            <Route
              path="/admin/alerts"
              element={lazyRoute(<AdminAlertEventsPage />)}
            />
            <Route
              path="/admin/bts"
              element={lazyRoute(<AdminBtsPage />)}
            />
            <Route
              path="/admin/bts/operator-aliases"
              element={lazyRoute(<AdminBtsOperatorAliasesPage />)}
            />
            <Route
              path="/admin/bts/review-queue"
              element={lazyRoute(<AdminBtsReviewQueuePage />)}
            />
            <Route
              path="/admin/bts/quality"
              element={lazyRoute(<AdminBtsQualityPage />)}
            />
          </Route>

          <Route path="*" element={<NotFound />} />
        </Route>
      </Route>
    </Routes>
  )
}

export default App
