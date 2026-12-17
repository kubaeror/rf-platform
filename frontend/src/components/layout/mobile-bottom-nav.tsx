import { useState } from 'react'
import { Link, useLocation } from 'react-router-dom'
import type { LucideIcon } from 'lucide-react'
import { Bell, Database, Map as MapIcon, MoreHorizontal, RadioTower, Search } from 'lucide-react'

import { findActiveNavPath, isPathActive } from '@/app/navigation'
import { useAuth } from '@/features/auth/useAuth'
import { cn } from '@/lib/utils'

import { MobileNavSheet } from './mobile-nav-sheet'

interface MobilePrimaryItem {
  to: string
  label: string
  icon: LucideIcon
}

const MOBILE_PRIMARY_ITEMS: MobilePrimaryItem[] = [
  { to: '/map', label: 'Mapa', icon: MapIcon },
  { to: '/bts', label: 'BTS', icon: RadioTower },
  { to: '/open-data', label: 'Dane', icon: Database },
  { to: '/watchdogs', label: 'Watchdogi', icon: Bell },
]

const MOBILE_ITEM_CLASS =
  'flex min-h-14 flex-col items-center justify-center gap-0.5 px-1 py-1.5 text-[11px] font-medium outline-none transition-colors pointer-coarse:min-h-11 pointer-coarse:min-w-11 focus-visible:bg-accent focus-visible:text-accent-foreground'

export interface MobileBottomNavProps {
  onSearchOpen?: () => void
}

export function MobileBottomNav({ onSearchOpen }: MobileBottomNavProps = {}) {
  const [moreOpen, setMoreOpen] = useState(false)
  const { pathname } = useLocation()
  const { user } = useAuth()
  const activePath = findActiveNavPath(pathname, user?.role)
  const moreActive = !MOBILE_PRIMARY_ITEMS.some((item) =>
    isPathActive(pathname, item.to),
  )

  return (
    <>
      <nav
        aria-label="Nawigacja mobilna"
        className="fixed inset-x-0 bottom-0 z-40 border-t border-border bg-card/95 pb-[env(safe-area-inset-bottom)] backdrop-blur supports-backdrop-filter:bg-card/80 lg:hidden"
      >
        <ul className="grid grid-cols-6">
          {MOBILE_PRIMARY_ITEMS.map((item) => {
            const Icon = item.icon
            const active = activePath === item.to

            return (
              <li key={item.to}>
                <Link
                  to={item.to}
                  aria-current={active ? 'page' : undefined}
                  className={cn(
                    MOBILE_ITEM_CLASS,
                    active
                      ? 'text-primary'
                      : 'text-muted-foreground hover:text-foreground',
                  )}
                >
                  <Icon aria-hidden="true" className="size-5 shrink-0" />
                  <span className="truncate">{item.label}</span>
                </Link>
              </li>
            )
          })}

          <li>
            <button
              type="button"
              aria-haspopup="dialog"
              onClick={onSearchOpen}
              className={cn(
                MOBILE_ITEM_CLASS,
                'w-full text-muted-foreground hover:text-foreground',
              )}
            >
              <Search aria-hidden="true" className="size-5 shrink-0" />
              <span className="truncate">Szukaj</span>
            </button>
          </li>

          <li>
            <button
              type="button"
              aria-haspopup="dialog"
              aria-expanded={moreOpen}
              data-active={moreActive ? 'true' : 'false'}
              onClick={() => setMoreOpen(true)}
              className={cn(
                MOBILE_ITEM_CLASS,
                'w-full',
                moreActive || moreOpen
                  ? 'text-primary'
                  : 'text-muted-foreground hover:text-foreground',
              )}
            >
              <MoreHorizontal aria-hidden="true" className="size-5 shrink-0" />
              <span className="truncate">Więcej</span>
            </button>
          </li>
        </ul>
      </nav>

      <MobileNavSheet open={moreOpen} onOpenChange={setMoreOpen} />
    </>
  )
}
