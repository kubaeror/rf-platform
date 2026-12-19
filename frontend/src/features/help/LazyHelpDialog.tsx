import { useCallback, useEffect, useRef, useState, type ComponentType } from 'react'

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
    <span
      role="status"
      aria-live="polite"
      data-help-overlay-open="true"
      className="sr-only"
    >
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
  /** Test seam for the hard-reload recovery after a cached chunk failure. */
  reloadPage?: () => void
}

/**
 * Lazy wrapper keeping the help content out of shared shell chunks. It shows
 * an accessible loading status while the dynamic chunk loads and a local
 * Polish error with retry/dismiss if loading fails.
 */
export function LazyHelpDialog({
  loadDialog = loadHelpDialog,
  reloadPage = () => window.location.reload(),
  open,
  onOpenChange,
  ...props
}: LazyHelpDialogProps) {
  const [attempt, setAttempt] = useState(0)
  const [state, setState] = useState<HelpDialogLoadState>({
    status: 'loading',
  })
  const [previousOpen, setPreviousOpen] = useState(open)
  const openerRef = useRef<HTMLElement | null>(null)
  const wasOpenRef = useRef(false)

  // Reopening after a failed chunk import must not show a stale error and a
  // no-op `?`: reset to loading and try the loader again.
  if (previousOpen !== open) {
    setPreviousOpen(open)
    if (open && state.status === 'error') {
      setState({ status: 'loading' })
      setAttempt((value) => value + 1)
    }
  }

  // Remember what had focus when help opened so the loading/error fallbacks
  // (which are not Radix dialogs) can restore it on Escape or Zamknij.
  useEffect(() => {
    if (open && !wasOpenRef.current) {
      const active = document.activeElement
      openerRef.current =
        active instanceof HTMLElement && active !== document.body
          ? active
          : null
    }
    wasOpenRef.current = open
  }, [open])

  const closeErrorPanel = useCallback(() => {
    const opener = openerRef.current
    openerRef.current = null
    onOpenChange(false)
    if (opener?.isConnected) {
      opener.focus()
    }
  }, [onOpenChange])

  useEffect(() => {
    if (!open || state.status !== 'error') {
      return
    }

    function handleKeyDown(event: KeyboardEvent) {
      if (event.key !== 'Escape') {
        return
      }
      event.preventDefault()
      closeErrorPanel()
    }

    window.addEventListener('keydown', handleKeyDown)
    return () => {
      window.removeEventListener('keydown', handleKeyDown)
    }
  }, [closeErrorPanel, open, state.status])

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
    return open ? <HelpDialogLoadingFallback /> : null
  }

  if (state.status === 'error') {
    if (!open) {
      return null
    }

    return (
      <div
        role="alert"
        data-testid="help-load-error"
        data-help-overlay-open="true"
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
          variant="outline"
          size="sm"
          onClick={() => reloadPage()}
        >
          Odśwież stronę
        </Button>
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={closeErrorPanel}
        >
          Zamknij
        </Button>
      </div>
    )
  }

  const LoadedHelpDialog = state.Component
  return (
    <LoadedHelpDialog
      open={open}
      onOpenChange={onOpenChange}
      {...props}
    />
  )
}
