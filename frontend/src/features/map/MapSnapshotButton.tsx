import { ImageDown, Loader2 } from 'lucide-react'
import { useState } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { saveBlob } from '@/features/export/download'
import { cn } from '@/lib/utils'

import { activeMapAttributionTexts } from './MapAttributions'
import { captureSnapshot } from './mapHandle'
import { useMapUiFilters, useMapUiSelection } from './MapUiProvider'
import { mapSnapshotFilename } from './mapSnapshot'

const SNAPSHOT_SUCCESS = 'Zapisano mapę jako PNG'
const SNAPSHOT_ERROR =
  'Nie udało się zapisać mapy jako PNG. Spróbuj ponownie.'

/**
 * „Zapisz mapę jako PNG” action. Captures the rendered MapLibre canvas with
 * the active layer attributions, timestamp, scale bar and north arrow.
 */
export function MapSnapshotButton({
  className,
}: {
  className?: string
}) {
  const filters = useMapUiFilters()
  const { asOf } = useMapUiSelection()
  const [busy, setBusy] = useState(false)

  async function handleSnapshot() {
    if (busy) {
      return
    }

    setBusy(true)
    try {
      const blob = await captureSnapshot({
        attributions: activeMapAttributionTexts(filters, asOf),
        title: 'RF Platform',
      })
      saveBlob(blob, mapSnapshotFilename())
      toast.success(SNAPSHOT_SUCCESS)
    } catch {
      toast.error(SNAPSHOT_ERROR)
    } finally {
      setBusy(false)
    }
  }

  return (
    <Button
      type="button"
      variant="secondary"
      size="sm"
      className={cn(
        'pointer-events-auto h-10 gap-2 rounded-full px-3 shadow-sm pointer-coarse:min-h-11 pointer-coarse:min-w-11',
        className,
      )}
      aria-label="Zapisz mapę jako PNG"
      title="Zapisz mapę jako PNG"
      aria-busy={busy}
      disabled={busy}
      onClick={() => void handleSnapshot()}
    >
      {busy ? (
        <Loader2 aria-hidden="true" className="animate-spin" />
      ) : (
        <ImageDown aria-hidden="true" />
      )}
      <span className="hidden sm:inline">Zapisz mapę jako PNG</span>
    </Button>
  )
}
