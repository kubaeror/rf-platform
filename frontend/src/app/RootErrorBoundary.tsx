import { Component, type ReactNode } from 'react'

import { Button } from '@/components/ui/button'

export interface RootErrorBoundaryProps {
  children: ReactNode
}

interface RootErrorBoundaryState {
  hasError: boolean
}

/**
 * Last-resort boundary around the data router. Route-level errors are caught
 * by `RouteErrorPage`; this catches render/provider failures that escape the
 * router and never exposes the underlying error message to the user.
 */
export class RootErrorBoundary extends Component<
  RootErrorBoundaryProps,
  RootErrorBoundaryState
> {
  state: RootErrorBoundaryState = { hasError: false }

  static getDerivedStateFromError(): RootErrorBoundaryState {
    return { hasError: true }
  }

  private handleRetry = () => {
    this.setState({ hasError: false })
  }

  render() {
    if (!this.state.hasError) {
      return this.props.children
    }

    return (
      <main className="flex min-h-dvh w-full flex-1 flex-col bg-background p-6 text-center text-foreground">
        <section
          data-testid="root-error"
          role="alert"
          className="flex flex-1 flex-col items-center justify-center gap-3"
        >
          <h1 className="text-xl font-semibold">Coś poszło nie tak</h1>
          <p className="max-w-md text-sm text-muted-foreground">
            Wystąpił nieoczekiwany błąd aplikacji. Spróbuj ponownie lub wróć
            do mapy.
          </p>
          <div className="flex flex-wrap items-center justify-center gap-2">
            <Button type="button" onClick={this.handleRetry}>
              Spróbuj ponownie
            </Button>
            <Button asChild variant="outline">
              <a href="/map">Wróć do mapy</a>
            </Button>
          </div>
        </section>
      </main>
    )
  }
}
