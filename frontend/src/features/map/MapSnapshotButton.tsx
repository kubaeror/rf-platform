import { ImageDown, Loader2 } from 'lucide-react'
import { useMemo, useState } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { useAppConfig } from '@/features/config/useAppConfig'
import { saveBlob } from '@/features/export/download'
import { cn } from '@/lib/utils'

import { activeMapAttributionTexts } from './MapAttributions'
import { filterExperimentalLayers } from './layerCatalog'
import { captureSnapshot } from './mapHandle'
import { useMapUiFilters, useMapUiSelection } from './MapUiProvider'
import { mapSnapshotFilename } from './mapSnapshot'
import type { MapFilters } from './mapUiState'

const SNAPSHOT_SUCCESS = 'Zapisano mapę jako PNG'
const SNAPSHOT_ERROR =
  'Nie udało się zapisać mapy jako PNG. Spróbuj ponownie.'

/**
 * „Zapisz mapę jako PNG” action. Captures the rendered MapLibre canvas with
 * the active layer attributions, timestamp, scale bar and north arrow.
 */
export function MapSnapshotButton({
  className,
  filters: filtersProp,
}: {
  className?: string
  /** Optional effective filter override for callers such as MapShellControls. */
  filters?: MapFilters
}) {
  const storeFilters = useMapUiFilters()
  const { asOf } = useMapUiSelection()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const baseFilters = filtersProp ?? storeFilters
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(baseFilters, experimentalMapLayers),
    [baseFilters, experimentalMapLayers],
  )
  const [busy, setBusy] = useState(false)

  async function handleSnapshot() {
    if (busy) {
      return
    }

    setBusy(true)
    try {
      const blob = await captureSnapshot({
        attributions: activeMapAttributionTexts(effectiveFilters, asOf),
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
