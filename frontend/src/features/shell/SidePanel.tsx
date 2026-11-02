import { X } from 'lucide-react'

import { Button } from '@/components/ui/button'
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

const PANEL_TABS: PanelTab[] = ['stations', 'live', 'scanner', 'los']

const PANEL_TITLES: Record<PanelTab, string> = {
  stations: 'Stacje',
  live: 'Live',
  scanner: 'Skaner',
  los: 'LOS',
}

/** Tabs whose form state must survive switching to another tab. */
const FORCE_MOUNTED_TABS = new Set<PanelTab>(['scanner', 'los'])

export interface SidePanelProps {
  onClose?: () => void
}

export function SidePanel({ onClose }: SidePanelProps) {
  const panel = useUiStore((state) => state.panel)
  const setPanel = useUiStore((state) => state.setPanel)

  return (
    <Tabs
      value={panel}
      onValueChange={(value) => setPanel(value as PanelTab)}
      className="flex h-full min-h-0 flex-col gap-0"
    >
      <div className="flex shrink-0 items-center gap-2 border-b border-border p-2">
        <TabsList className="w-full max-lg:h-auto! max-lg:min-h-11">
          {PANEL_TABS.map((tab) => (
            <TabsTrigger
              key={tab}
              value={tab}
              className="max-lg:min-h-11"
            >
              {PANEL_TITLES[tab]}
            </TabsTrigger>
          ))}
        </TabsList>
        {onClose ? (
          <Button
            type="button"
            variant="ghost"
            size="icon"
            className="max-lg:min-h-11 max-lg:min-w-11"
            aria-label="Zamknij panel"
            onClick={onClose}
          >
            <X />
          </Button>
        ) : null}
      </div>

      <div
        data-testid="panel-content"
        className="min-h-0 flex-1 overflow-y-auto p-4"
      >
        {PANEL_TABS.map((tab) => {
          const forceMounted = FORCE_MOUNTED_TABS.has(tab)

          return (
            <TabsContent
              key={tab}
              value={tab}
              forceMount={forceMounted ? true : undefined}
              // `forceMount` keeps the scanner and LOS form state alive, but
              // Radix treats a force-mounted panel as present even when
              // inactive, so hide it explicitly. Other tabs must omit `hidden`
              // entirely: spreading `hidden={undefined}` would remove Radix's
              // own inactive hidden attribute and leave empty, focusable
              // tabpanels behind.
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
  )
}
