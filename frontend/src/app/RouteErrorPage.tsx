import { Link } from 'react-router-dom'

import { useInsideShellMain } from '@/components/layout/shell-main-context'
import { Button } from '@/components/ui/button'

export interface RouteErrorPageProps {
  /**
   * Nested routes inside a layout that already owns the page h1 (for example
   * `/open-data/*` children) render the error heading as h2 to keep one h1.
   */
  headingLevel?: 1 | 2
}

/**
 * Route-level error UI for lazy chunk failures and render errors. The raw
 * router error stays out of the DOM; the user gets a Polish explanation and a
 * way to retry or return to the map.
 */
export function RouteErrorPage({ headingLevel = 1 }: RouteErrorPageProps) {
  const insideShellMain = useInsideShellMain()
  const Heading = headingLevel === 2 ? 'h2' : 'h1'

  const content = (
    <section
      data-testid="route-error"
      role="alert"
      className={`flex flex-1 flex-col items-center justify-center gap-3 bg-background p-6 text-center text-foreground ${
        insideShellMain ? 'min-h-[60dvh]' : 'min-h-dvh'
      }`}
    >
      <Heading className="text-lg font-semibold">
        Nie udało się załadować strony
      </Heading>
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

  if (insideShellMain) {
    return content
  }

  return (
    <main className="flex min-h-dvh w-full flex-1 flex-col bg-background text-foreground">
      {content}
    </main>
  )
}
