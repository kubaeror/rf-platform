import { useState } from 'react'

import { Button } from '@/components/ui/button'
import { useUiStore } from '@/stores/ui'

import { LiveRepeaterList } from './LiveRepeaterList'
import { LiveSondeList } from './LiveSondeList'
import { WebSdrList } from './WebSdrList'

type LiveSection = 'repeaters' | 'sondes' | 'websdrs'

const LIVE_SECTIONS: { key: LiveSection; label: string }[] = [
  { key: 'repeaters', label: 'Przemienniki' },
  { key: 'sondes', label: 'Sondy' },
  { key: 'websdrs', label: 'WebSDR' },
]

/**
 * The Live tab: a segmented switcher over the three live sources. Live data is
 * current-state only, so historical mode replaces the whole panel.
 */
export function LivePanel() {
  const asOf = useUiStore((state) => state.asOf)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const [section, setSection] = useState<LiveSection>('repeaters')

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
        className="grid grid-cols-3 gap-1 rounded-lg bg-muted p-1"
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
      ) : (
        <WebSdrList />
      )}
    </div>
  )
}
