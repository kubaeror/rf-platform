import { ChevronRight } from 'lucide-react'
import { Link, useLocation, useMatches } from 'react-router-dom'

import {
  getVisibleNavGroups,
  isPathActive,
  normalizePathname,
  type NavGroup,
  type NavItem,
} from '@/app/navigation'
import { useAuth } from '@/features/auth/useAuth'
import { cn } from '@/lib/utils'
import type { Role } from '@/types/api'

export interface BreadcrumbsProps {
  className?: string
}

export interface BreadcrumbMatch {
  pathname: string
  handle?: unknown
}

export interface BreadcrumbCrumb {
  label: string
  to?: string
  current?: boolean
}

interface BreadcrumbHandle {
  title?: unknown
  breadcrumb?: unknown
}

interface BuildBreadcrumbsOptions {
  pathname: string
  matches: BreadcrumbMatch[]
  role?: Role | null
}

function handleLabel(handle: unknown): string | null {
  if (!handle || typeof handle !== 'object') {
    return null
  }

  const { title, breadcrumb } = handle as BreadcrumbHandle
  const label =
    typeof breadcrumb === 'string' && breadcrumb.trim().length > 0
      ? breadcrumb
      : typeof title === 'string' && title.trim().length > 0
        ? title
        : null

  if (!label || label === 'RF Platform') {
    return null
  }

  return label
}

function flattenItems(groups: NavGroup[]): NavItem[] {
  return groups.flatMap((group) => [
    ...group.items,
    ...(group.subgroups ? flattenItems(group.subgroups) : []),
  ])
}

function findSectionLabel(
  pathname: string,
  role: Role | null | undefined,
): string | null {
  for (const group of getVisibleNavGroups(role)) {
    if (group.id === 'map') {
      continue
    }

    const items = flattenItems([group])

    if (items.some((item) => isPathActive(pathname, item.to))) {
      return group.label
    }
  }

  return null
}

function findFallbackLabel(
  pathname: string,
  role: Role | null | undefined,
): string | null {
  const normalized = normalizePathname(pathname)
  const visible = flattenItems(getVisibleNavGroups(role))
  const exact = visible.find(
    (item) => normalizePathname(item.to) === normalized,
  )

  if (exact) {
    return exact.label
  }

  const active = visible
    .filter((item) => isPathActive(normalized, item.to))
    .sort((left, right) => right.to.length - left.to.length)[0]

  return active?.label ?? null
}

export function buildBreadcrumbs({
  pathname,
  matches,
  role,
}: BuildBreadcrumbsOptions): BreadcrumbCrumb[] {
  const normalizedPath = normalizePathname(pathname)
  const routeLabels = new Map<string, string>()

  for (const match of matches) {
    const matchPath = normalizePathname(match.pathname)

    if (matchPath === '/') {
      continue
    }

    const label = handleLabel(match.handle)

    if (label) {
      routeLabels.set(matchPath, label)
    }
  }

  const currentRouteLabel = routeLabels.get(normalizedPath)
  const routeAncestors = [...routeLabels.entries()]
    .filter(
      ([matchPath]) =>
        matchPath !== normalizedPath &&
        isPathActive(normalizedPath, matchPath),
    )
    .map(([matchPath, label]) => ({
      pathname: matchPath,
      label,
      to: matchPath,
    }))

  const navAncestors = flattenItems(getVisibleNavGroups(role))
    .filter(
      (item) =>
        normalizePathname(item.to) !== normalizedPath &&
        isPathActive(normalizedPath, item.to),
    )
    .map((item) => ({
      pathname: normalizePathname(item.to),
      label: item.label,
      to: item.to,
    }))

  const ancestorByPath = new Map<
    string,
    { pathname: string; label: string; to: string }
  >()

  for (const ancestor of navAncestors) {
    ancestorByPath.set(ancestor.pathname, ancestor)
  }

  for (const ancestor of routeAncestors) {
    ancestorByPath.set(ancestor.pathname, ancestor)
  }

  const ancestors = [...ancestorByPath.values()].sort(
    (left, right) =>
      left.pathname.length - right.pathname.length ||
      left.pathname.localeCompare(right.pathname),
  )

  const currentLabel =
    currentRouteLabel ??
    findFallbackLabel(normalizedPath, role) ??
    [...routeLabels.values()].at(-1) ??
    'Strona'

  const sectionLabel = findSectionLabel(normalizedPath, role)
  const crumbs: BreadcrumbCrumb[] = []

  if (
    sectionLabel &&
    sectionLabel !== currentLabel &&
    ancestors[0]?.label !== sectionLabel
  ) {
    crumbs.push({ label: sectionLabel })
  }

  for (const ancestor of ancestors) {
    crumbs.push({ label: ancestor.label, to: ancestor.to })
  }

  crumbs.push({ label: currentLabel, current: true })

  return crumbs
}

export function Breadcrumbs({ className }: BreadcrumbsProps) {
  const matches = useMatches()
  const location = useLocation()
  const { user } = useAuth()
  const crumbs = buildBreadcrumbs({
    pathname: location.pathname,
    matches: matches.map((match) => ({
      pathname: match.pathname,
      handle: match.handle,
    })),
    role: user?.role,
  })

  return (
    <nav aria-label="Ścieżka nawigacji" className={cn('min-w-0', className)}>
      <ol className="flex min-w-0 flex-wrap items-center gap-1 text-sm text-muted-foreground">
        {crumbs.map((crumb, index) => (
          <li
            key={`${crumb.to ?? crumb.label}-${index}`}
            className="flex min-w-0 items-center gap-1"
          >
            {index > 0 ? (
              <ChevronRight
                aria-hidden="true"
                className="size-3.5 shrink-0 text-muted-foreground/70"
              />
            ) : null}

            {crumb.to && !crumb.current ? (
              <Link
                to={crumb.to}
                className="inline-flex items-center truncate rounded-sm outline-none transition-colors pointer-coarse:min-h-11 pointer-coarse:min-w-11 hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring/50"
              >
                {crumb.label}
              </Link>
            ) : (
              <span
                aria-current={crumb.current ? 'page' : undefined}
                className={cn(
                  'truncate',
                  crumb.current && 'font-medium text-foreground',
                )}
              >
                {crumb.label}
              </span>
            )}
          </li>
        ))}
      </ol>
    </nav>
  )
}
