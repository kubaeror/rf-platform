import { X } from 'lucide-react'

import { Button } from '@/components/ui/button'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import {
  Tabs,
  TabsContent,
  TabsList,
  TabsTrigger,
} from '@/components/ui/tabs'
import { LivePanel } from '@/features/live/LivePanel'
import { LosPanel } from '@/features/los/LosPanel'
import { flyToStation } from '@/features/map/mapHandle'
import { ScannerPanel } from '@/features/scanner/ScannerPanel'
import { StationPanel } from '@/features/stations/StationPanel'
import { useUiStore, type PanelTab } from '@/stores/ui'

import { AnalysisPanelCloseContext } from './analysisPanelContext'
import { PANEL_TABS } from './mapSearch'

const PANEL_TITLES: Record<PanelTab, string> = {
  stations: 'Stacje',
  live: 'Live',
  scanner: 'Skaner',
  los: 'LOS',
}

/** Tabs whose form state must survive switching to another tab. */
const FORCE_MOUNTED_TABS = new Set<PanelTab>(['scanner', 'los'])

export interface AnalysisPanelProps {
  /** Optional controlled open state; defaults to the UI store bridge. */
  open?: boolean
  onOpenChange?: (open: boolean) => void
}

/**
 * Slide-in analysis overlay (Stacje / Live / Skaner / LOS). It is closed by
 * default and overlays the map instead of reserving a permanent column, so
 * the map keeps the full viewport width. The sheet is full-width on small
 * screens and 400px wide from the `sm` breakpoint.
 */
export function AnalysisPanel({
  open: openProp,
  onOpenChange: onOpenChangeProp,
}: AnalysisPanelProps = {}) {
  const storeOpen = useUiStore((state) => state.panelOpen)
  const setStoreOpen = useUiStore((state) => state.setPanelOpen)
  const panel = useUiStore((state) => state.panel)
  const setPanel = useUiStore((state) => state.setPanel)

  const open = openProp ?? storeOpen
  const setOpen = onOpenChangeProp ?? setStoreOpen

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <AnalysisPanelCloseContext.Provider value={() => setOpen(false)}>
        <SheetContent
          side="left"
          showCloseButton={false}
          data-testid="analysis-panel"
          className="w-full max-w-none gap-0 overflow-x-hidden p-0 sm:w-[400px] sm:max-w-[400px] [&>[data-slot=sheet-body]]:overflow-hidden"
        >
          <SheetHeader className="flex-row items-center justify-between gap-2 pr-2">
            <div className="min-w-0">
              <SheetTitle>Panel analizy</SheetTitle>
              <SheetDescription className="sr-only">
                Stacje, live, skaner i LOS
              </SheetDescription>
            </div>
            <Button
              type="button"
              variant="ghost"
              size="icon-sm"
              className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
              aria-label="Zamknij panel"
              onClick={() => setOpen(false)}
            >
              <X aria-hidden="true" />
            </Button>
          </SheetHeader>

          <Tabs
            value={panel}
            onValueChange={(value) => setPanel(value as PanelTab)}
            className="flex min-h-0 min-w-0 flex-1 flex-col gap-0 overflow-hidden"
          >
            <div className="flex min-w-0 shrink-0 items-center gap-2 border-b border-border p-2">
              <TabsList className="w-full min-w-0">
                {PANEL_TABS.map((tab) => (
                  <TabsTrigger key={tab} value={tab}>
                    {PANEL_TITLES[tab]}
                  </TabsTrigger>
                ))}
              </TabsList>
            </div>

            <div
              data-testid="panel-content"
              className="min-h-0 min-w-0 flex-1 overflow-x-hidden overflow-y-auto p-3 sm:p-4"
            >
              {PANEL_TABS.map((tab) => {
                const forceMounted = FORCE_MOUNTED_TABS.has(tab)

                return (
                  <TabsContent
                    key={tab}
                    value={tab}
                    forceMount={forceMounted ? true : undefined}
                    // Keep scanner/LOS form state alive but hide inactive
                    // force-mounted panels from assistive tech. Other tabs must
                    // omit `hidden` entirely so Radix's own inactive hidden
                    // attribute is preserved.
                    {...(forceMounted ? { hidden: panel !== tab } : {})}
                  >
                    {tab === 'stations' ? (
                      <StationPanel
                        onFlyTo={(point) => flyToStation(point, 14)}
                      />
                    ) : tab === 'live' ? (
                      <LivePanel />
                    ) : tab === 'scanner' ? (
                      <ScannerPanel />
                    ) : (
                      <LosPanel />
                    )}
                  </TabsContent>
                )
              })}
            </div>
          </Tabs>
        </SheetContent>
      </AnalysisPanelCloseContext.Provider>
    </Sheet>
  )
}
