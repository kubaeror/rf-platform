import type {
  CacheRecord,
  OfflineCacheBackend,
} from '@/lib/offlineCache'

export interface MemoryOfflineCacheBackend extends OfflineCacheBackend {
  records: Map<string, CacheRecord>
}

/**
 * In-memory IndexedDB stand-in used by tests that need a controllable cache
 * backend. jsdom has no IndexedDB, so the production default is a no-op there.
 */
export function createMemoryOfflineCacheBackend(
  initial: readonly CacheRecord[] = [],
): MemoryOfflineCacheBackend {
  const records = new Map(initial.map((record) => [record.key, record]))

  return {
    records,
    async get(key) {
      return records.get(key) ?? null
    },
    async put(record) {
      records.set(record.key, record)
    },
    async delete(key) {
      records.delete(key)
    },
    async clear() {
      records.clear()
    },
    async entries() {
      return [...records.values()]
    },
  }
}
