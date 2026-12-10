import { Route, Routes } from 'react-router-dom'

import { ProtectedRoute } from '@/features/auth/ProtectedRoute'
import { BtsPage as BtsView } from '@/features/bts/BtsPage'

/**
 * The unified BTS catalog is available to every authenticated user.
 */
export function BtsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute />}>
        <Route path="*" element={<BtsView />} />
      </Route>
    </Routes>
  )
}
