import {
  ChevronLeft,
  ChevronRight,
  Pause,
  Play,
} from 'lucide-react'
import { useEffect, useId, useRef, useState } from 'react'

import { Button } from '@/components/ui/button'
import { cn } from '@/lib/utils'

import {
  addDaysAsOf,
  addMonthsAsOf,
  asOfToDate,
  asOfToOffset,
  dateToAsOf,
  formatAsOfLabel,
  maxAsOfOffset,
  MIN_AS_OF,
  normalizeAsOf,
  offsetToAsOf,
  today,
} from './date'

export const DEBOUNCE_MS = 150
export const PLAY_INTERVAL_MS = 1500

export interface TimeTravelControlProps {
  asOf: string | null
  onChange: (asOf: string | null) => void
  className?: string
}

function prefersReducedMotion(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof window.matchMedia === 'function' &&
    window.matchMedia('(prefers-reduced-motion: reduce)').matches
  )
}

function useReducedMotion(): boolean {
  const [reduced, setReduced] = useState(prefersReducedMotion)

  useEffect(() => {
    if (
      typeof window === 'undefined' ||
      typeof window.matchMedia !== 'function'
    ) {
      return
    }

    const query = window.matchMedia('(prefers-reduced-motion: reduce)')
    const update = () => setReduced(query.matches)
    update()

    if (typeof query.addEventListener === 'function') {
      query.addEventListener('change', update)
      return () => query.removeEventListener('change', update)
    }

    if (typeof query.addListener === 'function') {
      query.addListener(update)
      return () => query.removeListener(update)
    }

    return
  }, [])

  return reduced
}

export function TimeTravelControl({
  asOf,
  onChange,
  className,
}: TimeTravelControlProps) {
  const [draft, setDraft] = useState(() => asOfToDate(asOf))
  const [previousAsOf, setPreviousAsOf] = useState(asOf)
  const [playing, setPlaying] = useState(false)
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const draftRef = useRef(draft)
  const dateInputId = useId()
  const reducedMotion = useReducedMotion()

  const maxOffset = maxAsOfOffset()
  const draftAsOf = dateToAsOf(draft)
  const offset = asOfToOffset(draftAsOf)
  const live = asOf === null && draftAsOf === dateToAsOf(today())

  // Mirror the externally controlled value while rendering, so the slider
  // never paints a stale draft for one frame.
  if (previousAsOf !== asOf) {
    setPreviousAsOf(asOf)
    setDraft(asOfToDate(asOf))
  }

  useEffect(() => {
    draftRef.current = draft
  }, [draft])

  useEffect(() => {
    return () => {
      if (debounceRef.current !== null) {
        clearTimeout(debounceRef.current)
      }
    }
  }, [])

  const isPlaying = playing && !reducedMotion

  useEffect(() => {
    if (!isPlaying) {
      return
    }

    const interval = setInterval(() => {
      const current = dateToAsOf(draftRef.current)
      const next = addMonthsAsOf(current, 1)

      if (next === current) {
        setPlaying(false)
        return
      }

      setDraft(asOfToDate(next))
      onChange(next)
    }, PLAY_INTERVAL_MS)

    return () => {
      clearInterval(interval)
    }
  }, [isPlaying, onChange])

  function cancelDebounce() {
    if (debounceRef.current !== null) {
      clearTimeout(debounceRef.current)
      debounceRef.current = null
    }
  }

  function commit(next: string, debounce: boolean) {
    setPlaying(false)
    setDraft(asOfToDate(next))
    cancelDebounce()

    if (!debounce) {
      onChange(next)
      return
    }

    debounceRef.current = setTimeout(() => {
      debounceRef.current = null
      onChange(next)
    }, DEBOUNCE_MS)
  }

  function handleSliderChange(value: string) {
    commit(offsetToAsOf(Number(value)), true)
  }

  function handleDateChange(value: string) {
    const next = normalizeAsOf(value)
    if (next === null) {
      return
    }

    commit(next, false)
  }

  function handleDayStep(amount: number) {
    const current = dateToAsOf(draftRef.current)
    const next = addDaysAsOf(current, amount)
    if (next === current) {
      return
    }

    commit(next, false)
  }

  function handleLive() {
    cancelDebounce()
    setPlaying(false)
    setDraft(today())
    onChange(null)
  }

  const canGoBack = offset > 0
  const canGoForward = offset < maxOffset
  const reducedMotionHintId = reducedMotion
    ? `${dateInputId}-reduced-motion`
    : undefined

  return (
    <div
      data-testid="time-travel-control"
      role="group"
      aria-label="Podróż w czasie"
      className={cn(
        'pointer-events-auto flex min-w-0 max-w-full flex-wrap items-center gap-1.5 rounded-2xl border border-border bg-background/95 px-2 py-1.5 shadow-lg backdrop-blur supports-backdrop-filter:bg-background/80 sm:flex-nowrap sm:rounded-full',
        className,
      )}
    >
      <div className="flex min-w-0 items-center gap-1">
        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          aria-label="Poprzedni dzień"
          title="Poprzedni dzień"
          disabled={!canGoBack}
          onClick={() => handleDayStep(-1)}
        >
          <ChevronLeft aria-hidden="true" />
        </Button>

        <label htmlFor={dateInputId} className="sr-only">
          Wybierz datę
        </label>
        <input
          id={dateInputId}
          type="date"
          aria-label="Wybierz datę"
          value={draftAsOf}
          min={MIN_AS_OF}
          max={dateToAsOf(today())}
          onChange={(event) => handleDateChange(event.target.value)}
          className="h-8 w-[8.5rem] max-w-[42vw] min-w-0 rounded-md border border-input bg-background px-2 text-xs tabular-nums outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11"
        />

        <Button
          type="button"
          variant="ghost"
          size="icon-sm"
          className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
          aria-label="Następny dzień"
          title="Następny dzień"
          disabled={!canGoForward}
          onClick={() => handleDayStep(1)}
        >
          <ChevronRight aria-hidden="true" />
        </Button>
      </div>

      <input
        type="range"
        aria-label="Data historyczna"
        aria-valuetext={
          live ? 'Teraz' : formatAsOfLabel(dateToAsOf(draft))
        }
        min={0}
        max={maxOffset}
        step={1}
        value={offset}
        data-min-as-of={MIN_AS_OF}
        data-max-as-of={dateToAsOf(today())}
        onChange={(event) => handleSliderChange(event.target.value)}
        className="h-9 w-24 min-w-0 cursor-pointer appearance-none rounded-full bg-muted accent-primary outline-none focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 pointer-coarse:min-w-11 pointer-coarse:w-32 [&::-moz-range-thumb]:size-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-0 [&::-moz-range-thumb]:bg-primary [&::-webkit-slider-thumb]:size-4 [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-primary pointer-coarse:[&::-moz-range-thumb]:size-11 pointer-coarse:[&::-webkit-slider-thumb]:size-11"
      />

      <span
        data-testid="time-badge"
        aria-live="polite"
        className="min-w-16 text-center font-mono text-xs tabular-nums text-muted-foreground"
      >
        {live ? 'Teraz' : formatAsOfLabel(dateToAsOf(draft))}
      </span>

      <Button
        type="button"
        variant={live ? 'default' : 'outline'}
        size="sm"
        className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        aria-label="Teraz"
        aria-pressed={asOf === null}
        onClick={handleLive}
      >
        Teraz
      </Button>

      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
        aria-label={isPlaying ? 'Zatrzymaj' : 'Odtwórz'}
        aria-pressed={isPlaying}
        aria-describedby={reducedMotionHintId}
        title={
          reducedMotion
            ? 'Odtwarzanie jest wyłączone przy ograniczonym ruchu'
            : isPlaying
              ? 'Zatrzymaj'
              : 'Odtwórz'
        }
        disabled={reducedMotion}
        onClick={() => {
          cancelDebounce()
          setPlaying((current) => (reducedMotion ? false : !current))
        }}
      >
        {isPlaying ? (
          <Pause aria-hidden="true" />
        ) : (
          <Play aria-hidden="true" />
        )}
      </Button>

      {reducedMotion ? (
        <span id={reducedMotionHintId} className="sr-only">
          Odtwarzanie jest wyłączone, ponieważ systemowy tryb ograniczonego
          ruchu jest włączony.
        </span>
      ) : null}
    </div>
  )
}
