import { useMemo, useState } from 'react'
import { ChevronDown, Layers, X } from 'lucide-react'

import { SearchField } from '@/components/data/search-field'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import { useAppConfig } from '@/features/config/useAppConfig'
import {
  Sheet,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from '@/components/ui/sheet'
import { cn } from '@/lib/utils'

import {
  filterExperimentalLayers,
  isExperimentalLayer,
  LAYER_BY_KEY,
  LAYER_CATEGORIES,
  visibleLayerCatalog,
  type LayerCategory,
  type LayerDefinition,
} from './layerCatalog'
import { hasActiveLegends, MapLegends } from './MapLegends'
import {
  useMapUiActions,
  useMapUiFilters,
  useMapUiLayersOpen,
  useMapUiNetworkView,
  useMapUiSelection,
} from './MapUiProvider'
import type { CoverageMetric } from './networkLayers'
import { layersFromFilters } from './mapSearch'
import type { MapFilters } from './mapUiState'

export interface LayerManagerProps {
  open: boolean
  onOpenChange: (open: boolean) => void
  /**
   * Optional legend source for direct MapView rendering where filters arrive
   * as props. The real map page keeps provider state and props in sync.
   */
  legendFilters?: MapFilters
  legendAsOf?: string | null
  legendCoverageMetric?: CoverageMetric
}

function foldSearch(value: string): string {
  return value
    .toLocaleLowerCase('pl')
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/ł/g, 'l')
}

const CATEGORY_LABELS = new Map<LayerCategory['id'], string>(
  LAYER_CATEGORIES.map((category) => [category.id, category.label]),
)

function layerMatchesQuery(layer: LayerDefinition, query: string): boolean {
  const haystack = foldSearch(
    [
      layer.label,
      layer.title ?? '',
      layer.key,
      CATEGORY_LABELS.get(layer.category) ?? '',
    ].join(' '),
  )

  return haystack.includes(query)
}

function CategorySection({
  category,
  layers,
  filters,
  activeCount,
  totalCount,
  expanded,
  onToggle,
  query,
}: {
  category: LayerCategory
  layers: LayerDefinition[]
  filters: MapFilters
  activeCount: number
  totalCount: number
  expanded: boolean
  onToggle: () => void
  query: string
}) {
  const contentId = `layer-category-${category.id}`
  const headingId = `${contentId}-heading`

  return (
    <fieldset className="min-w-0 rounded-lg border border-border bg-card/70 p-0">
      <legend className="sr-only">{category.label}</legend>
      <button
        id={headingId}
        type="button"
        aria-expanded={expanded}
        aria-controls={contentId}
        onClick={onToggle}
        disabled={Boolean(query)}
        className="pointer-coarse:min-h-11 flex min-h-10 w-full items-center gap-2 rounded-t-lg px-3 text-left text-sm font-semibold text-foreground outline-none hover:bg-muted/60 focus-visible:ring-3 focus-visible:ring-ring/50 disabled:cursor-default disabled:hover:bg-transparent"
      >
        <ChevronDown
          aria-hidden="true"
          className={cn(
            'size-4 shrink-0 transition-transform',
            !expanded && '-rotate-90',
          )}
        />
        <span className="min-w-0 flex-1 break-words">{category.label}</span>
        <Badge
          variant="secondary"
          className="font-mono text-[11px] tabular-nums"
        >
          {activeCount}/{totalCount}
        </Badge>
      </button>
      <div
        id={contentId}
        hidden={!expanded}
        className="flex min-w-0 flex-col gap-0.5 border-t border-border/60 px-2 py-1.5"
      >
        {layers.map((layer) => (
          <LayerToggleRow key={layer.key} layer={layer} filters={filters} />
        ))}
      </div>
    </fieldset>
  )
}

function LayerToggleRow({
  layer,
  filters,
}: {
  layer: LayerDefinition
  filters: MapFilters
}) {
  const { setFilters } = useMapUiActions()
  const parent = layer.parentKey ? LAYER_BY_KEY[layer.parentKey] : null
  const disabled = Boolean(parent && filters[parent.filter] !== true)
  const pendingHintId = layer.pending ? 'lorawan-toggle-pending' : undefined

  return (
    <div
      className={cn(
        'pointer-coarse:min-h-11 flex min-w-0 items-start py-0.5',
        layer.parentKey && 'ml-4',
      )}
    >
      <Checkbox
        id={`layer-toggle-${layer.key}`}
        label={layer.label}
        title={layer.title}
        checked={filters[layer.filter] === true}
        disabled={disabled}
        aria-describedby={pendingHintId}
        onCheckedChange={(checked) => {
          setFilters({ [layer.filter]: checked } as Partial<MapFilters>)
        }}
        className="mt-0.5"
      />
      {layer.pending ? (
        <p
          id={pendingHintId}
          className="ml-7 text-[11px] leading-tight text-muted-foreground"
        >
          {layer.title}
        </p>
      ) : null}
    </div>
  )
}

/**
 * Searchable, grouped layer manager opened on demand from the floating
 * active-layers chip. On small screens it is a full-width sheet; on desktop a
 * right-hand drawer. Toggles write to the map-scoped provider consumed by
 * MapView, so URL/state synchronization is unchanged.
 */
export function LayerManager({
  open,
  onOpenChange,
  legendFilters,
  legendAsOf,
  legendCoverageMetric,
}: LayerManagerProps) {
  const filters = useMapUiFilters()
  const { asOf } = useMapUiSelection()
  const { coverageMetric } = useMapUiNetworkView()
  const effectiveCoverageMetric = legendCoverageMetric ?? coverageMetric ?? undefined
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const catalog = useMemo(
    () => visibleLayerCatalog(experimentalMapLayers),
    [experimentalMapLayers],
  )
  const [query, setQuery] = useState('')
  const [collapsed, setCollapsed] = useState<Set<LayerCategory['id']>>(
    () => new Set(),
  )

  const foldedQuery = foldSearch(query.trim())
  const filteredLayers = useMemo(
    () =>
      foldedQuery
        ? catalog.filter((layer) => layerMatchesQuery(layer, foldedQuery))
        : catalog,
    [catalog, foldedQuery],
  )

  const visibleCategories = LAYER_CATEGORIES.map((category) => ({
    category,
    layers: filteredLayers.filter(
      (layer) => layer.category === category.id,
    ),
  })).filter((entry) => entry.layers.length > 0)

  const activeLayerCount = layersFromFilters(filters).filter(
    (key) => experimentalMapLayers || !isExperimentalLayer(key),
  ).length
  const effectiveLegendFilters = filterExperimentalLayers(
    legendFilters ?? filters,
    experimentalMapLayers,
  )
  const effectiveLegendAsOf = legendAsOf === undefined ? asOf : legendAsOf
  const legendsVisible = hasActiveLegends(
    effectiveLegendFilters,
    effectiveLegendAsOf,
  )

  function toggleCategory(categoryId: LayerCategory['id']) {
    setCollapsed((current) => {
      const next = new Set(current)
      if (next.has(categoryId)) {
        next.delete(categoryId)
      } else {
        next.add(categoryId)
      }
      return next
    })
  }

  function handleOpenChange(nextOpen: boolean) {
    if (!nextOpen) {
      setQuery('')
      setCollapsed(new Set())
    }
    onOpenChange(nextOpen)
  }

  return (
    <Sheet open={open} onOpenChange={handleOpenChange}>
      <SheetContent
        id="map-layer-toggles"
        data-testid="layer-manager"
        side="right"
        size="md"
        className="w-full max-w-none gap-0 p-0 sm:max-w-md [&>[data-slot=sheet-body]]:overflow-x-hidden"
      >
        <SheetHeader className="pr-12">
          <SheetTitle>Menedżer warstw</SheetTitle>
          <SheetDescription>
            Włączaj warstwy mapy, wyszukuj je i przeglądaj legendy.
          </SheetDescription>
          <div className="flex flex-wrap items-center gap-1.5 pt-1">
            <Badge
              variant="secondary"
              data-testid="layer-manager-active-count"
              aria-live="polite"
              className="font-mono text-[11px] tabular-nums"
            >
              Aktywne: {activeLayerCount}
            </Badge>
          </div>
        </SheetHeader>

        <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-3 p-4">
          <div className="flex min-w-0 flex-wrap items-end gap-2">
            <SearchField
              label="Szukaj warstw"
              value={query}
              onChange={setQuery}
              placeholder="Szukaj warstw…"
              className="min-w-0 flex-1"
            />
            {query ? (
              <Button
                type="button"
                variant="outline"
                size="sm"
                aria-label="Wyczyść wyszukiwanie"
                className="pointer-coarse:min-h-11"
                onClick={() => setQuery('')}
              >
                <X aria-hidden="true" />
                Wyczyść
              </Button>
            ) : null}
          </div>

          {visibleCategories.length === 0 ? (
            <div
              role="status"
              className="rounded-lg border border-dashed border-border bg-muted/30 px-4 py-6 text-center text-sm text-muted-foreground"
            >
              Nie znaleziono warstw pasujących do „{query.trim()}”.
            </div>
          ) : (
            <div className="flex min-w-0 flex-col gap-3">
              {visibleCategories.map(({ category, layers }) => (
                <CategorySection
                  key={category.id}
                  category={category}
                  layers={layers}
                  filters={filters}
                  activeCount={
                    catalog.filter(
                      (layer) =>
                        layer.category === category.id &&
                        filters[layer.filter] === true,
                    ).length
                  }
                  totalCount={
                    catalog.filter(
                      (layer) => layer.category === category.id,
                    ).length
                  }
                  expanded={Boolean(foldedQuery) || !collapsed.has(category.id)}
                  onToggle={() => toggleCategory(category.id)}
                  query={foldedQuery}
                />
              ))}
            </div>
          )}

          {legendsVisible ? (
            <details
              open
              data-testid="layer-manager-legends"
              className="min-w-0 shrink-0 rounded-lg border border-border bg-muted/20 p-2"
            >
              <summary className="pointer-coarse:min-h-11 flex min-h-9 cursor-pointer items-center text-sm font-semibold text-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50">
                Aktywne legendy
              </summary>
              <div className="mt-2 min-w-0">
                <MapLegends
                  filters={effectiveLegendFilters}
                  asOf={effectiveLegendAsOf}
                  coverageMetric={effectiveCoverageMetric}
                />
              </div>
            </details>
          ) : null}
        </div>
      </SheetContent>
    </Sheet>
  )
}

export interface MapLayersButtonProps {
  legendFilters?: MapFilters
  legendAsOf?: string | null
  legendCoverageMetric?: CoverageMetric
  className?: string
}

/**
 * Floating active-layers chip and its on-demand manager. Used by both
 * MapShellControls (the real map page) and MapView's built-in controls.
 */
export function MapLayersButton({
  legendFilters,
  legendAsOf,
  legendCoverageMetric,
  className,
}: MapLayersButtonProps) {
  const layersOpen = useMapUiLayersOpen()
  const filters = useMapUiFilters()
  const { setLayersOpen } = useMapUiActions()
  const { config } = useAppConfig()
  const experimentalMapLayers = config.features.experimental_map_layers
  const activeLayerCount = layersFromFilters(filters).filter(
    (key) => experimentalMapLayers || !isExperimentalLayer(key),
  ).length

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
        aria-expanded={layersOpen}
        aria-haspopup="dialog"
        aria-controls="map-layer-toggles"
        onClick={() => setLayersOpen(!layersOpen)}
      >
        <Layers aria-hidden="true" />
        <span className="sr-only sm:not-sr-only">Warstwy</span>
        <span
          data-testid="active-layer-count"
          aria-hidden="true"
          className="rounded-full bg-background px-1.5 font-mono text-[11px] tabular-nums"
        >
          {activeLayerCount}
        </span>
        {' '}
        <span className="sr-only">(aktywne: {activeLayerCount})</span>
      </Button>
      <LayerManager
        open={layersOpen}
        onOpenChange={setLayersOpen}
        legendFilters={legendFilters}
        legendAsOf={legendAsOf}
        legendCoverageMetric={legendCoverageMetric}
      />
    </>
  )
}


