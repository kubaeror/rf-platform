import { Link } from 'react-router-dom'

import { Button } from '@/components/ui/button'

/**
 * Route-level error UI for lazy chunk failures and render errors. The raw
 * router error stays out of the DOM; the user gets a Polish explanation and a
 * way to retry or return to the map.
 */
export function RouteErrorPage() {
  return (
    <section
      data-testid="route-error"
      role="alert"
      className="flex min-h-dvh flex-1 flex-col items-center justify-center gap-3 bg-background p-6 text-center text-foreground"
    >
      <h2 className="text-lg font-semibold">Nie udało się załadować strony</h2>
      <p className="max-w-md text-sm text-muted-foreground">
        Wystąpił błąd podczas ładowania widoku. Odśwież stronę lub wróć do
        mapy.
      </p>
      <div className="flex flex-wrap items-center justify-center gap-2">
        <Button type="button" onClick={() => window.location.reload()}>
          Spróbuj ponownie
        </Button>
        <Button asChild variant="outline">
          <Link to="/map">Wróć do mapy</Link>
        </Button>
      </div>
    </section>
  )
}
