import { useState } from 'react'

import { Button } from '@/components/ui/button'
import { useUiStore, type LiveSelection } from '@/stores/ui'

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
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const liveSelection = useUiStore((state) => state.liveSelection)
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
        className="flex flex-col items-start gap-3 rounded-lg border border-border p-3 text-sm"
      >
        <p role="status">Dane live są dostępne tylko dla teraz.</p>
        <Button
          type="button"
          size="sm"
          className="max-lg:min-h-11"
          onClick={() => setAsOf(null)}
        >
          Wróć do teraz
        </Button>
      </div>
    )
  }

  return (
    <div data-testid="live-panel" className="flex min-h-0 flex-col gap-3">
      <div
        role="group"
        aria-label="Sekcje live"
        className="grid grid-cols-5 gap-1 rounded-lg bg-muted p-1"
      >
        {LIVE_SECTIONS.map(({ key, label }) => (
          <button
            key={key}
            type="button"
            aria-pressed={section === key}
            onClick={() => setSection(key)}
            className={`rounded-md px-2 py-1 text-sm transition-colors max-lg:min-h-11 ${
              section === key
                ? 'bg-background font-medium text-foreground shadow-sm'
                : 'text-muted-foreground hover:text-foreground'
            }`}
          >
            {label}
          </button>
        ))}
      </div>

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
