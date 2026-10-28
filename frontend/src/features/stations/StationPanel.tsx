import { useUiStore } from '@/stores/ui'
import type { GeoPoint } from '@/types/api'

import { StationDetailPanel } from './StationDetailPanel'
import { StationList } from './StationList'

const NOOP_FLY_TO: (point: GeoPoint) => void = () => {}

export interface StationPanelProps {
  onFlyTo?: (point: GeoPoint) => void
}

/**
 * The stations tab: the list until a station is selected, then its detail.
 */
export function StationPanel({ onFlyTo }: StationPanelProps) {
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const asOf = useUiStore((state) => state.asOf)

  if (selectedStationId) {
    return (
      <StationDetailPanel
        stationId={selectedStationId}
        asOf={asOf}
        onFlyTo={onFlyTo ?? NOOP_FLY_TO}
      />
    )
  }

  return <StationList asOf={asOf} />
}
