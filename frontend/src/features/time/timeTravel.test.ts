import { act, renderHook } from '@testing-library/react'
import { useState } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  DEFAULT_TIME_STEP,
  PLAYBACK_INTERVAL_MS,
  TIME_STEPS,
  useTimePlayback,
  type TimeStep,
} from './useTimePlayback'

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

function useControlledPlayback(
  initialAsOf: string | null,
  initialStep: TimeStep = DEFAULT_TIME_STEP,
) {
  const [asOf, setAsOf] = useState<string | null>(initialAsOf)
  const [stepDays, setStepDays] = useState<TimeStep>(initialStep)
  const playback = useTimePlayback({
    asOf,
    onChange: setAsOf,
    stepDays,
  })

  return {
    asOf,
    stepDays,
    setAsOf,
    setStepDays,
    ...playback,
  }
}

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(TODAY)
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('time playback configuration', () => {
  it('exposes 1, 7 and 30 day steps with 7 days as the default and an 800ms tick', () => {
    expect(TIME_STEPS).toEqual([1, 7, 30])
    expect(DEFAULT_TIME_STEP).toBe(7)
    expect(PLAYBACK_INTERVAL_MS).toBe(800)
  })
})

describe('useTimePlayback', () => {
  it('starts from asOf and advances by the selected step every 800ms', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-03-15'))

    expect(result.current.isPlaying).toBe(false)
    expect(result.current.canPlay).toBe(true)

    act(() => {
      result.current.play()
    })
    expect(result.current.isPlaying).toBe(true)

    act(() => {
      vi.advanceTimersByTime(799)
    })
    expect(result.current.asOf).toBe('2026-03-15')

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(result.current.asOf).toBe('2026-03-22')
    expect(result.current.isPlaying).toBe(true)

    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(result.current.asOf).toBe('2026-03-29')
  })

  it('supports 1-day and 30-day steps', () => {
    const oneDay = renderHook(() => useControlledPlayback('2026-03-15', 1))

    act(() => {
      oneDay.result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(oneDay.result.current.asOf).toBe('2026-03-16')
    oneDay.unmount()

    const thirtyDays = renderHook(() => useControlledPlayback('2026-03-15', 30))
    act(() => {
      thirtyDays.result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(thirtyDays.result.current.asOf).toBe('2026-04-14')
  })

  it('uses a changed step on subsequent ticks', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-03-15'))

    act(() => {
      result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(result.current.asOf).toBe('2026-03-22')

    act(() => {
      result.current.setStepDays(1)
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(result.current.asOf).toBe('2026-03-23')
  })

  it('stops at today and switches to live (asOf null) without exceeding today', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-10-26'))

    act(() => {
      result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })

    expect(result.current.asOf).toBeNull()
    expect(result.current.isPlaying).toBe(false)

    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(result.current.asOf).toBeNull()
  })

  it('clamps a large step that would jump past today to live', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-10-27', 30))

    act(() => {
      result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })

    expect(result.current.asOf).toBeNull()
    expect(result.current.isPlaying).toBe(false)
  })

  it('does not play when already live, today or in the future', () => {
    for (const asOf of [null, '2026-10-28', '2026-11-05']) {
      const { result, unmount } = renderHook(() =>
        useControlledPlayback(asOf),
      )

      expect(result.current.canPlay).toBe(false)
      act(() => {
        result.current.play()
        vi.advanceTimersByTime(1600)
      })
      expect(result.current.isPlaying).toBe(false)
      expect(result.current.asOf).toBe(asOf)
      unmount()
    }
  })

  it('pauses without emitting further ticks', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-03-15'))

    act(() => {
      result.current.play()
    })
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(result.current.asOf).toBe('2026-03-22')

    act(() => {
      result.current.pause()
    })
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(result.current.asOf).toBe('2026-03-22')
    expect(result.current.isPlaying).toBe(false)
  })

  it('pauses when asOf changes externally (deep link or back/forward)', () => {
    const { result } = renderHook(() => useControlledPlayback('2026-03-15'))

    act(() => {
      result.current.play()
    })
    expect(result.current.isPlaying).toBe(true)

    act(() => {
      result.current.setAsOf('2026-04-01')
    })
    expect(result.current.isPlaying).toBe(false)

    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(result.current.asOf).toBe('2026-04-01')
  })

  it('keeps playback and interval timing intact across a no-op rerender', () => {
    const { result, rerender } = renderHook(() =>
      useControlledPlayback('2026-03-15'),
    )

    act(() => {
      result.current.play()
    })
    expect(result.current.isPlaying).toBe(true)

    act(() => {
      vi.advanceTimersByTime(400)
    })
    rerender()
    expect(result.current.isPlaying).toBe(true)

    act(() => {
      vi.advanceTimersByTime(399)
    })
    expect(result.current.asOf).toBe('2026-03-15')
    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(result.current.asOf).toBe('2026-03-22')
    expect(result.current.isPlaying).toBe(true)
  })

  it('clears its interval on unmount', () => {
    const { result, unmount } = renderHook(() => useControlledPlayback('2026-03-15'))

    act(() => {
      result.current.play()
    })
    expect(vi.getTimerCount()).toBe(1)

    unmount()
    expect(vi.getTimerCount()).toBe(0)
  })

  it('respects an external enabled=false gate', () => {
    function useGatedPlayback() {
      const [asOf, setAsOf] = useState<string | null>('2026-03-15')
      return {
        ...useTimePlayback({
          asOf,
          onChange: setAsOf,
          stepDays: 7,
          enabled: false,
        }),
        asOf,
      }
    }

    const { result } = renderHook(() => useGatedPlayback())

    act(() => {
      result.current.play()
      vi.advanceTimersByTime(1600)
    })
    expect(result.current.isPlaying).toBe(false)
    expect(result.current.asOf).toBe('2026-03-15')
  })
})
