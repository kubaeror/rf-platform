import { Route, Routes } from 'react-router-dom'

import { BtsQualityPage } from '@/features/admin/bts/BtsQualityPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * The quality snapshot is guarded here as well as in `App` so the page can
 * never render for a non-admin, even when mounted directly.
 */
export function AdminBtsQualityPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<BtsQualityPage />} />
      </Route>
    </Routes>
  )
}
