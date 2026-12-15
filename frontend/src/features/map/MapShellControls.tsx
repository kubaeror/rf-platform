import { CalendarClock, Layers, Search } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { TimeTravelControl } from '@/features/time/TimeTravelControl'
import { formatAsOfLabel } from '@/features/time/date'
import { useUiStore } from '@/stores/ui'

import { LayerToggles } from './LayerToggles'
import { MapControls } from './MapControls'
import { layersFromFilters } from './mapSearch'

/**
 * Floating controls layered over the full-area map inside MapShell:
 * - top-left status chips (time state + active layer count) and the
 *   collapsible legacy layer toggles/tools (replaced by LayerManager in Task 9);
 * - top-right search/filter pill opening the analysis panel on Stacje;
 * - bottom-centered floating time-travel pill, visible at every width and
 *   kept clear of the mobile bottom navigation.
 * The right-hand zoom/geolocate/north rail remains owned by MapView so the
 * two control sets are never duplicated.
 */
export function MapShellControls() {
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const filters = useUiStore((state) => state.filters)
  const layersOpen = useUiStore((state) => state.layersOpen)
  const toggleLayers = useUiStore((state) => state.toggleLayers)
  const setPanel = useUiStore((state) => state.setPanel)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const requestSearchFocus = useUiStore(
    (state) => state.requestSearchFocus,
  )

  const activeLayerCount = layersFromFilters(filters).length

  function handleSearch() {
    setPanel('stations')
    setSelectedStationId(null)
    setPanelOpen(true)
    requestSearchFocus()
  }

  return (
    <div
      data-testid="map-shell-controls"
      className="pointer-events-none absolute inset-0 z-30"
    >
      <div className="pointer-events-auto absolute top-3 left-3 z-30 flex max-w-[calc(100%-1.5rem)] flex-col gap-2">
        <div className="flex flex-wrap items-center gap-1.5">
          <span
            data-testid="map-date-chip"
            className="inline-flex min-h-9 items-center gap-1.5 rounded-full border border-border bg-background/95 px-3 text-xs font-medium shadow-sm backdrop-blur supports-backdrop-filter:bg-background/80"
          >
            <CalendarClock aria-hidden="true" className="size-3.5" />
            {asOf ? formatAsOfLabel(asOf) : 'Teraz'}
          </span>

          <Button
            type="button"
            variant="secondary"
            size="sm"
            className="pointer-events-auto h-9 gap-1.5 rounded-full shadow-sm"
            aria-label={`Warstwy (aktywne: ${activeLayerCount})`}
            aria-expanded={layersOpen}
            aria-controls="map-layer-toggles"
            onClick={toggleLayers}
          >
            <Layers aria-hidden="true" />
            <span>Warstwy</span>
            <span
              data-testid="active-layer-count"
              className="rounded-full bg-background px-1.5 font-mono text-[11px] tabular-nums"
            >
              {activeLayerCount}
            </span>
          </Button>
        </div>

        <div className="pointer-events-auto flex max-h-[min(60dvh,calc(100dvh-8rem))] w-fit max-w-full flex-col gap-2 overflow-y-auto">
          <div className="w-fit rounded-lg border border-border bg-card/95 p-1 shadow-sm">
            <MapControls />
          </div>
          <div
            className="w-fit"
            hidden={!layersOpen}
            data-testid="map-layer-toggles-region"
          >
            <LayerToggles />
          </div>
        </div>
      </div>

      <div className="pointer-events-auto absolute top-16 right-3 z-30">
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className="pointer-events-auto h-10 gap-2 rounded-full px-3 shadow-lg max-lg:min-h-11"
          aria-label="Szukaj i filtruj"
          onClick={handleSearch}
        >
          <Search aria-hidden="true" />
          <span className="hidden sm:inline">Szukaj i filtruj</span>
        </Button>
      </div>

      <div className="pointer-events-auto absolute inset-x-3 bottom-[calc(4.75rem+env(safe-area-inset-bottom))] z-30 flex justify-center lg:inset-x-auto lg:bottom-4 lg:left-1/2 lg:-translate-x-1/2">
        <TimeTravelControl
          asOf={asOf}
          onChange={setAsOf}
          className="max-w-full"
        />
      </div>
    </div>
  )
}

/** Alias matching the task interface name for the floating map controls. */
export const MapSearchControls = MapShellControls
