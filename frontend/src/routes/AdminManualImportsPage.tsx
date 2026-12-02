import { Route, Routes } from 'react-router-dom'

import { ManualImportsPage } from '@/features/admin/manual-imports/ManualImportsPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Manual imports are admin-only both here and in `App`, so the upload/history
 * page can never render for a non-admin even when mounted directly.
 */
export function AdminManualImportsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<ManualImportsPage />} />
      </Route>
    </Routes>
  )
}
