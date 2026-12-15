import { createContext, useContext } from 'react'

import { useMediaQuery } from '@/components/data/data-table'

/** Lets nested panel content close the owning analysis sheet. */
export const AnalysisPanelCloseContext = createContext<
  (() => void) | null
>(null)

export const MOBILE_SHEET_QUERY = '(max-width: 767px)'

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
    return window.innerWidth <= 767
  }

  return mediaMobile
}
