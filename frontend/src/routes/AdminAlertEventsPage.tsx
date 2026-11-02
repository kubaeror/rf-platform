import { Route, Routes } from 'react-router-dom'

import { AlertEventsPage } from '@/features/admin/alerts/AlertEventsPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Alert delivery is guarded here as well as in `App` so the outbox can never
 * render for a non-admin, even when mounted directly.
 */
export function AdminAlertEventsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<AlertEventsPage />} />
      </Route>
    </Routes>
  )
}
