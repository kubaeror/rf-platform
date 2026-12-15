import { act, fireEvent, render, screen } from '@testing-library/react'
import { differenceInCalendarDays, parseISO } from 'date-fns'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { MIN_AS_OF, dateToAsOf, normalizeAsOf } from './date'
import { TimeTravelControl } from './TimeTravelControl'

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

function offsetOf(asOf: string): number {
  return differenceInCalendarDays(parseISO(asOf), parseISO(MIN_AS_OF))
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

    fireEvent.click(screen.getByRole('button', { name: 'Następny dzień' }))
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

  it('plays forward one month per interval and stops on pause', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-04-15')

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-05-15')

    fireEvent.click(screen.getByRole('button', { name: 'Zatrzymaj' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenCalledTimes(2)
  })

  it('stops playing when it reaches today', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-09-28" onChange={onChange} />)

    fireEvent.click(screen.getByRole('button', { name: 'Odtwórz' }))

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenLastCalledWith('2026-10-28')

    act(() => {
      vi.advanceTimersByTime(1500)
    })
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toBeInTheDocument()
  })

  it('disables playback with an explanation when reduced motion is preferred', () => {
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

    const play = screen.getByRole('button', { name: 'Odtwórz' })
    expect(play).toBeDisabled()
    expect(play).toHaveAttribute('aria-describedby')

    const hint = document.getElementById(
      play.getAttribute('aria-describedby') ?? '',
    )
    expect(hint).toHaveTextContent(/ograniczonego ruchu/i)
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
