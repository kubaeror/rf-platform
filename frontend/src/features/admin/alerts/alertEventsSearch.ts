import { ALERT_EVENT_STATUSES } from '@/lib/watchdogLabels'

import {
  normalizeAdminSearch,
  readEnumParam,
  readPageParam,
  type AdminSearchParseResult,
} from '../adminUrlState'

export const ALERT_EVENTS_SEARCH_PARAM_KEYS = ['status', 'page'] as const

export interface AlertEventsSearch {
  status: string
  page: number
}

export function emptyAlertEventsSearch(): AlertEventsSearch {
  return { status: '', page: 1 }
}

export function parseAlertEventsSearch(
  search: string,
): AdminSearchParseResult<AlertEventsSearch> {
  const params = new URLSearchParams(normalizeAdminSearch(search))
  const invalid = new Set<string>()
  const value = emptyAlertEventsSearch()

  value.status = readEnumParam(
    params,
    'status',
    ['', ...ALERT_EVENT_STATUSES],
    '',
    invalid,
  )

  if (value.status === '' && params.has('status')) {
    invalid.add('status')
  }

  value.page = readPageParam(params, invalid)

  return {
    value,
    invalidKeys: ALERT_EVENTS_SEARCH_PARAM_KEYS.filter((key) =>
      invalid.has(key),
    ),
  }
}

export function buildAlertEventsSearch(
  value: AlertEventsSearch,
): URLSearchParams {
  const params = new URLSearchParams()

  if (
    value.status &&
    (ALERT_EVENT_STATUSES as readonly string[]).includes(value.status)
  ) {
    params.set('status', value.status)
  }

  if (Number.isSafeInteger(value.page) && value.page >= 2) {
    params.set('page', String(value.page))
  }

  return params
}
