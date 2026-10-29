import { Crosshair, Radio } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { useUiStore } from '@/stores/ui'

/** Tool selection buttons layered over the map. */
export function MapControls() {
  const tool = useUiStore((state) => state.mapTool)
  const setMapTool = useUiStore((state) => state.setMapTool)

  return (
    <div className="flex flex-col gap-2">
      <Button
        type="button"
        size="sm"
        variant={tool === 'scan' ? 'default' : 'secondary'}
        aria-pressed={tool === 'scan'}
        className="justify-start max-lg:min-h-11"
        onClick={() => setMapTool(tool === 'scan' ? 'none' : 'scan')}
      >
        <Crosshair aria-hidden="true" />
        Skan obszaru
      </Button>

      <Button
        type="button"
        size="sm"
        variant={tool === 'los' ? 'default' : 'secondary'}
        aria-pressed={tool === 'los'}
        className="justify-start max-lg:min-h-11"
        onClick={() => setMapTool(tool === 'los' ? 'none' : 'los')}
      >
        <Radio aria-hidden="true" />
        Linia LOS
      </Button>
    </div>
  )
}
