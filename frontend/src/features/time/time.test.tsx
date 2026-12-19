import { act, fireEvent, render, screen } from '@testing-library/react'
import { differenceInCalendarDays, parseISO } from 'date-fns'
import { useState } from 'react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  MIN_AS_OF,
  dateToAsOf,
  formatAsOfLabel,
  normalizeAsOf,
} from './date'
import { TimeTravelControl } from './TimeTravelControl'

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

function offsetOf(asOf: string): number {
  return differenceInCalendarDays(parseISO(asOf), parseISO(MIN_AS_OF))
}

function ControlledTimeTravel({
  initialAsOf,
}: {
  initialAsOf: string | null
}) {
  const [asOf, setAsOf] = useState<string | null>(initialAsOf)

  return (
    <>
      <TimeTravelControl asOf={asOf} onChange={setAsOf} />
      <output data-testid="controlled-as-of">{asOf ?? 'live'}</output>
    </>
  )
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

describe('date helpers', () => {
  it('formats dates and clamps them to the supported range', () => {
    expect(dateToAsOf(new Date(2026, 2, 15))).toBe('2026-03-15')
    expect(dateToAsOf(new Date(2025, 11, 1))).toBe(MIN_AS_OF)
    expect(dateToAsOf(new Date(2027, 0, 2))).toBe('2026-10-28')
  })

  it('normalizes as_of values and rejects invalid input', () => {
    expect(normalizeAsOf('2026-09-30')).toBe('2026-09-30')
    expect(normalizeAsOf(null)).toBeNull()
    expect(normalizeAsOf('garbage')).toBeNull()
    expect(normalizeAsOf('2025-12-01')).toBe(MIN_AS_OF)
    expect(normalizeAsOf('2027-01-01')).toBe('2026-10-28')
  })

  it('formats Polish chip labels and uses Teraz for the live state', () => {
    expect(formatAsOfLabel(null)).toBe('Teraz')
    expect(formatAsOfLabel('2026-03-15')).toBe('15.03.2026')
  })
})

describe('TimeTravelControl', () => {
  it('runs the slider from MIN_AS_OF to today and debounces changes by 150ms', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf={null} onChange={onChange} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    expect(slider).toHaveAttribute('min', '0')
    expect(slider).toHaveAttribute('max', String(offsetOf('2026-10-28')))
    expect(slider).toHaveAttribute('data-min-as-of', MIN_AS_OF)
    expect(slider).toHaveAttribute('data-max-as-of', '2026-10-28')
    expect(slider).toHaveAttribute('aria-valuetext', 'Teraz')
    expect(screen.getByTestId('time-badge')).toHaveTextContent('Teraz')

    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-03-15')) },
    })

    expect(onChange).not.toHaveBeenCalled()
    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')
    expect(slider).toHaveAttribute('aria-valuetext', '15.03.2026')

    act(() => {
      vi.advanceTimersByTime(149)
    })
    expect(onChange).not.toHaveBeenCalled()

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('2026-03-15')
  })

  it('only emits the last value when the slider moves repeatedly', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })

    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-04-01')) },
    })
    act(() => {
      vi.advanceTimersByTime(100)
    })
    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-05-01')) },
    })
    act(() => {
      vi.advanceTimersByTime(150)
    })

    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('2026-05-01')
  })

  it('returns to live immediately with the Teraz action', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')
    expect(screen.getByRole('button', { name: 'Teraz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )

    fireEvent.click(screen.getByRole('button', { name: 'Teraz' }))

    expect(onChange).toHaveBeenCalledWith(null)
  })

  it('offers a bounded date input and previous/next day buttons', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    const dateInput = screen.getByLabelText('Wybierz datę')
    expect(dateInput).toHaveAttribute('type', 'date')
    expect(dateInput).toHaveAttribute('min', MIN_AS_OF)
    expect(dateInput).toHaveAttribute('max', '2026-10-28')
    expect(dateInput).toHaveValue('2026-03-15')

    fireEvent.click(screen.getByRole('button', { name: 'Poprzedni dzień' }))
    expect(onChange).toHaveBeenLastCalledWith('2026-03-14')

    const nextDay = screen.getByRole('button', { name: 'Następny dzień' })
    expect(nextDay.querySelector('svg')).toHaveClass('lucide-chevron-right')
    expect(nextDay.querySelector('.lucide-skip-forward')).toBeNull()
    fireEvent.click(nextDay)
    expect(onChange).toHaveBeenLastCalledWith('2026-03-15')

    fireEvent.change(dateInput, { target: { value: '2026-04-02' } })
    expect(onChange).toHaveBeenLastCalledWith('2026-04-02')
  })

  it('disables day stepping outside the supported range', () => {
    const onChange = vi.fn()
    const { rerender } = render(
      <TimeTravelControl asOf={MIN_AS_OF} onChange={onChange} />,
    )

    expect(
      screen.getByRole('button', { name: 'Poprzedni dzień' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Następny dzień' }),
    ).toBeEnabled()

    rerender(<TimeTravelControl asOf="2026-10-28" onChange={onChange} />)

    expect(
      screen.getByRole('button', { name: 'Poprzedni dzień' }),
    ).toBeEnabled()
    expect(
      screen.getByRole('button', { name: 'Następny dzień' }),
    ).toBeDisabled()
  })

  it('offers 1, 7 and 30 day steps with 7 days selected by default', () => {
    render(<TimeTravelControl asOf="2026-03-15" onChange={vi.fn()} />)

    const select = screen.getByLabelText('Krok odtwarzania')
    expect(select).toHaveValue('7')
    expect(
      screen.getByRole('option', { name: '1 dzień' }),
    ).toBeInTheDocument()
    expect(screen.getByRole('option', { name: '7 dni' })).toBeInTheDocument()
    expect(screen.getByRole('option', { name: '30 dni' })).toBeInTheDocument()

    fireEvent.change(select, { target: { value: '1' } })
    expect(select).toHaveValue('1')
    fireEvent.change(select, { target: { value: '30' } })
    expect(select).toHaveValue('30')
  })

  it('plays forward by the default 7-day step every 800ms and stops on pause', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    const play = screen.getByRole('button', { name: 'Odtwórz' })
    expect(play).toHaveAttribute('aria-pressed', 'false')
    fireEvent.click(play)

    const pause = screen.getByRole('button', { name: 'Zatrzymaj' })
    expect(pause).toHaveAttribute('aria-pressed', 'true')

    act(() => {
      vi.advanceTimersByTime(799)
    })
    expect(onChange).not.toHaveBeenCalled()

    act(() => {
      vi.advanceTimersByTime(1)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-03-22')
    expect(screen.getByTestId('time-badge')).toHaveTextContent('22.03.2026')

    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-03-29')

    fireEvent.click(screen.getByRole('button', { name: 'Zatrzymaj' }))

    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).toHaveBeenCalledTimes(2)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
  })

  it('plays by a selected 1-day or 30-day step', () => {
    const onChange = vi.fn()

    const { rerender } = render(
      <TimeTravelControl asOf="2026-03-15" onChange={onChange} />,
    )

    fireEvent.change(screen.getByLabelText('Krok odtwarzania'), {
      target: { value: '1' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-03-16')

    rerender(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)
    fireEvent.click(screen.getByRole('button', { name: 'Zatrzymaj' }))
    fireEvent.change(screen.getByLabelText('Krok odtwarzania'), {
      target: { value: '30' },
    })
    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-04-14')
  })

  it('flushes a pending slider date before starting playback', () => {
    render(<ControlledTimeTravel initialAsOf="2026-03-15" />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-06-01')) },
    })

    expect(screen.getByTestId('time-badge')).toHaveTextContent('01.06.2026')
    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-03-15',
    )

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-06-01',
    )
    expect(screen.getByRole('button', { name: 'Zatrzymaj' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    act(() => {
      vi.advanceTimersByTime(150)
    })
    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-06-01',
    )
    expect(screen.getByTestId('time-badge')).toHaveTextContent('01.06.2026')

    act(() => {
      vi.advanceTimersByTime(650)
    })
    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-06-08',
    )
    expect(screen.getByTestId('time-badge')).toHaveTextContent('08.06.2026')
  })

  it('flushes a slider draft and starts playback directly from live', () => {
    render(<ControlledTimeTravel initialAsOf={null} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-06-01')) },
    })

    const play = screen.getByRole('button', { name: 'Odtwórz' })
    expect(play).toBeEnabled()
    fireEvent.click(play)

    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-06-01',
    )
    expect(screen.getByRole('button', { name: 'Zatrzymaj' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )

    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(screen.getByTestId('controlled-as-of')).toHaveTextContent(
      '2026-06-08',
    )
  })

  it('stops playing at today and switches to Teraz (asOf null)', () => {
    function ControlledTimeTravel() {
      const [asOf, setAsOf] = useState<string | null>('2026-10-26')
      return <TimeTravelControl asOf={asOf} onChange={setAsOf} />
    }

    render(<ControlledTimeTravel />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(screen.getByTestId('time-badge')).toHaveTextContent('Teraz')

    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(screen.getByRole('button', { name: 'Teraz' })).toHaveAttribute(
      'aria-pressed',
      'true',
    )
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toBeDisabled()
  })

  it('disables play at Teraz and today because there is no future to play into', () => {
    const { rerender } = render(
      <TimeTravelControl asOf={null} onChange={vi.fn()} />,
    )

    expect(screen.getByRole('button', { name: 'Odtwórz' })).toBeDisabled()

    rerender(<TimeTravelControl asOf="2026-10-28" onChange={vi.fn()} />)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toBeDisabled()
  })

  it('pauses when asOf changes externally', () => {
    const onChange = vi.fn()

    const { rerender } = render(
      <TimeTravelControl asOf="2026-03-15" onChange={onChange} />,
    )

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    rerender(<TimeTravelControl asOf="2026-04-01" onChange={onChange} />)

    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).not.toHaveBeenCalled()
  })

  it('pauses when the user returns to Teraz or changes the date manually', () => {
    const onChange = vi.fn()

    const { unmount } = render(
      <TimeTravelControl asOf="2026-03-15" onChange={onChange} />,
    )

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    fireEvent.click(screen.getByRole('button', { name: 'Teraz' }))
    expect(onChange).toHaveBeenCalledWith(null)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )

    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).toHaveBeenCalledTimes(1)

    unmount()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)
    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    fireEvent.click(screen.getByRole('button', { name: 'Poprzedni dzień' }))
    expect(onChange).toHaveBeenLastCalledWith('2026-03-14')
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('pauses and returns to live when clearing the date input', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    fireEvent.change(screen.getByLabelText('Wybierz datę'), {
      target: { value: '' },
    })

    expect(onChange).toHaveBeenLastCalledWith(null)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).toHaveBeenCalledTimes(1)
  })

  it('clears the playback timer on unmount', () => {
    const onChange = vi.fn()

    const { unmount } = render(
      <TimeTravelControl asOf="2026-03-15" onChange={onChange} />,
    )

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))
    expect(vi.getTimerCount()).toBe(1)

    unmount()
    expect(vi.getTimerCount()).toBe(0)
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).not.toHaveBeenCalled()
  })

  it('allows explicit playback under reduced motion without auto-starting it', () => {
    vi.stubGlobal(
      'matchMedia',
      vi.fn((query: string) => ({
        matches: query === '(prefers-reduced-motion: reduce)',
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(() => false),
      })),
    )
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    // Reduced motion never starts playback on its own.
    act(() => {
      vi.advanceTimersByTime(1600)
    })
    expect(onChange).not.toHaveBeenCalled()

    const play = screen.getByRole('button', { name: 'Odtwórz' })
    expect(play).toBeEnabled()
    expect(play).toHaveAttribute('aria-describedby')

    const hint = document.getElementById(
      play.getAttribute('aria-describedby') ?? '',
    )
    expect(hint).toHaveTextContent(/ograniczonego ruchu/i)
    expect(hint).toHaveTextContent(/bez animacji/i)

    fireEvent.click(play)
    expect(screen.getByRole('button', { name: 'Zatrzymaj' })).toBeEnabled()
    act(() => {
      vi.advanceTimersByTime(800)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-03-22')

    fireEvent.click(screen.getByRole('button', { name: 'Zatrzymaj' }))
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveAttribute(
      'aria-pressed',
      'false',
    )
  })

  it('stays within a narrow mobile viewport without horizontal overflow', () => {
    render(<TimeTravelControl asOf="2026-03-15" onChange={vi.fn()} />)

    expect(screen.getByRole('group', { name: 'Podróż w czasie' })).toHaveClass(
      'max-w-full',
      'flex-wrap',
    )
    expect(screen.getByLabelText('Wybierz datę')).toHaveClass('min-w-0')
    expect(screen.getByRole('slider', { name: 'Data historyczna' })).toHaveClass(
      'min-w-0',
    )
  })

  it('keeps coarse touch targets for all pointer sizes via pointer-coarse', () => {
    render(<TimeTravelControl asOf="2026-03-15" onChange={vi.fn()} />)

    expect(screen.getByRole('button', { name: 'Teraz' })).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(screen.getByRole('button', { name: 'Poprzedni dzień' })).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(screen.getByLabelText('Wybierz datę')).toHaveClass(
      'pointer-coarse:min-h-11',
    )
    expect(screen.getByLabelText('Krok odtwarzania')).toHaveClass(
      'pointer-coarse:min-h-11',
    )

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    expect(slider).not.toBeDisabled()
    expect(slider).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:[&::-webkit-slider-thumb]:size-11',
      'pointer-coarse:[&::-moz-range-thumb]:size-11',
    )
    for (const element of [
      screen.getByRole('button', { name: 'Teraz' }),
      screen.getByLabelText('Wybierz datę'),
      slider,
    ]) {
      expect(element.className).not.toMatch(/max-lg:min-(h|w)-11/)
    }
  })
})
