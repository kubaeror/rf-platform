import { CalendarClock, GitCompare, Search } from 'lucide-react'
import { useMemo, useState } from 'react'

import { Button } from '@/components/ui/button'
import { useAppConfig } from '@/features/config/useAppConfig'
import { StationComparePanel } from '@/features/stations/StationComparePanel'
import { MeasurePanel } from '@/features/tools/MeasurePanel'
import { TimeTravelControl } from '@/features/time/TimeTravelControl'
import { formatAsOfLabel } from '@/features/time/date'
import { MapViewsMenu } from '@/features/views/MapViewsMenu'

import { MapLayersButton } from './LayerManager'
import { filterExperimentalLayers } from './layerCatalog'
import {
  useMapUiActions,
  useMapUiCompare,
  useMapUiFilters,
  useMapUiMeasure,
  useMapUiSelection,
} from './MapUiProvider'
import { MapAttributionsButton } from './MapAttributions'
import { MapControls } from './MapControls'
import { MapExportControl } from './MapExportControl'
import { MapFeatureObjectsButton } from './MapFeaturePanel'

/**
 * Floating controls layered over the full-area map inside MapShell:
 * - top-left status chips (time state, on-demand layer manager chip with the
 *   active layer count, and the map feature list trigger);
 * - top-right search/filter pill opening the analysis panel on Stacje;
 * - bottom-centered floating time-travel pill, visible at every width and
 *   kept clear of the mobile bottom navigation.
 * The right-hand zoom/geolocate/north rail remains owned by MapView so the
 * two control sets are never duplicated.
 */
export function MapShellControls() {
  const { asOf } = useMapUiSelection()
  const filters = useMapUiFilters()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(filters, experimentalMapLayers),
    [filters, experimentalMapLayers],
  )
  const compare = useMapUiCompare()
  const measure = useMapUiMeasure()
  const [compareOpen, setCompareOpen] = useState(false)
  const {
    setAsOf,
    setPanel,
    setPanelOpen,
    setSelectedStationId,
    requestSearchFocus,
    clearCompareStations,
  } = useMapUiActions()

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
      <div
        data-testid="map-top-left-controls"
        className="pointer-events-none absolute top-3 left-3 z-30 flex max-w-[calc(100%-236px)] flex-col gap-2 sm:max-w-[calc(100%-280px)] md:max-w-[calc(100%-320px)]"
      >
        <div className="flex flex-wrap items-center gap-1.5">
          <span
            data-testid="map-date-chip"
            className="inline-flex min-h-9 items-center gap-1.5 rounded-full border border-border bg-background/95 px-3 text-xs font-medium shadow-sm backdrop-blur supports-backdrop-filter:bg-background/80"
          >
            <CalendarClock aria-hidden="true" className="size-3.5" />
            {formatAsOfLabel(asOf)}
          </span>

          <MapLayersButton
            legendFilters={effectiveFilters}
            legendAsOf={asOf}
          />
          <MapViewsMenu />
          <MapFeatureObjectsButton />
          <MapAttributionsButton filters={effectiveFilters} asOf={asOf} />
        </div>

        <div className="pointer-events-auto flex max-h-[min(60dvh,calc(100dvh-8rem))] w-fit max-w-full flex-col gap-2 overflow-y-auto">
          <div className="w-fit rounded-lg border border-border bg-card/95 p-1 shadow-sm">
            <MapControls />
          </div>
        </div>
      </div>

      <div
        data-testid="map-search-controls"
        className="pointer-events-none absolute top-16 right-3 z-30 flex flex-col items-end gap-1.5 pointer-coarse:top-[4.5rem]"
      >
        <Button
          type="button"
          variant="secondary"
          size="sm"
          className="pointer-coarse:min-h-11 pointer-events-auto h-10 gap-2 rounded-full px-3 shadow-lg"
          aria-label="Szukaj i filtruj"
          onClick={handleSearch}
        >
          <Search aria-hidden="true" />
          <span className="hidden sm:inline">Szukaj i filtruj</span>
        </Button>
        <MapExportControl
          filters={effectiveFilters}
          asOf={asOf}
          className="shadow-lg"
        />
      </div>

      <div className="pointer-events-auto absolute inset-x-3 bottom-[calc(4.75rem+env(safe-area-inset-bottom))] z-30 flex justify-center lg:inset-x-auto lg:bottom-4 lg:left-1/2 lg:-translate-x-1/2">
        <TimeTravelControl
          asOf={asOf}
          onChange={setAsOf}
          className="max-w-full"
        />
      </div>

      {compare.ids.length > 0 && measure === null ? (
        <div
          data-testid="compare-bar"
          role="region"
          aria-label="Porównanie stacji"
          className="pointer-events-auto absolute inset-x-3 bottom-[calc(9.5rem+env(safe-area-inset-bottom))] z-30 flex justify-center lg:inset-x-auto lg:bottom-20 lg:left-1/2 lg:-translate-x-1/2"
        >
          <div className="flex min-w-0 max-w-full flex-wrap items-center justify-center gap-2 rounded-xl border border-border bg-card/95 p-2 shadow-lg backdrop-blur supports-backdrop-filter:bg-card/85 sm:rounded-full sm:px-3">
            <span className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5 text-xs">
              <span className="text-muted-foreground">Porównanie:</span>
              {compare.ids.map((id) => (
                <span
                  key={id}
                  className="inline-flex max-w-full min-w-0 items-center rounded-full bg-muted px-2 py-0.5 font-medium"
                >
                  <span className="max-w-40 truncate">
                    {compare.labels[id] ?? id}
                  </span>
                </span>
              ))}
            </span>
            <div className="flex shrink-0 items-center gap-1.5">
              <Button
                type="button"
                size="sm"
                className="pointer-coarse:min-h-11"
                onClick={() => setCompareOpen(true)}
              >
                <GitCompare aria-hidden="true" />
                Porównaj ({compare.ids.length})
              </Button>
              <Button
                type="button"
                size="sm"
                variant="outline"
                className="pointer-coarse:min-h-11"
                onClick={clearCompareStations}
              >
                Wyczyść
              </Button>
            </div>
          </div>
        </div>
      ) : null}

      <MeasurePanel />
      <StationComparePanel open={compareOpen} onOpenChange={setCompareOpen} />
    </div>
  )
}

/** Alias matching the task interface name for the floating map controls. */
export const MapSearchControls = MapShellControls
