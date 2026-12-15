import { fireEvent, render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { describe, expect, it, vi } from 'vitest'

import { formatCount } from '@/lib/format'

import { FilterBar, type FilterBarProps } from '../filter-bar'
import { MetricList } from '../metric-list'
import { Pagination } from '../pagination'
import { SearchField } from '../search-field'
import { StatusBadge } from '../status-badge'

describe('Pagination', () => {
  it('renders nothing for zero or negative totals', () => {
    const { container, rerender } = render(
      <Pagination
        page={1}
        pageCount={0}
        total={0}
        onPageChange={() => {}}
      />,
    )
    expect(container).toBeEmptyDOMElement()

    rerender(
      <Pagination
        page={1}
        pageCount={1}
        total={-5}
        onPageChange={() => {}}
      />,
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('renders Polish status, total via formatCount, and navigates between pages', async () => {
    const user = userEvent.setup()
    const onPageChange = vi.fn()

    render(
      <Pagination
        page={2}
        pageCount={5}
        total={1234}
        onPageChange={onPageChange}
      />,
    )

    expect(
      screen.getByRole('navigation', { name: 'Paginacja' }),
    ).toBeInTheDocument()
    expect(screen.getByText('Strona 2 z 5')).toBeInTheDocument()
    expect(
      screen.getByText(`Łącznie: ${formatCount(1234)}`),
    ).toBeInTheDocument()

    const previous = screen.getByRole('button', { name: 'Poprzednia strona' })
    const next = screen.getByRole('button', { name: 'Następna strona' })
    expect(previous).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(next).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    await user.click(previous)
    expect(onPageChange).toHaveBeenLastCalledWith(1)
    await user.click(next)
    expect(onPageChange).toHaveBeenLastCalledWith(3)
  })

  it('disables buttons at bounds and when disabled is set', async () => {
    const user = userEvent.setup()
    const onPageChange = vi.fn()

    const { rerender } = render(
      <Pagination page={1} pageCount={3} total={30} onPageChange={onPageChange} />,
    )
    expect(
      screen.getByRole('button', { name: 'Poprzednia strona' }),
    ).toBeDisabled()
    expect(
      screen.getByRole('button', { name: 'Następna strona' }),
    ).toBeEnabled()

    rerender(
      <Pagination page={3} pageCount={3} total={30} onPageChange={onPageChange} />,
    )
    expect(
      screen.getByRole('button', { name: 'Poprzednia strona' }),
    ).toBeEnabled()
    expect(
      screen.getByRole('button', { name: 'Następna strona' }),
    ).toBeDisabled()

    rerender(
      <Pagination
        page={2}
        pageCount={3}
        total={30}
        onPageChange={onPageChange}
        disabled
      />,
    )
    const previous = screen.getByRole('button', { name: 'Poprzednia strona' })
    const next = screen.getByRole('button', { name: 'Następna strona' })
    expect(previous).toBeDisabled()
    expect(next).toBeDisabled()
    await user.click(previous)
    await user.click(next)
    expect(onPageChange).not.toHaveBeenCalled()
  })
})

describe('FilterBar', () => {
  it('renders a wrapping filter group and shows the Polish clear button only when useful', async () => {
    const user = userEvent.setup()
    const onClear = vi.fn()

    const { rerender } = render(
      <FilterBar>
        <input aria-label="Szukaj" />
      </FilterBar>,
    )

    const group = screen.getByRole('group', { name: 'Filtry' })
    expect(group).toHaveClass('flex-wrap')
    expect(screen.queryByRole('button', { name: 'Wyczyść filtry' })).not.toBeInTheDocument()

    rerender(
      <FilterBar onClear={onClear} hasActiveFilters>
        <input aria-label="Szukaj" />
      </FilterBar>,
    )
    const clear = screen.getByRole('button', { name: 'Wyczyść filtry' })
    expect(clear).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    await user.click(clear)
    expect(onClear).toHaveBeenCalledTimes(1)

    rerender(
      <FilterBar onClear={onClear} hasActiveFilters={false}>
        <input aria-label="Szukaj" />
      </FilterBar>,
    )
    expect(screen.queryByRole('button', { name: 'Wyczyść filtry' })).not.toBeInTheDocument()

    // Runtime safety net: a caller that bypasses the typed API and omits
    // hasActiveFilters must not get a misleading clear button.
    rerender(
      <FilterBar {...({ onClear } as unknown as FilterBarProps)}>
        <input aria-label="Szukaj" />
      </FilterBar>,
    )
    expect(screen.queryByRole('button', { name: 'Wyczyść filtry' })).not.toBeInTheDocument()
  })
})

describe('SearchField', () => {
  function ControlledSearch({
    initial = '',
    hideLabel = false,
  }: {
    initial?: string
    hideLabel?: boolean
  }) {
    const [value, setValue] = useState(initial)
    return (
      <SearchField
        label="Szukaj stacji"
        value={value}
        onChange={setValue}
        placeholder="Nazwa lub znak wywoławczy"
        hideLabel={hideLabel}
      />
    )
  }

  it('associates a visible label with a search input and updates immediately', () => {
    const onChange = vi.fn()

    render(
      <SearchField
        label="Szukaj stacji"
        value=""
        onChange={onChange}
        placeholder="Wpisz nazwę"
        id="station-search"
      />,
    )

    const input = screen.getByLabelText('Szukaj stacji')
    expect(input).toHaveAttribute('type', 'search')
    expect(input).toHaveAttribute('id', 'station-search')
    expect(input).toHaveAttribute('placeholder', 'Wpisz nazwę')
    expect(input).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
    expect(input.className).not.toMatch(/\bw-(?:48|52|64)\b/)
    expect(screen.getByText('Szukaj stacji')).not.toHaveClass('sr-only')

    fireEvent.change(input, { target: { value: 'abc' } })
    expect(onChange).toHaveBeenCalledTimes(1)
    expect(onChange).toHaveBeenCalledWith('abc')
  })

  it('preserves controlled input value and supports a visually hidden label', async () => {
    const user = userEvent.setup()

    render(<ControlledSearch hideLabel />)

    const input = screen.getByLabelText('Szukaj stacji')
    const label = screen.getByText('Szukaj stacji')
    expect(label).toHaveClass('sr-only')
    expect(input).toHaveAttribute('type', 'search')

    await user.type(input, 'Radio Zet')
    expect(input).toHaveValue('Radio Zet')
  })
})

describe('MetricList', () => {
  it('renders a definition list with labels, ReactNode values, hints, and column variants', () => {
    const { container, rerender } = render(
      <MetricList
        items={[
          { label: 'Stacje', value: <strong>120</strong>, hint: 'aktywne' },
          { label: 'Kanały', value: '340' },
        ]}
      />,
    )

    const list = container.querySelector('dl')
    expect(list).not.toBeNull()
    expect(list).toHaveClass('grid', 'grid-cols-1', 'sm:grid-cols-2')
    expect(screen.getAllByRole('term').map((term) => term.textContent)).toEqual([
      'Stacje',
      'Kanały',
    ])
    const definitions = screen.getAllByRole('definition')
    expect(definitions).toHaveLength(2)
    expect(definitions[0]).toHaveTextContent('120')
    expect(definitions[0]).toHaveTextContent('aktywne')
    expect(definitions[1]).toHaveTextContent('340')

    rerender(
      <MetricList
        columns={3}
        items={[{ label: 'A', value: '1' }]}
      />,
    )
    expect(container.querySelector('dl')).toHaveClass(
      'sm:grid-cols-2',
      'lg:grid-cols-3',
    )

    rerender(
      <MetricList
        columns={1}
        items={[{ label: 'A', value: '1' }]}
      />,
    )
    expect(container.querySelector('dl')).toHaveClass('grid-cols-1')
    expect(container.querySelector('dl')?.className).not.toContain(
      'sm:grid-cols-2',
    )
  })
})

describe('StatusBadge', () => {
  it('wraps Badge with semantic tones and an optional role', () => {
    const { rerender } = render(
      <StatusBadge tone="success" role="status">
        Połączone
      </StatusBadge>,
    )

    const badge = screen.getByRole('status')
    expect(badge).toHaveTextContent('Połączone')
    expect(badge).toHaveAttribute('data-slot', 'badge')
    expect(badge).toHaveAttribute('data-variant', 'success')

    const tones = [
      ['neutral', 'secondary'],
      ['success', 'success'],
      ['warning', 'warning'],
      ['danger', 'destructive'],
      ['info', 'info'],
    ] as const

    for (const [tone, variant] of tones) {
      rerender(<StatusBadge tone={tone}>Etykieta</StatusBadge>)
      expect(screen.getByText('Etykieta')).toHaveAttribute(
        'data-variant',
        variant,
      )
    }

    rerender(<StatusBadge>Domyślny</StatusBadge>)
    expect(screen.getByText('Domyślny')).toHaveAttribute(
      'data-variant',
      'secondary',
    )
  })
})
