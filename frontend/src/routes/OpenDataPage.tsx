import { Route, Routes } from 'react-router-dom'

import { ProtectedRoute } from '@/features/auth/ProtectedRoute'
import { OpenDataPage as OpenDataView } from '@/features/open-data/OpenDataPage'

/**
 * Open Data is available to every authenticated user, so this wrapper only
 * requires a session (unlike the admin routes).
 */
export function OpenDataPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute />}>
        <Route path="*" element={<OpenDataView />} />
      </Route>
    </Routes>
  )
}
