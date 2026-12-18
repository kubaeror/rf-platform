import { useCallback } from 'react'
import { useNavigate } from 'react-router-dom'

import { useAlertStream } from './useAlertStream'

/**
 * Mounts the app-wide SSE alert consumer under the router and auth providers.
 * The toast action navigates through React Router instead of reloading.
 */
export function AlertStreamBridge() {
  const navigate = useNavigate()
  const handleOpen = useCallback(
    (href: string) => {
      navigate(href)
    },
    [navigate],
  )

  useAlertStream({ onOpen: handleOpen })

  return null
}
