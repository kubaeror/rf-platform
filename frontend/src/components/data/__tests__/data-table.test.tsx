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

function makeRect(width: number): DOMRect {
  return {
    x: 0,
    y: 0,
    top: 0,
    left: 0,
    right: width,
    bottom: 300,
    width,
    height: 300,
    toJSON: () => ({}),
  } as DOMRect
}

function installContainerWidth(initialWidth: number) {
  let currentWidth = initialWidth
  const observers = new Set<{
    callback: ResizeObserverCallback
    targets: Set<Element>
  }>()

  const getBoundingClientRect = vi
    .spyOn(HTMLElement.prototype, 'getBoundingClientRect')
    .mockImplementation(() => makeRect(currentWidth))

  class ResizeObserverMock {
    private readonly entry: {
      callback: ResizeObserverCallback
      targets: Set<Element>
    }

    constructor(callback: ResizeObserverCallback) {
      this.entry = { callback, targets: new Set() }
      observers.add(this.entry)
    }

    observe(target: Element) {
      this.entry.targets.add(target)
    }

    unobserve(target: Element) {
      this.entry.targets.delete(target)
    }

    disconnect() {
      this.entry.targets.clear()
      observers.delete(this.entry)
    }
  }

  vi.stubGlobal('ResizeObserver', ResizeObserverMock)

  return {
    getBoundingClientRect,
    setWidth(nextWidth: number) {
      currentWidth = nextWidth
      act(() => {
        for (const observer of [...observers]) {
          const entries = [...observer.targets].map(
            (target) =>
              ({
                target,
                contentRect: makeRect(nextWidth),
                borderBoxSize: [],
                contentBoxSize: [],
                devicePixelContentBoxSize: [],
              }) as unknown as ResizeObserverEntry,
          )
          if (entries.length > 0) {
            observer.callback(entries, {} as ResizeObserver)
          }
        }
      })
    },
  }
}

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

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

function installViewportMedia(initialWidth: number) {
  let width = initialWidth
  const queries = new Map<
    string,
    { listeners: Set<(event: MediaQueryListEvent) => void> }
  >()

  function matchesFor(query: string): boolean {
    const maxWidth = /^\(max-width: (-?\d+(?:\.\d+)?)px\)$/.exec(query)
    return maxWidth ? width <= Number(maxWidth[1]) : false
  }

  function entryFor(query: string) {
    let entry = queries.get(query)
    if (!entry) {
      entry = { listeners: new Set() }
      queries.set(query, entry)
    }
    return entry
  }

  const matchMedia = vi.fn((query: string) => {
    const entry = entryFor(query)
    return {
      get matches() {
        return matchesFor(query)
      },
      media: query,
      onchange: null,
      addEventListener: vi.fn(
        (event: string, listener: (event: MediaQueryListEvent) => void) => {
          if (event === 'change') {
            entry.listeners.add(listener)
          }
        },
      ),
      removeEventListener: vi.fn(
        (event: string, listener: (event: MediaQueryListEvent) => void) => {
          if (event === 'change') {
            entry.listeners.delete(listener)
          }
        },
      ),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(() => false),
    }
  })
  vi.stubGlobal('matchMedia', matchMedia)

  return {
    matchMedia,
    setWidth(nextWidth: number) {
      width = nextWidth
      act(() => {
        for (const [query, entry] of queries) {
          for (const listener of [...entry.listeners]) {
            listener({
              matches: matchesFor(query),
              media: query,
            } as MediaQueryListEvent)
          }
        }
      })
    },
  }
}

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

describe('DataTable container width', () => {
  it('renders cards for a narrow container even when the viewport is desktop', () => {
    installMatchMedia(false)
    installContainerWidth(400)

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        caption="Stacje testowe"
        rowTestId={(row) => `card-${row.id}`}
        rowAttributes={(row) => ({ 'data-row-id': row.id })}
      />,
    )

    expect(screen.queryByRole('table')).not.toBeInTheDocument()
    const wrapper = document.querySelector('[data-slot="data-table"]')
    expect(wrapper).toHaveAttribute('data-mode', 'cards')

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    expect(first).toHaveAttribute('data-testid', 'card-1')
    expect(first).toHaveAttribute('data-row-id', '1')
    expect(within(first).getByText('Alpha')).toBeInTheDocument()
    expect(within(first).getByText('Bazowa')).toBeInTheDocument()
    expect(within(first).queryByText('Warszawa')).not.toBeInTheDocument()
  })

  it('keeps the table for a wide container and preserves grouping, ariaSort and row attributes', () => {
    installMatchMedia(false)
    installContainerWidth(1200)
    const columns: DataTableColumn<Row>[] = makeColumns().map((column) =>
      column.id === 'name' ? { ...column, ariaSort: 'ascending' } : column,
    )

    render(
      <DataTable
        rows={[]}
        groups={[
          {
            key: 'active',
            label: 'Aktywne',
            rows: [ROWS[0]],
            testId: 'group-active',
            headingTestId: 'group-active-heading',
            attributes: { 'data-group': 'active' },
          },
        ]}
        columns={columns}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        caption="Stacje testowe"
        rowTestId={(row) => `row-${row.id}`}
        rowAttributes={(row) => ({ 'data-row-id': row.id })}
      />,
    )

    const table = screen.getByRole('table', { name: 'Lista stacji' })
    expect(table.querySelector('caption')).toHaveTextContent('Stacje testowe')
    expect(screen.getByRole('columnheader', { name: 'Nazwa' })).toHaveAttribute(
      'aria-sort',
      'ascending',
    )
    expect(screen.getByTestId('group-active')).toHaveAttribute(
      'data-group',
      'active',
    )
    expect(screen.getByTestId('group-active-heading')).toHaveTextContent(
      'Aktywne',
    )
    const row = screen.getByTestId('row-1')
    expect(row).toHaveAttribute('data-row-id', '1')
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })

  it('switches between table and cards when the container width changes', () => {
    installMatchMedia(false)
    const container = installContainerWidth(900)

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()

    container.setWidth(400)
    expect(screen.getByRole('list', { name: 'Lista stacji' })).toBeInTheDocument()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()

    container.setWidth(900)
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()
    expect(screen.queryByRole('list')).not.toBeInTheDocument()
  })

  it('honors a custom container breakpoint', () => {
    installMatchMedia(false)
    installContainerWidth(600)

    const { rerender } = render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        breakpoint={500}
      />,
    )
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()

    rerender(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        breakpoint={700}
      />,
    )
    expect(screen.getByRole('list', { name: 'Lista stacji' })).toBeInTheDocument()
  })

  it('falls back to the viewport media query when ResizeObserver is unavailable', () => {
    vi.stubGlobal('ResizeObserver', undefined)
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(
      makeRect(400),
    )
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

  it('defaults to the desktop table when both ResizeObserver and matchMedia are unavailable', () => {
    vi.stubGlobal('ResizeObserver', undefined)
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

  it('honors a custom breakpoint for the viewport fallback when ResizeObserver is unavailable', () => {
    vi.stubGlobal('ResizeObserver', undefined)
    vi.spyOn(HTMLElement.prototype, 'getBoundingClientRect').mockReturnValue(
      makeRect(400),
    )
    const media = installViewportMedia(520)

    const { rerender } = render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        breakpoint={600}
      />,
    )

    expect(media.matchMedia).toHaveBeenCalledWith('(max-width: 599px)')
    expect(media.matchMedia).not.toHaveBeenCalledWith('(max-width: 767px)')
    expect(screen.getByRole('list', { name: 'Lista stacji' })).toBeInTheDocument()

    act(() => {
      media.setWidth(700)
    })
    expect(screen.getByRole('table', { name: 'Lista stacji' })).toBeInTheDocument()

    rerender(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        breakpoint={800}
      />,
    )
    expect(media.matchMedia).toHaveBeenCalledWith('(max-width: 799px)')
    expect(screen.getByRole('list', { name: 'Lista stacji' })).toBeInTheDocument()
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

  it('uses a semantic card action button without nesting block content in buttons', async () => {
    installMatchMedia(false)
    installContainerWidth(400)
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

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    const trigger = within(first).getByRole('button', {
      name: 'Otwórz szczegóły: Alpha',
    })

    expect(trigger.tagName).toBe('BUTTON')
    expect(trigger).toHaveAttribute('type', 'button')
    expect(trigger).toHaveClass(
      'pointer-coarse:min-h-11',
      'focus-visible:ring-3',
    )
    expect(trigger.querySelector('div, dl, p, ul, li')).toBeNull()
    expect(first.querySelector('dl')?.closest('button')).toBeNull()
    expect(screen.getByText('Alpha').closest('button')).toBeNull()
    for (const button of screen.getAllByRole('button')) {
      expect(button.querySelector('div, dl')).toBeNull()
    }
    const labelledBy = trigger.getAttribute('aria-labelledby')
    expect(labelledBy).toBeTruthy()
    for (const id of labelledBy?.split(' ') ?? []) {
      expect(document.getElementById(id)).not.toBeNull()
    }

    await user.click(trigger)
    expect(onRowClick).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenLastCalledWith(ROWS[0])

    // Pointer clicks on the card body still work via the card click fallback.
    await user.click(within(first).getByText('Alpha'))
    expect(onRowClick).toHaveBeenCalledTimes(2)

    trigger.focus()
    await user.keyboard('{Enter}')
    expect(onRowClick).toHaveBeenCalledTimes(3)
    await user.keyboard(' ')
    expect(onRowClick).toHaveBeenCalledTimes(4)

    const action = within(first).getByRole('button', { name: 'Otwórz Alpha' })
    await user.click(action)
    expect(onAction).toHaveBeenCalledTimes(1)
    expect(onRowClick).toHaveBeenCalledTimes(4)

    action.focus()
    await user.keyboard('{Enter}')
    expect(onAction).toHaveBeenCalledTimes(2)
    expect(onRowClick).toHaveBeenCalledTimes(4)
  })

  it('isolates pointer and click handling for role and contenteditable controls on clickable cards', async () => {
    installMatchMedia(false)
    installContainerWidth(400)
    const user = userEvent.setup()
    const onRowClick = vi.fn()
    const onRoleButton = vi.fn()
    const onRoleLink = vi.fn()
    const onEditable = vi.fn()

    const columns: DataTableColumn<Row>[] = [
      { id: 'name', header: 'Nazwa', cell: (row) => row.name, mobile: 'title' },
      {
        id: 'controls',
        header: 'Sterowanie',
        mobile: 'body',
        cell: (row) => (
          <div className="flex flex-wrap items-center gap-2">
            <span
              role="button"
              tabIndex={0}
              onClick={(event) => {
                event.preventDefault()
                onRoleButton(row)
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault()
                  onRoleButton(row)
                }
              }}
            >
              Akcja
            </span>
            <span
              role="link"
              tabIndex={0}
              onClick={(event) => {
                event.preventDefault()
                onRoleLink(row)
              }}
              onKeyDown={(event) => {
                if (event.key === 'Enter') {
                  event.preventDefault()
                  onRoleLink(row)
                }
              }}
            >
              Szczegóły
            </span>
            <div
              role="textbox"
              aria-label="Notatka"
              tabIndex={0}
              contentEditable
              suppressContentEditableWarning
              onClick={() => onEditable(row)}
              onKeyDown={() => {}}
            >
              Notatka
            </div>
          </div>
        ),
      },
    ]

    render(
      <DataTable
        rows={ROWS}
        columns={columns}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        onRowClick={onRowClick}
      />,
    )

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    const content = within(first)
      .getByRole('button', { name: 'Akcja' })
      .closest('[class~="pointer-events-none"]')
    expect(content?.className).toContain(
      '[&_[role=button]]:pointer-events-auto',
    )
    expect(content?.className).toContain('[&_[role=link]]:pointer-events-auto')
    expect(content?.className).toContain(
      '[&_[contenteditable=true]]:pointer-events-auto',
    )

    await user.click(within(first).getByRole('button', { name: 'Akcja' }))
    expect(onRoleButton).toHaveBeenCalledTimes(1)
    expect(onRowClick).not.toHaveBeenCalled()

    await user.click(within(first).getByRole('link', { name: 'Szczegóły' }))
    expect(onRoleLink).toHaveBeenCalledTimes(1)
    expect(onRowClick).not.toHaveBeenCalled()

    await user.click(within(first).getByText('Notatka'))
    expect(onEditable).toHaveBeenCalledTimes(1)
    expect(onRowClick).not.toHaveBeenCalled()

    await user.click(within(first).getByText('Alpha'))
    expect(onRowClick).toHaveBeenCalledTimes(1)
  })

  it('omits clickable wrappers and generated ids from non-clickable cards', () => {
    installMatchMedia(true)

    render(
      <DataTable
        rows={ROWS}
        columns={makeColumns()}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
      />,
    )

    const list = screen.getByRole('list', { name: 'Lista stacji' })
    const first = within(list).getAllByRole('listitem')[0] as HTMLElement
    const title = first.querySelector('[data-slot="data-table-card-title"]')
    expect(title).not.toHaveAttribute('id')
    expect(first.querySelector('[id*="-hint"]')).not.toBeInTheDocument()
    const content = title?.parentElement?.parentElement
    expect(content).toHaveClass('flex', 'min-w-0', 'flex-col', 'gap-2')
    expect(content).not.toHaveClass('pointer-events-none')
  })

  it('gives clickable cards a fallback accessible name when no title column exists', () => {
    installMatchMedia(false)
    installContainerWidth(400)

    render(
      <DataTable
        rows={ROWS}
        columns={[
          { id: 'city', header: 'Miasto', cell: (row) => row.city, mobile: 'meta' },
        ]}
        rowKey={(row) => row.id}
        ariaLabel="Lista stacji"
        onRowClick={() => {}}
      />,
    )

    expect(
      screen.getByRole('button', {
        name: 'Otwórz szczegóły: Lista stacji — wiersz 1',
      }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('button', {
        name: 'Otwórz szczegóły: Lista stacji — wiersz 2',
      }),
    ).toBeInTheDocument()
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
    installMatchMedia(false)
    installContainerWidth(400)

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
