import type { LucideIcon } from 'lucide-react'
import {
  Activity,
  Bell,
  BellRing,
  ChartColumn,
  Compass,
  Database,
  FileDown,
  Flag,
  Gauge,
  GitCompareArrows,
  HeartPulse,
  Info,
  LayoutDashboard,
  ListChecks,
  ListTree,
  Map as MapIcon,
  Network,
  Radio,
  RadioTower,
  ScrollText,
  Star,
  Sun,
  Upload,
  Users,
} from 'lucide-react'

import type { Role } from '@/types/api'

export interface NavItem {
  to: string
  label: string
  icon: LucideIcon
  adminOnly?: boolean
}

export interface NavGroup {
  id: string
  label: string
  adminOnly?: boolean
  items: NavItem[]
  subgroups?: NavGroup[]
}

export const NAV_GROUPS: NavGroup[] = [
  {
    id: 'overview',
    label: 'Przegląd',
    items: [{ to: '/', label: 'Pulpit', icon: LayoutDashboard }],
  },
  {
    id: 'map',
    label: 'Mapa',
    items: [{ to: '/map', label: 'Mapa', icon: MapIcon }],
  },
  {
    id: 'data',
    label: 'Dane',
    items: [
      { to: '/bts', label: 'BTS', icon: RadioTower },
      { to: '/favorites', label: 'Ulubione', icon: Star },
      { to: '/open-data', label: 'Dane otwarte', icon: Database },
      { to: '/network', label: 'Sieć i miasta', icon: Network },
      { to: '/analytics', label: 'Pokrycie', icon: ChartColumn },
      { to: '/changes', label: 'Zmiany', icon: GitCompareArrows },
      { to: '/export', label: 'Zrzut danych', icon: FileDown },
      { to: '/watchdogs', label: 'Watchdogi', icon: Bell },
      { to: '/propagation', label: 'Propagacja', icon: Sun },
      { to: '/tools', label: 'Narzędzia', icon: Compass },
    ],
  },
  {
    id: 'info',
    label: 'Informacje',
    items: [{ to: '/about', label: 'O platformie', icon: Info }],
  },
  {
    id: 'admin',
    label: 'Administracja',
    adminOnly: true,
    items: [],
    subgroups: [
      {
        id: 'admin-system',
        label: 'System',
        adminOnly: true,
        items: [
          {
            to: '/admin/data-status',
            label: 'Status danych',
            icon: Gauge,
            adminOnly: true,
          },
          {
            to: '/admin/ingest-runs',
            label: 'Historia importów',
            icon: Database,
            adminOnly: true,
          },
          {
            to: '/admin/sources',
            label: 'Źródła',
            icon: RadioTower,
            adminOnly: true,
          },
          {
            to: '/admin/workers',
            label: 'Workery',
            icon: Activity,
            adminOnly: true,
          },
          {
            to: '/admin/manual-imports',
            label: 'Importy ręczne',
            icon: Upload,
            adminOnly: true,
          },
          {
            to: '/admin/web-sdrs',
            label: 'WebSDR',
            icon: Radio,
            adminOnly: true,
          },
          {
            to: '/admin/alerts',
            label: 'Alerty',
            icon: BellRing,
            adminOnly: true,
          },
          {
            to: '/admin/audit',
            label: 'Dziennik audytu',
            icon: ScrollText,
            adminOnly: true,
          },
          {
            to: '/admin/request-log',
            label: 'Log zapytań',
            icon: ListTree,
            adminOnly: true,
          },
          {
            to: '/admin/slo',
            label: 'SLO i zdrowie',
            icon: HeartPulse,
            adminOnly: true,
          },
          {
            to: '/admin/flags',
            label: 'Flagi systemu',
            icon: Flag,
            adminOnly: true,
          },
          {
            to: '/admin/network',
            label: 'Dane sieci',
            icon: Network,
            adminOnly: true,
          },
        ],
      },
      {
        id: 'admin-bts',
        label: 'BTS',
        adminOnly: true,
        items: [
          {
            to: '/admin/bts',
            label: 'Przegląd BTS',
            icon: LayoutDashboard,
            adminOnly: true,
          },
          {
            to: '/admin/bts/quality',
            label: 'Jakość BTS',
            icon: ChartColumn,
            adminOnly: true,
          },
          {
            to: '/admin/bts/operator-aliases',
            label: 'Aliasy BTS',
            icon: RadioTower,
            adminOnly: true,
          },
          {
            to: '/admin/bts/review-queue',
            label: 'Kolejka BTS',
            icon: ListChecks,
            adminOnly: true,
          },
        ],
      },
      {
        id: 'admin-users',
        label: 'Użytkownicy',
        adminOnly: true,
        items: [
          {
            to: '/admin/users',
            label: 'Użytkownicy',
            icon: Users,
            adminOnly: true,
          },
        ],
      },
    ],
  },
]

function filterGroup(group: NavGroup, isAdmin: boolean): NavGroup | null {
  if (group.adminOnly && !isAdmin) {
    return null
  }

  const items = group.items.filter((item) => !item.adminOnly || isAdmin)
  const subgroups = group.subgroups
    ?.map((subgroup) => filterGroup(subgroup, isAdmin))
    .filter((subgroup): subgroup is NavGroup => subgroup !== null)

  if (items.length === 0 && (!subgroups || subgroups.length === 0)) {
    return null
  }

  return {
    ...group,
    items,
    ...(subgroups ? { subgroups } : {}),
  }
}

/** Returns a role-filtered copy of the navigation tree. */
export function getVisibleNavGroups(role: Role | null | undefined): NavGroup[] {
  const isAdmin = role === 'admin'

  return NAV_GROUPS.map((group) => filterGroup(group, isAdmin)).filter(
    (group): group is NavGroup => group !== null,
  )
}

export function normalizePathname(pathname: string): string {
  if (pathname.length > 1 && pathname.endsWith('/')) {
    return pathname.replace(/\/+$/, '') || '/'
  }

  return pathname
}

/** Matches a destination only on a path boundary (`/bts` or `/bts/...`). */
export function isPathActive(pathname: string, to: string): boolean {
  const normalizedPath = normalizePathname(pathname)
  const normalizedTo = normalizePathname(to)

  return (
    normalizedPath === normalizedTo ||
    normalizedPath.startsWith(`${normalizedTo}/`)
  )
}

function flattenGroups(groups: NavGroup[]): NavItem[] {
  return groups.flatMap((group) => [
    ...group.items,
    ...(group.subgroups ? flattenGroups(group.subgroups) : []),
  ])
}

/** Finds the most specific destination matching the current pathname. */
export function findActiveNavPath(
  pathname: string,
  role: Role | null | undefined,
): string | null {
  const normalizedPath = normalizePathname(pathname)
  let best: string | null = null

  for (const item of flattenGroups(getVisibleNavGroups(role))) {
    if (!isPathActive(normalizedPath, item.to)) {
      continue
    }

    if (best === null || item.to.length > best.length) {
      best = item.to
    }
  }

  return best
}
