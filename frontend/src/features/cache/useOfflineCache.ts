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

export function useOfflineCache(): UseOfflineCacheResult {
  const [stats, setStats] = useState<OfflineCacheStats | null>(null)
  const [isLoading, setIsLoading] = useState(true)
  const [isError, setIsError] = useState(false)
  const aliveRef = useRef(true)

  const refresh = useCallback(async () => {
    setIsLoading(true)
    setIsError(false)
    try {
      const next = await getOfflineCacheStats()
      if (aliveRef.current) {
        setStats(next)
      }
    } catch {
      if (aliveRef.current) {
        setIsError(true)
      }
    } finally {
      if (aliveRef.current) {
        setIsLoading(false)
      }
    }
  }, [])

  useEffect(() => {
    let active = true
    aliveRef.current = true
    getOfflineCacheStats().then(
      (next) => {
        if (active) {
          setStats(next)
          setIsLoading(false)
        }
      },
      () => {
        if (active) {
          setIsError(true)
          setIsLoading(false)
        }
      },
    )
    return () => {
      active = false
      aliveRef.current = false
    }
  }, [])

  const clear = useCallback(async () => {
    await clearOfflineCache()
    await refresh()
  }, [refresh])

  const exportCache = useCallback(async (): Promise<ExportedCacheData> => {
    return exportCachedData()
  }, [])

  return { stats, isLoading, isError, refresh, clear, exportCache }
}
