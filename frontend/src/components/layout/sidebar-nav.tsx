import { useId } from 'react'
import { Link, useLocation } from 'react-router-dom'

import type { NavGroup, NavItem } from '@/app/navigation'
import {
  findActiveNavPath,
  getVisibleNavGroups,
} from '@/app/navigation'
import {
  Tooltip,
  TooltipContent,
  TooltipTrigger,
} from '@/components/ui/tooltip'
import { useAuth } from '@/features/auth/useAuth'
import { cn } from '@/lib/utils'

export interface SidebarNavProps {
  collapsed?: boolean
  onNavigate?: () => void
  ariaLabel?: string
  className?: string
}

interface NavLinkItemProps {
  item: NavItem
  active: boolean
  collapsed: boolean
  onNavigate?: () => void
}

function NavLinkItem({
  item,
  active,
  collapsed,
  onNavigate,
}: NavLinkItemProps) {
  const Icon = item.icon
  const link = (
    <Link
      to={item.to}
      aria-current={active ? 'page' : undefined}
      onClick={onNavigate}
      className={cn(
        'flex items-center gap-3 rounded-lg px-3 py-2 text-sm outline-none transition-colors pointer-coarse:min-h-11 pointer-coarse:min-w-11 focus-visible:ring-3 focus-visible:ring-sidebar-ring/50',
        collapsed && 'justify-center px-0',
        active
          ? 'bg-sidebar-accent font-medium text-sidebar-accent-foreground'
          : 'text-muted-foreground hover:bg-sidebar-accent hover:text-sidebar-accent-foreground',
      )}
    >
      <Icon aria-hidden="true" className="size-4 shrink-0" />
      <span className={cn('truncate', collapsed && 'sr-only')}>
        {item.label}
      </span>
    </Link>
  )

  if (!collapsed) {
    return link
  }

  return (
    <Tooltip>
      <TooltipTrigger asChild>{link}</TooltipTrigger>
      <TooltipContent side="right">{item.label}</TooltipContent>
    </Tooltip>
  )
}

interface NavGroupSectionProps {
  group: NavGroup
  baseId: string
  activePath: string | null
  collapsed: boolean
  onNavigate?: () => void
}

function NavGroupSection({
  group,
  baseId,
  activePath,
  collapsed,
  onNavigate,
}: NavGroupSectionProps) {
  const headingId = `${baseId}-${group.id}`
  const hasSubgroups = Boolean(group.subgroups?.length)
  const onlyItem =
    !hasSubgroups && group.items.length === 1 ? group.items[0] : null
  const redundantHeading = onlyItem?.label === group.label

  return (
    <div
      role="group"
      aria-labelledby={headingId}
      data-nav-group={group.id}
      className="flex flex-col gap-1"
    >
      <span
        id={headingId}
        className={cn(
          'px-3 text-xs font-medium tracking-wide text-muted-foreground',
          (collapsed || redundantHeading) && 'sr-only',
        )}
      >
        {group.label}
      </span>

      {group.items.length > 0 ? (
        <ul className="flex flex-col gap-0.5">
          {group.items.map((item) => (
            <li key={item.to}>
              <NavLinkItem
                item={item}
                active={activePath === item.to}
                collapsed={collapsed}
                onNavigate={onNavigate}
              />
            </li>
          ))}
        </ul>
      ) : null}

      {group.subgroups?.map((subgroup) => (
        <NavGroupSection
          key={subgroup.id}
          group={subgroup}
          baseId={baseId}
          activePath={activePath}
          collapsed={collapsed}
          onNavigate={onNavigate}
        />
      ))}
    </div>
  )
}

export function SidebarNav({
  collapsed = false,
  onNavigate,
  ariaLabel = 'Menu główne',
  className,
}: SidebarNavProps) {
  const { user } = useAuth()
  const location = useLocation()
  const baseId = useId()
  const groups = getVisibleNavGroups(user?.role)
  const activePath = findActiveNavPath(location.pathname, user?.role)

  return (
    <nav
      aria-label={ariaLabel}
      className={cn('flex flex-col gap-4', className)}
    >
      {groups.map((group) => (
        <NavGroupSection
          key={group.id}
          group={group}
          baseId={baseId}
          activePath={activePath}
          collapsed={collapsed}
          onNavigate={onNavigate}
        />
      ))}
    </nav>
  )
}
