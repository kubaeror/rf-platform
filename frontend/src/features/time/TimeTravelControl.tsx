import { Pause, Play } from 'lucide-react'
import { useEffect, useRef, useState } from 'react'

import { Button } from '@/components/ui/button'

import {
  addMonthsAsOf,
  asOfToDate,
  asOfToOffset,
  dateToAsOf,
  formatAsOfLabel,
  maxAsOfOffset,
  offsetToAsOf,
  today,
  MIN_AS_OF,
} from './date'

export const DEBOUNCE_MS = 150
export const PLAY_INTERVAL_MS = 1500

export interface TimeTravelControlProps {
  asOf: string | null
  onChange: (asOf: string | null) => void
}

export function TimeTravelControl({ asOf, onChange }: TimeTravelControlProps) {
  const [draft, setDraft] = useState(() => asOfToDate(asOf))
  const [previousAsOf, setPreviousAsOf] = useState(asOf)
  const [playing, setPlaying] = useState(false)
  const debounceRef = useRef<ReturnType<typeof setTimeout> | null>(null)
  const draftRef = useRef(draft)

  const maxOffset = maxAsOfOffset()
  const offset = asOfToOffset(dateToAsOf(draft))
  const live = asOf === null && dateToAsOf(draft) === dateToAsOf(today())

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

  useEffect(() => {
    if (!playing) {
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
  }, [onChange, playing])

  function cancelDebounce() {
    if (debounceRef.current !== null) {
      clearTimeout(debounceRef.current)
      debounceRef.current = null
    }
  }

  function handleSliderChange(value: string) {
    const next = offsetToAsOf(Number(value))

    setPlaying(false)
    setDraft(asOfToDate(next))
    cancelDebounce()
    debounceRef.current = setTimeout(() => {
      debounceRef.current = null
      onChange(next)
    }, DEBOUNCE_MS)
  }

  function handleLive() {
    cancelDebounce()
    setPlaying(false)
    setDraft(today())
    onChange(null)
  }

  return (
    <div
      data-testid="time-travel-control"
      className="flex min-w-0 items-center gap-1.5"
    >
      <Button
        type="button"
        variant={live ? 'default' : 'outline'}
        size="sm"
        className="h-9 max-lg:min-h-11 max-lg:min-w-11"
        aria-label="Live"
        aria-pressed={asOf === null}
        onClick={handleLive}
      >
        Live
      </Button>

      <input
        type="range"
        aria-label="Data historyczna"
        aria-valuetext={formatAsOfLabel(dateToAsOf(draft))}
        min={0}
        max={maxOffset}
        step={1}
        value={offset}
        data-min-as-of={MIN_AS_OF}
        data-max-as-of={dateToAsOf(today())}
        onChange={(event) => handleSliderChange(event.target.value)}
        className="h-9 w-24 cursor-pointer appearance-none rounded-full bg-muted accent-primary outline-none focus-visible:ring-3 focus-visible:ring-ring/50 max-lg:min-h-11 max-lg:w-32 [&::-moz-range-thumb]:size-4 [&::-moz-range-thumb]:rounded-full [&::-moz-range-thumb]:border-0 [&::-moz-range-thumb]:bg-primary [&::-webkit-slider-thumb]:size-4 [&::-webkit-slider-thumb]:appearance-none [&::-webkit-slider-thumb]:rounded-full [&::-webkit-slider-thumb]:bg-primary max-lg:[&::-moz-range-thumb]:size-11 max-lg:[&::-webkit-slider-thumb]:size-11"
      />

      <span
        data-testid="time-badge"
        aria-live="polite"
        className="min-w-16 text-center font-mono text-xs tabular-nums text-muted-foreground"
      >
        {live ? 'Live' : formatAsOfLabel(dateToAsOf(draft))}
      </span>

      <Button
        type="button"
        variant="outline"
        size="icon-sm"
        className="max-lg:min-h-11 max-lg:min-w-11"
        aria-label={playing ? 'Zatrzymaj' : 'Odtwórz'}
        aria-pressed={playing}
        onClick={() => {
          cancelDebounce()
          setPlaying((current) => !current)
        }}
      >
        {playing ? (
          <Pause aria-hidden="true" />
        ) : (
          <Play aria-hidden="true" />
        )}
      </Button>
    </div>
  )
}
