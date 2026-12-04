import { Route, Routes } from 'react-router-dom'

import { ProtectedRoute } from '@/features/auth/ProtectedRoute'
import { PropagationPage as PropagationView } from '@/features/propagation/PropagationPage'

/**
 * Propagation is available to every authenticated user; it is read-only NOAA
 * SWPC data and never touches the UKE station registers.
 */
export function PropagationPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute />}>
        <Route path="*" element={<PropagationView />} />
      </Route>
    </Routes>
  )
}
