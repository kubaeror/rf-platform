import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from '@testing-library/react'
import { differenceInCalendarDays, parseISO } from 'date-fns'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { TopBar } from '@/features/shell/TopBar'
import { useUiStore } from '@/stores/ui'

import { MIN_AS_OF, dateToAsOf } from './date'
import { TimeTravelControl } from './TimeTravelControl'
import { useAsOfUrl } from './useAsOfUrl'

vi.mock('@/features/shell/UserMenu', () => ({
  UserMenu: () => <span data-testid="user-menu-mock" />,
}))

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

function offsetOf(asOf: string): number {
  return differenceInCalendarDays(parseISO(asOf), parseISO(MIN_AS_OF))
}

function resetStore(): void {
  useUiStore.setState(useUiStore.getInitialState(), true)
}

function AsOfProbe() {
  const [asOf, setAsOf] = useAsOfUrl()

  return (
    <div>
      <span data-testid="hook-as-of">{asOf ?? 'live'}</span>
      <button type="button" onClick={() => setAsOf('2026-10-15')}>
        set-date
      </button>
    </div>
  )
}

beforeEach(() => {
  resetStore()
  window.history.replaceState(null, '', '/')
})

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
})

describe('date helpers', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(TODAY)
  })

  it('formats dates and clamps them to the supported range', () => {
    expect(dateToAsOf(new Date(2026, 2, 15))).toBe('2026-03-15')
    expect(dateToAsOf(new Date(2025, 11, 1))).toBe(MIN_AS_OF)
    expect(dateToAsOf(new Date(2027, 0, 2))).toBe('2026-10-28')
  })
})

describe('TimeTravelControl', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(TODAY)
  })

  it('runs the slider from MIN_AS_OF to today and debounces changes by 150ms', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf={null} onChange={onChange} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })
    expect(slider).toHaveAttribute('min', '0')
    expect(slider).toHaveAttribute('max', String(offsetOf('2026-10-28')))
    expect(slider).toHaveAttribute('data-min-as-of', MIN_AS_OF)
    expect(slider).toHaveAttribute('data-max-as-of', '2026-10-28')
    expect(screen.getByTestId('time-badge')).toHaveTextContent('Live')

    fireEvent.change(slider, {
      target: { value: String(offsetOf('2026-03-15')) },
    })

    expect(onChange).not.toHaveBeenCalled()
    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')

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

  it('returns to live immediately', () => {
    const onChange = vi.fn()

    render(<TimeTravelControl asOf="2026-03-15" onChange={onChange} />)

    expect(screen.getByTestId('time-badge')).toHaveTextContent('15.03.2026')

    fireEvent.click(screen.getByRole('button', { name: 'Live' }))

    expect(onChange).toHaveBeenCalledWith(null)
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
})

describe('useAsOfUrl', () => {
  beforeEach(() => {
    vi.useRealTimers()
    window.history.replaceState(null, '', '/map?as_of=2026-09-30')
  })

  it('reads ?as_of= into the store and writes store changes with replaceState', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })
    expect(screen.getByTestId('hook-as-of')).toHaveTextContent('2026-09-30')

    const pushSpy = vi.spyOn(window.history, 'pushState')
    const replaceSpy = vi.spyOn(window.history, 'replaceState')

    fireEvent.click(screen.getByRole('button', { name: 'set-date' }))

    expect(useUiStore.getState().asOf).toBe('2026-10-15')
    expect(window.location.pathname).toBe('/map')
    expect(new URLSearchParams(window.location.search).get('as_of')).toBe(
      '2026-10-15',
    )
    expect(pushSpy).not.toHaveBeenCalled()
    expect(replaceSpy).toHaveBeenCalled()
  })

  it('applies URL changes to the store on popstate', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })

    act(() => {
      window.history.replaceState(null, '', '/map?as_of=2026-08-01')
      window.dispatchEvent(new PopStateEvent('popstate'))
    })

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-08-01')
    })
    expect(window.location.search).toBe('?as_of=2026-08-01')
  })

  it('removes as_of when returning to live', async () => {
    render(<AsOfProbe />)

    await waitFor(() => {
      expect(useUiStore.getState().asOf).toBe('2026-09-30')
    })

    act(() => {
      useUiStore.getState().setAsOf(null)
    })

    await waitFor(() => {
      expect(window.location.search).toBe('')
    })
  })
})

describe('TopBar time travel', () => {
  beforeEach(() => {
    vi.useRealTimers()
  })

  it('mounts the control and reads the current asOf from the store', () => {
    render(<TopBar isDesktop onOpenPanel={vi.fn()} />)

    expect(screen.getByRole('slider', { name: 'Data historyczna' })).toBeVisible()

    act(() => {
      useUiStore.getState().setAsOf('2026-05-10')
    })

    expect(screen.getByTestId('time-badge')).toHaveTextContent('10.05.2026')
  })

  it('keeps the slider reachable with a 44px thumb on tablet', () => {
    render(<TopBar isDesktop={false} onOpenPanel={vi.fn()} />)

    const slider = screen.getByRole('slider', { name: 'Data historyczna' })

    expect(slider).not.toBeDisabled()
    expect(slider).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:[&::-webkit-slider-thumb]:size-11',
    )
    expect(screen.getByRole('button', { name: 'Live' })).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:min-w-11',
    )
    expect(screen.getByRole('button', { name: 'Odtwórz' })).toHaveClass(
      'max-lg:min-h-11',
      'max-lg:min-w-11',
    )
  })
})
