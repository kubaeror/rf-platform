import { Route, Routes } from 'react-router-dom'

import { UsersPage } from '@/features/admin/UsersPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Admin user management is guarded here as well as in `App` so the page can
 * never render its data for a non-admin, even when mounted directly.
 */
export function AdminUsersPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<UsersPage />} />
      </Route>
    </Routes>
  )
}
