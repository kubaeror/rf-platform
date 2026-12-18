import { getCsrfToken } from './csrf'
import { getOfflineCacheEpoch } from './offlineCacheEpoch'
import { cachePolicyForApiPath } from './offlineCachePolicy'

export const UNAUTHORIZED_EVENT = 'rf:unauthorized'

const UNSAFE_METHODS = new Set(['POST', 'PATCH', 'PUT', 'DELETE'])

export type QueryParams = Record<
  string,
  string | number | boolean | null | undefined
>

export interface ApiFetchOptions {
  method?: string
  query?: object
  body?: unknown
  signal?: AbortSignal
  /** Set `false` to bypass the allowlisted offline cache for a GET. */
  cache?: boolean
}

const REQUEST_TIMEOUT_MS = 9_000
const GATEWAY_FALLBACK_STATUSES = new Set([502, 503, 504])

let offlineApiCacheLoader: Promise<typeof import('./offlineApiCache')> | null =
  null

function loadOfflineApiCache(): Promise<typeof import('./offlineApiCache')> {
  if (!offlineApiCacheLoader) {
    offlineApiCacheLoader = import('./offlineApiCache').catch((error) => {
      offlineApiCacheLoader = null
      throw error
    })
  }
  return offlineApiCacheLoader
}

function abortReason(signal: AbortSignal): unknown {
  return signal.reason ?? new DOMException('Aborted', 'AbortError')
}

async function readOfflineFallback(
  path: string,
  query: object | undefined,
  signal: AbortSignal | undefined,
): Promise<{
  key: string
  cachedAt: number
  data: unknown
} | null> {
  try {
    const cacheMod = await loadOfflineApiCache()
    const hit = await cacheMod.readOfflineApiCacheForRequest(path, query)
    if (signal?.aborted) {
      throw abortReason(signal)
    }
    return hit
  } catch {
    if (signal?.aborted) {
      throw abortReason(signal)
    }
    return null
  }
}

function dispatchCacheHit(
  key: string,
  path: string,
  cachedAt: number,
): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(
      new CustomEvent('rf:cache-hit', {
        detail: { key, path, cachedAt },
      }),
    )
  }
}

function dispatchNetworkOk(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event('rf:network-ok'))
  }
}

/**
 * A failed API request, carrying the HTTP status and the API error code from
 * the `{"error":{"code":"...","message":"..."}}` envelope.
 */
export class ApiError extends Error {
  readonly status: number
  readonly code: string

  constructor(status: number, code: string, message?: string) {
    super(message ?? code)
    this.name = 'ApiError'
    this.status = status
    this.code = code
  }
}

function buildUrl(path: string, query?: object): string {
  if (!query) {
    return path
  }

  const params = new URLSearchParams()

  for (const [key, value] of Object.entries(query)) {
    if (value === undefined || value === null) {
      continue
    }
    params.set(key, String(value))
  }

  const search = params.toString()

  return search ? `${path}?${search}` : path
}

function notifyUnauthorized(): void {
  if (typeof window !== 'undefined') {
    window.dispatchEvent(new Event(UNAUTHORIZED_EVENT))
  }
}

async function errorFromResponse(response: Response): Promise<ApiError> {
  let code = 'http_error'
  let message = response.statusText || `HTTP ${response.status}`

  try {
    const payload = (await response.json()) as {
      error?: { code?: unknown; message?: unknown }
    }

    if (payload?.error) {
      if (typeof payload.error.code === 'string') {
        code = payload.error.code
      }
      if (typeof payload.error.message === 'string') {
        message = payload.error.message
      }
    }
  } catch {
    // A non-JSON error body keeps the generic status-based message.
  }

  return new ApiError(response.status, code, message)
}

function filenameFromDisposition(disposition: string | null): string {
  if (!disposition) {
    return 'download'
  }

  const encoded = /filename\*=UTF-8''([^;]+)/i.exec(disposition)
  if (encoded?.[1]) {
    const value = encoded[1].trim()
    try {
      return decodeURIComponent(value)
    } catch {
      return value
    }
  }

  const quoted = /filename="([^"]+)"/i.exec(disposition)
  if (quoted?.[1]) {
    return quoted[1]
  }

  const bare = /filename=([^;]+)/i.exec(disposition)
  if (bare?.[1]) {
    return bare[1].trim()
  }

  return 'download'
}

/**
 * Fetch JSON from the API with the session cookie, CSRF header, and the shared
 * error envelope. A 401 dispatches `rf:unauthorized` so the auth layer can
 * clear the session.
 */
export async function apiFetch<T>(
  path: string,
  options: ApiFetchOptions = {},
): Promise<T> {
  const method = (options.method ?? 'GET').toUpperCase()
  const headers = new Headers({ Accept: 'application/json' })

  if (UNSAFE_METHODS.has(method)) {
    const csrfToken = getCsrfToken()
    if (csrfToken) {
      headers.set('X-CSRF-Token', csrfToken)
    }
  }

  let body: string | undefined
  if (options.body !== undefined) {
    headers.set('Content-Type', 'application/json')
    body = JSON.stringify(options.body)
  }

  const cachePolicy =
    method === 'GET' && options.cache !== false
      ? cachePolicyForApiPath(path)
      : null
  const cacheEpoch = cachePolicy ? getOfflineCacheEpoch() : undefined

  const url = buildUrl(path, options.query)
  if (
    cachePolicy &&
    typeof navigator !== 'undefined' &&
    navigator.onLine === false
  ) {
    if (options.signal?.aborted) {
      throw abortReason(options.signal)
    }
    const cached = await readOfflineFallback(path, options.query, options.signal)
    if (cached) {
      dispatchCacheHit(cached.key, path, cached.cachedAt)
      return cached.data as T
    }
  }
  const controller = new AbortController()
  let timedOut = false
  let timeoutId: ReturnType<typeof setTimeout> | undefined
  if (cachePolicy) {
    timeoutId = setTimeout(() => {
      timedOut = true
      controller.abort()
    }, REQUEST_TIMEOUT_MS)
  }
  const callerSignal = options.signal
  const onCallerAbort = () => {
    if (callerSignal) {
      controller.abort(abortReason(callerSignal))
    }
  }
  if (callerSignal) {
    if (callerSignal.aborted) {
      onCallerAbort()
    } else {
      callerSignal.addEventListener('abort', onCallerAbort, { once: true })
    }
  }

  let response: Response
  try {
    response = await fetch(url, {
      method,
      headers,
      body,
      credentials: 'same-origin',
      signal: controller.signal,
    })
  } catch (error) {
    if (timeoutId !== undefined) {
      clearTimeout(timeoutId)
    }
    callerSignal?.removeEventListener('abort', onCallerAbort)

    if (callerSignal?.aborted) {
      throw abortReason(callerSignal)
    }
    if ((timedOut || error instanceof TypeError) && cachePolicy) {
      const cached = await readOfflineFallback(
        path,
        options.query,
        callerSignal,
      )
      if (cached) {
        dispatchCacheHit(cached.key, path, cached.cachedAt)
        return cached.data as T
      }
    }
    throw error
  }
  if (timeoutId !== undefined) {
    clearTimeout(timeoutId)
  }
  callerSignal?.removeEventListener('abort', onCallerAbort)

  if (response.ok) {
    dispatchNetworkOk()
  }

  if (response.status === 401) {
    notifyUnauthorized()
  }

  if (GATEWAY_FALLBACK_STATUSES.has(response.status)) {
    if (cachePolicy) {
      const cached = await readOfflineFallback(
        path,
        options.query,
        callerSignal,
      )
      if (cached) {
        dispatchCacheHit(cached.key, path, cached.cachedAt)
        return cached.data as T
      }
    }
    throw await errorFromResponse(response)
  }

  if (!response.ok) {
    throw await errorFromResponse(response)
  }

  if (response.status === 204 || response.status === 205) {
    return undefined as T
  }

  const contentType = response.headers.get('content-type') ?? ''
  if (!contentType.includes('application/json')) {
    return undefined as T
  }

  const data = (await response.json()) as T
  if (cachePolicy && response.status === 200) {
    void loadOfflineApiCache()
      .then((cacheMod) =>
        cacheMod.storeOfflineApiCacheForRequest(
          path,
          options.query,
          url,
          data,
          cacheEpoch,
        ),
      )
      .catch(() => {})
  }
  return data
}

/**
 * Upload a `FormData` body with the session cookie and CSRF header. The
 * browser sets the multipart boundary; never set `Content-Type` here.
 */
export async function apiUpload<T>(path: string, body: FormData): Promise<T> {
  const headers = new Headers({ Accept: 'application/json' })
  const csrfToken = getCsrfToken()
  if (csrfToken) {
    headers.set('X-CSRF-Token', csrfToken)
  }

  const response = await fetch(path, {
    method: 'POST',
    headers,
    body,
    credentials: 'same-origin',
  })

  if (response.status === 401) {
    notifyUnauthorized()
  }

  if (!response.ok) {
    throw await errorFromResponse(response)
  }

  return (await response.json()) as T
}

export interface ApiDownloadOptions {
  /** Override the default download Accept header (for example a format media type). */
  accept?: string
}

/**
 * Download a file from the API and read its filename from
 * `Content-Disposition`.
 */
export async function apiDownload(
  path: string,
  query?: object,
  options: ApiDownloadOptions = {},
): Promise<{ blob: Blob; filename: string }> {
  const response = await fetch(buildUrl(path, query), {
    method: 'GET',
    headers: {
      Accept: options.accept ?? 'text/csv, application/octet-stream',
    },
    credentials: 'same-origin',
  })

  if (response.status === 401) {
    notifyUnauthorized()
  }

  if (!response.ok) {
    throw await errorFromResponse(response)
  }

  return {
    blob: await response.blob(),
    filename: filenameFromDisposition(
      response.headers.get('content-disposition'),
    ),
  }
}
