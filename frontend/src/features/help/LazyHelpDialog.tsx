import { lazy, Suspense } from 'react'

import type { HelpDialogProps } from './HelpDialog'

const HelpDialog = lazy(() =>
  import('./HelpDialog').then((module) => ({
    default: module.HelpDialog,
  })),
)

/** Lazy wrapper keeping the help content out of shared shell chunks. */
export function LazyHelpDialog(props: HelpDialogProps) {
  return (
    <Suspense fallback={null}>
      <HelpDialog {...props} />
    </Suspense>
  )
}
