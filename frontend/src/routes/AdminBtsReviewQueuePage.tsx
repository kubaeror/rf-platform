import { Route, Routes } from 'react-router-dom'

import { BtsReviewQueuePage } from '@/features/admin/bts/BtsReviewQueuePage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

/**
 * The ambiguous review queue is guarded here as well as in `App` so the queue
 * can never render or mutate match overrides for a non-admin, even when
 * mounted directly.
 */
export function AdminBtsReviewQueuePage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<BtsReviewQueuePage />} />
      </Route>
    </Routes>
  )
}
