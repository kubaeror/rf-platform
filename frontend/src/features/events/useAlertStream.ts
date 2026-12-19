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

/**
 * Shared singleton audio controller. Every alert-stream consumer and the
 * preference checkboxes talk to this single AudioContext, so the enabling
 * click itself can arm audio even before the PATCH response flips
 * `sound_enabled` and the stream hook sees the new preference.
 */
let alertAudioContext: AudioContext | null = null
let alertAudioListenersAttached = false
let alertAudioGeneration = 0

function closeSharedAudioContext(): void {
  const context = alertAudioContext
  alertAudioContext = null
  if (!context || typeof context.close !== 'function') {
    return
  }

  try {
    void Promise.resolve(context.close()).catch(() => {})
  } catch {
    // Closing audio is best-effort.
  }
}

function handleAlertAudioGesture(): void {
  armAlertAudio()
}

function detachAlertAudioListeners(): void {
  if (!alertAudioListenersAttached) {
    return
  }
  alertAudioListenersAttached = false
  if (typeof document === 'undefined') {
    return
  }
  document.removeEventListener('pointerdown', handleAlertAudioGesture)
  document.removeEventListener('keydown', handleAlertAudioGesture)
}

function attachAlertAudioListeners(): void {
  if (alertAudioListenersAttached || typeof document === 'undefined') {
    return
  }
  alertAudioListenersAttached = true
  document.addEventListener('pointerdown', handleAlertAudioGesture, {
    passive: true,
  })
  document.addEventListener('keydown', handleAlertAudioGesture)
}

function tryArmSharedAudioContext(): AudioContext | null {
  const AudioContextCtor = getAudioContextConstructor()
  if (AudioContextCtor === null) {
    // Stay armed in case support becomes available; cleanup removes listeners.
    attachAlertAudioListeners()
    return null
  }

  const generation = alertAudioGeneration
  try {
    let context = alertAudioContext
    if (!context || context.state === 'closed') {
      context = new AudioContextCtor()
      alertAudioContext = context
    }

    if (context.state === 'suspended' && typeof context.resume === 'function') {
      let resumed: Promise<void> | undefined
      try {
        resumed = context.resume()
      } catch {
        resumed = undefined
      }

      if (resumed && typeof resumed.then === 'function') {
        void resumed.then(
          () => {
            if (
              generation !== alertAudioGeneration ||
              alertAudioContext !== context
            ) {
              return
            }
            if (context.state === 'running') {
              detachAlertAudioListeners()
            } else {
              attachAlertAudioListeners()
            }
          },
          () => {
            if (
              generation !== alertAudioGeneration ||
              alertAudioContext !== context
            ) {
              return
            }
            // Resume failed: keep listening so the next user gesture retries.
            attachAlertAudioListeners()
          },
        )
      }
    }

    if (context.state === 'running') {
      detachAlertAudioListeners()
    } else {
      attachAlertAudioListeners()
    }
    return context
  } catch {
    // Construction/resume failed: stay armed for the next gesture.
    attachAlertAudioListeners()
    return null
  }
}

/**
 * Create or resume the shared Web Audio context from inside a user gesture
 * (`pointerdown`/`keydown`, or synchronously from a preference toggle before
 * it mutates the preference). Strict autoplay policies only allow audio to
 * start after an interaction, so SSE alert handlers never create it. Listeners
 * are only dropped once the context is actually running; a failed or still
 * suspended arm stays armed for the next gesture.
 */
export function armAlertAudio(): void {
  try {
    const context = tryArmSharedAudioContext()
    if (context === null) {
      return
    }
    if (context.state === 'running') {
      detachAlertAudioListeners()
    } else {
      attachAlertAudioListeners()
    }
  } catch {
    attachAlertAudioListeners()
  }
}

function activateAlertAudio(): void {
  if (alertAudioContext?.state === 'closed') {
    alertAudioContext = null
  }
  if (alertAudioContext?.state === 'running') {
    detachAlertAudioListeners()
  } else {
    attachAlertAudioListeners()
  }
}

function deactivateAlertAudio(): void {
  alertAudioGeneration += 1
  detachAlertAudioListeners()
  closeSharedAudioContext()
}

/** Reset the module-level audio singleton between tests. */
export function resetAlertAudioForTests(): void {
  deactivateAlertAudio()
}

/**
 * Play a short, quiet Web Audio beep for a new alert only when the shared
 * context was already armed by a user gesture and is running. Missing support,
 * blocked autoplay, and audio errors are silently ignored so SSE handling and
 * query invalidation are never blocked.
 */
function playAlertSound(): void {
  try {
    let context = alertAudioContext
    if (context?.state === 'closed') {
      alertAudioContext = null
      context = null
    }
    if (!context) {
      // Without a context the hook should already be listening; keeping the
      // listeners attached lets the next gesture create it when supported.
      if (getAudioContextConstructor() !== null) {
        attachAlertAudioListeners()
      }
      return
    }
    if (context.state !== 'running') {
      // E.g. the browser suspended the context again: re-arm on the next gesture.
      attachAlertAudioListeners()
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
  // The shared controller keeps listeners armed until the context is running;
  // alerts never create it. Changing user, logging out, disabling sound, or
  // unmounting removes listeners and closes the old context.
  useEffect(() => {
    if (userId === null || !soundEnabled) {
      deactivateAlertAudio()
      return
    }

    activateAlertAudio()

    return () => {
      deactivateAlertAudio()
    }
  }, [soundEnabled, userId])

  // Ensure a context armed from an enabling click (before sound_enabled has
  // flipped) is still cleaned up if this consumer unmounts in the meantime.
  useEffect(
    () => () => {
      deactivateAlertAudio()
    },
    [],
  )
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
        playAlertSound()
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
