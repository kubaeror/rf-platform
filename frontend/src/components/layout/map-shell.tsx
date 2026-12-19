import { useCallback, useState, type ReactNode } from 'react'
import { Link, Outlet } from 'react-router-dom'
import { PanelLeftClose, PanelLeftOpen, RadioTower, Search } from 'lucide-react'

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

const SKIP_LINK_CLASS =
  'sr-only focus:not-sr-only focus:fixed focus:top-3 focus:left-3 focus:z-[60] focus:inline-flex focus:min-h-10 focus:items-center focus:rounded-lg focus:bg-primary focus:px-4 focus:text-sm focus:font-medium focus:text-primary-foreground focus:outline-none focus-visible:ring-3 focus-visible:ring-ring/50'

export interface MapShellProps {
  children?: ReactNode
  /**
   * Floating map controls rendered in an absolutely positioned overlay.
   * The slot itself is pointer-events-none so map drags pass through;
   * interactive children should add pointer-events-auto.
   */
  overlay?: ReactNode
  className?: string
}

export function MapShell({ children, overlay, className }: MapShellProps) {
  const [collapsed, setCollapsed] = useState(true)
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

  return (
    <div
      data-testid="map-shell"
      data-layout="map"
      data-theme={theme}
      className={cn(
        'relative flex h-dvh min-h-dvh w-full overflow-hidden bg-background text-foreground',
        className,
      )}
    >
      <a href="#main-content" className={SKIP_LINK_CLASS}>
        Przejdź do treści
      </a>

      <aside
        aria-label="Nawigacja główna"
        data-collapsed={collapsed ? 'true' : 'false'}
        className={cn(
          'z-30 hidden h-dvh shrink-0 flex-col border-r border-sidebar-border bg-sidebar text-sidebar-foreground lg:flex',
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
            onClick={() => setCollapsed((current) => !current)}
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

      <div className="relative flex min-h-0 min-w-0 flex-1 flex-col">
        <ModeBanners />
        <OfflineBanner />

        <div className="relative flex min-h-0 min-w-0 flex-1">
          <header
            role="banner"
            className="absolute top-[max(0.75rem,env(safe-area-inset-top))] right-[max(0.75rem,env(safe-area-inset-right))] z-30 flex items-center gap-1 rounded-lg border border-border bg-background/90 p-1 shadow-sm backdrop-blur supports-backdrop-filter:bg-background/75"
          >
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
          </header>

          <ShellMainContext.Provider value={true}>
            <main
              id="main-content"
              tabIndex={-1}
              className="relative min-h-0 min-w-0 flex-1 overflow-hidden outline-none"
            >
              {children ?? <Outlet />}

              {overlay ? (
                <div
                  data-testid="map-overlay-slot"
                  className="pointer-events-none absolute inset-0 z-20"
                >
                  {overlay}
                </div>
              ) : null}
            </main>
          </ShellMainContext.Provider>
        </div>
      </div>

      <MobileBottomNav onSearchOpen={openSearch} />
      <SearchPalette open={searchOpen} onOpenChange={setSearchOpen} />
      {helpMounted ? (
        <LazyHelpDialog open={helpOpen} onOpenChange={setHelpOpen} />
      ) : null}
    </div>
  )
}
