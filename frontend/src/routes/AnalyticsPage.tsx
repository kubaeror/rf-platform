import { Route, Routes } from 'react-router-dom'

import { AnalyticsPage as AnalyticsView } from '@/features/analytics/AnalyticsPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Coverage analytics is available to every authenticated user; the wrapper
 * keeps `/analytics` behind a session even when mounted directly.
 */
export function AnalyticsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute />}>
        <Route path="*" element={<AnalyticsView />} />
      </Route>
    </Routes>
  )
}
