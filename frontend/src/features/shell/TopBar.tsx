import { Layers, Menu, Search } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { TimeTravelControl } from '@/features/time/TimeTravelControl'
import { useUiStore } from '@/stores/ui'
import { UserMenu } from './UserMenu'

export interface TopBarProps {
  isDesktop: boolean
  onOpenPanel: () => void
  /** Layer controls only exist on the map route. */
  showLayers?: boolean
}

export function TopBar({
  isDesktop,
  onOpenPanel,
  showLayers = true,
}: TopBarProps) {
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const setPanel = useUiStore((state) => state.setPanel)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const requestSearchFocus = useUiStore(
    (state) => state.requestSearchFocus,
  )
  const layersOpen = useUiStore((state) => state.layersOpen)
  const toggleLayers = useUiStore((state) => state.toggleLayers)

  function handleSearch() {
    // Bring the stations tab forward and focus its search field. On tablet the
    // panel is a sheet, so it has to be opened first.
    setPanel('stations')
    setSelectedStationId(null)

    if (!isDesktop) {
      onOpenPanel()
    }

    requestSearchFocus()
  }

  return (
    <header
      role="banner"
      className="flex h-14 shrink-0 items-center gap-2 border-b border-border bg-card px-3 sm:px-4"
    >
      {isDesktop ? null : (
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="max-lg:min-h-11 max-lg:min-w-11"
          aria-label="Otwórz panel"
          onClick={onOpenPanel}
        >
          <Menu />
        </Button>
      )}

      <div className="flex min-w-0 items-center gap-2">
        <span
          aria-hidden="true"
          className="size-2.5 shrink-0 rounded-full bg-primary"
        />
        <h1 className="truncate text-base font-semibold tracking-tight">
          RF Platform
        </h1>
        <span className="hidden text-xs text-muted-foreground md:inline">
          Analiza widma radiowego
        </span>
      </div>

      <div className="ml-auto flex min-w-0 items-center gap-1.5 sm:gap-2">
        <Button
          type="button"
          variant="outline"
          size="sm"
          aria-label="Szukaj stacji"
          className="h-9 max-lg:min-h-11"
          onClick={handleSearch}
        >
          <Search />
          <span className="hidden md:inline">Szukaj</span>
        </Button>

        <div
          data-testid="time-travel-slot"
          className="hidden items-center sm:flex"
        >
          <TimeTravelControl asOf={asOf} onChange={setAsOf} />
        </div>

        {showLayers ? (
          <Button
            type="button"
            variant="outline"
            size="icon"
            aria-label="Warstwy"
            aria-expanded={layersOpen}
            aria-controls="map-layer-toggles"
            className="size-9 max-lg:min-h-11 max-lg:min-w-11"
            onClick={toggleLayers}
          >
            <Layers />
          </Button>
        ) : null}

        <UserMenu />
      </div>
    </header>
  )
}
