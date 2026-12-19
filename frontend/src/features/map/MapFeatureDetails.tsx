import { X } from 'lucide-react'

import { Button } from '@/components/ui/button'
import { ContextLinks } from '@/features/linkouts/ContextLinks'
import { cn } from '@/lib/utils'

import { layerLabelForStyleLayer } from './layerCatalog'
import {
  buildFeatureDetail,
  type MapFeatureSummary,
} from './mapFeatureDetails'

export interface MapFeatureDetailsProps {
  feature: MapFeatureSummary | null
  onClose?: () => void
  className?: string
}

/**
 * Accessible DOM details panel for a map-only feature. Rows use the same
 * translated detail builder as the map popups; raw fallback keys stay
 * secondary code, never the primary label.
 */
export function MapFeatureDetails({
  feature,
  onClose,
  className,
}: MapFeatureDetailsProps) {
  if (!feature) {
    return null
  }

  const rows = buildFeatureDetail(feature.layerId, feature.properties)
  const layerLabel =
    layerLabelForStyleLayer(feature.layerId) ?? 'Obiekt mapy'
  const [longitude, latitude] = feature.lngLat

  return (
    <section
      data-testid="map-feature-details"
      aria-label={`Szczegóły obiektu: ${feature.title}`}
      className={cn(
        'min-w-0 rounded-lg border border-border bg-card p-3 text-card-foreground shadow-sm',
        className,
      )}
    >
      <header className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <p className="text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
            {layerLabel}
          </p>
          <h3 className="text-sm font-semibold break-words">
            {feature.title}
          </h3>
          {feature.subtitle ? (
            <p className="text-xs text-muted-foreground break-words">
              {feature.subtitle}
            </p>
          ) : null}
        </div>
        {onClose ? (
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label="Zamknij szczegóły"
            className="pointer-coarse:min-h-11 pointer-coarse:min-w-11"
            onClick={onClose}
          >
            <X aria-hidden="true" />
          </Button>
        ) : null}
      </header>

      {rows.length > 0 ? (
        <dl className="mt-3 grid min-w-0 grid-cols-1 gap-x-3 gap-y-1.5 text-sm">
          {rows.map((row, index) => (
            <div
              key={`${row.label}-${row.rawKey ?? index}`}
              className="grid min-w-0 grid-cols-[minmax(0,9rem)_minmax(0,1fr)] gap-2 border-b border-border/50 pb-1.5 last:border-0 last:pb-0"
            >
              <dt className="min-w-0 text-xs text-muted-foreground">
                <span className="break-words">{row.label}</span>
                {row.rawKey ? (
                  <code className="mt-0.5 block text-[10px] break-all opacity-70">
                    {row.rawKey}
                  </code>
                ) : null}
              </dt>
              <dd className="min-w-0 text-sm break-words">
                <span className="break-words">{row.value}</span>
                {row.rawValue ? (
                  <code className="mt-0.5 block font-mono text-[10px] break-all text-muted-foreground select-all">
                    {row.rawValue}
                  </code>
                ) : null}
              </dd>
            </div>
          ))}
        </dl>
      ) : (
        <p className="mt-3 text-sm text-muted-foreground">
          Brak szczegółów obiektu.
        </p>
      )}

      <ContextLinks
        lat={latitude}
        lon={longitude}
        zoom={10}
        heading="Linki zewnętrzne"
        headingLevel={4}
        className="mt-3"
      />
    </section>
  )
}
