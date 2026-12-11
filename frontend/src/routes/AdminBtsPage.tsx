import { Route, Routes } from 'react-router-dom'

import { BtsAdminPage } from '@/features/admin/bts/BtsAdminPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * The BTS overview is guarded here as well as in `App` so the page can never
 * render for a non-admin, even when mounted directly.
 */
export function AdminBtsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<BtsAdminPage />} />
      </Route>
    </Routes>
  )
}
