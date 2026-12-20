let offlineCacheEpoch = 0

/**
 * Monotonic generation of the local cache. Captured when a cacheable request
 * starts so writes or reads that straddle `clearOfflineCache()` can be dropped.
 */
export function getOfflineCacheEpoch(): number {
  return offlineCacheEpoch
}

/** Invalidates work that started against the previous cache generation. */
export function invalidateOfflineCacheEpoch(): void {
  offlineCacheEpoch += 1
}
