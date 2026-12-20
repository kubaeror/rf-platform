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
import { mapExportFilename } from './mapSnapshot'
import type { MapFilters } from './mapUiState'

export const MAP_EXPORT_DISCLAIMER =
  'Eksport PNG: atrybucje aktywnych warstw są zapisane w stopce pliku; legenda nie jest częścią PNG.'
export const MAP_EXPORT_SUCCESS_MESSAGE =
  'Zapisano mapę jako PNG — mapa zawiera atrybucje aktywnych warstw w stopce; legenda nie jest częścią pliku.'
const SNAPSHOT_ERROR =
  'Nie udało się zapisać mapy jako PNG. Spróbuj ponownie.'

export interface MapExportControlProps {
  className?: string
  /** Optional effective filter override for callers such as MapShellControls. */
  filters?: MapFilters
  /** Optional historical date override (defaults to the provider selection). */
  asOf?: string | null
}

/**
 * Single PNG export control for `/map`. It reuses the existing deterministic
 * snapshot compositor (canvas -> `toBlob('image/png')` with WebGL
 * `preserveDrawingBuffer: true`, active-layer attribution footer and title)
 * and downloads `rf-map-YYYYMMDD.png`. The visible notice/disclaimer shows
 * that the legend is not part of the raster export and exposes the active
 * attributions before download.
 */
export function MapExportControl({
  className,
  filters: filtersProp,
  asOf: asOfProp,
}: MapExportControlProps) {
  const storeFilters = useMapUiFilters()
  const { asOf: storeAsOf } = useMapUiSelection()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const baseFilters = filtersProp ?? storeFilters
  const effectiveAsOf = asOfProp === undefined ? storeAsOf : asOfProp
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(baseFilters, experimentalMapLayers),
    [baseFilters, experimentalMapLayers],
  )
  const attributions = useMemo(
    () => activeMapAttributionTexts(effectiveFilters, effectiveAsOf),
    [effectiveAsOf, effectiveFilters],
  )
  const [busy, setBusy] = useState(false)

  async function handleExport() {
    if (busy) {
      return
    }

    setBusy(true)
    try {
      const blob = await captureSnapshot({
        attributions,
        title: 'RF Platform',
      })
      saveBlob(blob, mapExportFilename())
      toast.success(MAP_EXPORT_SUCCESS_MESSAGE)
    } catch {
      toast.error(SNAPSHOT_ERROR)
    } finally {
      setBusy(false)
    }
  }

  return (
    <div className="pointer-events-none flex max-w-full flex-col items-end gap-1">
      <Button
        type="button"
        variant="secondary"
        size="sm"
        className={cn(
          'pointer-events-auto h-10 gap-2 rounded-full px-3 shadow-sm pointer-coarse:min-h-11 pointer-coarse:min-w-11',
          className,
        )}
        aria-label="Eksport mapy (PNG)"
        title="Eksport mapy (PNG)"
        aria-describedby="map-export-notice"
        aria-busy={busy}
        disabled={busy}
        onClick={() => void handleExport()}
      >
        {busy ? (
          <Loader2 aria-hidden="true" className="animate-spin" />
        ) : (
          <ImageDown aria-hidden="true" />
        )}
        <span className="hidden sm:inline">Eksport mapy (PNG)</span>
      </Button>
      <p
        id="map-export-notice"
        data-testid="map-export-notice"
        className="pointer-events-none max-w-[9rem] rounded-md sm:max-w-[16rem] border border-border bg-card/90 px-2 py-1 text-[10px] leading-tight text-muted-foreground shadow-sm backdrop-blur supports-backdrop-filter:bg-card/80"
      >
        {MAP_EXPORT_DISCLAIMER}
        <span className="sr-only">
          {' '}
          {attributions.join(' · ')}
        </span>
      </p>
    </div>
  )
}
