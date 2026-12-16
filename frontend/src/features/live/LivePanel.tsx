import { useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { Button } from '@/components/ui/button'
import { SegmentedControl } from '@/components/ui/segmented-control'
import {
  useMapUiActions,
  useMapUiSelection,
} from '@/features/map/MapUiProvider'
import type { LiveSelection } from '@/features/map/mapUiState'

import { LiveAprsList } from './LiveAprsList'
import { LiveMeshList } from './LiveMeshList'
import { LiveRepeaterList } from './LiveRepeaterList'
import { LiveSondeList } from './LiveSondeList'
import { WebSdrList } from './WebSdrList'

type LiveSection = 'repeaters' | 'sondes' | 'aprs' | 'mesh' | 'websdrs'

const LIVE_SECTIONS: { key: LiveSection; label: string }[] = [
  { key: 'repeaters', label: 'Przemienniki' },
  { key: 'sondes', label: 'Sondy' },
  { key: 'aprs', label: 'APRS' },
  { key: 'mesh', label: 'Mesh' },
  { key: 'websdrs', label: 'WebSDR' },
]

function sectionForSelection(
  selection: LiveSelection | null,
): LiveSection | null {
  switch (selection?.kind) {
    case 'repeater':
      return 'repeaters'
    case 'sonde':
      return 'sondes'
    case 'aprs':
      return 'aprs'
    case 'websdr':
      return 'websdrs'
    default:
      return null
  }
}

/**
 * The Live tab: a segmented switcher over the live sources. Live data is
 * current-state only, so historical mode replaces the whole panel.
 */
export function LivePanel() {
  const { asOf, liveSelection } = useMapUiSelection()
  const { setAsOf } = useMapUiActions()
  const [section, setSection] = useState<LiveSection>(
    () => sectionForSelection(liveSelection) ?? 'repeaters',
  )
  const [previousSelection, setPreviousSelection] = useState(liveSelection)

  // A deep link or map click selects an item outside this component; switch
  // to the section that owns it. Manual tab switches are unaffected because
  // this only runs when the selection itself changes.
  if (liveSelection !== previousSelection) {
    setPreviousSelection(liveSelection)

    const next = sectionForSelection(liveSelection)
    if (next) {
      setSection(next)
    }
  }

  if (asOf !== null) {
    return (
      <div
        data-testid="live-panel"
        className="flex min-w-0 flex-col items-start gap-3"
      >
        <EmptyState title="Dane live są dostępne tylko dla teraz." />
        <Button
          type="button"
          size="sm"
          onClick={() => setAsOf(null)}
        >
          Wróć do teraz
        </Button>
      </div>
    )
  }

  return (
    <div
      data-testid="live-panel"
      className="flex min-h-0 min-w-0 flex-col gap-3"
    >
      <SegmentedControl
        value={section}
        onValueChange={setSection}
        options={LIVE_SECTIONS.map(({ key, label }) => ({
          value: key,
          label,
        }))}
        ariaLabel="Sekcje live"
        className="w-full"
      />

      {section === 'repeaters' ? (
        <LiveRepeaterList />
      ) : section === 'sondes' ? (
        <LiveSondeList />
      ) : section === 'aprs' ? (
        <LiveAprsList />
      ) : section === 'mesh' ? (
        <LiveMeshList />
      ) : (
        <WebSdrList />
      )}
    </div>
  )
}
