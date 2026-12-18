import { useCallback, useEffect, useRef, useState } from 'react'

import {
  clearOfflineCache,
  exportCachedData,
  getOfflineCacheStats,
  type ExportedCacheData,
  type OfflineCacheStats,
} from '@/lib/offlineCache'

export interface UseOfflineCacheResult {
  stats: OfflineCacheStats | null
  isLoading: boolean
  isError: boolean
  refresh: () => Promise<void>
  clear: () => Promise<void>
  exportCache: () => Promise<ExportedCacheData>
}

export function useOfflineCache(open = true): UseOfflineCacheResult {
  const [stats, setStats] = useState<OfflineCacheStats | null>(null)
  const [isLoading, setIsLoading] = useState(true)
  const [isError, setIsError] = useState(false)
  const requestIdRef = useRef(0)

  const refresh = useCallback(async () => {
    const requestId = requestIdRef.current + 1
    requestIdRef.current = requestId
    setIsLoading(true)
    setIsError(false)
    try {
      const next = await getOfflineCacheStats()
      if (requestIdRef.current === requestId) {
        setStats(next)
      }
    } catch {
      if (requestIdRef.current === requestId) {
        setIsError(true)
      }
    } finally {
      if (requestIdRef.current === requestId) {
        setIsLoading(false)
      }
    }
  }, [])

  useEffect(() => {
    if (!open) {
      requestIdRef.current += 1
      return
    }
    const requestId = requestIdRef.current + 1
    requestIdRef.current = requestId
    // Start the refresh in a microtask so reopening does not synchronously call
    // setState from the effect body (which would cause cascading renders).
    void Promise.resolve().then(() => {
      if (requestIdRef.current === requestId) {
        return refresh()
      }
      return undefined
    })
    return () => {
      requestIdRef.current += 1
    }
  }, [open, refresh])

  const clear = useCallback(async () => {
    await clearOfflineCache()
    await refresh()
  }, [refresh])

  const exportCache = useCallback(async (): Promise<ExportedCacheData> => {
    return exportCachedData()
  }, [])

  return { stats, isLoading, isError, refresh, clear, exportCache }
}
