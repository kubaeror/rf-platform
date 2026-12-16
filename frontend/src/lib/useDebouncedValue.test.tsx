import { act, render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { useDebouncedValue } from './useDebouncedValue'

function Probe({ value, delay }: { value: string; delay?: number }) {
  const debounced = useDebouncedValue(value, delay)
  return <span data-testid="value">{debounced}</span>
}

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('useDebouncedValue', () => {
  it('returns the initial value immediately', () => {
    render(<Probe value="start" />)
    expect(screen.getByTestId('value')).toHaveTextContent('start')
  })

  it('defaults to a 250ms delay and emits only after the timer elapses', () => {
    vi.useFakeTimers()
    const { rerender } = render(<Probe value="a" />)

    rerender(<Probe value="b" />)
    expect(screen.getByTestId('value')).toHaveTextContent('a')

    act(() => {
      vi.advanceTimersByTime(249)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('a')

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('b')
  })

  it('resets the timer on rapid changes and emits only the final value', () => {
    vi.useFakeTimers()
    const { rerender } = render(<Probe value="a" delay={100} />)

    rerender(<Probe value="ab" delay={100} />)
    act(() => {
      vi.advanceTimersByTime(60)
    })
    rerender(<Probe value="abc" delay={100} />)
    act(() => {
      vi.advanceTimersByTime(60)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('a')

    rerender(<Probe value="abcd" delay={100} />)
    act(() => {
      vi.advanceTimersByTime(99)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('a')

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('abcd')
  })

  it('cancels a pending timer when the value returns to the current debounced value', () => {
    vi.useFakeTimers()
    const { rerender } = render(<Probe value="a" delay={100} />)

    rerender(<Probe value="b" delay={100} />)
    act(() => {
      vi.advanceTimersByTime(50)
    })
    rerender(<Probe value="a" delay={100} />)

    act(() => {
      vi.advanceTimersByTime(200)
    })
    expect(screen.getByTestId('value')).toHaveTextContent('a')
  })

  it('clears the pending timer on unmount', () => {
    vi.useFakeTimers()
    const clearSpy = vi.spyOn(globalThis, 'clearTimeout')
    const { rerender, unmount } = render(<Probe value="a" delay={100} />)

    rerender(<Probe value="b" delay={100} />)
    unmount()

    expect(clearSpy).toHaveBeenCalled()
    act(() => {
      vi.advanceTimersByTime(200)
    })
  })
})
