import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, useLocation, useNavigationType } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  buildSearchParams,
  parseAsOfParam,
  parseEnumParam,
  parseIntRange,
  useReplaceSearchParams,
} from './urlState'

const STATUSES = ['ACTIVE', 'EXPIRED', 'CONFIRMED_DEAD'] as const

afterEach(() => {
  vi.useRealTimers()
})

describe('parseEnumParam', () => {
  it('returns an allowed value and falls back for missing or invalid values', () => {
    expect(
      parseEnumParam(
        new URLSearchParams('status=ACTIVE'),
        'status',
        STATUSES,
        'ACTIVE',
      ),
    ).toBe('ACTIVE')
    expect(
      parseEnumParam(
        new URLSearchParams('status=EXPIRED'),
        'status',
        STATUSES,
        'ACTIVE',
      ),
    ).toBe('EXPIRED')
    expect(
      parseEnumParam(new URLSearchParams(''), 'status', STATUSES, 'ACTIVE'),
    ).toBe('ACTIVE')
    expect(
      parseEnumParam(
        new URLSearchParams('status=active'),
        'status',
        STATUSES,
        'ACTIVE',
      ),
    ).toBe('ACTIVE')
    expect(
      parseEnumParam(
        new URLSearchParams('status=UNKNOWN'),
        'status',
        STATUSES,
        'ACTIVE',
      ),
    ).toBe('ACTIVE')
  })
})

describe('parseIntRange', () => {
  const options = { min: 1, max: 50, fallback: 1 }

  it('accepts integer values inside the inclusive range', () => {
    expect(
      parseIntRange(new URLSearchParams('page=1'), 'page', options),
    ).toBe(1)
    expect(
      parseIntRange(new URLSearchParams('page=25'), 'page', options),
    ).toBe(25)
    expect(
      parseIntRange(new URLSearchParams('page=50'), 'page', options),
    ).toBe(50)
    expect(
      parseIntRange(new URLSearchParams('page=%2042%20'), 'page', options),
    ).toBe(42)
  })

  it.each([
    '',
    'page=',
    'page=abc',
    'page=1.5',
    'page=1e2',
    'page=0',
    'page=-1',
    'page=51',
    'page=999999999999999999999',
    'other=3',
  ])('rejects invalid or out-of-range input %s', (search) => {
    expect(parseIntRange(new URLSearchParams(search), 'page', options)).toBe(1)
  })

  it('supports a negative minimum', () => {
    expect(
      parseIntRange(new URLSearchParams('offset=-2'), 'offset', {
        min: -5,
        max: 5,
        fallback: 0,
      }),
    ).toBe(-2)
  })
})

describe('parseAsOfParam', () => {
  beforeEach(() => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date(2026, 9, 28, 12, 0, 0))
  })

  it('normalizes valid dates and rejects invalid input', () => {
    expect(
      parseAsOfParam(new URLSearchParams('as_of=2026-09-30')),
    ).toBe('2026-09-30')
    expect(parseAsOfParam(new URLSearchParams('as_of=garbage'))).toBeNull()
    expect(parseAsOfParam(new URLSearchParams(''))).toBeNull()
    expect(parseAsOfParam(new URLSearchParams('as_of=2025-12-01'))).toBe(
      '2026-01-01',
    )
    expect(parseAsOfParam(new URLSearchParams('as_of=2027-01-01'))).toBe(
      '2026-10-28',
    )
  })

  it('supports a custom parameter key', () => {
    expect(
      parseAsOfParam(new URLSearchParams('date=2026-03-15'), 'date'),
    ).toBe('2026-03-15')
  })
})

describe('buildSearchParams', () => {
  it('omits empty values and defaults, and stringifies defined values', () => {
    const params = buildSearchParams(
      {
        q: '',
        source: 'UKE_PL',
        status: 'ACTIVE',
        page: 1,
        limit: 25,
        enabled: true,
        missing: undefined,
        nothing: null,
      },
      { status: 'ACTIVE', page: 1 },
    )

    expect(params.toString()).toBe('source=UKE_PL&limit=25&enabled=true')
    expect(params.has('q')).toBe(false)
    expect(params.has('missing')).toBe(false)
    expect(params.has('nothing')).toBe(false)
  })

  it('round-trips through the parse helpers and falls back to defaults for omitted keys', () => {
    const params = buildSearchParams(
      { status: 'EXPIRED', page: 3, as_of: '2026-09-30', q: 'radio' },
      { status: 'ACTIVE', page: 1 },
    )

    expect(parseEnumParam(params, 'status', STATUSES, 'ACTIVE')).toBe(
      'EXPIRED',
    )
    expect(
      parseIntRange(params, 'page', { min: 1, max: 50, fallback: 1 }),
    ).toBe(3)
    expect(params.get('as_of')).toBe('2026-09-30')
    expect(params.get('q')).toBe('radio')

    const defaulted = buildSearchParams(
      { status: 'ACTIVE', page: 1 },
      { status: 'ACTIVE', page: 1 },
    )
    expect(defaulted.toString()).toBe('')
    expect(parseEnumParam(defaulted, 'status', STATUSES, 'ACTIVE')).toBe(
      'ACTIVE',
    )
    expect(
      parseIntRange(defaulted, 'page', { min: 1, max: 50, fallback: 1 }),
    ).toBe(1)
  })
})

function LocationProbe() {
  const location = useLocation()
  const navigationType = useNavigationType()
  const replace = useReplaceSearchParams()

  return (
    <div>
      <span data-testid="search">{location.search}</span>
      <span data-testid="pathname">{location.pathname}</span>
      <span data-testid="navigation-type">{navigationType}</span>
      <button
        type="button"
        onClick={() =>
          replace((params) => {
            params.set('q', 'bts')
            params.delete('source')
            params.set('page', '3')
          })
        }
      >
        mutate
      </button>
    </div>
  )
}

describe('useReplaceSearchParams', () => {
  it('mutates a copy with replace navigation and preserves unrelated params', async () => {
    const user = userEvent.setup()

    render(
      <MemoryRouter initialEntries={['/bts?source=uke&operator=plus&page=2']}>
        <LocationProbe />
      </MemoryRouter>,
    )

    expect(screen.getByTestId('search')).toHaveTextContent(
      '?source=uke&operator=plus&page=2',
    )

    await user.click(screen.getByRole('button', { name: 'mutate' }))

    const search = screen.getByTestId('search').textContent ?? ''
    const params = new URLSearchParams(search)
    expect(screen.getByTestId('pathname')).toHaveTextContent('/bts')
    expect(screen.getByTestId('navigation-type')).toHaveTextContent('REPLACE')
    expect(params.get('q')).toBe('bts')
    expect(params.get('operator')).toBe('plus')
    expect(params.get('page')).toBe('3')
    expect(params.has('source')).toBe(false)

    await user.click(screen.getByRole('button', { name: 'mutate' }))
    expect(screen.getByTestId('navigation-type')).toHaveTextContent('REPLACE')
    expect(screen.getByTestId('search').textContent).toContain('q=bts')
  })
})
