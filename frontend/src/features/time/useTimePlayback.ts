import { useCallback, useEffect, useLayoutEffect, useRef, useState } from 'react'

import { addDaysAsOf, dateToAsOf, normalizeAsOf, today } from './date'

/** Supported playback step sizes in days. */
export type TimeStep = 1 | 7 | 30

export const TIME_STEPS: readonly TimeStep[] = [1, 7, 30]
export const DEFAULT_TIME_STEP: TimeStep = 7
export const PLAYBACK_INTERVAL_MS = 800

export interface UseTimePlaybackOptions {
  /** Current historical date, or `null` for the live ("Teraz") view. */
  asOf: string | null
  /** Called with each advanced date, and with `null` on reaching today. */
  onChange: (asOf: string | null) => void
  /** Days advanced per tick. */
  stepDays: TimeStep
  /**
   * Optional caller gate. When `false`, playback cannot run. The control does
   * not tie this to `prefers-reduced-motion`: playback only starts on an
   * explicit user action and advances in discrete date jumps.
   */
  isPlaying?: boolean
}

export interface TimePlaybackController {
  /** True only while the interval is actively ticking. */
  isPlaying: boolean
  /** Playback only makes sense for a historical date before today. */
  canPlay: boolean
  play: () => void
  pause: () => void
  toggle: () => void
}

/**
 * Drives time-travel playback on a fixed 800ms interval.
 *
 * The interval is owned here and always cleared on pause/unmount. Each tick
 * advances from the last emitted date (not only from the `asOf` prop, so the
 * timer keeps moving even when a parent does not echo updates synchronously),
 * clamps at today, and on reaching today stops playback and emits `null`
 * ("Teraz"). Any external `asOf` change — deep link, back/forward, or the
 * user's own Teraz/manual controls — pauses playback; echoes of our own
 * emitted dates are recognized so they do not interrupt the timer.
 */
export function useTimePlayback({
  asOf,
  onChange,
  stepDays,
  isPlaying: enabled = true,
}: UseTimePlaybackOptions): TimePlaybackController {
  const [playing, setPlaying] = useState(false)
  const [previousAsOf, setPreviousAsOf] = useState(asOf)
  const [emittedAsOf, setEmittedAsOf] = useState<string | null | undefined>(
    undefined,
  )
  const currentRef = useRef<string | null>(asOf)
  const onChangeRef = useRef(onChange)
  const stepRef = useRef(stepDays)

  if (previousAsOf !== asOf) {
    setPreviousAsOf(asOf)

    if (emittedAsOf !== undefined && emittedAsOf === asOf) {
      // Echo of a date this hook emitted on its last tick.
      setEmittedAsOf(undefined)
    } else {
      // An external URL/state change (deep link, back/forward, Teraz) owns
      // the new date; never let an in-flight timer overwrite it.
      setEmittedAsOf(undefined)
      setPlaying(false)
    }
  }

  const todayKey = dateToAsOf(today())
  const canonicalAsOf = asOf === null ? null : normalizeAsOf(asOf)
  const canPlay = canonicalAsOf !== null && canonicalAsOf < todayKey

  if (playing && (!enabled || !canPlay)) {
    setPlaying(false)
    setEmittedAsOf(undefined)
  }

  const active = playing && enabled && canPlay

  useEffect(() => {
    onChangeRef.current = onChange
    stepRef.current = stepDays
  })

  // Keep the interval's cursor on the prop value when the URL/state changes,
  // without overwriting an emitted tick when the prop has not echoed yet.
  useLayoutEffect(() => {
    currentRef.current = asOf
  }, [asOf])

  useLayoutEffect(() => {
    if (!active) {
      return
    }

    const interval = setInterval(() => {
      const nowKey = dateToAsOf(today())
      const rawCurrent = currentRef.current
      const current =
        rawCurrent === null ? nowKey : (normalizeAsOf(rawCurrent) ?? nowKey)

      if (current >= nowKey) {
        setPlaying(false)
        setEmittedAsOf(null)
        if (rawCurrent !== null) {
          currentRef.current = null
          onChangeRef.current(null)
        }
        return
      }

      const next = addDaysAsOf(current, stepRef.current)

      if (next >= nowKey) {
        setPlaying(false)
        setEmittedAsOf(null)
        currentRef.current = null
        onChangeRef.current(null)
        return
      }

      currentRef.current = next
      setEmittedAsOf(next)
      onChangeRef.current(next)
    }, PLAYBACK_INTERVAL_MS)

    return () => {
      clearInterval(interval)
    }
  }, [active])

  const pause = useCallback(() => {
    setPlaying(false)
    setEmittedAsOf(undefined)
  }, [])

  const play = useCallback(() => {
    const canonical = asOf === null ? null : normalizeAsOf(asOf)
    const nowKey = dateToAsOf(today())

    if (!enabled || canonical === null || canonical >= nowKey) {
      return
    }

    currentRef.current = canonical
    setEmittedAsOf(undefined)
    setPlaying(true)
  }, [asOf, enabled])

  const toggle = useCallback(() => {
    if (active) {
      pause()
      return
    }

    play()
  }, [active, pause, play])

  return {
    isPlaying: active,
    canPlay,
    play,
    pause,
    toggle,
  }
}
