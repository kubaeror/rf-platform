import { http, HttpResponse } from 'msw'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  createMemoryOfflineCacheBackend,
  type MemoryOfflineCacheBackend,
} from '@/test/memoryOfflineCacheBackend'
import { server } from '../test/msw'
import {
  ApiError,
  apiDownload,
  apiFetch,
  type ApiFetchOptions,
} from './api'
import {
  MAX_ENTRY_BYTES,
  buildCacheKey,
  clearOfflineCache,
  getOfflineCacheStats,
  readCachedResponse,
  setOfflineCacheBackendForTests,
  writeCachedResponse,
} from './offlineCache'

afterEach(() => {
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

describe('apiFetch', () => {
  it('sends the CSRF token from the rf_csrf cookie on POST', async () => {
    document.cookie = 'rf_csrf=abc'
    let csrfHeader: string | null = null

    server.use(
      http.post('/api/v1/auth/logout', ({ request }) => {
        csrfHeader = request.headers.get('x-csrf-token')
        return new HttpResponse(null, { status: 204 })
      }),
    )

    await apiFetch('/api/v1/auth/logout', { method: 'POST' })

    expect(csrfHeader).toBe('abc')
  })

  it('does not send the CSRF header on GET', async () => {
    document.cookie = 'rf_csrf=abc'
    let csrfHeader: string | null = 'unset'

    server.use(
      http.get('/api/v1/auth/me', ({ request }) => {
        csrfHeader = request.headers.get('x-csrf-token')
        return HttpResponse.json({
          user: { id: 'user-1', username: 'anna', role: 'admin' },
        })
      }),
    )

    await apiFetch('/api/v1/auth/me')

    expect(csrfHeader).toBeNull()
  })

  it('throws ApiError with the status and code from the error envelope', async () => {
    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'session expired' } },
          { status: 401 },
        ),
      ),
    )

    const request = apiFetch('/api/v1/stations')

    await expect(request).rejects.toBeInstanceOf(ApiError)
    await expect(request).rejects.toMatchObject({
      status: 401,
      code: 'unauthorized',
    })
  })

  it('dispatches rf:unauthorized on a 401 response', async () => {
    const listener = vi.fn()
    window.addEventListener('rf:unauthorized', listener)

    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'session expired' } },
          { status: 401 },
        ),
      ),
    )

    await expect(apiFetch('/api/v1/stations')).rejects.toThrow()

    expect(listener).toHaveBeenCalledTimes(1)
    window.removeEventListener('rf:unauthorized', listener)
  })

  it.each([400, 401, 404, 500])(
    'does not dispatch rf:network-ok for HTTP %s error responses',
    async (status) => {
      const networkOk = vi.fn()
      window.addEventListener('rf:network-ok', networkOk)
      server.use(
        http.get('/api/v1/auth/me', () =>
          HttpResponse.json(
            { error: { code: 'http_error', message: 'failure' } },
            { status },
          ),
        ),
      )

      try {
        await expect(apiFetch('/api/v1/auth/me')).rejects.toMatchObject({
          status,
        })
        expect(networkOk).not.toHaveBeenCalled()
      } finally {
        window.removeEventListener('rf:network-ok', networkOk)
      }
    },
  )

  it('forwards the abort signal to fetch', async () => {
    const state: { signal: AbortSignal | null } = { signal: null }
    let notifyStarted = () => {}
    const started = new Promise<void>((resolve) => {
      notifyStarted = resolve
    })

    server.use(
      http.get('/api/v1/stations', async ({ request }) => {
        state.signal = request.signal
        notifyStarted()

        await new Promise<never>((_, reject) => {
          request.signal.addEventListener(
            'abort',
            () => reject(new DOMException('Aborted', 'AbortError')),
            { once: true },
          )
        })

        return HttpResponse.json({ items: [] })
      }),
    )

    const controller = new AbortController()
    const request = apiFetch('/api/v1/stations', {
      signal: controller.signal,
    })

    await started
    controller.abort()

    await expect(request).rejects.toMatchObject({ name: 'AbortError' })
    expect(state.signal?.aborted).toBe(true)
  })
})

const DAY = 24 * 60 * 60 * 1000
const WEEK = 7 * DAY

describe('apiFetch local offline cache', () => {
  let backend: MemoryOfflineCacheBackend

  beforeEach(() => {
    backend = createMemoryOfflineCacheBackend()
    setOfflineCacheBackendForTests(backend)
  })

  afterEach(() => {
    setOfflineCacheBackendForTests(null)
    Reflect.deleteProperty(window.navigator, 'onLine')
    vi.restoreAllMocks()
    vi.useRealTimers()
  })

  function setNavigatorOnline(online: boolean) {
    Object.defineProperty(window.navigator, 'onLine', {
      configurable: true,
      value: online,
    })
  }

  async function seedCache(
    path: string,
    data: unknown,
    query?: object,
    cachedAt = Date.now(),
  ) {
    const key = buildCacheKey(path, query)
    const now = vi.spyOn(Date, 'now').mockReturnValue(cachedAt)
    await writeCachedResponse(key, { path, url: key }, data)
    now.mockRestore()
    return key
  }

  it('writes a successful allowlisted JSON GET to the cache and dispatches network-ok', async () => {
    const data = { items: [{ id: 'station-1' }] }
    const networkOk = vi.fn()
    window.addEventListener('rf:network-ok', networkOk)
    server.use(
      http.get('/api/v1/stations', ({ request }) => {
        expect(new URL(request.url).searchParams.get('a')).toBe('1')
        expect(new URL(request.url).searchParams.get('b')).toBe('2')
        return HttpResponse.json(data)
      }),
    )

    try {
      await expect(
        apiFetch('/api/v1/stations', { query: { b: 2, a: 1 } }),
      ).resolves.toEqual(data)

      expect(networkOk).toHaveBeenCalledTimes(1)
      await vi.waitFor(async () => {
        expect((await getOfflineCacheStats()).entries).toBe(1)
      })
      const record = backend.records.get('/api/v1/stations?a=1&b=2')
      expect(record).toMatchObject({
        key: '/api/v1/stations?a=1&b=2',
        path: '/api/v1/stations',
        url: '/api/v1/stations?b=2&a=1',
        data,
      })
      expect(
        await readCachedResponse(buildCacheKey('/api/v1/stations', { a: 1, b: 2 }), WEEK),
      ).toEqual({ data, cachedAt: expect.any(Number) })
    } finally {
      window.removeEventListener('rf:network-ok', networkOk)
    }
  })

  it('returns a fresh cached response without fetching when offline', async () => {
    const data = { items: ['cached'] }
    const key = await seedCache('/api/v1/stations', data, { a: 1, b: 2 })
    let fetches = 0
    const cacheHit = vi.fn()
    const networkOk = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    window.addEventListener('rf:network-ok', networkOk)
    server.use(
      http.get('/api/v1/stations', () => {
        fetches += 1
        return HttpResponse.json({ items: ['network'] })
      }),
    )
    setNavigatorOnline(false)

    try {
      await expect(
        apiFetch('/api/v1/stations', { query: { b: 2, a: 1 } }),
      ).resolves.toEqual(data)

      expect(fetches).toBe(0)
      expect(networkOk).not.toHaveBeenCalled()
      expect(cacheHit).toHaveBeenCalledTimes(1)
      const detail = (cacheHit.mock.calls[0]?.[0] as CustomEvent).detail
      expect(detail).toMatchObject({ key, path: '/api/v1/stations' })
      expect(typeof detail.cachedAt).toBe('number')
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
      window.removeEventListener('rf:network-ok', networkOk)
    }
  })

  it('does not use an expired entry while offline and tries the network instead', async () => {
    const key = '/api/v1/stations'
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000)
    await writeCachedResponse(key, { path: key, url: key }, { items: ['stale'] })
    now.mockReturnValue(1_000 + WEEK + 1)
    let fetches = 0
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(
      http.get('/api/v1/stations', () => {
        fetches += 1
        return HttpResponse.json({ items: ['fresh'] })
      }),
    )
    setNavigatorOnline(false)

    try {
      await expect(apiFetch('/api/v1/stations')).resolves.toEqual({
        items: ['fresh'],
      })
      expect(fetches).toBe(1)
      expect(cacheHit).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it('falls back to a fresh cached response on network TypeError', async () => {
    const data = { items: ['cached'] }
    await seedCache('/api/v1/bts', data)
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(http.get('/api/v1/bts', () => HttpResponse.error()))

    try {
      await expect(apiFetch('/api/v1/bts')).resolves.toEqual(data)
      expect(cacheHit).toHaveBeenCalledTimes(1)
      expect(cacheHit.mock.calls[0]?.[0]).toMatchObject({
        type: 'rf:cache-hit',
      })
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it('rethrows the network error when no fresh cache exists', async () => {
    server.use(http.get('/api/v1/bts', () => HttpResponse.error()))

    await expect(apiFetch('/api/v1/bts')).rejects.toBeInstanceOf(TypeError)
  })

  it.each([502, 503, 504])(
    'falls back to cache for HTTP %s responses',
    async (status) => {
      const data = { items: ['cached'] }
      await seedCache('/api/v1/stations', data)
      const cacheHit = vi.fn()
      window.addEventListener('rf:cache-hit', cacheHit)
      server.use(
        http.get('/api/v1/stations', () =>
          HttpResponse.json(
            { error: { code: 'unavailable', message: 'unavailable' } },
            { status },
          ),
        ),
      )

      try {
        await expect(apiFetch('/api/v1/stations')).resolves.toEqual(data)
        expect(cacheHit).toHaveBeenCalledTimes(1)
      } finally {
        window.removeEventListener('rf:cache-hit', cacheHit)
      }
    },
  )

  it('throws the original ApiError when a 502/503/504 fallback cache is expired', async () => {
    const key = '/api/v1/stations'
    const now = vi.spyOn(Date, 'now').mockReturnValue(1_000)
    await writeCachedResponse(key, { path: key, url: key }, { items: ['stale'] })
    now.mockReturnValue(1_000 + WEEK + 1)
    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unavailable', message: 'unavailable' } },
          { status: 503 },
        ),
      ),
    )

    await expect(apiFetch('/api/v1/stations')).rejects.toMatchObject({
      status: 503,
      code: 'unavailable',
    })
  })

  it('never falls back to cache on a 401 and still dispatches rf:unauthorized', async () => {
    await seedCache('/api/v1/stations', { items: ['cached'] })
    const unauthorized = vi.fn()
    const cacheHit = vi.fn()
    window.addEventListener('rf:unauthorized', unauthorized)
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'session expired' } },
          { status: 401 },
        ),
      ),
    )

    try {
      await expect(apiFetch('/api/v1/stations')).rejects.toMatchObject({
        status: 401,
        code: 'unauthorized',
      })
      expect(unauthorized).toHaveBeenCalledTimes(1)
      expect(cacheHit).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener('rf:unauthorized', unauthorized)
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it.each([400, 403, 404, 409, 422, 429, 500])(
    'never falls back to cache on HTTP %s',
    async (status) => {
      await seedCache('/api/v1/stations', { items: ['cached'] })
      const cacheHit = vi.fn()
      window.addEventListener('rf:cache-hit', cacheHit)
      server.use(
        http.get('/api/v1/stations', () =>
          HttpResponse.json(
            { error: { code: 'client_error', message: 'failure' } },
            { status },
          ),
        ),
      )

      try {
        await expect(apiFetch('/api/v1/stations')).rejects.toMatchObject({
          status,
        })
        expect(cacheHit).not.toHaveBeenCalled()
      } finally {
        window.removeEventListener('rf:cache-hit', cacheHit)
      }
    },
  )

  it('never masks a caller abort with a cached fallback', async () => {
    await seedCache('/api/v1/stations', { items: ['cached'] })
    let notifyStarted = () => {}
    const started = new Promise<void>((resolve) => {
      notifyStarted = resolve
    })
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(
      http.get('/api/v1/stations', async ({ request }) => {
        notifyStarted()
        await new Promise<never>((_, reject) => {
          request.signal.addEventListener(
            'abort',
            () => reject(new DOMException('Aborted', 'AbortError')),
            { once: true },
          )
        })
        return HttpResponse.json({ items: ['network'] })
      }),
    )
    const controller = new AbortController()
    const request = apiFetch('/api/v1/stations', {
      signal: controller.signal,
    })

    try {
      await started
      controller.abort()
      await expect(request).rejects.toMatchObject({ name: 'AbortError' })
      expect(cacheHit).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it('falls back to cache after the 9s request timeout', async () => {
    const data = { items: ['cached'] }
    await seedCache('/api/v1/stations', data)
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    vi.spyOn(globalThis, 'fetch').mockImplementation(
      (_input, init) =>
        new Promise<Response>((_, reject) => {
          const signal = init?.signal
          const rejectAbort = () =>
            reject(
              signal?.reason ?? new DOMException('Aborted', 'AbortError'),
            )
          if (signal?.aborted) {
            rejectAbort()
            return
          }
          signal?.addEventListener('abort', rejectAbort, { once: true })
        }),
    )
    vi.useFakeTimers()

    try {
      const request = apiFetch('/api/v1/stations')
      await vi.advanceTimersByTimeAsync(9_000)
      await expect(request).resolves.toEqual(data)
      expect(cacheHit).toHaveBeenCalledTimes(1)
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it.each([
    ['mutations', '/api/v1/stations', { method: 'POST', body: { name: 'slow' } }],
    ['non-allowlisted GETs', '/api/v1/auth/me', {}],
  ] as Array<[string, string, ApiFetchOptions]>)(
    'does not apply the 9s cache timeout to %s',
    async (_label, path, options) => {
      let resolveFetch!: (response: Response) => void
      let requestSignal: AbortSignal | null | undefined
      vi.spyOn(globalThis, 'fetch').mockImplementation((_input, init) => {
        requestSignal = init?.signal
        return new Promise<Response>((resolve) => {
          resolveFetch = resolve
        })
      })
      vi.useFakeTimers()

      const request = apiFetch(path, options)
      await vi.advanceTimersByTimeAsync(9_000)

      expect(requestSignal?.aborted).toBe(false)
      resolveFetch(
        new Response(JSON.stringify({ ok: true }), {
          status: 200,
          headers: { 'Content-Type': 'application/json' },
        }),
      )
      await expect(request).resolves.toEqual({ ok: true })
    },
  )

  it.each(['POST', 'PATCH', 'PUT', 'DELETE'])(
    'does not cache a successful %s JSON response',
    async (method) => {
      const cacheHit = vi.fn()
      window.addEventListener('rf:cache-hit', cacheHit)
      server.use(
        http.all('/api/v1/stations', ({ request }) => {
          expect(request.method).toBe(method)
          return HttpResponse.json({ ok: true })
        }),
      )

      try {
        await expect(
          apiFetch('/api/v1/stations', {
            method,
            body: method === 'DELETE' ? undefined : { name: 'x' },
          }),
        ).resolves.toEqual({ ok: true })
        expect(await getOfflineCacheStats()).toEqual({
          supported: true,
          entries: 0,
          bytes: 0,
        })
        expect(cacheHit).not.toHaveBeenCalled()
      } finally {
        window.removeEventListener('rf:cache-hit', cacheHit)
      }
    },
  )

  it('drops a cache write when the cache is cleared while its GET is in flight', async () => {
    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json({ items: ['warm'] }),
      ),
    )
    await apiFetch('/api/v1/stations')
    await vi.waitFor(async () => {
      expect((await getOfflineCacheStats()).entries).toBe(1)
    })
    await clearOfflineCache()

    vi.spyOn(globalThis, 'fetch').mockImplementation(
      () =>
        new Promise<Response>((resolve) => {
          queueMicrotask(() => {
            resolve(
              new Response(JSON.stringify({ items: ['late'] }), {
                status: 200,
                headers: { 'Content-Type': 'application/json' },
              }),
            )
          })
        }),
    )
    const request = apiFetch('/api/v1/bts')
    await clearOfflineCache()
    await expect(request).resolves.toEqual({ items: ['late'] })
    await new Promise((resolve) => setTimeout(resolve, 0))

    expect(backend.records.size).toBe(0)
    expect(await getOfflineCacheStats()).toEqual({
      supported: true,
      entries: 0,
      bytes: 0,
    })
  })

  it.each([
    '/api/v1/auth/me',
    '/api/v1/me/favorites',
    '/api/v1/watchdogs',
    '/api/v1/push/config',
    '/api/v1/admin/users',
    '/api/v1/events/stream',
    '/api/v1/feeds/watchdogs/token.atom',
    '/api/v1/search',
    '/api/v1/export/stations',
    '/api/v1/map/tiles/stations/1/2/3.mvt',
  ])('never caches excluded path %s', async (path) => {
    server.use(http.get(path, () => HttpResponse.json({ ok: true })))

    await apiFetch(path)

    expect(await getOfflineCacheStats()).toEqual({
      supported: true,
      entries: 0,
      bytes: 0,
    })
  })

  it('never reads or writes cache for mutations', async () => {
    const cached = { items: ['cached'] }
    await seedCache('/api/v1/stations', cached)
    let fetches = 0
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(
      http.post('/api/v1/stations', () => {
        fetches += 1
        return HttpResponse.error()
      }),
    )

    try {
      await expect(
        apiFetch('/api/v1/stations', { method: 'POST', body: { name: 'x' } }),
      ).rejects.toBeInstanceOf(TypeError)
      expect(fetches).toBe(1)
      expect(cacheHit).not.toHaveBeenCalled()
      expect(backend.records.get('/api/v1/stations')?.data).toEqual(cached)
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it('skips cache reads and writes when options.cache is false', async () => {
    await seedCache('/api/v1/stations', { items: ['cached'] })
    let fetches = 0
    const cacheHit = vi.fn()
    window.addEventListener('rf:cache-hit', cacheHit)
    server.use(
      http.get('/api/v1/stations', () => {
        fetches += 1
        return HttpResponse.json({ items: ['fresh'] })
      }),
    )
    setNavigatorOnline(false)

    try {
      await expect(
        apiFetch('/api/v1/stations', { cache: false }),
      ).resolves.toEqual({ items: ['fresh'] })
      expect(fetches).toBe(1)
      expect(cacheHit).not.toHaveBeenCalled()
    } finally {
      window.removeEventListener('rf:cache-hit', cacheHit)
    }
  })

  it('does not cache non-JSON or oversized responses', async () => {
    server.use(
      http.get('/api/v1/data-sources', () =>
        HttpResponse.html('<html>not json</html>'),
      ),
      http.get('/api/v1/bts', () =>
        HttpResponse.json({ blob: 'x'.repeat(MAX_ENTRY_BYTES + 10) }),
      ),
    )

    await expect(apiFetch('/api/v1/data-sources')).resolves.toBeUndefined()
    await expect(apiFetch('/api/v1/bts')).resolves.toEqual({
      blob: 'x'.repeat(MAX_ENTRY_BYTES + 10),
    })

    await vi.waitFor(async () => {
      expect(await getOfflineCacheStats()).toEqual({
        supported: true,
        entries: 0,
        bytes: 0,
      })
    })
  })

  it('does not surface cache write failures as request failures', async () => {
    setOfflineCacheBackendForTests({
      get: vi.fn(async () => null),
      put: vi.fn(async () => {
        throw new Error('quota exceeded')
      }),
      delete: vi.fn(async () => undefined),
      clear: vi.fn(async () => undefined),
      entries: vi.fn(async () => {
        throw new Error('quota exceeded')
      }),
    })
    vi.spyOn(console, 'warn').mockImplementation(() => {})
    server.use(
      http.get('/api/v1/bts', () => HttpResponse.json({ items: ['ok'] })),
    )

    await expect(apiFetch('/api/v1/bts')).resolves.toEqual({ items: ['ok'] })
  })
})

describe('apiDownload', () => {
  it('returns the blob and the filename from Content-Disposition', async () => {
    server.use(
      http.get('/api/v1/export/chirp', ({ request }) => {
        expect(new URL(request.url).searchParams.get('as_of')).toBe('2026-09-30')

        return new HttpResponse('freq,name\n145.5,Warsaw\n', {
          headers: {
            'Content-Type': 'text/csv; charset=utf-8',
            'Content-Disposition':
              'attachment; filename="rf-chirp-20260930.csv"',
          },
        })
      }),
    )

    const { blob, filename } = await apiDownload('/api/v1/export/chirp', {
      as_of: '2026-09-30',
    })

    expect(filename).toBe('rf-chirp-20260930.csv')
    expect(await blob.text()).toBe('freq,name\n145.5,Warsaw\n')
  })

  it('sends the default Accept header when no accept option is provided', async () => {
    let accept: string | null = null
    server.use(
      http.get('/api/v1/export/chirp', ({ request }) => {
        accept = request.headers.get('accept')
        return new HttpResponse('csv', {
          headers: {
            'Content-Disposition': 'attachment; filename="rf-chirp.csv"',
          },
        })
      }),
    )

    await apiDownload('/api/v1/export/chirp')

    expect(accept).toBe('text/csv, application/octet-stream')
  })

  it('sends an explicit accept option for export formats', async () => {
    let accept: string | null = null
    server.use(
      http.get('/api/v1/export/stations', ({ request }) => {
        accept = request.headers.get('accept')
        expect(new URL(request.url).searchParams.get('format')).toBe('kml')
        return new HttpResponse('<kml/>', {
          headers: {
            'Content-Type': 'application/vnd.google-earth.kml+xml',
            'Content-Disposition':
              'attachment; filename="rf-stations-20261214.kml"',
          },
        })
      }),
    )

    const { blob, filename } = await apiDownload(
      '/api/v1/export/stations',
      { format: 'kml' },
      { accept: 'application/vnd.google-earth.kml+xml' },
    )

    expect(accept).toBe('application/vnd.google-earth.kml+xml')
    expect(filename).toBe('rf-stations-20261214.kml')
    expect(await blob.text()).toBe('<kml/>')
  })
})
