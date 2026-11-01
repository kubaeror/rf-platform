import { Route, Routes } from 'react-router-dom'

import { WorkersPage } from '@/features/admin/workers/WorkersPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Worker status is guarded here as well as in `App` so the page can never
 * render heartbeat data for a non-admin, even when mounted directly.
 */
export function AdminWorkersPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<WorkersPage />} />
      </Route>
    </Routes>
  )
}
