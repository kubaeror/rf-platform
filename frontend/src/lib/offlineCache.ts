import {
  getOfflineCacheEpoch,
  invalidateOfflineCacheEpoch,
} from './offlineCacheEpoch'

export const SCHEMA_VERSION = 1
export const MAX_ENTRY_BYTES = 2 * 1024 * 1024
export const MAX_TOTAL_BYTES = 25 * 1024 * 1024
export const MAX_ENTRIES = 500

const DB_NAME = 'rf-platform-offline'
const STORE_NAME = 'responses'

export interface CacheRecord {
  key: string
  path: string
  url: string
  data: unknown
  cachedAt: number
  accessedAt: number
  bytes: number
}

export interface OfflineCacheBackend {
  get(key: string): Promise<CacheRecord | null>
  put(record: CacheRecord): Promise<void>
  delete(key: string): Promise<void>
  clear(): Promise<void>
  entries(): Promise<CacheRecord[]>
}

export interface CacheWriteMeta {
  path: string
  url?: string
  /** Cache generation captured when the request started (optional). */
  epoch?: number
}

export interface OfflineCacheStats {
  supported: boolean
  entries: number
  bytes: number
}

export interface ExportedCacheData {
  exportedAt: string
  entries: {
    key: string
    path: string
    cachedAt: string
    data: unknown
  }[]
}

let warned = false

function warnOnce(message: string, error: unknown): void {
  if (warned) {
    return
  }
  warned = true
  console.warn(message, error)
}

/**
 * Native IndexedDB backend (`rf-platform-offline` / `responses`, schema 1).
 * Returns `null` when IndexedDB is unavailable. Async open failures (error or
 * blocked) warn once and turn every operation into a no-op.
 */
export function createIndexedDbBackend(): OfflineCacheBackend | null {
  if (typeof indexedDB === 'undefined' || indexedDB === null) {
    return null
  }

  const factory = indexedDB
  let dbPromise: Promise<IDBDatabase> | null = null

  function openDb(): Promise<IDBDatabase> {
    if (dbPromise) {
      return dbPromise
    }

    dbPromise = new Promise<IDBDatabase>((resolve, reject) => {
      let request: IDBOpenDBRequest
      try {
        request = factory.open(DB_NAME, SCHEMA_VERSION)
      } catch (error) {
        warnOnce('Lokalny cache IndexedDB jest niedostępny.', error)
        reject(error)
        return
      }

      request.onupgradeneeded = () => {
        const db = request.result
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          db.createObjectStore(STORE_NAME, { keyPath: 'key' })
        }
      }
      request.onerror = () => {
        const error = request.error ?? new Error('IndexedDB open error')
        warnOnce('Lokalny cache IndexedDB jest niedostępny.', error)
        reject(error)
      }
      request.onblocked = () => {
        const error = new Error('IndexedDB open blocked')
        warnOnce('Lokalny cache IndexedDB jest zablokowany.', error)
        reject(error)
      }
      request.onsuccess = () => {
        resolve(request.result)
      }
    })

    return dbPromise
  }

  async function run<T>(
    mode: IDBTransactionMode,
    operation: (store: IDBObjectStore) => IDBRequest<T> | void,
    options: { propagateErrors?: boolean } = {},
  ): Promise<T | undefined> {
    try {
      const db = await openDb()

      return await new Promise<T | undefined>((resolve, reject) => {
        let transaction: IDBTransaction
        try {
          transaction = db.transaction(STORE_NAME, mode)
        } catch (error) {
          reject(error)
          return
        }

        const store = transaction.objectStore(STORE_NAME)
        let result: T | undefined
        const request = operation(store)
        if (request) {
          request.onsuccess = () => {
            result = request.result
          }
          request.onerror = () => {
            reject(request.error ?? new Error('IndexedDB request error'))
          }
        }
        transaction.oncomplete = () => resolve(result)
        transaction.onerror = () => {
          reject(transaction.error ?? new Error('IndexedDB transaction error'))
        }
        transaction.onabort = () => {
          reject(transaction.error ?? new Error('IndexedDB transaction aborted'))
        }
      })
    } catch (error) {
      warnOnce('Operacja lokalnego cache IndexedDB nie powiodła się.', error)
      if (options.propagateErrors) {
        throw error
      }
      return undefined
    }
  }

  return {
    async get(key) {
      const record = await run<CacheRecord | undefined>('readonly', (store) =>
        store.get(key),
      )
      return record ?? null
    },
    async put(record) {
      await run('readwrite', (store) => store.put(record))
    },
    async delete(key) {
      await run('readwrite', (store) => store.delete(key))
    },
    async clear() {
      await run('readwrite', (store) => store.clear(), {
        propagateErrors: true,
      })
    },
    async entries() {
      const records = await run<CacheRecord[]>('readonly', (store) =>
        typeof store.getAll === 'function' ? store.getAll() : undefined,
      )
      return records ?? []
    },
  }
}

let backendOverride: OfflineCacheBackend | null | undefined
let defaultBackend: OfflineCacheBackend | null | undefined

function getBackend(): OfflineCacheBackend | null {
  if (backendOverride !== undefined) {
    return backendOverride
  }
  if (defaultBackend === undefined) {
    defaultBackend = createIndexedDbBackend()
  }
  return defaultBackend
}

/** Injects a test backend (or `null` for the unsupported no-op mode). */
export function setOfflineCacheBackendForTests(
  backend: OfflineCacheBackend | null,
): void {
  backendOverride = backend
}

/** Build a stable cache key from the path and sorted query parameters. */
export function buildCacheKey(
  path: string,
  query?: object | URLSearchParams,
): string {
  const params = new URLSearchParams()

  if (query instanceof URLSearchParams) {
    for (const [key, value] of query.entries()) {
      params.append(key, value)
    }
  } else if (query) {
    for (const [key, value] of Object.entries(query)) {
      if (value === undefined || value === null) {
        continue
      }
      params.append(key, String(value))
    }
  }

  const compare = (left: string, right: string) =>
    left < right ? -1 : left > right ? 1 : 0
  const sorted = [...params.entries()].sort(([aKey, aValue], [bKey, bValue]) => {
    const byKey = compare(aKey, bKey)
    return byKey !== 0 ? byKey : compare(aValue, bValue)
  })
  const normalized = new URLSearchParams()
  for (const [key, value] of sorted) {
    normalized.append(key, value)
  }

  const search = normalized.toString()
  return search ? `${path}?${search}` : path
}

export async function readCachedResponse(
  key: string,
  maxAgeMs: number,
  now: number = Date.now(),
): Promise<{ data: unknown; cachedAt: number } | null> {
  const backend = getBackend()
  if (!backend) {
    return null
  }

  const epoch = getOfflineCacheEpoch()
  let record: CacheRecord | null
  try {
    record = await backend.get(key)
  } catch (error) {
    warnOnce('Nie udało się odczytać lokalnego cache.', error)
    return null
  }

  if (!record || epoch !== getOfflineCacheEpoch()) {
    return null
  }

  if (now - record.cachedAt > maxAgeMs) {
    return null
  }

  try {
    if (epoch !== getOfflineCacheEpoch()) {
      return null
    }
    await backend.put({ ...record, accessedAt: now })
  } catch (error) {
    warnOnce('Nie udało się zaktualizować lokalnego cache.', error)
  }

  if (epoch !== getOfflineCacheEpoch()) {
    return null
  }

  return { data: record.data, cachedAt: record.cachedAt }
}

function evictionCandidateTimestamp(record: CacheRecord): number {
  const accessed =
    typeof record.accessedAt === 'number' && Number.isFinite(record.accessedAt)
      ? record.accessedAt
      : 0
  const cached =
    typeof record.cachedAt === 'number' && Number.isFinite(record.cachedAt)
      ? record.cachedAt
      : 0
  return accessed > 0 ? accessed : cached
}

export async function writeCachedResponse(
  key: string,
  meta: CacheWriteMeta,
  data: unknown,
): Promise<void> {
  const backend = getBackend()
  if (!backend) {
    return
  }

  let serialized: string | undefined
  try {
    serialized = JSON.stringify(data)
  } catch {
    return
  }
  if (typeof serialized !== 'string') {
    return
  }

  const bytes = serialized.length
  if (bytes > MAX_ENTRY_BYTES) {
    return
  }

  const now = Date.now()
  const record: CacheRecord = {
    key,
    path: meta.path,
    url: meta.url ?? meta.path,
    data,
    cachedAt: now,
    accessedAt: now,
    bytes,
  }

  const expectedEpoch = meta.epoch
  const isEpochCurrent = () =>
    expectedEpoch === undefined || expectedEpoch === getOfflineCacheEpoch()

  if (!isEpochCurrent()) {
    return
  }

  try {
    const existing = await backend.entries()
    if (!isEpochCurrent()) {
      return
    }
    const others = existing.filter((entry) => entry.key !== key)
    const sorted = [...others].sort((left, right) => {
      const byAccess =
        evictionCandidateTimestamp(left) - evictionCandidateTimestamp(right)
      if (byAccess !== 0) {
        return byAccess
      }
      const byCached = left.cachedAt - right.cachedAt
      if (byCached !== 0) {
        return byCached
      }
      return left.key < right.key ? -1 : left.key > right.key ? 1 : 0
    })

    let count = others.length
    let totalBytes = others.reduce(
      (sum, entry) => sum + (Number.isFinite(entry.bytes) ? entry.bytes : 0),
      0,
    )
    let index = 0
    while (
      (count + 1 > MAX_ENTRIES || totalBytes + bytes > MAX_TOTAL_BYTES) &&
      index < sorted.length
    ) {
      const candidate = sorted[index]
      index += 1
      if (!candidate) {
        break
      }
      if (!isEpochCurrent()) {
        return
      }
      totalBytes -= Number.isFinite(candidate.bytes) ? candidate.bytes : 0
      count -= 1
      await backend.delete(candidate.key)
    }

    if (!isEpochCurrent()) {
      return
    }
    await backend.put(record)
  } catch (error) {
    warnOnce('Nie udało się zapisać lokalnego cache.', error)
  }
}

export async function deleteCachedResponse(key: string): Promise<void> {
  const backend = getBackend()
  if (!backend) {
    return
  }

  try {
    await backend.delete(key)
  } catch (error) {
    warnOnce('Nie udało się usunąć wpisu lokalnego cache.', error)
  }
}

export async function clearOfflineCache(): Promise<void> {
  invalidateOfflineCacheEpoch()
  const backend = getBackend()
  if (!backend) {
    return
  }

  try {
    await backend.clear()
  } catch (error) {
    warnOnce('Nie udało się wyczyścić lokalnego cache.', error)
    // Clearing is user-visible and must not report a false success.
    throw error
  }
}

export async function getOfflineCacheStats(): Promise<OfflineCacheStats> {
  const backend = getBackend()
  if (!backend) {
    return { supported: false, entries: 0, bytes: 0 }
  }

  try {
    const records = await backend.entries()
    const bytes = records.reduce(
      (sum, record) =>
        sum + (Number.isFinite(record.bytes) ? record.bytes : 0),
      0,
    )
    return { supported: true, entries: records.length, bytes }
  } catch (error) {
    warnOnce('Nie udało się odczytać statystyk lokalnego cache.', error)
    return { supported: false, entries: 0, bytes: 0 }
  }
}

export async function exportCachedData(): Promise<ExportedCacheData> {
  const backend = getBackend()
  let records: CacheRecord[] = []

  if (backend) {
    try {
      records = await backend.entries()
    } catch (error) {
      warnOnce('Nie udało się wyeksportować lokalnego cache.', error)
    }
  }

  const entries = [...records]
    .sort((left, right) =>
      left.key < right.key ? -1 : left.key > right.key ? 1 : 0,
    )
    .map((record) => ({
      key: record.key,
      path: record.path,
      cachedAt: new Date(
        Number.isFinite(record.cachedAt) ? record.cachedAt : 0,
      ).toISOString(),
      data: record.data,
    }))

  return {
    exportedAt: new Date().toISOString(),
    entries,
  }
}
