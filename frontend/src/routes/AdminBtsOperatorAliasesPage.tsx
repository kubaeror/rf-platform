import { Route, Routes } from 'react-router-dom'

import { OperatorAliasesPage } from '@/features/admin/bts/OperatorAliasesPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Operator aliases are guarded here as well as in `App` so the page can never
 * render or mutate matching overrides for a non-admin, even when mounted
 * directly.
 */
export function AdminBtsOperatorAliasesPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<OperatorAliasesPage />} />
      </Route>
    </Routes>
  )
}
