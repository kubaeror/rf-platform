import { cachePolicyForApiPath } from './offlineCachePolicy'
import { buildCacheKey, readCachedResponse, writeCachedResponse } from './offlineCache'

export interface OfflineApiCacheTarget {
  key: string
  maxAgeMs: number
}

export interface OfflineApiCacheEntry {
  data: unknown
  cachedAt: number
}

/**
 * Resolve the allowlisted cache policy and sorted query key for an API path.
 * Returns `null` for excluded paths (callers also restrict this to GETs).
 */
export function resolveOfflineApiCacheTarget(
  path: string,
  query?: object,
): OfflineApiCacheTarget | null {
  const policy = cachePolicyForApiPath(path)
  if (!policy) {
    return null
  }
  return { key: buildCacheKey(path, query), maxAgeMs: policy.maxAgeMs }
}

export async function readOfflineApiCacheEntry(
  target: OfflineApiCacheTarget,
): Promise<OfflineApiCacheEntry | null> {
  try {
    return await readCachedResponse(target.key, target.maxAgeMs)
  } catch {
    return null
  }
}

export interface OfflineApiCacheHit extends OfflineApiCacheEntry {
  key: string
}

export async function readOfflineApiCacheForRequest(
  path: string,
  query?: object,
): Promise<OfflineApiCacheHit | null> {
  const target = resolveOfflineApiCacheTarget(path, query)
  if (!target) {
    return null
  }
  const cached = await readOfflineApiCacheEntry(target)
  return cached ? { ...cached, key: target.key } : null
}

/** Fire-and-forget cache write that can never reject or break a request. */
export function storeOfflineApiCacheEntry(
  target: OfflineApiCacheTarget,
  path: string,
  url: string,
  data: unknown,
  epoch?: number,
): void {
  try {
    void writeCachedResponse(target.key, { path, url, epoch }, data).catch(
      () => {},
    )
  } catch {
    // The cache is best-effort and must never affect the API response.
  }
}

export function storeOfflineApiCacheForRequest(
  path: string,
  query: object | undefined,
  url: string,
  data: unknown,
  epoch?: number,
): void {
  const target = resolveOfflineApiCacheTarget(path, query)
  if (!target) {
    return
  }
  storeOfflineApiCacheEntry(target, path, url, data, epoch)
}
