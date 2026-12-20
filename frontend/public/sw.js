/* RF Platform service worker: offline navigation fallback + WebPush UI. */

const CACHE_VERSION = 'v1'
const CACHE_NAME = `rf-offline-${CACHE_VERSION}`
const OFFLINE_URL = '/offline.html'
const ICON_URL = '/icons/icon-192.png'
const DEFAULT_NOTIFICATION_TITLE = 'Nowe powiadomienie RF Platform'
const DEFAULT_NOTIFICATION_TAG = 'rf-alert'

self.addEventListener('install', (event) => {
  event.waitUntil(
    (async () => {
      const cache = await caches.open(CACHE_NAME)
      await cache.addAll([OFFLINE_URL])
      await self.skipWaiting()
    })(),
  )
})

self.addEventListener('activate', (event) => {
  event.waitUntil(
    (async () => {
      const keys = await caches.keys()
      await Promise.all(
        keys
          .filter(
            (key) => key.startsWith('rf-offline-') && key !== CACHE_NAME,
          )
          .map((key) => caches.delete(key)),
      )
      await self.clients.claim()
    })(),
  )
})

// Only full page navigation gets the offline fallback; API responses, assets,
// tiles and fonts are never cached by the service worker.
self.addEventListener('fetch', (event) => {
  if (event.request.mode !== 'navigate') {
    return
  }

  event.respondWith(
    (async () => {
      try {
        return await fetch(event.request)
      } catch {
        const cached = await caches.match(OFFLINE_URL)
        return cached || Response.error()
      }
    })(),
  )
})

function resolveSameOriginUrl(raw) {
  if (typeof raw !== 'string') {
    return '/'
  }

  const trimmed = raw.trim()
  if (!trimmed) {
    return '/'
  }

  if (/^(?:javascript|data|vbscript):/i.test(trimmed)) {
    return '/'
  }

  try {
    const resolved = new URL(trimmed, self.location.origin)
    if (resolved.origin !== self.location.origin) {
      return '/'
    }
    return `${resolved.pathname}${resolved.search}${resolved.hash}`
  } catch {
    return '/'
  }
}

async function readPushPayload(event) {
  try {
    if (!event.data) {
      return {}
    }
    if (typeof event.data.json === 'function') {
      return await event.data.json()
    }
    if (typeof event.data.text === 'function') {
      return JSON.parse(await event.data.text())
    }
  } catch {
    return {}
  }
  return {}
}

self.addEventListener('push', (event) => {
  event.waitUntil(
    (async () => {
      const payload = await readPushPayload(event)
      const rawTitle =
        payload && typeof payload.title === 'string'
          ? payload.title.trim()
          : ''
      const title = rawTitle || DEFAULT_NOTIFICATION_TITLE
      const body =
        payload && typeof payload.body === 'string' ? payload.body : ''
      const rawTag =
        payload && typeof payload.tag === 'string' ? payload.tag.trim() : ''
      const tag = rawTag || DEFAULT_NOTIFICATION_TAG
      const url = resolveSameOriginUrl(payload && payload.url)

      await self.registration.showNotification(title, {
        body,
        icon: ICON_URL,
        badge: ICON_URL,
        data: { url },
        tag,
      })
    })(),
  )
})

self.addEventListener('notificationclick', (event) => {
  event.notification.close()

  event.waitUntil(
    (async () => {
      const url = resolveSameOriginUrl(
        event.notification.data && event.notification.data.url,
      )
      const windowClients = await self.clients.matchAll({
        type: 'window',
        includeUncontrolled: true,
      })
      const client = windowClients.find((candidate) => {
        try {
          return new URL(candidate.url).origin === self.location.origin
        } catch {
          return false
        }
      })

      if (client) {
        try {
          if (typeof client.focus === 'function') {
            await client.focus()
          }
        } catch {
          // Focus can fail if the window just closed; keep trying to navigate.
        }

        if (typeof client.navigate === 'function') {
          try {
            await client.navigate(url)
            return
          } catch {
            // Fall back to a message when navigation is not supported.
          }
        }

        if (typeof client.postMessage === 'function') {
          client.postMessage({ type: 'rf-push-navigate', url })
        }
        return
      }

      await self.clients.openWindow(url)
    })(),
  )
})

self.addEventListener('pushsubscriptionchange', (event) => {
  event.waitUntil(
    (async () => {
      try {
        const windowClients = await self.clients.matchAll({
          type: 'window',
          includeUncontrolled: true,
        })
        await Promise.all(
          windowClients.map((client) =>
            Promise.resolve(
              client.postMessage({ type: 'rf-push-subscription-change' }),
            ).catch(() => undefined),
          ),
        )
      } catch {
        // Best effort: the next visit can re-register the subscription.
      }
    })(),
  )
})
