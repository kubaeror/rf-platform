import { useEffect, useRef, useState } from 'react'
import { useQueryClient } from '@tanstack/react-query'
import { toast } from 'sonner'

import { useAuth } from '@/features/auth/useAuth'
import { usePreferences } from '@/features/preferences/usePreferences'
import { watchdogEventLabel } from '@/lib/watchdogLabels'
import type { AlertStreamEvent, UserPreferences } from '@/types/api'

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

const ALERT_SOUND_FREQUENCY_HZ = 880
const ALERT_SOUND_DURATION_SECS = 0.18
const ALERT_SOUND_VOLUME = 0.08

type AudioContextConstructor = new () => AudioContext

interface AudioCapableWindow extends Window {
  webkitAudioContext?: AudioContextConstructor
}

function getAudioContextConstructor(): AudioContextConstructor | null {
  if (typeof window === 'undefined') {
    return null
  }

  const globalConstructor = (
    globalThis as typeof globalThis & {
      AudioContext?: AudioContextConstructor
      webkitAudioContext?: AudioContextConstructor
    }
  ).AudioContext
  const windowConstructor = (window as AudioCapableWindow).webkitAudioContext
  const AudioContextCtor = globalConstructor ?? windowConstructor

  return typeof AudioContextCtor === 'function' ? AudioContextCtor : null
}

function closeAudioContext(contextRef: { current: AudioContext | null }): void {
  try {
    const context = contextRef.current
    contextRef.current = null
    if (context && typeof context.close === 'function') {
      void Promise.resolve(context.close()).catch(() => {})
    }
  } catch {
    // Closing audio is best-effort.
  }
}

/**
 * Create or resume the Web Audio context from inside a user gesture handler
 * (`pointerdown`/`keydown`). Strict autoplay policies only allow audio to
 * start after an interaction, so the context is never created by an SSE
 * alert handler.
 */
function armAudioContext(contextRef: { current: AudioContext | null }): void {
  const AudioContextCtor = getAudioContextConstructor()
  if (AudioContextCtor === null) {
    return
  }

  try {
    let context = contextRef.current
    if (!context) {
      context = new AudioContextCtor()
      contextRef.current = context
    }

    if (context.state === 'suspended') {
      const resumed = context.resume()
      if (resumed && typeof resumed.catch === 'function') {
        void resumed.catch(() => {})
      }
    }
  } catch {
    // Audio is best-effort; missing support and blocked audio stay silent.
  }
}

/**
 * Play a short, quiet Web Audio beep for a new alert only when the context
 * was already armed by a user gesture and is running. Missing support,
 * blocked autoplay, and audio errors are silently ignored so SSE handling and
 * query invalidation are never blocked.
 */
function playAlertSound(
  contextRef: { current: AudioContext | null },
): void {
  try {
    const context = contextRef.current
    if (!context || context.state !== 'running') {
      return
    }

    const oscillator = context.createOscillator()
    const gain = context.createGain()
    oscillator.type = 'sine'
    oscillator.frequency.value = ALERT_SOUND_FREQUENCY_HZ
    const startAt = context.currentTime
    gain.gain.setValueAtTime(ALERT_SOUND_VOLUME, startAt)
    gain.gain.exponentialRampToValueAtTime(
      0.0001,
      startAt + ALERT_SOUND_DURATION_SECS,
    )
    oscillator.connect(gain)
    gain.connect(context.destination)
    oscillator.start(startAt)
    oscillator.stop(startAt + ALERT_SOUND_DURATION_SECS)
  } catch {
    // Audio is best-effort; never break SSE handling or query refresh.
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
  const preferences = usePreferences(user !== null)
  const [connection, setConnection] = useState<{
    userId: string | null
    status: AlertStreamStatus
  }>({ userId: null, status: 'disconnected' })
  const seenIdsRef = useRef<Set<string>>(new Set())
  const onOpenRef = useRef(onOpen)
  const preferencesRef = useRef<UserPreferences | null>(null)
  const audioContextRef = useRef<AudioContext | null>(null)

  useEffect(() => {
    onOpenRef.current = onOpen
  }, [onOpen])

  useEffect(() => {
    preferencesRef.current = preferences.data ?? null
  }, [preferences.data, user?.id])

  const userId = user?.id ?? null

  // Recent alert ids belong to one signed-in session; a new user (or a fresh
  // session after logout) must still see notifications reusing an old id.
  useEffect(() => {
    seenIdsRef.current.clear()
  }, [userId])
  const soundEnabled =
    userId !== null && preferences.data?.sound_enabled === true

  // Arm audio only from a user gesture for the current signed-in session.
  // The first pointerdown/keydown creates/resumes the AudioContext inside the
  // gesture handler; alerts never create it. Changing user or disabling sound
  // removes listeners and closes the old context so a new session re-arms.
  useEffect(() => {
    let disposed = false

    const handleGesture = () => {
      if (disposed) {
        return
      }
      document.removeEventListener('pointerdown', handleGesture)
      document.removeEventListener('keydown', handleGesture)
      armAudioContext(audioContextRef)
    }

    if (userId !== null && soundEnabled && typeof document !== 'undefined') {
      document.addEventListener('pointerdown', handleGesture, {
        passive: true,
      })
      document.addEventListener('keydown', handleGesture)
    }

    return () => {
      disposed = true
      if (typeof document !== 'undefined') {
        document.removeEventListener('pointerdown', handleGesture)
        document.removeEventListener('keydown', handleGesture)
      }
      closeAudioContext(audioContextRef)
    }
  }, [soundEnabled, userId])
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
      setConnection({ userId, status: 'connected' })
    }

    const handleError = () => {
      setConnection((current) =>
        current.userId === userId
          ? { userId, status: 'disconnected' }
          : current,
      )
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

      // Preferences default to toast on, sound off while loading/unavailable.
      const currentPreferences = preferencesRef.current
      if (currentPreferences?.sound_enabled === true) {
        playAlertSound(audioContextRef)
      }

      if (currentPreferences?.toast_enabled !== false) {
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
      setConnection((current) =>
        current.userId === userId
          ? { userId, status: 'disconnected' }
          : current,
      )
    }
  }, [queryClient, shouldConnect, userId])

  const connected =
    shouldConnect &&
    userId !== null &&
    connection.userId === userId &&
    connection.status === 'connected'

  return connected ? 'connected' : 'disconnected'
}
