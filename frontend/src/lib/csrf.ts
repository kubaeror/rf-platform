export const CSRF_COOKIE = 'rf_csrf'

/**
 * Read the CSRF token from the `rf_csrf` cookie.
 *
 * The API sets this cookie on login; unsafe requests must echo it in the
 * `X-CSRF-Token` header. Returns `null` outside a browser or when the cookie
 * is absent.
 */
export function getCsrfToken(): string | null {
  if (typeof document === 'undefined') {
    return null
  }

  for (const part of document.cookie.split(';')) {
    const separator = part.indexOf('=')
    if (separator === -1) {
      continue
    }

    const name = part.slice(0, separator).trim()
    if (name !== CSRF_COOKIE) {
      continue
    }

    const raw = part.slice(separator + 1)
    if (!raw) {
      return null
    }

    try {
      return decodeURIComponent(raw)
    } catch {
      return raw
    }
  }

  return null
}
