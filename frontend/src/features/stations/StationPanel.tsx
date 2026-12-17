import { Button } from '@/components/ui/button'
import {
  MAX_COMPARE_STATIONS,
  useMapUiActions,
  useMapUiCompare,
  useMapUiSelection,
} from '@/features/map/MapUiProvider'
import { flyToStation } from '@/features/map/mapHandle'
import type { GeoPoint } from '@/types/api'

import { StationDetailPanel } from './StationDetailPanel'
import { StationList } from './StationList'

export interface StationPanelProps {
  onFlyTo?: (point: GeoPoint) => void
}

/**
 * The stations tab: the list until a station is selected, then its detail.
 * The default fly-to action goes through the live map handle so the panel
 * never silently drops a camera request when it is mounted over `/map`.
 */
export function StationPanel({ onFlyTo }: StationPanelProps) {
  const { selectedStationId, asOf } = useMapUiSelection()
  const compare = useMapUiCompare()
  const { clearCompareStations } = useMapUiActions()
  const flyTo = onFlyTo ?? flyToStation

  if (selectedStationId) {
    return (
      <StationDetailPanel
        stationId={selectedStationId}
        asOf={asOf}
        onFlyTo={flyTo}
      />
    )
  }

  return (
    <div className="flex min-w-0 flex-col gap-3">
      {compare.ids.length > 0 ? (
        <div
          data-testid="station-panel-compare"
          className="flex min-w-0 flex-wrap items-center justify-between gap-2 rounded-lg border border-border bg-muted/40 px-2.5 py-2 text-xs"
        >
          <span>
            Do porównania: {compare.ids.length}/{MAX_COMPARE_STATIONS}
          </span>
          <Button
            type="button"
            size="xs"
            variant="ghost"
            onClick={clearCompareStations}
          >
            Wyczyść porównanie
          </Button>
        </div>
      ) : null}
      <StationList asOf={asOf} onFlyTo={flyTo} />
    </div>
  )
}
