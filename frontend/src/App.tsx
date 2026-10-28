import { Navigate, Route, Routes } from 'react-router-dom'

import { ProtectedRoute } from '@/features/auth/ProtectedRoute'
import { LoginPage } from '@/features/auth/LoginPage'
import { AppShell } from '@/features/shell/AppShell'
import { AdminIngestRunsPage } from '@/routes/AdminIngestRunsPage'
import { AdminUsersPage } from '@/routes/AdminUsersPage'
import { MapPage } from '@/routes/MapPage'
import { NotFound } from '@/routes/NotFound'

function App() {
  return (
    <Routes>
      <Route path="/login" element={<LoginPage />} />

      <Route element={<ProtectedRoute />}>
        <Route element={<AppShell />}>
          <Route index element={<Navigate to="/map" replace />} />
          <Route path="/map" element={<MapPage />} />

          <Route element={<ProtectedRoute adminOnly />}>
            <Route path="/admin/users" element={<AdminUsersPage />} />
            <Route
              path="/admin/ingest-runs"
              element={<AdminIngestRunsPage />}
            />
          </Route>

          <Route path="*" element={<NotFound />} />
        </Route>
      </Route>
    </Routes>
  )
}

export default App
