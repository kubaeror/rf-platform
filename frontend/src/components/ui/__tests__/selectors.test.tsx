import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { beforeAll, describe, expect, it, vi } from 'vitest'

import { renderWithProviders } from '@/test/render'

import { Button } from '../button'
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from '../dropdown-menu'
import { SegmentedControl } from '../segmented-control'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '../select'
import { Tooltip, TooltipContent, TooltipTrigger } from '../tooltip'

beforeAll(() => {
  // Radix Select and DropdownMenu use pointer-capture and scroll APIs that
  // jsdom lacks.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

const SEGMENT_OPTIONS = [
  { value: 'stations', label: 'Stacje' },
  { value: 'live', label: 'Live' },
  { value: 'scanner', label: 'Skaner', disabled: true },
  { value: 'los', label: 'LOS' },
] as const

type SegmentValue = (typeof SEGMENT_OPTIONS)[number]['value']

function SegmentedExample() {
  const [value, setValue] = useState<SegmentValue>('stations')

  return (
    <SegmentedControl
      value={value}
      onValueChange={setValue}
      options={SEGMENT_OPTIONS}
      ariaLabel="Widok panelu"
    />
  )
}

describe('SegmentedControl', () => {
  it('renders an accessible radio group with roving tabindex and coarse touch targets', async () => {
    const user = userEvent.setup()

    render(<SegmentedExample />)

    const group = screen.getByRole('radiogroup', { name: 'Widok panelu' })
    expect(group).toHaveClass('flex-wrap', 'max-w-full')

    const stations = within(group).getByRole('radio', { name: 'Stacje' })
    const live = within(group).getByRole('radio', { name: 'Live' })
    const scanner = within(group).getByRole('radio', { name: 'Skaner' })
    const los = within(group).getByRole('radio', { name: 'LOS' })

    expect(stations).toBeChecked()
    expect(stations).toHaveAttribute('tabindex', '0')
    expect(live).not.toBeChecked()
    expect(live).toHaveAttribute('tabindex', '-1')
    expect(scanner).toBeDisabled()
    expect(los).toHaveAttribute('tabindex', '-1')

    for (const option of [stations, live, scanner, los]) {
      expect(option).toHaveClass(
        'pointer-coarse:min-h-11',
        'pointer-coarse:min-w-11',
      )
    }

    await user.click(live)
    expect(live).toBeChecked()
    expect(stations).not.toBeChecked()
    expect(live).toHaveAttribute('tabindex', '0')
  })

  it('supports arrow keys with wrapping, skipping disabled options and Home/End', async () => {
    const user = userEvent.setup()

    render(<SegmentedExample />)

    const stations = screen.getByRole('radio', { name: 'Stacje' })
    const live = screen.getByRole('radio', { name: 'Live' })
    const los = screen.getByRole('radio', { name: 'LOS' })

    stations.focus()
    await user.keyboard('{ArrowRight}')
    expect(live).toHaveFocus()
    expect(live).toBeChecked()

    await user.keyboard('{ArrowDown}')
    expect(los).toHaveFocus()
    expect(los).toBeChecked()

    await user.keyboard('{ArrowRight}')
    expect(stations).toHaveFocus()
    expect(stations).toBeChecked()

    await user.keyboard('{ArrowLeft}')
    expect(los).toHaveFocus()
    expect(los).toBeChecked()

    await user.keyboard('{Home}')
    expect(stations).toHaveFocus()
    expect(stations).toBeChecked()

    await user.keyboard('{End}')
    expect(los).toHaveFocus()
    expect(los).toBeChecked()

    await user.keyboard('{ArrowUp}')
    expect(live).toHaveFocus()
    expect(live).toBeChecked()
  })
})

function SelectExample({ rootSize }: { rootSize?: 'sm' | 'md' }) {
  const [value, setValue] = useState('alfa')

  return (
    <div>
      <Select value={value} onValueChange={setValue} size={rootSize}>
        <SelectTrigger
          aria-label="Wybór"
          aria-invalid="true"
          size={rootSize ? undefined : 'sm'}
        >
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="alfa">Alfa</SelectItem>
          <SelectItem value="beta">Beta</SelectItem>
          <SelectItem value="gamma">Gamma</SelectItem>
        </SelectContent>
      </Select>
      <output data-testid="selected-value">{value}</output>
    </div>
  )
}

describe('Select', () => {
  it('exposes size, invalid state and coarse touch target on the trigger', () => {
    const { rerender } = render(<SelectExample />)

    let trigger = screen.getByRole('combobox', { name: 'Wybór' })
    expect(trigger).toHaveAttribute('data-size', 'sm')
    expect(trigger).toHaveAttribute('aria-invalid', 'true')
    expect(trigger).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )

    rerender(<SelectExample rootSize="md" />)
    trigger = screen.getByRole('combobox', { name: 'Wybór' })
    expect(trigger).toHaveAttribute('data-size', 'md')
  })

  it('opens with the keyboard and selects an option with arrow keys and Enter', async () => {
    const user = userEvent.setup()

    render(<SelectExample rootSize="md" />)

    const trigger = screen.getByRole('combobox', { name: 'Wybór' })
    trigger.focus()
    await user.keyboard('{ArrowDown}')

    const listbox = await screen.findByRole('listbox')
    const options = within(listbox).getAllByRole('option')
    expect(options.map((option) => option.textContent)).toEqual([
      'Alfa',
      'Beta',
      'Gamma',
    ])

    await user.keyboard('{ArrowDown}{Enter}')

    await waitFor(() => {
      expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('selected-value')).toHaveTextContent('beta')
    expect(trigger).toHaveFocus()
  })

  it('supports Space to open and Escape to close without changing the value', async () => {
    const user = userEvent.setup()

    render(<SelectExample />)

    const trigger = screen.getByRole('combobox', { name: 'Wybór' })
    trigger.focus()
    await user.keyboard(' ')

    await screen.findByRole('listbox')
    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    })
    expect(screen.getByTestId('selected-value')).toHaveTextContent('alfa')
  })
})

describe('DropdownMenu', () => {
  it('gives items coarse touch targets and token-based focus styles', async () => {
    const user = userEvent.setup()
    const onSelect = vi.fn()

    render(
      <DropdownMenu>
        <DropdownMenuTrigger asChild>
          <Button>Menu użytkownika</Button>
        </DropdownMenuTrigger>
        <DropdownMenuContent>
          <DropdownMenuItem onSelect={onSelect}>Edytuj</DropdownMenuItem>
        </DropdownMenuContent>
      </DropdownMenu>,
    )

    await user.click(screen.getByRole('button', { name: 'Menu użytkownika' }))

    const item = await screen.findByRole('menuitem', { name: 'Edytuj' })
    expect(item).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
      'focus:bg-accent',
      'focus:text-accent-foreground',
    )

    await user.click(item)
    expect(onSelect).toHaveBeenCalledTimes(1)
  })
})

describe('TooltipProvider', () => {
  it('shows a tooltip through the root provider mounted by the test harness', async () => {
    const user = userEvent.setup()

    renderWithProviders(
      <Tooltip>
        <TooltipTrigger asChild>
          <Button>Pomoc</Button>
        </TooltipTrigger>
        <TooltipContent>Krótka podpowiedź</TooltipContent>
      </Tooltip>,
    )

    const trigger = screen.getByRole('button', { name: 'Pomoc' })
    await user.hover(trigger)

    expect(await screen.findByRole('tooltip')).toHaveTextContent(
      'Krótka podpowiedź',
    )
  })

  it('is mounted once at the application root in main.tsx', () => {
    const mainSource = readFileSync(
      resolve(
        dirname(fileURLToPath(import.meta.url)),
        '../../../main.tsx',
      ),
      'utf8',
    )

    expect(mainSource).toContain('TooltipProvider')
    expect(mainSource.match(/<TooltipProvider\b/g)).toHaveLength(1)
  })
})
