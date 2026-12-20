import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  MAX_ENTRIES,
  MAX_ENTRY_BYTES,
  MAX_TOTAL_BYTES,
  SCHEMA_VERSION,
  buildCacheKey,
  clearOfflineCache,
  createIndexedDbBackend,
  deleteCachedResponse,
  exportCachedData,
  getOfflineCacheStats,
  readCachedResponse,
  setOfflineCacheBackendForTests,
  writeCachedResponse,
} from './offlineCache'
import { getOfflineCacheEpoch } from './offlineCacheEpoch'
import {
  createMemoryOfflineCacheBackend,
  type MemoryOfflineCacheBackend,
} from '@/test/memoryOfflineCacheBackend'

const HOUR = 60 * 60 * 1000

let backend: MemoryOfflineCacheBackend

beforeEach(() => {
  backend = createMemoryOfflineCacheBackend()
  setOfflineCacheBackendForTests(backend)
})

afterEach(() => {
  setOfflineCacheBackendForTests(null)
  vi.restoreAllMocks()
})

describe('offline cache constants and keys', () => {
  it('exposes the schema version and documented limits', () => {
    expect(SCHEMA_VERSION).toBe(1)
    expect(MAX_ENTRY_BYTES).toBe(2 * 1024 * 1024)
    expect(MAX_TOTAL_BYTES).toBe(25 * 1024 * 1024)
    expect(MAX_ENTRIES).toBe(500)
  })

  it('builds stable keys from the path and sorted query parameters', () => {
    expect(buildCacheKey('/api/v1/stations')).toBe('/api/v1/stations')
    expect(buildCacheKey('/api/v1/stations', { b: 2, a: '1' })).toBe(
      '/api/v1/stations?a=1&b=2',
    )
    expect(buildCacheKey('/api/v1/stations', { b: 2, a: 1 })).toBe(
      buildCacheKey('/api/v1/stations', { a: 1, b: 2 }),
    )
    expect(
      buildCacheKey('/api/v1/stations', {
        q: 'alpha',
        empty: undefined,
        none: null,
        flag: false,
      }),
    ).toBe('/api/v1/stations?flag=false&q=alpha')
    expect(
      buildCacheKey('/api/v1/stations', new URLSearchParams('b=2&a=1')),
    ).toBe('/api/v1/stations?a=1&b=2')
  })
})

describe('offline cache operations', () => {
  it('writes, reads, updates accessedAt, and reports stats and bytes', async () => {
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000)
    const data = { items: [{ id: 'station-1' }] }

    await writeCachedResponse(
      'key-1',
      { path: '/api/v1/stations', url: '/api/v1/stations?q=a' },
      data,
    )

    const stats = await getOfflineCacheStats()
    expect(stats).toEqual({
      supported: true,
      entries: 1,
      bytes: JSON.stringify(data).length,
    })

    const record = backend.records.get('key-1')
    expect(record).toMatchObject({
      key: 'key-1',
      path: '/api/v1/stations',
      url: '/api/v1/stations?q=a',
      cachedAt: 1_000,
      accessedAt: 1_000,
      bytes: JSON.stringify(data).length,
      data,
    })

    now.mockReturnValue(5_000)
    const hit = await readCachedResponse('key-1', HOUR, 5_000)
    expect(hit).toEqual({ data, cachedAt: 1_000 })
    expect(backend.records.get('key-1')?.accessedAt).toBe(5_000)
  })

  it('returns null for missing and expired entries', async () => {
    await writeCachedResponse(
      'expiring',
      { path: '/api/v1/propagation/summary' },
      { kp: 1 },
    )

    const cachedAt = backend.records.get('expiring')?.cachedAt
    expect(typeof cachedAt).toBe('number')
    expect(await readCachedResponse('missing', HOUR, Date.now())).toBeNull()
    expect(
      await readCachedResponse('expiring', HOUR, (cachedAt ?? 0) + HOUR),
    ).toEqual({ data: { kp: 1 }, cachedAt: expect.any(Number) })
    expect(
      await readCachedResponse(
        'expiring',
        HOUR,
        (cachedAt ?? 0) + HOUR + 1,
      ),
    ).toBeNull()
  })

  it('deletes a single entry and clears all entries', async () => {
    await writeCachedResponse('a', { path: '/api/v1/bts' }, { items: [] })
    await writeCachedResponse('b', { path: '/api/v1/stations' }, { items: [] })

    await deleteCachedResponse('a')
    expect((await getOfflineCacheStats()).entries).toBe(1)
    expect(await readCachedResponse('a', HOUR)).toBeNull()

    await clearOfflineCache()
    expect(await getOfflineCacheStats()).toEqual({
      supported: true,
      entries: 0,
      bytes: 0,
    })
  })

  it('skips entries larger than the per-entry byte limit', async () => {
    const oversized = 'x'.repeat(MAX_ENTRY_BYTES)

    await writeCachedResponse('too-big', { path: '/api/v1/bts' }, oversized)

    expect(await getOfflineCacheStats()).toEqual({
      supported: true,
      entries: 0,
      bytes: 0,
    })
    expect(await readCachedResponse('too-big', HOUR)).toBeNull()
  })

  it('evicts least-recently-accessed entries over the entry count limit', async () => {
    let now = 1
    vi.spyOn(Date, 'now').mockImplementation(() => now)

    for (let index = 0; index < MAX_ENTRIES; index += 1) {
      now += 1
      await writeCachedResponse(
        `entry-${index}`,
        { path: '/api/v1/stations' },
        { index },
      )
    }

    // Touch the oldest entry so it is no longer the eviction candidate.
    const touchedAt = now + 10
    now = touchedAt
    await readCachedResponse('entry-0', HOUR, touchedAt)

    now += 1
    await writeCachedResponse(
      'new-entry',
      { path: '/api/v1/stations' },
      { index: 'new' },
    )

    const stats = await getOfflineCacheStats()
    expect(stats.entries).toBe(MAX_ENTRIES)
    expect(backend.records.has('new-entry')).toBe(true)
    expect(backend.records.has('entry-0')).toBe(true)
    expect(backend.records.has('entry-1')).toBe(false)
  })

  it('evicts entries over the total byte budget', async () => {
    let now = 1
    vi.spyOn(Date, 'now').mockImplementation(() => now)
    const oneMegabyte = 'a'.repeat(1_000_000)

    for (let index = 0; index < 27; index += 1) {
      now += 1
      await writeCachedResponse(
        `bulk-${index}`,
        { path: '/api/v1/satellites' },
        oneMegabyte,
      )
    }

    const stats = await getOfflineCacheStats()
    expect(stats.supported).toBe(true)
    expect(stats.entries).toBeLessThan(27)
    expect(stats.bytes).toBeLessThanOrEqual(MAX_TOTAL_BYTES)
    expect(backend.records.has('bulk-0')).toBe(false)
    expect(backend.records.has('bulk-26')).toBe(true)
  })

  it('exports entries with ISO timestamps and data sorted by key', async () => {
    vi.spyOn(Date, 'now').mockReturnValue(1_700_000_000_000)

    await writeCachedResponse('b', { path: '/api/v1/bts' }, { list: [2] })
    await writeCachedResponse('a', { path: '/api/v1/stations' }, { list: [1] })

    const exported = await exportCachedData()

    expect(new Date(exported.exportedAt).toISOString()).toBe(
      exported.exportedAt,
    )
    expect(exported.entries).toEqual([
      {
        key: 'a',
        path: '/api/v1/stations',
        cachedAt: new Date(1_700_000_000_000).toISOString(),
        data: { list: [1] },
      },
      {
        key: 'b',
        path: '/api/v1/bts',
        cachedAt: new Date(1_700_000_000_000).toISOString(),
        data: { list: [2] },
      },
    ])
  })

  it('is a safe no-op when IndexedDB-backed caching is unsupported', async () => {
    setOfflineCacheBackendForTests(null)

    await expect(
      writeCachedResponse('key', { path: '/api/v1/stations' }, { ok: true }),
    ).resolves.toBeUndefined()
    expect(await readCachedResponse('key', HOUR)).toBeNull()
    await expect(deleteCachedResponse('key')).resolves.toBeUndefined()
    await expect(clearOfflineCache()).resolves.toBeUndefined()
    expect(await getOfflineCacheStats()).toEqual({
      supported: false,
      entries: 0,
      bytes: 0,
    })

    const exported = await exportCachedData()
    expect(exported.entries).toEqual([])
    expect(new Date(exported.exportedAt).toISOString()).toBe(
      exported.exportedAt,
    )
  })

  it('swallows non-clear backend failures, logs at most once, and propagates clear failures', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const failure = new Error('backend down')
    setOfflineCacheBackendForTests({
      get: vi.fn(async () => {
        throw failure
      }),
      put: vi.fn(async () => {
        throw failure
      }),
      delete: vi.fn(async () => {
        throw failure
      }),
      clear: vi.fn(async () => {
        throw failure
      }),
      entries: vi.fn(async () => {
        throw failure
      }),
    })

    await expect(
      writeCachedResponse('key', { path: '/api/v1/stations' }, { ok: true }),
    ).resolves.toBeUndefined()
    expect(await readCachedResponse('key', HOUR)).toBeNull()
    await expect(deleteCachedResponse('key')).resolves.toBeUndefined()
    await expect(clearOfflineCache()).rejects.toBe(failure)
    expect(await getOfflineCacheStats()).toEqual({
      supported: false,
      entries: 0,
      bytes: 0,
    })
    expect((await exportCachedData()).entries).toEqual([])
    expect(warn).toHaveBeenCalledTimes(1)
  })

  it('returns null from createIndexedDbBackend when indexedDB is unavailable', () => {
    const original = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
    Object.defineProperty(globalThis, 'indexedDB', {
      configurable: true,
      value: undefined,
    })

    try {
      expect(createIndexedDbBackend()).toBeNull()
    } finally {
      if (original) {
        Object.defineProperty(globalThis, 'indexedDB', original)
      } else {
        Reflect.deleteProperty(globalThis, 'indexedDB')
      }
    }
  })

  it('drops a write tagged with an epoch from before clearOfflineCache', async () => {
    const staleEpoch = getOfflineCacheEpoch()
    await clearOfflineCache()
    const entriesSpy = vi.spyOn(backend, 'entries')

    await writeCachedResponse(
      'stale-write',
      { path: '/api/v1/bts', epoch: staleEpoch },
      { items: ['late'] },
    )

    expect(entriesSpy).not.toHaveBeenCalled()
    expect(await getOfflineCacheStats()).toMatchObject({ entries: 0 })
  })

  it('drops an in-flight read when clearOfflineCache invalidates its epoch', async () => {
    const record = {
      key: 'inflight',
      path: '/api/v1/bts',
      url: '/api/v1/bts',
      data: { items: ['stale'] },
      cachedAt: 1_000,
      accessedAt: 1_000,
      bytes: 20,
    }
    let releaseGet!: (value: typeof record | null) => void
    const put = vi.fn(async () => undefined)
    setOfflineCacheBackendForTests({
      get: vi.fn(
        () =>
          new Promise<typeof record | null>((resolve) => {
            releaseGet = resolve
          }),
      ),
      put,
      delete: vi.fn(async () => undefined),
      clear: vi.fn(async () => undefined),
      entries: vi.fn(async () => []),
    })

    const read = readCachedResponse('inflight', HOUR)
    await clearOfflineCache()
    releaseGet(record)

    await expect(read).resolves.toBeNull()
    expect(put).not.toHaveBeenCalled()
  })

  it('turns IndexedDB open errors into a warning-once no-op backend', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {})
    const original = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
    const request: {
      error?: Error
      onerror?: (() => void) | null
      onblocked?: (() => void) | null
      onsuccess?: (() => void) | null
      onupgradeneeded?: (() => void) | null
    } = { error: new Error('open failed') }
    Object.defineProperty(globalThis, 'indexedDB', {
      configurable: true,
      value: {
        open: vi.fn(() => {
          queueMicrotask(() => request.onerror?.())
          return request
        }),
      },
    })
    vi.resetModules()

    try {
      const mod = await import('./offlineCache')
      const failedBackend = mod.createIndexedDbBackend()
      expect(failedBackend).not.toBeNull()

      await expect(
        failedBackend!.put({
          key: 'k',
          path: '/api/v1/bts',
          url: '/api/v1/bts',
          data: { ok: true },
          cachedAt: 1,
          accessedAt: 1,
          bytes: 11,
        }),
      ).resolves.toBeUndefined()
      await expect(failedBackend!.get('k')).resolves.toBeNull()
      await expect(failedBackend!.entries()).resolves.toEqual([])
      await expect(failedBackend!.delete('k')).resolves.toBeUndefined()
      await expect(failedBackend!.clear()).rejects.toThrow('open failed')
      expect(warn).toHaveBeenCalledTimes(1)
    } finally {
      if (original) {
        Object.defineProperty(globalThis, 'indexedDB', original)
      } else {
        Reflect.deleteProperty(globalThis, 'indexedDB')
      }
    }
  })

  it('propagates a native IndexedDB clear request failure', async () => {
    const original = Object.getOwnPropertyDescriptor(globalThis, 'indexedDB')
    const clearError = new Error('clear transaction failed')
    const db = {
      objectStoreNames: { contains: () => true },
      transaction: vi.fn(() => ({
        error: null,
        oncomplete: null,
        onerror: null,
        onabort: null,
        objectStore: () => ({
          clear: () => {
            const request: {
              error?: Error
              onsuccess?: (() => void) | null
              onerror?: (() => void) | null
            } = { error: clearError }
            queueMicrotask(() => request.onerror?.())
            return request
          },
        }),
      })),
    }
    Object.defineProperty(globalThis, 'indexedDB', {
      configurable: true,
      value: {
        open: vi.fn(() => {
          const request: {
            result?: unknown
            error?: Error
            onerror?: (() => void) | null
            onblocked?: (() => void) | null
            onsuccess?: (() => void) | null
            onupgradeneeded?: (() => void) | null
          } = {}
          queueMicrotask(() => {
            request.result = db
            request.onsuccess?.()
          })
          return request
        }),
      },
    })

    try {
      const nativeBackend = createIndexedDbBackend()
      expect(nativeBackend).not.toBeNull()
      await expect(nativeBackend!.clear()).rejects.toBe(clearError)
    } finally {
      if (original) {
        Object.defineProperty(globalThis, 'indexedDB', original)
      } else {
        Reflect.deleteProperty(globalThis, 'indexedDB')
      }
    }
  })
})
