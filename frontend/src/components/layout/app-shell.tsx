import { useCallback, useState, type ReactNode } from 'react'
import { Link, Outlet } from 'react-router-dom'
import { PanelLeftClose, PanelLeftOpen, RadioTower, Search } from 'lucide-react'

import { Breadcrumbs } from '@/components/layout/breadcrumbs'
import { MobileBottomNav } from '@/components/layout/mobile-bottom-nav'
import { SidebarNav } from '@/components/layout/sidebar-nav'
import { ShellMainContext } from '@/components/layout/shell-main-context'
import { UserMenu } from '@/components/layout/user-menu'
import { Button } from '@/components/ui/button'
import { OfflineBanner } from '@/features/cache/OfflineBanner'
import { ModeBanners } from '@/features/config/ReadOnlyBanner'
import { LazyHelpDialog } from '@/features/help/LazyHelpDialog'
import { useHelpDialogShortcut } from '@/features/help/useHelpDialogShortcut'
import { NotificationBell } from '@/features/notifications/NotificationBell'
import { SearchPalette, useSearchPaletteShortcut } from '@/features/search/SearchPalette'
import { ThemeToggle } from '@/theme/ThemeToggle'
import { useTheme } from '@/theme/ThemeProvider'
import { cn } from '@/lib/utils'

export const SIDEBAR_STORAGE_KEY = 'rf-sidebar-collapsed'

const SKIP_LINK_CLASS =
  'sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-[60] focus:inline-flex focus:min-h-10 focus:items-center focus:rounded-lg focus:bg-primary focus:px-4 focus:text-sm focus:font-medium focus:text-primary-foreground focus:outline-none focus-visible:ring-3 focus-visible:ring-ring/50'

function readSidebarCollapsed(): boolean {
  if (typeof window === 'undefined') {
    return false
  }

  try {
    return window.localStorage.getItem(SIDEBAR_STORAGE_KEY) === 'true'
  } catch {
    return false
  }
}

function persistSidebarCollapsed(collapsed: boolean): void {
  if (typeof window === 'undefined') {
    return
  }

  try {
    window.localStorage.setItem(SIDEBAR_STORAGE_KEY, String(collapsed))
  } catch {
    // Storage can be unavailable (private mode/quota); the in-memory state
    // still toggles for this session.
  }
}

export interface AppShellProps {
  children?: ReactNode
}

export function AppShell({ children }: AppShellProps) {
  const [collapsed, setCollapsed] = useState(readSidebarCollapsed)
  const [searchOpen, setSearchOpen] = useState(false)
  const [helpOpen, setHelpOpen] = useState(false)
  const [helpMounted, setHelpMounted] = useState(false)
  const openSearch = useCallback(() => setSearchOpen(true), [])
  const openHelp = useCallback(() => {
    setHelpMounted(true)
    setHelpOpen(true)
  }, [])
  const { theme } = useTheme()
  useSearchPaletteShortcut(openSearch)
  useHelpDialogShortcut(openHelp)

  function handleToggleSidebar() {
    setCollapsed((current) => {
      const next = !current
      persistSidebarCollapsed(next)
      return next
    })
  }

  return (
    <div
      data-testid="app-shell"
      data-layout="content"
      data-theme={theme}
      className="flex min-h-dvh w-full bg-background text-foreground"
    >
      <a href="#main-content" className={SKIP_LINK_CLASS}>
        Przejdź do treści
      </a>

      <aside
        aria-label="Nawigacja główna"
        data-collapsed={collapsed ? 'true' : 'false'}
        className={cn(
          'sticky top-0 hidden h-dvh shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground lg:flex',
          collapsed ? 'w-16' : 'w-[248px]',
        )}
      >
        <div className="flex h-14 shrink-0 items-center border-b border-sidebar-border px-2">
          <Link
            to="/map"
            aria-label="RF Platform — przejdź do mapy"
            className={cn(
              'flex min-w-0 items-center gap-2 rounded-lg px-2 py-1.5 text-sm font-semibold tracking-tight outline-none transition-colors hover:bg-sidebar-accent focus-visible:ring-3 focus-visible:ring-sidebar-ring/50 pointer-coarse:min-h-11 pointer-coarse:min-w-11',
              collapsed && 'mx-auto justify-center px-0',
            )}
          >
            <span
              aria-hidden="true"
              className="flex size-7 shrink-0 items-center justify-center rounded-lg bg-primary text-primary-foreground"
            >
              <RadioTower className="size-4" />
            </span>
            <span className={cn('truncate', collapsed && 'sr-only')}>
              RF Platform
            </span>
          </Link>
        </div>

        <SidebarNav
          collapsed={collapsed}
          className="min-h-0 flex-1 overflow-y-auto px-2 py-3"
        />

        <div className="shrink-0 border-t border-sidebar-border p-2">
          <Button
            type="button"
            variant="ghost"
            size="sm"
            aria-label={
              collapsed ? 'Rozwiń nawigację' : 'Zwiń nawigację'
            }
            aria-expanded={!collapsed}
            onClick={handleToggleSidebar}
            className={cn(
              'w-full justify-start gap-2',
              collapsed && 'justify-center px-0',
            )}
          >
            {collapsed ? (
              <PanelLeftOpen aria-hidden="true" />
            ) : (
              <PanelLeftClose aria-hidden="true" />
            )}
            <span className={cn('truncate', collapsed && 'sr-only')}>
              {collapsed ? 'Rozwiń' : 'Zwiń'}
            </span>
          </Button>
        </div>
      </aside>

      <div className="flex min-h-dvh min-w-0 flex-1 flex-col">
        <ModeBanners />
        <OfflineBanner />
        <header
          role="banner"
          className="sticky top-0 z-30 flex h-14 shrink-0 items-center gap-2 border-b border-border bg-background/95 px-3 backdrop-blur supports-backdrop-filter:bg-background/80 sm:px-4 lg:px-6"
        >
          <div className="min-w-0 flex-1">
            <Breadcrumbs />
          </div>
          <div className="flex shrink-0 items-center gap-1">
            <Button
              type="button"
              variant="ghost"
              size="sm"
              aria-label="Szukaj (Ctrl+K)"
              onClick={openSearch}
            >
              <Search aria-hidden="true" />
              <span className="hidden sm:inline">Szukaj</span>
            </Button>
            <NotificationBell />
            <ThemeToggle />
            <UserMenu />
          </div>
        </header>

        <ShellMainContext.Provider value={true}>
          <main
            id="main-content"
            tabIndex={-1}
            className="min-w-0 flex-1 px-4 pt-4 pb-[calc(4.5rem_+_env(safe-area-inset-bottom))] outline-none sm:px-6 lg:px-8 lg:py-6 lg:pb-6"
          >
            {children ?? <Outlet />}
          </main>
        </ShellMainContext.Provider>
      </div>

      <MobileBottomNav onSearchOpen={openSearch} />
      <SearchPalette open={searchOpen} onOpenChange={setSearchOpen} />
      {helpMounted ? (
        <LazyHelpDialog open={helpOpen} onOpenChange={setHelpOpen} />
      ) : null}
    </div>
  )
}
