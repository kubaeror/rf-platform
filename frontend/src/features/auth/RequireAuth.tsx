import { Navigate, Outlet, useLocation } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { effectiveLocation } from '@/lib/url'
import { useAuth } from './useAuth'

export function RequireAuth() {
  const { user, isLoading, isError, refetch } = useAuth()
  const location = useLocation()

  if (isLoading) {
    return (
      <div
        data-testid="auth-loading"
        role="status"
        aria-label="Ładowanie sesji"
        className="flex flex-1 flex-col gap-3 p-6"
      >
        <Skeleton className="h-8 w-56" />
        <Skeleton className="h-4 w-80" />
        <Skeleton className="h-4 w-64" />
      </div>
    )
  }

  if (isError) {
    return (
      <section
        data-testid="auth-error"
        role="alert"
        className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center"
      >
        <h2 className="text-lg font-semibold">
          Nie udało się sprawdzić sesji
        </h2>
        <p className="max-w-md text-sm text-muted-foreground">
          Wystąpił błąd podczas weryfikacji zalogowania. Spróbuj ponownie.
        </p>
        <Button type="button" onClick={() => void refetch()}>
          Spróbuj ponownie
        </Button>
      </section>
    )
  }

  if (!user) {
    // The router snapshot can lag behind direct `replaceState` writes made by
    // the URL hooks. Build the login return target from the effective URL so
    // the redirect cannot carry stale params.
    const effective = effectiveLocation(location)
    const returnTo = encodeURIComponent(effective.pathname + effective.search)

    return <Navigate to={`/login?returnTo=${returnTo}`} replace />
  }

  return <Outlet />
}
