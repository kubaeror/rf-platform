import { Route, Routes } from 'react-router-dom'

import { SourcesPage } from '@/features/admin/sources/SourcesPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Source catalog is guarded here as well as in `App` so the page can never
 * render license/budget data for a non-admin, even when mounted directly.
 */
export function AdminSourcesPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<SourcesPage />} />
      </Route>
    </Routes>
  )
}
