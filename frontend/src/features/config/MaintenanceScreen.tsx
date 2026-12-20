import { Loader2, LogOut, RefreshCw, Wrench } from 'lucide-react'
import { useState } from 'react'

import { Button } from '@/components/ui/button'
import { Card } from '@/components/ui/card'
import { useAuth } from '@/features/auth/useAuth'

import { useAppConfig } from './useAppConfig'

/**
 * Full-screen maintenance notice shown to non-admin users (including the
 * public login route) when `maintenance_mode` is enabled. Users with an active
 * session can log out; everyone can re-fetch `/api/v1/config` without reload.
 */
export function MaintenanceScreen() {
  const { user, logout } = useAuth()
  const { refetch } = useAppConfig()
  const [busy, setBusy] = useState<'refresh' | 'logout' | null>(null)

  async function handleRefresh() {
    setBusy('refresh')
    try {
      await refetch()
    } finally {
      setBusy(null)
    }
  }

  async function handleLogout() {
    setBusy('logout')
    try {
      await logout()
    } finally {
      setBusy(null)
    }
  }

  return (
    <main
      data-testid="maintenance-screen"
      className="flex min-h-dvh w-full min-w-0 flex-col items-center justify-center overflow-x-hidden bg-background px-4 py-10 text-foreground sm:px-6"
    >
      <Card className="w-full max-w-md min-w-0 gap-0 border-border bg-card p-6 shadow-sm sm:p-8">
        <div className="flex min-w-0 flex-col items-center gap-4 text-center">
          <span
            aria-hidden="true"
            className="flex size-12 items-center justify-center rounded-full bg-warning/15 text-warning"
          >
            <Wrench className="size-6" />
          </span>
          <h1 className="text-2xl font-semibold tracking-tight break-words">
            Trwają prace konserwacyjne…
          </h1>
          <p className="max-w-sm text-sm break-words text-muted-foreground">
            Serwis jest chwilowo niedostępny. Spróbuj ponownie za chwilę —
            trwają prace konserwacyjne.
          </p>
          <div className="flex w-full min-w-0 flex-col gap-2 sm:flex-row sm:justify-center">
            <Button
              type="button"
              className="pointer-coarse:min-h-11"
              disabled={busy !== null}
              aria-busy={busy === 'refresh' || undefined}
              onClick={() => void handleRefresh()}
            >
              {busy === 'refresh' ? (
                <Loader2 aria-hidden="true" className="animate-spin" />
              ) : (
                <RefreshCw aria-hidden="true" />
              )}
              {busy === 'refresh' ? 'Odświeżanie…' : 'Odśwież'}
            </Button>
            {user ? (
              <Button
                type="button"
                variant="outline"
                className="pointer-coarse:min-h-11"
                disabled={busy !== null}
                aria-busy={busy === 'logout' || undefined}
                onClick={() => void handleLogout()}
              >
                {busy === 'logout' ? (
                  <Loader2 aria-hidden="true" className="animate-spin" />
                ) : (
                  <LogOut aria-hidden="true" />
                )}
                {busy === 'logout' ? 'Wylogowywanie…' : 'Wyloguj się'}
              </Button>
            ) : null}
          </div>
        </div>
      </Card>
    </main>
  )
}
