import {
  Fragment,
  useCallback,
  useSyncExternalStore,
  type KeyboardEvent as ReactKeyboardEvent,
  type MouseEvent as ReactMouseEvent,
  type ReactNode,
} from 'react'

import { cn } from '@/lib/utils'

import { EmptyState } from './empty-state'

export type DataTableAlign = 'left' | 'center' | 'right'
export type DataTableMobilePriority =
  | 'title'
  | 'meta'
  | 'body'
  | 'hidden'
  | 'actions'
export type DataTableMobileMode = 'cards' | 'table'

export interface DataTableColumn<T> {
  id: string
  header: ReactNode
  cell: (row: T) => ReactNode
  align?: DataTableAlign
  mobile?: DataTableMobilePriority
  className?: string
  /** Optional `aria-sort` on the desktop column header. */
  ariaSort?: 'ascending' | 'descending' | 'none'
}

export interface DataTableGroup<T> {
  key: string
  label: ReactNode
  rows: readonly T[]
  /** Optional wrapper `data-testid` for the desktop row group. */
  testId?: string
  /** Optional `data-testid` for the group heading. */
  headingTestId?: string
  /** Optional data attributes applied to both the group and its heading. */
  attributes?: Record<string, string>
}

export interface DataTableProps<T> {
  rows: readonly T[]
  columns: readonly DataTableColumn<T>[]
  rowKey: (row: T, index: number) => string | number
  /** Optional stable `data-testid` applied to each row/card. */
  rowTestId?: (row: T, index: number) => string
  /** Optional extra data attributes applied to each row/card. */
  rowAttributes?: (row: T, index: number) => Record<string, string>
  /** Optional row groups with headings; keeps one shared table header. */
  groups?: readonly DataTableGroup<T>[]
  ariaLabel: string
  /** `cards` (default) swaps to a card list below 768px; `table` keeps the table. */
  mobileMode?: DataTableMobileMode
  caption?: ReactNode
  onRowClick?: (row: T) => void
  empty?: ReactNode
  className?: string
}

const MOBILE_QUERY = '(max-width: 767px)'

const ALIGN_CLASS: Record<DataTableAlign, string> = {
  left: 'text-left',
  center: 'text-center',
  right: 'text-right',
}

function getServerSnapshot(): boolean {
  return false
}

function getMediaSnapshot(query: string): boolean {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return false
  }

  return window.matchMedia(query).matches
}

function subscribeToMediaQuery(
  query: string,
  onChange: () => void,
): () => void {
  if (typeof window === 'undefined' || typeof window.matchMedia !== 'function') {
    return () => {}
  }

  const mediaQuery = window.matchMedia(query)

  if (typeof mediaQuery.addEventListener === 'function') {
    mediaQuery.addEventListener('change', onChange)
    return () => {
      mediaQuery.removeEventListener('change', onChange)
    }
  }

  if (typeof mediaQuery.addListener === 'function') {
    mediaQuery.addListener(onChange)
    return () => {
      mediaQuery.removeListener(onChange)
    }
  }

  return () => {}
}

/**
 * Subscribe to a CSS media query. MatchMedia-unavailable environments (SSR,
 * jsdom without a stub) default to desktop.
 */
export function useMediaQuery(query: string): boolean {
  const subscribe = useCallback(
    (onChange: () => void) => subscribeToMediaQuery(query, onChange),
    [query],
  )
  const getSnapshot = useCallback(() => getMediaSnapshot(query), [query])

  return useSyncExternalStore(subscribe, getSnapshot, getServerSnapshot)
}

function isInteractiveTarget(target: EventTarget | null): boolean {
  if (!(target instanceof Element)) {
    return false
  }

  return (
    target.closest(
      'a, button, input, select, textarea, label, summary, [role="button"], [role="link"], [contenteditable="true"]',
    ) !== null
  )
}

interface ResolvedMobileColumn<T> {
  column: DataTableColumn<T>
  priority: Exclude<DataTableMobilePriority, 'hidden'>
}

function resolveMobileColumns<T>(
  columns: readonly DataTableColumn<T>[],
): ResolvedMobileColumn<T>[] {
  const hasExplicitTitle = columns.some((column) => column.mobile === 'title')
  let defaultTitleAssigned = hasExplicitTitle
  const resolved: ResolvedMobileColumn<T>[] = []

  for (const column of columns) {
    if (column.mobile === 'hidden') {
      continue
    }

    if (column.mobile) {
      resolved.push({ column, priority: column.mobile })
      continue
    }

    if (!defaultTitleAssigned) {
      defaultTitleAssigned = true
      resolved.push({ column, priority: 'title' })
    } else {
      resolved.push({ column, priority: 'body' })
    }
  }

  return resolved
}

/**
 * Generic data table with semantic table markup on desktop and card lists
 * below 768px. Columns map their mobile priority to title/meta/body/actions.
 */
export function DataTable<T>({
  rows,
  columns,
  rowKey,
  rowTestId,
  rowAttributes,
  groups,
  ariaLabel,
  mobileMode = 'cards',
  caption,
  onRowClick,
  empty,
  className,
}: DataTableProps<T>) {
  const isMobileViewport = useMediaQuery(MOBILE_QUERY)
  const renderCards = mobileMode === 'cards' && isMobileViewport

  const grouped = groups !== undefined && groups.length > 0
  const visibleGroups = grouped
    ? groups.filter((group) => group.rows.length > 0)
    : []
  const totalRows = grouped
    ? visibleGroups.reduce((count, group) => count + group.rows.length, 0)
    : rows.length

  if (totalRows === 0) {
    return (
      <div
        data-slot="data-table"
        data-mode="empty"
        className={cn('w-full min-w-0 max-w-full', className)}
      >
        {empty ?? <EmptyState title="Brak danych" />}
      </div>
    )
  }

  if (renderCards) {
    const mobileColumns = resolveMobileColumns(columns)
    const titleColumns = mobileColumns.filter(
      (entry) => entry.priority === 'title',
    )
    const metaColumns = mobileColumns.filter(
      (entry) => entry.priority === 'meta',
    )
    const bodyColumns = mobileColumns.filter(
      (entry) => entry.priority === 'body',
    )
    const actionColumns = mobileColumns.filter(
      (entry) => entry.priority === 'actions',
    )

    function renderCard(row: T, index: number) {
      const cardContent = (
        <div className="flex min-w-0 flex-col gap-2">
          {titleColumns.length > 0 ? (
            <div className="flex min-w-0 flex-col gap-0.5">
              {titleColumns.map(({ column }) => (
                <div
                  key={column.id}
                  data-slot="data-table-card-title"
                  className="min-w-0 font-medium break-words"
                >
                  {column.cell(row)}
                </div>
              ))}
            </div>
          ) : null}

          {metaColumns.length > 0 ? (
            <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground">
              {metaColumns.map(({ column }) => (
                <span
                  key={column.id}
                  className="inline-flex min-w-0 flex-wrap items-baseline gap-1"
                >
                  <span className="sr-only">{column.header}:</span>
                  <span className="min-w-0 break-words">
                    {column.cell(row)}
                  </span>
                </span>
              ))}
            </div>
          ) : null}

          {bodyColumns.length > 0 ? (
            <dl className="grid min-w-0 grid-cols-1 gap-2">
              {bodyColumns.map(({ column }) => (
                <div key={column.id} className="min-w-0">
                  <dt className="text-xs text-muted-foreground">
                    {column.header}
                  </dt>
                  <dd className="min-w-0 break-words">
                    {column.cell(row)}
                  </dd>
                </div>
              ))}
            </dl>
          ) : null}
        </div>
      )

      return (
        <li
          key={rowKey(row, index)}
          {...(rowAttributes?.(row, index) ?? {})}
          data-testid={rowTestId?.(row, index)}
          data-slot="data-table-card"
          className="min-w-0 rounded-xl border border-border bg-card p-3 text-sm text-card-foreground"
        >
          {onRowClick ? (
            <button
              type="button"
              onClick={() => onRowClick(row)}
              className="pointer-coarse:min-h-11 flex w-full min-w-0 flex-col rounded-md text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              {cardContent}
            </button>
          ) : (
            cardContent
          )}

          {actionColumns.length > 0 ? (
            <div className="mt-3 flex min-w-0 flex-wrap items-center gap-2 border-t border-border pt-3">
              {actionColumns.map(({ column }) => (
                <div
                  key={column.id}
                  className={cn(
                    'flex min-w-0 flex-wrap items-center gap-2',
                    ALIGN_CLASS[column.align ?? 'left'],
                  )}
                >
                  {column.cell(row)}
                </div>
              ))}
            </div>
          ) : null}
        </li>
      )
    }

    return (
      <div
        data-slot="data-table"
        data-mode="cards"
        className={cn('w-full min-w-0 max-w-full', className)}
      >
        <ul
          aria-label={ariaLabel}
          data-slot="data-table-cards"
          className="flex min-w-0 flex-col gap-2"
        >
          {grouped
            ? visibleGroups.map((group) => (
                <Fragment key={group.key}>
                  <li
                    data-testid={group.testId}
                    {...(group.attributes ?? {})}
                    className="list-none"
                  >
                    <div
                      data-testid={group.headingTestId}
                      {...(group.attributes ?? {})}
                      className="min-w-0 font-semibold"
                    >
                      {group.label}
                    </div>
                  </li>
                  {group.rows.map((row, index) => renderCard(row, index))}
                </Fragment>
              ))
            : rows.map((row, index) => renderCard(row, index))}
        </ul>
      </div>
    )
  }

  function renderRow(row: T, index: number) {
    const interactive = Boolean(onRowClick)

    return (
      <tr
        key={rowKey(row, index)}
        {...(rowAttributes?.(row, index) ?? {})}
        data-testid={rowTestId?.(row, index)}
        data-slot="data-table-row"
        {...(interactive
          ? {
              tabIndex: 0,
              'data-clickable': 'true',
              onClick: (event: ReactMouseEvent<HTMLTableRowElement>) => {
                if (
                  !onRowClick ||
                  event.defaultPrevented ||
                  isInteractiveTarget(event.target)
                ) {
                  return
                }

                onRowClick(row)
              },
              onKeyDown: (event: ReactKeyboardEvent<HTMLTableRowElement>) => {
                if (!onRowClick || event.target !== event.currentTarget) {
                  return
                }

                if (event.key === 'Enter' || event.key === ' ') {
                  event.preventDefault()
                  onRowClick(row)
                }
              },
            }
          : {})}
        className={cn(
          'border-b border-border align-top last:border-0',
          interactive &&
            'cursor-pointer hover:bg-muted/50 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring focus-visible:outline-none',
        )}
      >
        {columns.map((column) => {
          const align = column.align ?? 'left'
          return (
            <td
              key={column.id}
              className={cn(
                'px-3 py-2 align-top whitespace-normal break-words',
                ALIGN_CLASS[align],
                column.className,
              )}
            >
              {column.cell(row)}
            </td>
          )
        })}
      </tr>
    )
  }

  return (
    <div
      data-slot="data-table"
      data-mode="table"
      className={cn('w-full min-w-0 max-w-full', className)}
    >
      <div
        role="region"
        aria-label={`${ariaLabel} — obszar przewijania tabeli`}
        tabIndex={0}
        className="w-full max-w-full overflow-x-auto outline-none focus-visible:ring-3 focus-visible:ring-ring/50 rounded-sm"
      >
        <table
          aria-label={ariaLabel}
          data-slot="data-table-table"
          className="w-full border-collapse text-sm"
        >
          {caption ? (
            <caption className="mb-2 text-left text-sm text-muted-foreground">
              {caption}
            </caption>
          ) : null}
          <thead>
            <tr className="border-b border-border">
              {columns.map((column) => {
                const align = column.align ?? 'left'
                return (
                  <th
                    key={column.id}
                    scope="col"
                    aria-sort={column.ariaSort}
                    className={cn(
                      'px-3 py-2 align-bottom font-medium whitespace-normal break-words text-foreground',
                      ALIGN_CLASS[align],
                      column.className,
                    )}
                  >
                    {column.header}
                  </th>
                )
              })}
            </tr>
          </thead>
          {grouped ? (
            visibleGroups.map((group) => (
              <tbody
                key={group.key}
                data-testid={group.testId}
                {...(group.attributes ?? {})}
              >
                <tr className="border-b border-border bg-muted/40">
                  <th
                    scope="colgroup"
                    colSpan={columns.length}
                    data-testid={group.headingTestId}
                    {...(group.attributes ?? {})}
                    className="px-3 py-2 text-left align-middle font-medium whitespace-normal"
                  >
                    {group.label}
                  </th>
                </tr>
                {group.rows.map((row, index) => renderRow(row, index))}
              </tbody>
            ))
          ) : (
            <tbody>{rows.map((row, index) => renderRow(row, index))}</tbody>
          )}
        </table>
      </div>
    </div>
  )
}
