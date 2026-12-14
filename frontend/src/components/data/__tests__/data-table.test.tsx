import { act, fireEvent, render, screen, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { Button } from '@/components/ui/button'

import { DataTable, type DataTableColumn } from '../data-table'

interface Row {
  id: string
  name: string
  status: string
  role: string
  city: string
}

const ROWS: Row[] = [
  { id: '1', name: 'Alpha', status: 'Aktywna', role: 'Bazowa', city: 'Warszawa' },
  { id: '2', name: 'Beta', status: 'Wygasła', role: 'Mobilna', city: 'Kraków' },
]

function makeColumns(
  onAction: (row: Row) => void = vi.fn(),
): DataTableColumn<Row>[] {
  return [
    { id: 'name', header: 'Nazwa', cell: (row) => row.name, mobile: 'title' },
    {
      id: 'status',
      header: 'Status',
      cell: (row) => row.status,
      mobile: 'meta',
    },
    {
      id: 'role',
      header: 'Rola',
      cell: (row) => row.role,
      mobile: 'body',
      align: 'center',
    },
    {
      id: 'city',
      header: 'Miasto',
      cell: (row) => row.city,
      mobile: 'hidden',
    },
    {
      id: 'actions',
      header: 'Akcje',
      cell: (row) => (
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => onAction(row)}
        >
          {`Otwórz ${row.name}`}
        </Button>
      ),
      mobile: 'actions',
      align: 'right',
    },
  ]
}

function installMatchMedia(initialMobile: boolean) {
  const listeners = new Set<(event: MediaQueryListEvent) => void>()
  const mediaQuery = {
    matches: initialMobile,
    media: '(max-width: 767px)',
    onchange: null,
    addEventListener: vi.fn((event: string, listener: (event: MediaQueryListEvent) => void) => {
      if (event === 'change') {
        listeners.add(listener)
      }
    }),
    removeEventListener: vi.fn((event: string, listener: (event: MediaQueryListEvent) => void) => {
      if (event === 'change') {
        listeners.delete(listener)
      }
    }),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(() => false),
  }
  const matchMedia = vi.fn(() => mediaQuery)
  vi.stubGlobal('matchMedia', matchMedia)

  return {
    matchMedia,
    mediaQuery,
    setMobile(mobile: boolean) {
      mediaQuery.matches = mobile
      for (const listener of [...listeners]) {
        listener({
          matches: mobile,
          media: mediaQuery.media,
        } as MediaQueryListEvent)
      }
    },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('DataTable desktop', () => {
  it('renders a semantic table with caption, column scopes, alignment, and wrapping cells', () => {
    vi.stubGlobal('matchMedia', undefined)
    const onAction = vi.fn()

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns(onAction)}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        caption="Stacje testowe"
      />,
    )

    const table = screen.getByRole('table', { name: 'Lista stacji' })
    expect(table.querySelector('caption')).toHaveTextContent('Stacje testowe')

    const headers = screen.getAllByRole('columnheader')
    expect(headers.map((header) => header.textContent)).toEqual([
      'Nazwa',
      'Status',
      'Rola',
      'Miasto',
      'Akcje',
    ])
    for (const header of headers) {
      expect(header).toHaveAttribute('scope', 'col')
    }

    const roleHeader = headers.find((header) => header.textContent === 'Rola')
    expect(roleHeader).toHaveClass('text-center')
    const actionsHeader = headers.find((header) => header.textContent === 'Akcje')
    expect(actionsHeader).toHaveClass('text-right')

    const cells = screen.getAllByRole('cell')
    expect(cells).toHaveLength(ROWS.length * 5)
    const roleCell = cells.find((cell) => cell.textContent === 'Bazowa')
    expect(roleCell).toHaveClass('text-center', 'whitespace-normal', 'break-words')
    const actionsCell = cells.find((cell) =>
      cell.textContent?.includes('Otwórz Alpha'),
    )
    expect(actionsCell).toHaveClass('text-right')

    expect(table.parentElement).toHaveClass('max-w-full', 'overflow-x-auto')
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })

  it('defaults to the desktop table when matchMedia is unavailable', () => {
    vi.stubGlobal('matchMedia', undefined)
    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })

  it('renders the provided empty node or a default empty state without a table', () => {
    vi.stubGlobal('matchMedia', undefined)
    const { rerender } = render(
      <DataTable
        rows={[]}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Pusta lista"
        empty={<p>Brak wyników</p>}
      />,
    )

    expect(screen.getByText('Brak wyników')).toBeInTheDocument()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    rerender(
      <DataTable
        rows={[]}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Pusta lista"
      />,
    )
    expect(screen.getByRole('status')).toHaveTextContent('Brak danych')
  })

  it('makes clickable rows keyboard operable and ignores nested button clicks', async () => {
    vi.stubGlobal('matchMedia', undefined)
    const user = userEvent.setup()
    const onRowClick = vi.fn()
    const onAction = vi.fn()

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns(onAction)}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        onRowClick={onRowClick}
      />,
    )

    const rows = screen.getAllByRole('row')
    const firstRow = rows[1] as HTMLElement
    expect(firstRow).toHaveAttribute('tabindex', '0')

    await user.click(screen.getByText('Alpha'))
    expect(onRowClick).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenLastCalledWith(ROWS[0])

    await user.click(screen.getByRole('button', { name: 'Otwórz Alpha' }))
    expect(onAction).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenCalledTimes(1)

    firstRow.focus()
    await user.keyboard('{Enter}')
    expect(onRowClick).toHaveBeenCalledTimes(2)

    fireEvent.keyDown(firstRow, { key: ' ' })
    expect(onRowClick).toHaveBeenCalledTimes(3)

    const actionButton = screen.getByRole('button', { name: 'Otwórz Beta' })
    actionButton.focus()
    await user.keyboard('{Enter}')
    expect(onAction).toHaveBeenCalledTimes(2)
    expect(onRowClick).toHaveBeenCalledTimes(3)
  })
})

describe('DataTable mobile', () => {
  it('uses matchMedia, renders cards with priorities, and hides hidden columns', () => {
    const media = installMatchMedia(true)
    const onAction = vi.fn()

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns(onAction)}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )

    expect(media.matchMedia).toHaveBeenCalledWith('(max-width: 767px)')
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const items = within(list).getAllByRole('listitem')
    expect(items).toHaveLength(2)

    const first = items[0] as HTMLElement
    expect(within(first).getByText('Alpha')).toBeInTheDocument()
    expect(within(first).getByText('Aktywna')).toBeInTheDocument()
    expect(within(first).getByText('Rola')).toBeInTheDocument()
    expect(within(first).getByText('Bazowa')).toBeInTheDocument()
    expect(within(first).queryByText('Warszawa')).not.toBeInTheDocument()
    expect(
      within(first).getByRole('button', { name: 'Otwórz Alpha' }),
    ).toBeInTheDocument()
    expect(first.querySelector('dl')).not.toBeNull()

    const action = within(first).getByRole('button', { name: 'Otwórz Alpha' })
    expect(action).toHaveClass(
      'pointer-coarse:min-h-11',
      'pointer-coarse:min-w-11',
    )
  })

  it('makes cards keyboard operable via a real button and avoids nested action double-firing', async () => {
    installMatchMedia(true)
    const user = userEvent.setup()
    const onRowClick = vi.fn()
    const onAction = vi.fn()

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns(onAction)}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        onRowClick={onRowClick}
      />,
    )

    const cardButton = screen.getByText('Alpha').closest('button')
    expect(cardButton).not.toBeNull()
    expect(cardButton).toHaveClass('pointer-coarse:min-h-11')

    await user.click(cardButton as HTMLButtonElement)
    expect(onRowClick).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenLastCalledWith(ROWS[0])

    cardButton?.focus()
    await user.keyboard('{Enter}')
    expect(onRowClick).toHaveBeenCalledTimes(2)
    await user.keyboard(' ')
    expect(onRowClick).toHaveBeenCalledTimes(3)

    await user.click(screen.getByRole('button', { name: 'Otwórz Alpha' }))
    expect(onAction).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenCalledTimes(3)
  })

  it('switches between table and cards when the media query changes', () => {
    const media = installMatchMedia(false)

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()

    act(() => {
      media.setMobile(true)
    })
    expect(screen.getByRole('list', { name: 'Lista stacji' })).toBeInTheDocument()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    act(() => {
      media.setMobile(false)
    })
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()
  })

  it('keeps the table when mobileMode is explicitly set to table', () => {
    installMatchMedia(true)

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        mobileMode="table"
      />,
    )

    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })

  it('supports columns without explicit mobile priorities by using the first as title', () => {
    installMatchMedia(true)

    render(
      <DataTable
        rows={ROWS}
        columns={[
          { id: 'name', header: 'Nazwa', cell: (row) => row.name },
          { id: 'city', header: 'Miasto', cell: (row) => row.city },
        ]}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    expect(within(first).getByText('Alpha')).toBeInTheDocument()
    expect(within(first).getByText('Miasto')).toBeInTheDocument()
    expect(within(first).getByText('Warszawa')).toBeInTheDocument()
  })

  it('does not promote an unspecified column to title when a title column exists', () => {
    installMatchMedia(true)

    render(
      <DataTable
        rows={ROWS}
        columns={[
          { id: 'name', header: 'Nazwa', cell: (row) => row.name, mobile: 'title' },
          { id: 'city', header: 'Miasto', cell: (row) => row.city },
        ]}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    expect(first.querySelectorAll('[data-slot="data-table-card-title"]')).toHaveLength(1)
    expect(within(first).getByText('Miasto')).toBeInTheDocument()
  })
})
