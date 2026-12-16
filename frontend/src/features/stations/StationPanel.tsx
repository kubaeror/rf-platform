import { useMapUiSelection } from '@/features/map/MapUiProvider'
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

  return <StationList asOf={asOf} onFlyTo={flyTo} />
}
