import { Navigate, Outlet, useLocation } from 'react-router-dom'

import { Button } from '@/components/ui/button'
import { Skeleton } from '@/components/ui/skeleton'
import { stripMapSessionParams } from '@/features/map/mapSearch'
import { useAuth } from './useAuth'

export function RequireAuth() {
  const { user, isLoading, isError, isFetching, refetch, sessionEnded } =
    useAuth()
  const location = useLocation()

  if (isLoading) {
    return (
      <main className="flex min-h-dvh w-full flex-1 flex-col bg-background text-foreground">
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
      </main>
    )
  }

  if (isError) {
    return (
      <main className="flex min-h-dvh w-full flex-1 flex-col bg-background text-foreground">
        <section
          data-testid="auth-error"
          role="alert"
          className="flex flex-1 flex-col items-center justify-center gap-3 p-6 text-center"
        >
          <h1 className="text-lg font-semibold">
            Nie udało się sprawdzić sesji
          </h1>
          <p className="max-w-md text-sm text-muted-foreground">
            Wystąpił błąd podczas weryfikacji zalogowania. Spróbuj ponownie.
          </p>
          <Button
            type="button"
            disabled={isFetching}
            aria-busy={isFetching || undefined}
            onClick={() => {
              void Promise.resolve(refetch()).catch(() => {})
            }}
          >
            {isFetching ? 'Ponawianie…' : 'Spróbuj ponownie'}
          </Button>
        </section>
      </main>
    )
  }

  if (!user) {
    // React Router search params are authoritative for URL state, so the
    // login return target is built directly from the router location. After an
    // authenticated session ends, strip session-owned map params from the
    // return target even if the cleanup navigation has not committed yet.
    const search = sessionEnded
      ? stripMapSessionParams(location.search)
      : location.search.replace(/^\?/, '')
    const returnTo = encodeURIComponent(
      `${location.pathname}${search ? `?${search}` : ''}`,
    )

    return <Navigate to={`/login?returnTo=${returnTo}`} replace />
  }

  return <Outlet />
}
