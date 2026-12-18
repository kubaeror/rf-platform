import { useEffect, useState, type ComponentType } from 'react'

import { Button } from '@/components/ui/button'

import type { HelpDialogProps } from './HelpDialog'

export type HelpDialogLoader = () => Promise<{
  default: ComponentType<HelpDialogProps>
}>

const loadHelpDialog: HelpDialogLoader = () =>
  import('./HelpDialog').then((module) => ({
    default: module.HelpDialog,
  }))

export const HELP_DIALOG_LOADING_LABEL = 'Ładowanie pomocy…'

function HelpDialogLoadingFallback() {
  return (
    <span role="status" aria-live="polite" className="sr-only">
      {HELP_DIALOG_LOADING_LABEL}
    </span>
  )
}

type HelpDialogLoadState =
  | { status: 'loading' }
  | { status: 'loaded'; Component: ComponentType<HelpDialogProps> }
  | { status: 'error' }

export interface LazyHelpDialogProps extends HelpDialogProps {
  /** Test seam for exercising the loading fallback and load failures. */
  loadDialog?: HelpDialogLoader
}

/**
 * Lazy wrapper keeping the help content out of shared shell chunks. It shows
 * an accessible loading status while the dynamic chunk loads and a local
 * Polish error with retry/dismiss if loading fails.
 */
export function LazyHelpDialog({
  loadDialog = loadHelpDialog,
  ...props
}: LazyHelpDialogProps) {
  const [attempt, setAttempt] = useState(0)
  const [state, setState] = useState<HelpDialogLoadState>({
    status: 'loading',
  })

  useEffect(() => {
    let cancelled = false

    void loadDialog().then(
      (module) => {
        if (!cancelled) {
          setState({ status: 'loaded', Component: module.default })
        }
      },
      () => {
        if (!cancelled) {
          setState({ status: 'error' })
        }
      },
    )

    return () => {
      cancelled = true
    }
  }, [attempt, loadDialog])

  function handleRetry() {
    setState({ status: 'loading' })
    setAttempt((value) => value + 1)
  }

  if (state.status === 'loading') {
    return props.open ? <HelpDialogLoadingFallback /> : null
  }

  if (state.status === 'error') {
    if (!props.open) {
      return null
    }

    return (
      <div
        role="alert"
        data-testid="help-load-error"
        className="fixed bottom-4 left-1/2 z-50 flex max-w-[calc(100vw-2rem)] -translate-x-1/2 flex-wrap items-center gap-2 rounded-lg border border-destructive/40 bg-popover px-3 py-2 text-sm text-foreground shadow-lg"
      >
        <span className="min-w-0 break-words">
          Nie udało się załadować pomocy.
        </span>
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={handleRetry}
        >
          Spróbuj ponownie
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => props.onOpenChange(false)}
        >
          Zamknij
        </Button>
      </div>
    )
  }

  const LoadedHelpDialog = state.Component
  return <LoadedHelpDialog {...props} />
}
