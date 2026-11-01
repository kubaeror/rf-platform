import { Route, Routes } from 'react-router-dom'

import { WebSdrsPage } from '@/features/admin/web-sdrs/WebSdrsPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * WebSDR management is guarded here as well as in `App` so the page can never
 * render receiver data for a non-admin, even when mounted directly.
 */
export function AdminWebSdrsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<WebSdrsPage />} />
      </Route>
    </Routes>
  )
}
