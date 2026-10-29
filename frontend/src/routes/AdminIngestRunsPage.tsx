import { Route, Routes } from 'react-router-dom'

import { IngestRunsPage } from '@/features/admin/IngestRunsPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * Ingest-run history is guarded here as well as in `App` so the page can
 * never render its data for a non-admin, even when mounted directly.
 */
export function AdminIngestRunsPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<IngestRunsPage />} />
      </Route>
    </Routes>
  )
}
