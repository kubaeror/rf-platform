import { describe, expect, it } from 'vitest'

import {
  DEFAULT_NOTIFICATION_FILTER,
  buildNotificationsSearch,
  emptyNotificationsSearch,
  isNotificationFilter,
  parseNotificationsSearch,
} from './notificationsSearch'

describe('notificationsSearch', () => {
  it('defaults to unread page 1 and accepts all filters', () => {
    expect(DEFAULT_NOTIFICATION_FILTER).toBe('unread')
    expect(emptyNotificationsSearch()).toEqual({ status: 'unread', page: 1 })
    expect(parseNotificationsSearch('')).toEqual({
      value: { status: 'unread', page: 1 },
      invalidKeys: [],
    })
    expect(parseNotificationsSearch('?')).toEqual({
      value: { status: 'unread', page: 1 },
      invalidKeys: [],
    })

    for (const status of ['unread', 'all', 'dismissed'] as const) {
      expect(parseNotificationsSearch(`?status=${status}`)).toEqual({
        value: { status, page: 1 },
        invalidKeys: [],
      })
      expect(isNotificationFilter(status)).toBe(true)
    }
    expect(parseNotificationsSearch('?status=all&page=3')).toEqual({
      value: { status: 'all', page: 3 },
      invalidKeys: [],
    })
  })

  it('replaces invalid status and page values with defaults and reports them', () => {
    for (const invalid of ['', 'read', 'UNREAD', 'unknown', 'all,unread']) {
      const parsed = parseNotificationsSearch(
        `?status=${encodeURIComponent(invalid)}&page=0`,
      )
      expect(parsed.value).toEqual({ status: 'unread', page: 1 })
      expect(parsed.invalidKeys).toEqual(['status', 'page'])
    }

    for (const invalid of ['0', '-1', '1.5', 'abc', '99999999999999999999']) {
      const parsed = parseNotificationsSearch(
        `?status=dismissed&page=${encodeURIComponent(invalid)}`,
      )
      expect(parsed.value, invalid).toEqual({
        status: 'dismissed',
        page: 1,
      })
      expect(parsed.invalidKeys, invalid).toEqual(['page'])
    }
  })

  it('accepts leading-zero page digits like the shared page parser and canonicalizes them away', () => {
    const parsed = parseNotificationsSearch('?page=01')
    expect(parsed.value).toEqual({ status: 'unread', page: 1 })
    expect(parsed.invalidKeys).toEqual([])
    expect(buildNotificationsSearch(parsed.value).toString()).toBe('')
  })

  it('builds canonical search params and omits defaults', () => {
    expect(buildNotificationsSearch({ status: 'unread', page: 1 }).toString()).toBe(
      '',
    )
    expect(buildNotificationsSearch({ status: 'all', page: 1 }).toString()).toBe(
      'status=all',
    )
    expect(
      buildNotificationsSearch({ status: 'dismissed', page: 2 }).toString(),
    ).toBe('status=dismissed&page=2')
    expect(buildNotificationsSearch({ status: 'unread', page: 2 }).toString()).toBe(
      'page=2',
    )

    // Unknown camera/query params are not part of canonical state.
    const parsed = parseNotificationsSearch('?status=all&page=2&utm=1')
    expect(buildNotificationsSearch(parsed.value).toString()).toBe(
      'status=all&page=2',
    )
  })

  it('rejects non-filter values in the type guard', () => {
    for (const invalid of [null, undefined, '', 'ALL', 'Unread', 'next']) {
      expect(isNotificationFilter(invalid)).toBe(false)
    }
  })
})
