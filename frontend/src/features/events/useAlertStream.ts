import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { useAuth } from '@/features/auth/useAuth'
import { watchdogEventLabel } from '@/lib/watchdogLabels'
import type { AlertStreamEvent } from '@/types/api'

import { alertDeepLink } from './alertDeepLink'

export const ALERT_STREAM_URL = '/api/v1/events/stream'
const MAX_SEEN_ALERT_IDS = 50

/**
 * Query prefixes refreshed whenever an alert arrives (or the stream lagged and
 * events may have been missed). `['notifications']` also covers the unread
 * notification count query.
 */
export const ALERT_STREAM_QUERY_KEYS = [
  ['watchdogs'],
  ['watchdog-events'],
  ['admin-alert-events'],
  ['notifications'],
  ['notifications', 'unread'],
] as const

export type AlertStreamStatus = 'connected' | 'disconnected'

export interface UseAlertStreamOptions {
  /**
   * Explicit switch over the default auth/support/fixture-mode guard. Passing
   * `false` keeps the stream closed; `true` still requires a signed-in user,
   * EventSource support, and a non-fixture build.
   */
  enabled?: boolean
  /** Navigate to the resolved alert deep link from the toast action. */
  onOpen?: (href: string) => void
}

function isAlertStreamEvent(value: unknown): value is AlertStreamEvent {
  if (typeof value !== 'object' || value === null || Array.isArray(value)) {
    return false
  }

  const record = value as Record<string, unknown>
  const stringFields = [
    'id',
    'watchdog_id',
    'event_type',
    'entity_type',
    'entity_id',
    'status',
    'title',
    'created_at',
  ] as const

  for (const field of stringFields) {
    if (typeof record[field] !== 'string') {
      return false
    }
  }

  return (record.id as string).trim().length > 0
}

/** Parse and shape-check one `event: alert` data frame; malformed data is ignored. */
export function parseAlertStreamEvent(raw: unknown): AlertStreamEvent | null {
  if (typeof raw !== 'string') {
    return null
  }

  let parsed: unknown
  try {
    parsed = JSON.parse(raw)
  } catch {
    return null
  }

  return isAlertStreamEvent(parsed) ? parsed : null
}

function invalidateAlertQueries(
  queryClient: ReturnType<typeof useQueryClient>,
): void {
  for (const queryKey of ALERT_STREAM_QUERY_KEYS) {
    void queryClient.invalidateQueries({ queryKey })
  }
}

/**
 * Consume the authenticated same-origin SSE alert stream.
 *
 * EventSource sends same-origin session cookies automatically and reconnects
 * on its own after errors, so the hook never runs a manual reconnect loop. It
 * closes the stream when unmounted, logged out, user changes, disabled, or in
 * fixture mode.
 */
export function useAlertStream({
  enabled,
  onOpen,
}: UseAlertStreamOptions = {}): AlertStreamStatus {
  const { user } = useAuth()
  const queryClient = useQueryClient()
  const [status, setStatus] = useState<AlertStreamStatus>('disconnected')
  const seenIdsRef = useRef<Set<string>>(new Set())
  const onOpenRef = useRef(onOpen)

  useEffect(() => {
    onOpenRef.current = onOpen
  }, [onOpen])

  const userId = user?.id ?? null
  const supportsEventSource = typeof EventSource !== 'undefined'
  const fixtureMode = Boolean(import.meta.env.VITE_FIXTURE_MODE)
  const defaultEnabled =
    userId !== null && supportsEventSource && !fixtureMode
  const shouldConnect = defaultEnabled && (enabled ?? true)

  useEffect(() => {
    if (!shouldConnect || userId === null) {
      return
    }

    const source = new EventSource(ALERT_STREAM_URL)

    const handleOpen = () => {
      setStatus('connected')
    }

    const handleError = () => {
      setStatus('disconnected')
    }

    const handleAlert = (event: Event) => {
      const data = (event as MessageEvent).data
      const alert = parseAlertStreamEvent(data)

      if (!alert) {
        return
      }

      const seenIds = seenIdsRef.current
      if (seenIds.has(alert.id)) {
        return
      }

      seenIds.add(alert.id)
      if (seenIds.size > MAX_SEEN_ALERT_IDS) {
        const oldestId = seenIds.values().next().value
        if (typeof oldestId === 'string') {
          seenIds.delete(oldestId)
        }
      }

      invalidateAlertQueries(queryClient)

      const title = alert.title.trim() || 'Nowy alert'
      toast.info(title, {
        description: watchdogEventLabel(alert.event_type),
        action: {
          label: 'Pokaż',
          onClick: () => {
            onOpenRef.current?.(alertDeepLink(alert))
          },
        },
      })
    }

    const handleLagged = () => {
      invalidateAlertQueries(queryClient)
    }

    source.addEventListener('open', handleOpen)
    source.addEventListener('error', handleError)
    source.addEventListener('alert', handleAlert)
    source.addEventListener('lagged', handleLagged)

    return () => {
      source.removeEventListener('open', handleOpen)
      source.removeEventListener('error', handleError)
      source.removeEventListener('alert', handleAlert)
      source.removeEventListener('lagged', handleLagged)
      source.close()
      setStatus('disconnected')
    }
  }, [queryClient, shouldConnect, userId])

  return shouldConnect && status === 'connected' ? 'connected' : 'disconnected'
}
