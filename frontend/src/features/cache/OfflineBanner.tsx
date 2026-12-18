import { useEffect, useState } from 'react'
import { WifiOff } from 'lucide-react'

import { formatDateTime } from '@/lib/format'

interface CacheHitDetail {
  key?: string
  path?: string
  cachedAt?: number
}

function initialOfflineState(): boolean {
  return typeof navigator !== 'undefined' && navigator.onLine === false
}

/**
 * Compact app-shell notice for offline mode and cached API fallbacks. It listens
 * to browser connectivity events and the cache events dispatched by `apiFetch`.
 */
export function OfflineBanner() {
  const [offline, setOffline] = useState(initialOfflineState)
  const [cachedAt, setCachedAt] = useState<number | null>(null)

  useEffect(() => {
    const handleOffline = () => {
      setOffline(true)
    }
    const handleOnline = () => {
      setOffline(false)
      setCachedAt(null)
    }
    const handleCacheHit = (event: Event) => {
      const detail = (event as CustomEvent<CacheHitDetail>).detail
      if (
        typeof detail?.cachedAt === 'number' &&
        Number.isFinite(detail.cachedAt)
      ) {
        setCachedAt(detail.cachedAt)
      }
    }
    const handleNetworkOk = () => {
      setOffline(false)
      setCachedAt(null)
    }

    window.addEventListener('offline', handleOffline)
    window.addEventListener('online', handleOnline)
    window.addEventListener('rf:cache-hit', handleCacheHit)
    window.addEventListener('rf:network-ok', handleNetworkOk)

    return () => {
      window.removeEventListener('offline', handleOffline)
      window.removeEventListener('online', handleOnline)
      window.removeEventListener('rf:cache-hit', handleCacheHit)
      window.removeEventListener('rf:network-ok', handleNetworkOk)
    }
  }, [])

  if (!offline && cachedAt === null) {
    return null
  }

  const message =
    cachedAt !== null
      ? `Brak połączenia z API — pokazano dane z lokalnego cache (ostatnia aktualizacja: ${formatDateTime(
          new Date(cachedAt).toISOString(),
        )})`
      : 'Jesteś offline — część danych może być niedostępna'

  return (
    <div
      role="status"
      data-testid="offline-banner"
      className="flex min-w-0 shrink-0 items-start gap-2 border-b border-warning/40 bg-warning/10 px-3 py-2 text-xs text-foreground sm:px-4"
    >
      <WifiOff
        aria-hidden="true"
        className="mt-0.5 size-4 shrink-0 text-warning"
      />
      <p className="min-w-0 break-words">{message}</p>
    </div>
  )
}
