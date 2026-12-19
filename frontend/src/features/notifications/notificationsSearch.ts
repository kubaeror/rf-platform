import type { NotificationFilter } from '@/types/api'

export const NOTIFICATION_FILTERS = [
  'unread',
  'all',
  'dismissed',
] as const satisfies readonly NotificationFilter[]

export const DEFAULT_NOTIFICATION_FILTER: NotificationFilter = 'unread'

export const NOTIFICATIONS_SEARCH_PARAM_KEYS = ['status', 'page'] as const

export interface NotificationsSearch {
  status: NotificationFilter
  page: number
}

export interface ParsedNotificationsSearch {
  value: NotificationsSearch
  invalidKeys: string[]
}

function normalizeSearch(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

export function isNotificationFilter(
  value: string | null | undefined,
): value is NotificationFilter {
  return (
    typeof value === 'string' &&
    (NOTIFICATION_FILTERS as readonly string[]).includes(value)
  )
}

export function emptyNotificationsSearch(): NotificationsSearch {
  return { status: DEFAULT_NOTIFICATION_FILTER, page: 1 }
}

/**
 * Parse `/notifications` query state. Missing/blank `status` defaults to
 * `unread`; an invalid status or non-positive/malformed page falls back to
 * the default and is reported in `invalidKeys` so the page can rewrite the URL
 * once with replace. Default values are canonicalized away.
 */
export function parseNotificationsSearch(
  search: string,
): ParsedNotificationsSearch {
  const params = new URLSearchParams(normalizeSearch(search))
  const invalid = new Set<string>()
  const value = emptyNotificationsSearch()

  if (params.has('status')) {
    const raw = params.get('status') ?? ''
    if (isNotificationFilter(raw)) {
      value.status = raw
    } else {
      invalid.add('status')
    }
  }

  if (params.has('page')) {
    const raw = (params.get('page') ?? '').trim()
    if (/^\d+$/.test(raw)) {
      const parsed = Number(raw)
      if (Number.isSafeInteger(parsed) && parsed >= 1) {
        value.page = parsed
      } else {
        invalid.add('page')
      }
    } else {
      invalid.add('page')
    }
  }

  return {
    value,
    invalidKeys: NOTIFICATIONS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

/** Canonical query string: default status/page are omitted. */
export function buildNotificationsSearch(
  value: NotificationsSearch,
): URLSearchParams {
  const params = new URLSearchParams()

  if (
    value.status !== DEFAULT_NOTIFICATION_FILTER &&
    isNotificationFilter(value.status)
  ) {
    params.set('status', value.status)
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}
