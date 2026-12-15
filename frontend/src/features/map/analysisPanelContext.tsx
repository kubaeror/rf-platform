import { createContext, useContext } from 'react'

import { useMediaQuery } from '@/components/data/data-table'

/** Lets nested panel content close the owning analysis sheet. */
export const AnalysisPanelCloseContext = createContext<
  (() => void) | null
>(null)

// Matches Tailwind's `sm` breakpoint (640px): below it the analysis panel is a
// full-width mobile sheet, from 640px up it is the 400px desktop panel.
export const MOBILE_SHEET_QUERY = '(max-width: 639px)'

export function useAnalysisPanelClose(
  fallback: () => void,
): () => void {
  const close = useContext(AnalysisPanelCloseContext)

  return close ?? fallback
}

/** Whether the analysis panel currently renders as a narrow mobile sheet. */
export function useMobileSheet(): boolean {
  const mediaMobile = useMediaQuery(MOBILE_SHEET_QUERY)

  if (
    typeof window !== 'undefined' &&
    typeof window.matchMedia !== 'function'
  ) {
    return window.innerWidth < 640
  }

  return mediaMobile
}
