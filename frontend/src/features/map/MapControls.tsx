import { Crosshair, Radio } from 'lucide-react'

import { Button } from '@/components/ui/button'

import {
  useMapUiActions,
  useMapUiEphemeral,
} from './MapUiProvider'
import type { PanelTab } from './mapUiState'

/** Tool selection buttons layered over the map. */
export function MapControls() {
  const { mapTool: tool } = useMapUiEphemeral()
  const { setMapTool, setPanel, setPanelOpen } = useMapUiActions()

  function toggleTool(next: 'scan' | 'los', tab: PanelTab) {
    setMapTool(tool === next ? 'none' : next)
    setPanel(tab)
    setPanelOpen(true)
  }

  return (
    <div className="flex flex-col gap-2">
      <Button
        type="button"
        size="sm"
        variant={tool === 'scan' ? 'default' : 'secondary'}
        aria-pressed={tool === 'scan'}
        className="pointer-coarse:min-h-11 justify-start"
        onClick={() => toggleTool('scan', 'scanner')}
      >
        <Crosshair aria-hidden="true" />
        Skan obszaru
      </Button>

      <Button
        type="button"
        size="sm"
        variant={tool === 'los' ? 'default' : 'secondary'}
        aria-pressed={tool === 'los'}
        className="pointer-coarse:min-h-11 justify-start"
        onClick={() => toggleTool('los', 'los')}
      >
        <Radio aria-hidden="true" />
        Linia LOS
      </Button>
    </div>
  )
}
