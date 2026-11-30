import { Route, Routes } from 'react-router-dom'

import { DataStatusPage } from '@/features/admin/data-status/DataStatusPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Data status is guarded here as well as in `App` so the page can never render
 * admin-only freshness data for a non-admin, even when mounted directly.
 */
export function AdminDataStatusPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<DataStatusPage />} />
      </Route>
    </Routes>
  )
}
