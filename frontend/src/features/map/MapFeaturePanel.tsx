import { useId, useMemo, useState } from 'react'
import { MapPin } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { useAppConfig } from '@/features/config/useAppConfig'
import { Label } from '@/components/ui/label'
import {
  Select,
  SelectContent,
  SelectGroup,
  SelectItem,
  SelectLabel,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { cn } from '@/lib/utils'

import { MapFeatureDetails } from './MapFeatureDetails'
import { MapFeatureList } from './MapFeatureList'
import { useMapUiFilters } from './MapUiProvider'
import type { MapFilters } from './mapUiState'
import {
  filterExperimentalLayers,
  LAYER_CATALOG,
  LAYER_CATEGORIES,
  type LayerDefinition,
} from './layerCatalog'
import type { MapFeatureSummary } from './mapFeatureDetails'
import { layersFromFilters, type MapLayerKey } from './mapSearch'

export interface MapFeaturePanelProps {
  open: boolean
  onOpenChange: (open: boolean) => void
}

function activeLayers(filters: MapFilters): LayerDefinition[] {
  const active = new Set<MapLayerKey>(layersFromFilters(filters))
  return LAYER_CATALOG.filter((layer) => active.has(layer.key))
}

/**
 * Accessible DOM alternative to pointer-only map inspection: lists rendered
 * features for active layers, flies to a selected feature and expands its
 * translated details.
 */
export function MapFeaturePanel({ open, onOpenChange }: MapFeaturePanelProps) {
  const selectId = useId()
  const filters = useMapUiFilters()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const effectiveFilters = useMemo(
    () => filterExperimentalLayers(filters, experimentalMapLayers),
    [filters, experimentalMapLayers],
  )
  const [layerFilter, setLayerFilter] = useState<string>('all')
  const [selectedFeature, setSelectedFeature] =
    useState<MapFeatureSummary | null>(null)

  const active = useMemo(
    () => activeLayers(effectiveFilters),
    [effectiveFilters],
  )
  const activeKeys = useMemo(
    () => new Set(active.map((layer) => layer.key)),
    [active],
  )
  const layerFilterIsActive =
    layerFilter === 'all' || activeKeys.has(layerFilter as MapLayerKey)
  const effectiveLayerFilter = layerFilterIsActive ? layerFilter : 'all'

  // Adjust state during render (not in an effect) so a closed panel or a
  // hidden layer cannot resurrect a stale filter when reopened/reenabled.
  if (!open || !layerFilterIsActive) {
    if (layerFilter !== 'all') {
      setLayerFilter('all')
    }
    if (selectedFeature !== null) {
      setSelectedFeature(null)
    }
  }

  const grouped = LAYER_CATEGORIES.map((category) => ({
    category,
    layers: active.filter((layer) => layer.category === category.id),
  })).filter((group) => group.layers.length > 0)

  function handleOpenChange(next: boolean) {
    if (!next) {
      setSelectedFeature(null)
      setLayerFilter('all')
    }
    onOpenChange(next)
  }

  return (
    <Sheet open={open} onOpenChange={handleOpenChange}>
      <SheetContent
        id="map-feature-panel"
        side="left"
        size="md"
        data-testid="map-feature-panel"
        className="w-full max-w-none gap-0 p-0 sm:max-w-md [&>[data-slot=sheet-body]]:overflow-x-hidden"
      >
        <SheetHeader className="pr-12">
          <SheetTitle>Obiekty mapy</SheetTitle>
          <SheetDescription>
            Obiekty widoczne w obszarze mapy. Wybierz obiekt, aby przenieść
            mapę i zobaczyć szczegóły.
          </SheetDescription>
        </SheetHeader>

        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-4 p-4">
          <div className="flex min-w-0 flex-col gap-1.5">
            <Label htmlFor={selectId}>Warstwa</Label>
            <Select
              value={effectiveLayerFilter}
              onValueChange={(next) => {
                setLayerFilter(next)
                setSelectedFeature(null)
              }}
            >
              <SelectTrigger
                id={selectId}
                aria-label="Warstwa"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent
                position="popper"
                className="max-w-[calc(100vw-2rem)] w-(--radix-select-trigger-width)"
              >
                <SelectItem value="all">
                  Wszystkie aktywne warstwy
                </SelectItem>
                {grouped.map(({ category, layers }) => (
                  <SelectGroup key={category.id}>
                    <SelectLabel>{category.label}</SelectLabel>
                    {layers.map((layer) => (
                      <SelectItem key={layer.key} value={layer.key}>
                        {layer.label}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                ))}
              </SelectContent>
            </Select>
          </div>

          <MapFeatureList
            layerId={effectiveLayerFilter === 'all' ? null : effectiveLayerFilter}
            selectedId={
              selectedFeature
                ? `${selectedFeature.layerId}:${selectedFeature.id}`
                : null
            }
            onSelect={setSelectedFeature}
          />

          {selectedFeature ? (
            <MapFeatureDetails
              feature={selectedFeature}
              onClose={() => setSelectedFeature(null)}
            />
          ) : null}
        </div>
      </SheetContent>
    </Sheet>
  )
}

/** Floating "Obiekty mapy" trigger with its on-demand panel. */
export function MapFeatureObjectsButton({
  className,
}: {
  className?: string
}) {
  const [open, setOpen] = useState(false)

  return (
    <>
      <Button
        type="button"
        variant="secondary"
        size="sm"
        className={cn(
          'pointer-events-auto h-9 gap-1.5 rounded-full shadow-sm pointer-coarse:min-h-11',
          className,
        )}
        aria-label="Obiekty mapy"
        aria-haspopup="dialog"
        aria-expanded={open}
        aria-controls="map-feature-panel"
        onClick={() => setOpen(true)}
      >
        <MapPin aria-hidden="true" />
        <span className="hidden sm:inline">Obiekty mapy</span>
      </Button>
      <MapFeaturePanel open={open} onOpenChange={setOpen} />
    </>
  )
}
