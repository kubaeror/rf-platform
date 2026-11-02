import { useEffect, useState } from 'react'
import { Outlet, useLocation } from 'react-router-dom'
import { Toaster } from 'sonner'

import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetTitle,
} from '@/components/ui/sheet'
import { useAsOfUrl } from '@/features/time/useAsOfUrl'
import { useDeepLink } from '@/features/time/useDeepLink'
import { useUiStore } from '@/stores/ui'
import { SidePanel } from './SidePanel'
import { TopBar } from './TopBar'

const DESKTOP_QUERY = '(min-width: 1024px)'

function useIsDesktop(): boolean {
  const [isDesktop, setIsDesktop] = useState(() => {
    if (typeof window === 'undefined' || !window.matchMedia) {
      return true
    }

    return window.matchMedia(DESKTOP_QUERY).matches
  })

  useEffect(() => {
    if (!window.matchMedia) {
      return
    }

    const mediaQuery = window.matchMedia(DESKTOP_QUERY)
    const handleChange = (event: MediaQueryListEvent) => {
      setIsDesktop(event.matches)
    }

    setIsDesktop(mediaQuery.matches)
    mediaQuery.addEventListener('change', handleChange)

    return () => {
      mediaQuery.removeEventListener('change', handleChange)
    }
  }, [])

  return isDesktop
}

export function AppShell() {
  const isDesktop = useIsDesktop()
  const location = useLocation()
  const panelOpen = useUiStore((state) => state.panelOpen)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

  useAsOfUrl()
  useDeepLink()

  useEffect(() => {
    if (isDesktop) {
      setPanelOpen(false)
    }
  }, [isDesktop, setPanelOpen])

  return (
    <div
      data-testid="app-shell"
      data-theme="dark"
      className="flex h-dvh min-h-dvh flex-col overflow-hidden bg-background text-foreground"
    >
      <TopBar
        isDesktop={isDesktop}
        onOpenPanel={() => setPanelOpen(true)}
        showLayers={location.pathname.startsWith('/map')}
      />

      <div className="relative flex min-h-0 flex-1">
        {isDesktop ? (
          <aside
            data-testid="side-panel"
            className="flex w-[400px] shrink-0 flex-col border-r border-border bg-card"
          >
            <SidePanel />
          </aside>
        ) : (
          <Sheet open={panelOpen} onOpenChange={setPanelOpen}>
            <SheetContent
              side="left"
              showCloseButton={false}
              className="w-[min(420px,90vw)] max-w-[420px] gap-0 p-0"
            >
              <SheetTitle className="sr-only">Panel analizy</SheetTitle>
              <SheetDescription className="sr-only">
                Stacje, live, skaner i LOS
              </SheetDescription>
              <SidePanel onClose={() => setPanelOpen(false)} />
            </SheetContent>
          </Sheet>
        )}

        <main className="relative min-h-0 min-w-0 flex-1 overflow-hidden">
          <Outlet />
        </main>
      </div>

      <Toaster theme="dark" position="bottom-right" richColors />
    </div>
  )
}
