import { useCallback, useEffect, useMemo, useState, type KeyboardEvent } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { Badge } from '@/components/ui/badge'
import { cn } from '@/lib/utils'

import { LAYER_BY_KEY, canonicalFeatureLayerId } from './layerCatalog'
import {
  flyTo,
  queryVisibleFeatures,
  subscribeViewport,
  type MapFeatureSummary,
} from './mapHandle'
import { isMapLayerKey } from './mapSearch'

export interface MapFeatureListProps {
  /**
   * Optional layer filter: a URL layer key (e.g. `stations`), a MapLibre
   * style layer id, or null/`all` for every visible feature.
   */
  layerId?: string | null
  onSelect?: (feature: MapFeatureSummary) => void
  selectedId?: string | null
  className?: string
}

function featureMatchesLayer(
  feature: MapFeatureSummary,
  layerId: string | null | undefined,
): boolean {
  if (!layerId || layerId === 'all') {
    return true
  }

  const canonical = canonicalFeatureLayerId(feature.layerId)
  if (
    layerId === feature.layerId ||
    layerId === canonical ||
    canonicalFeatureLayerId(layerId) === canonical
  ) {
    return true
  }

  if (isMapLayerKey(layerId)) {
    const definition = LAYER_BY_KEY[layerId]
    return definition.styleLayers.some(
      (styleLayer) => canonicalFeatureLayerId(styleLayer) === canonical,
    )
  }

  return false
}

function layerLabel(feature: MapFeatureSummary): string {
  if (isMapLayerKey(feature.layerId)) {
    return LAYER_BY_KEY[feature.layerId].label
  }

  for (const definition of Object.values(LAYER_BY_KEY)) {
    if (
      definition.styleLayers.some(
        (styleLayer) =>
          canonicalFeatureLayerId(styleLayer) ===
          canonicalFeatureLayerId(feature.layerId),
      )
    ) {
      return definition.label
    }
  }

  return 'Obiekt mapy'
}

/**
 * Keyboard-accessible list of features currently rendered by the map. It
 * queries the imperative MapHandle and refreshes whenever the viewport or
 * rendered sources settle. Selecting a row flies the map to the feature and
 * reports the summary to the parent details panel.
 */
export function MapFeatureList({
  layerId,
  onSelect,
  selectedId,
  className,
}: MapFeatureListProps) {
  const [allFeatures, setAllFeatures] = useState<MapFeatureSummary[]>(() =>
    queryVisibleFeatures(),
  )

  const refresh = useCallback(() => {
    setAllFeatures(queryVisibleFeatures())
  }, [])

  useEffect(() => {
    return subscribeViewport(refresh)
  }, [refresh])

  const features = useMemo(
    () =>
      allFeatures.filter((feature) =>
        featureMatchesLayer(feature, layerId),
      ),
    [allFeatures, layerId],
  )

  const liveMessage = `Widoczne obiekty: ${features.length}`

  function activate(feature: MapFeatureSummary) {
    flyTo({ lat: feature.lngLat[1], lon: feature.lngLat[0] })
    onSelect?.(feature)
  }

  function handleKeyDown(
    event: KeyboardEvent<HTMLDivElement>,
    feature: MapFeatureSummary,
  ) {
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault()
      activate(feature)
    }
  }

  return (
    <div
      data-testid="map-feature-list"
      className={cn('flex min-w-0 flex-col gap-2', className)}
    >
      <p
        role="status"
        aria-live="polite"
        data-testid="map-feature-count"
        className="text-xs font-medium text-muted-foreground"
      >
        {liveMessage}
      </p>

      {features.length === 0 ? (
        <EmptyState
          title="Brak widocznych obiektów"
          description="Przesuń lub przybliż mapę, aby zobaczyć obiekty w wybranej warstwie."
        />
      ) : (
        <ul
          aria-label="Obiekty mapy"
          className="flex min-w-0 flex-col gap-1.5"
        >
          {features.map((feature, index) => {
            const rowId = `${feature.layerId}:${feature.id}:${index}`
            const isSelected = Boolean(
              selectedId &&
                (selectedId === feature.id ||
                  selectedId === `${feature.layerId}:${feature.id}`),
            )

            return (
              <li key={rowId} className="min-w-0">
                <div
                  role="button"
                  tabIndex={0}
                  data-testid="map-feature-row"
                  aria-current={isSelected ? 'true' : undefined}
                  onClick={() => activate(feature)}
                  onKeyDown={(event) => handleKeyDown(event, feature)}
                  className={cn(
                    'pointer-coarse:min-h-12 flex min-h-11 min-w-0 cursor-pointer flex-col gap-0.5 rounded-lg border border-transparent px-3 py-2 text-left outline-none transition-colors hover:bg-muted/60 focus-visible:ring-3 focus-visible:ring-ring/50',
                    isSelected && 'border-ring bg-muted/60',
                  )}
                >
                  <span className="flex min-w-0 flex-wrap items-center gap-1.5">
                    <span className="min-w-0 text-sm font-medium break-words">
                      {feature.title}
                    </span>
                    <Badge
                      variant="outline"
                      className="max-w-full truncate text-[10px]"
                    >
                      {layerLabel(feature)}
                    </Badge>
                  </span>
                  {feature.subtitle ? (
                    <span className="text-xs break-words text-muted-foreground">
                      {feature.subtitle}
                    </span>
                  ) : null}
                </div>
              </li>
            )
          })}
        </ul>
      )}
    </div>
  )
}
