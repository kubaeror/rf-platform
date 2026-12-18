import { existsSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import vm from 'node:vm'

import { afterEach, describe, expect, it, vi } from 'vitest'

const ROOT = process.cwd()
const PUBLIC_DIR = resolve(ROOT, 'public')

function readPublic(name: string): string {
  return readFileSync(resolve(PUBLIC_DIR, name), 'utf8')
}

function pngDimensions(name: string) {
  const file = resolve(PUBLIC_DIR, name)
  expect(existsSync(file), `${name} must exist`).toBe(true)
  const buffer = readFileSync(file)
  expect(buffer.subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
  return {
    width: buffer.readUInt32BE(16),
    height: buffer.readUInt32BE(20),
  }
}

describe('PWA manifest and static shell', () => {
  it('declares a Polish installable manifest with 192/512/maskable icons', () => {
    const manifest = JSON.parse(readPublic('manifest.webmanifest')) as {
      name: string
      short_name: string
      description: string
      start_url: string
      scope: string
      display: string
      background_color: string
      theme_color: string
      lang: string
      icons: Array<{
        src: string
        sizes: string
        type: string
        purpose?: string
      }>
    }

    expect(manifest.name).toBe('RF Platform')
    expect(manifest.short_name).toBe('RF Platform')
    expect(manifest.description).toMatch(/RF Platform/)
    expect(manifest.description).toMatch(/[ąćęłńóśźż]/i)
    expect(manifest.start_url).toBe('/')
    expect(manifest.scope).toBe('/')
    expect(manifest.display).toBe('standalone')
    expect(manifest.lang).toBe('pl')
    expect(manifest.background_color).toMatch(/^#[0-9a-f]{6}$/i)
    expect(manifest.theme_color).toMatch(/^#[0-9a-f]{6}$/i)

    expect(manifest.icons).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          src: '/icons/icon-192.png',
          sizes: '192x192',
          type: 'image/png',
        }),
        expect.objectContaining({
          src: '/icons/icon-512.png',
          sizes: '512x512',
          type: 'image/png',
        }),
        expect.objectContaining({
          src: '/icons/icon-maskable-512.png',
          sizes: '512x512',
          type: 'image/png',
          purpose: 'maskable',
        }),
      ]),
    )
  })

  it('ships valid PNG icons at the declared sizes', () => {
    expect(pngDimensions('icons/icon-192.png')).toEqual({
      width: 192,
      height: 192,
    })
    expect(pngDimensions('icons/icon-512.png')).toEqual({
      width: 512,
      height: 512,
    })
    expect(pngDimensions('icons/icon-maskable-512.png')).toEqual({
      width: 512,
      height: 512,
    })
  })

  it('links the manifest and apple touch icon while keeping existing head tags', () => {
    const html = readFileSync(resolve(ROOT, 'index.html'), 'utf8')

    expect(html).toContain(
      '<link rel="manifest" href="/manifest.webmanifest" />',
    )
    expect(html).toContain(
      '<link rel="apple-touch-icon" href="/icons/icon-192.png" />',
    )
    expect(html).toContain('<script src="/theme-init.js"></script>')
    expect(html).toContain('meta name="theme-color"')
    expect(html).toContain('rel="icon"')
  })

  it('provides a minimal Polish offline page with no scripts or external assets', () => {
    const offline = readPublic('offline.html')

    expect(offline).toMatch(/lang="pl"/)
    expect(offline).toMatch(/Brak połączenia|niedostępn/i)
    expect(offline).toContain('/')
    expect(offline).not.toMatch(/<script\b/i)
    expect(offline).not.toMatch(/https?:\/\//i)
  })

  it('serves sw.js and manifest with safe cache policies in Nginx', () => {
    const nginx = readFileSync(resolve(ROOT, 'nginx.conf.template'), 'utf8')

    expect(nginx).toMatch(
      /~\^\/sw\\\.js\$\s+"no-cache, no-store, must-revalidate"/,
    )
    expect(nginx).toMatch(
      /~\^\/manifest\\\.webmanifest\$\s+"no-cache, must-revalidate"/,
    )
    expect(nginx).toContain('default_type application/manifest+json;')
    const csp = nginx.match(
      /add_header Content-Security-Policy "([^"]+)"/,
    )?.[1]
    expect(csp).toContain("worker-src 'self' blob:")
    expect(csp).toContain("manifest-src 'self'")
  })

  it('masks the public Atom feed token in the Nginx access log', () => {
    const nginx = readFileSync(resolve(ROOT, 'nginx.conf.template'), 'utf8')

    expect(nginx).toContain('map $request_uri $rf_loggable_uri {')
    expect(nginx).toMatch(
      /~?\^\/api\/v1\/feeds\/watchdogs\/\[\^\/\?\]\+\\\.atom\s+"\/api\/v1\/feeds\/watchdogs\/<redacted>\.atom"/,
    )
    const logFormat = nginx.match(/log_format rf_main ([\s\S]*?);/)?.[1]
    expect(logFormat).toBeTruthy()
    expect(logFormat).toContain('$rf_loggable_uri')
    expect(logFormat).not.toMatch(/\$request\b/)
    expect(logFormat).not.toContain('$request_uri')
    expect(logFormat).not.toContain('$http_referer')
    expect(nginx).toContain('access_log /var/log/nginx/access.log rf_main;')
    expect(nginx).toContain('error_log /var/log/nginx/error.log warn;')
    expect(nginx).toContain('location ^~ /api/v1/feeds/watchdogs/ {')
    expect(nginx).toContain('error_log /dev/null crit;')
    expect(nginx).not.toMatch(/access_log\s+[^;]*\bmain\s*;/)
  })
})

interface SwListener {
  (event: Record<string, unknown>): void
}

function createServiceWorkerHarness() {
  const source = readPublic('sw.js')
  const listeners = new Map<string, SwListener[]>()
  const cacheStores = new Map<string, Map<string, unknown>>()

  function cacheFor(name: string) {
    let store = cacheStores.get(name)
    if (!store) {
      store = new Map()
      cacheStores.set(name, store)
    }
    return {
      addAll: vi.fn(async (urls: string[]) => {
        for (const url of urls) {
          store!.set(url, { cached: url })
        }
      }),
      match: vi.fn(async (url: string) => store!.get(url)),
    }
  }

  const caches = {
    open: vi.fn(async (name: string) => cacheFor(name)),
    keys: vi.fn(async () => [...cacheStores.keys()]),
    delete: vi.fn(async (name: string) => cacheStores.delete(name)),
    match: vi.fn(async (request: string | { url?: string }) => {
      const url = typeof request === 'string' ? request : request.url
      for (const store of cacheStores.values()) {
        if (url && store.has(url)) {
          return store.get(url)
        }
      }
      return undefined
    }),
  }

  const fetchMock = vi.fn()
  const showNotification = vi.fn(async () => undefined)
  const matchAll = vi.fn(async () => [] as Array<Record<string, unknown>>)
  const openWindow = vi.fn(async () => null)
  const skipWaiting = vi.fn(async () => undefined)
  const claim = vi.fn(async () => undefined)

  const self = {
    location: new URL('https://rf.example/sw.js'),
    addEventListener: vi.fn((type: string, listener: SwListener) => {
      const list = listeners.get(type) ?? []
      list.push(listener)
      listeners.set(type, list)
    }),
    skipWaiting,
    registration: { showNotification },
    clients: { matchAll, openWindow, claim },
  }

  const context = {
    self,
    caches,
    fetch: fetchMock,
    URL,
    Response: globalThis.Response,
    console,
    Promise,
    Set,
    Map,
  }
  vm.runInNewContext(source, context, { filename: 'public/sw.js' })

  async function dispatch(
    type: string,
    event: Record<string, unknown> = {},
  ): Promise<{ response?: unknown; waits: Promise<unknown>[] }> {
    const waits: Promise<unknown>[] = []
    let responsePromise: unknown
    const fullEvent = {
      ...event,
      waitUntil: (promise: Promise<unknown>) => {
        waits.push(promise)
      },
      respondWith: (promise: unknown) => {
        responsePromise = promise
      },
    }
    for (const listener of listeners.get(type) ?? []) {
      listener(fullEvent)
    }
    await Promise.all(waits)
    const response =
      responsePromise &&
      typeof (responsePromise as { then?: unknown }).then === 'function'
        ? await (responsePromise as Promise<unknown>)
        : responsePromise
    return { response, waits }
  }

  return {
    cacheStores,
    caches,
    fetchMock,
    showNotification,
    matchAll,
    openWindow,
    skipWaiting,
    claim,
    dispatch,
  }
}

afterEach(() => {
  vi.restoreAllMocks()
})

describe('service worker', () => {
  it('caches /offline.html during install and activates', async () => {
    const sw = createServiceWorkerHarness()

    await sw.dispatch('install')

    expect(sw.caches.open).toHaveBeenCalled()
    const stores = [...sw.cacheStores.values()]
    expect(stores.some((store) => store.has('/offline.html'))).toBe(true)
    expect(sw.skipWaiting).toHaveBeenCalledTimes(1)
  })

  it('removes old rf-offline caches and claims clients on activate', async () => {
    const sw = createServiceWorkerHarness()
    await sw.dispatch('install')
    const current = [...sw.cacheStores.keys()][0]
    sw.cacheStores.set('rf-offline-old', new Map())
    sw.cacheStores.set('unrelated-cache', new Map())

    await sw.dispatch('activate')

    expect(sw.caches.delete).toHaveBeenCalledWith('rf-offline-old')
    expect(sw.caches.delete).not.toHaveBeenCalledWith(current)
    expect(sw.caches.delete).not.toHaveBeenCalledWith('unrelated-cache')
    expect(sw.claim).toHaveBeenCalledTimes(1)
  })

  it('uses network-first offline fallback only for navigation requests', async () => {
    const sw = createServiceWorkerHarness()
    await sw.dispatch('install')
    const online = new Response('online')
    sw.fetchMock.mockResolvedValueOnce(online)

    const navigation = await sw.dispatch('fetch', {
      request: { mode: 'navigate', url: 'https://rf.example/watchdogs' },
    })
    expect(sw.fetchMock).toHaveBeenCalledTimes(1)
    expect(navigation.response).toBe(online)

    const asset = await sw.dispatch('fetch', {
      request: { mode: 'no-cors', url: 'https://rf.example/assets/app.js' },
    })
    expect(asset.response).toBeUndefined()
    expect(sw.fetchMock).toHaveBeenCalledTimes(1)

    sw.fetchMock.mockRejectedValueOnce(new Error('offline'))
    const offline = await sw.dispatch('fetch', {
      request: { mode: 'navigate', url: 'https://rf.example/watchdogs' },
    })
    expect(sw.caches.match).toHaveBeenCalledWith('/offline.html')
    expect(offline.response).toEqual({ cached: '/offline.html' })
  })

  it('never caches map tiles, styles, glyphs or sprites and has no offline map pack cache', async () => {
    const sw = createServiceWorkerHarness()
    await sw.dispatch('install')

    const source = readPublic('sw.js')
    expect(source).not.toMatch(/rf-map-pack|map-pack|tiles\.openfreemap\.org/i)

    for (const request of [
      {
        mode: 'cors',
        url: 'https://rf.example/api/v1/map/tiles/stations/7/72/42.mvt',
      },
      {
        mode: 'same-origin',
        url: 'https://rf.example/api/v1/map/tiles/external_sites/8/144/84.mvt?category=HOTSPOT',
      },
      {
        mode: 'cors',
        url: 'https://tiles.openfreemap.org/styles/positron',
      },
      {
        mode: 'cors',
        url: 'https://tiles.openfreemap.org/fonts/Noto%20Sans%20Regular/0-255.pbf',
      },
      {
        mode: 'cors',
        url: 'https://tiles.openfreemap.org/sprites/positron/sprite.json',
      },
    ]) {
      sw.fetchMock.mockClear()
      sw.caches.open.mockClear()
      const result = await sw.dispatch('fetch', { request })
      expect(result.response, request.url).toBeUndefined()
      expect(sw.fetchMock, request.url).not.toHaveBeenCalled()
      expect(sw.caches.open, request.url).not.toHaveBeenCalled()
    }

    // Only the navigation offline fallback exists in Cache Storage.
    const cachedUrls = [...sw.cacheStores.values()].flatMap((store) => [
      ...store.keys(),
    ])
    expect(cachedUrls).toEqual(['/offline.html'])
  })

  it('shows parsed push notifications with safe defaults and icon metadata', async () => {
    const sw = createServiceWorkerHarness()

    await sw.dispatch('push', {
      data: {
        json: async () => ({
          title: 'Nowa stacja',
          body: 'SP5ABC w Warszawie',
          url: '/watchdogs',
          tag: 'station-alert',
        }),
      },
    })

    expect(sw.showNotification).toHaveBeenCalledWith(
      'Nowa stacja',
      expect.objectContaining({
        body: 'SP5ABC w Warszawie',
        icon: '/icons/icon-192.png',
        badge: '/icons/icon-192.png',
        tag: 'station-alert',
        data: { url: '/watchdogs' },
      }),
    )

    sw.showNotification.mockClear()
    await sw.dispatch('push', {
      data: { json: async () => ({ title: '', body: '', url: null }) },
    })

    expect(sw.showNotification).toHaveBeenCalledWith(
      'Nowe powiadomienie RF Platform',
      expect.objectContaining({
        tag: 'rf-alert',
        data: { url: '/' },
      }),
    )

    sw.showNotification.mockClear()
    await sw.dispatch('push', {
      data: {
        json: async () => ({
          title: 'Cross origin',
          body: 'Test',
          url: 'javascript:alert(1)',
        }),
      },
    })
    expect(sw.showNotification).toHaveBeenCalledWith(
      'Cross origin',
      expect.objectContaining({ data: { url: '/' } }),
    )
  })

  it('focuses an existing same-origin window and navigates to a validated URL', async () => {
    const sw = createServiceWorkerHarness()
    const client = {
      url: 'https://rf.example/map',
      focus: vi.fn(async () => undefined),
      navigate: vi.fn(async () => undefined),
      postMessage: vi.fn(),
    }
    sw.matchAll.mockResolvedValueOnce([client])
    const close = vi.fn()

    await sw.dispatch('notificationclick', {
      notification: {
        close,
        data: { url: '/watchdogs?station=1' },
      },
    })

    expect(close).toHaveBeenCalledTimes(1)
    expect(sw.matchAll).toHaveBeenCalledWith({
      type: 'window',
      includeUncontrolled: true,
    })
    expect(client.focus).toHaveBeenCalledTimes(1)
    expect(client.navigate).toHaveBeenCalledWith('/watchdogs?station=1')
    expect(sw.openWindow).not.toHaveBeenCalled()
  })

  it('falls back to postMessage or openWindow and rejects cross-origin URLs', async () => {
    const sw = createServiceWorkerHarness()
    const client = {
      url: 'https://rf.example/map',
      focus: vi.fn(async () => undefined),
      postMessage: vi.fn(),
    }
    sw.matchAll.mockResolvedValueOnce([client])
    await sw.dispatch('notificationclick', {
      notification: {
        close: vi.fn(),
        data: { url: 'https://evil.example/phish' },
      },
    })
    expect(client.postMessage).toHaveBeenCalledWith({
      type: 'rf-push-navigate',
      url: '/',
    })

    sw.matchAll.mockResolvedValueOnce([])
    await sw.dispatch('notificationclick', {
      notification: {
        close: vi.fn(),
        data: { url: 'https://evil.example/phish' },
      },
    })
    expect(sw.openWindow).toHaveBeenCalledWith('/')

    sw.openWindow.mockClear()
    await sw.dispatch('notificationclick', {
      notification: {
        close: vi.fn(),
        data: { url: '/watchdogs' },
      },
    })
    expect(sw.openWindow).toHaveBeenCalledWith('/watchdogs')
  })

  it('notifies clients about pushsubscriptionchange', async () => {
    const sw = createServiceWorkerHarness()
    const client = { postMessage: vi.fn() }
    sw.matchAll.mockResolvedValueOnce([client])

    await sw.dispatch('pushsubscriptionchange')

    expect(sw.matchAll).toHaveBeenCalledWith({
      type: 'window',
      includeUncontrolled: true,
    })
    expect(client.postMessage).toHaveBeenCalledWith({
      type: 'rf-push-subscription-change',
    })
  })
})
