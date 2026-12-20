import { useMemo, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { ErrorState } from '@/components/data/error-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { Button } from '@/components/ui/button'
import { SegmentedControl } from '@/components/ui/segmented-control'
import { formatCount } from '@/lib/format'
import { cn } from '@/lib/utils'
import { useChartPalette } from '@/theme/chartPalette'
import type { RegionChoroplethFeature } from '@/types/api'

import type {
  CoverageFilters,
  CoverageRegionLevel,
} from './analyticsSearch'
import {
  CHOROPLETH_HEIGHT,
  CHOROPLETH_WIDTH,
  combinedGeometryBounds,
  projectGeometry,
} from './choroplethProjection'
import { useCoverageRegions } from './useAnalytics'

export type ChoroplethMetric = 'stations' | 'channels'

/** Five sequential class labels (zero plus four shares of the maximum). */
export const CHOROPLETH_CLASS_LABELS = [
  '0',
  'do 25% maks.',
  '25–50% maks.',
  '50–75% maks.',
  '75–100% maks.',
] as const

const METRIC_OPTIONS = [
  { value: 'stations', label: 'Stacje' },
  { value: 'channels', label: 'Kanały' },
] as const

const LEVEL_OPTIONS = [
  { value: '1', label: 'Województwa' },
  { value: '2', label: 'Powiaty' },
] as const

const EMPTY_FEATURES: RegionChoroplethFeature[] = []

function metricValue(
  feature: RegionChoroplethFeature,
  metric: ChoroplethMetric,
): number {
  return metric === 'stations' ? feature.stations : feature.channels
}

export function choroplethClass(value: number, maximum: number): number {
  if (
    !Number.isFinite(value) ||
    !Number.isFinite(maximum) ||
    value <= 0 ||
    maximum <= 0
  ) {
    return 0
  }

  const share = value / maximum
  if (share <= 0.25) return 1
  if (share <= 0.5) return 2
  if (share <= 0.75) return 3
  return 4
}

function metricUnit(metric: ChoroplethMetric): string {
  return metric === 'stations' ? 'stacji' : 'kanałów'
}

/** Polish plural form for a whole count (1 / 2–4 / 5+, with 12–14 exceptions). */
function polishPlural(
  count: number,
  one: string,
  few: string,
  many: string,
): string {
  const absolute = Math.abs(Math.trunc(count))
  const mod10 = absolute % 10
  const mod100 = absolute % 100

  if (absolute === 1) {
    return one
  }
  if (mod10 >= 2 && mod10 <= 4 && (mod100 < 12 || mod100 > 14)) {
    return few
  }
  return many
}

export interface RegionChoroplethProps {
  filters?: CoverageFilters
  selectedRegion?: string
  onSelectRegion?: (code: string | undefined) => void
  /** Controlled boundary level: 1 voivodeships (default), 2 counties. */
  level?: 1 | 2
  onLevelChange?: (level: 1 | 2) => void
}

/**
 * Voivodeship/county choropleth drawn as a dependency-free inline SVG (no
 * MapLibre) over `/api/v1/analytics/coverage/regions` with the same URL filters
 * as the coverage snapshot. The level toggle requests level 1 (voivodeships,
 * default) or level 2 (counties, simplified 4-digit TERYT boundaries). The SVG
 * carries the summary label; an adjacent keyboard-accessible region/county
 * button list is the equivalent selection control and the paths also select on
 * click. Zero/small classes use theme-aware sequential colours from
 * `chartPalette`.
 */
export function RegionChoropleth({
  filters = {},
  selectedRegion,
  onSelectRegion,
  level,
  onLevelChange,
}: RegionChoroplethProps) {
  const [metric, setMetric] = useState<ChoroplethMetric>('stations')
  const [internalLevel, setInternalLevel] = useState<CoverageRegionLevel>(
    level === 2 ? '2' : '1',
  )
  const activeLevel: 1 | 2 = level ?? (internalLevel === '2' ? 2 : 1)
  const palette = useChartPalette()
  const { data, isPending, isFetching, isError, error, refetch } =
    useCoverageRegions(filters, activeLevel)
  const features = data?.features ?? EMPTY_FEATURES

  function handleLevelChange(next: CoverageRegionLevel) {
    setInternalLevel(next)
    onLevelChange?.(next === '2' ? 2 : 1)
  }

  const maximum = useMemo(
    () =>
      features.reduce(
        (current, feature) =>
          Math.max(current, metricValue(feature, metric)),
        0,
      ),
    [features, metric],
  )
  const bounds = useMemo(
    () => combinedGeometryBounds(features.map((feature) => feature.geometry)),
    [features],
  )
  const projected = useMemo(
    () =>
      features.map((feature) => ({
        feature,
        path: projectGeometry(
          feature.geometry,
          CHOROPLETH_WIDTH,
          CHOROPLETH_HEIGHT,
          bounds ?? undefined,
        ),
      })),
    [bounds, features],
  )

  const metricLabel = metric === 'stations' ? 'Stacje' : 'Kanały'
  // Prefer the response level for labels so stale/cached features are never
  // described under the wrong administrative level.
  const responseLevel = data?.level ?? activeLevel
  const isCounties = responseLevel === 2
  const unitNoun = isCounties ? 'powiatów' : 'województw'
  const regionNoun = isCounties
    ? polishPlural(features.length, 'powiat', 'powiaty', 'powiatów')
    : polishPlural(
        features.length,
        'województwo',
        'województwa',
        'województw',
      )
  const selectedFeature = features.find(
    (feature) => feature.teryt_code === selectedRegion,
  )
  const total = features.reduce(
    (sum, feature) => sum + metricValue(feature, metric),
    0,
  )
  const mapLabel = `Mapa pokrycia ${unitNoun} — ${metricLabel}: ${formatCount(
    features.length,
  )} ${regionNoun}, suma ${formatCount(total)}${
    selectedFeature ? `, wybrano ${selectedFeature.name}` : ''
  }`

  return (
    <div
      data-testid="region-choropleth"
      aria-busy={isFetching || undefined}
      className="flex min-w-0 flex-col gap-3"
    >
      <div className="flex min-w-0 flex-wrap items-center justify-between gap-2">
        <div className="flex min-w-0 flex-wrap items-center gap-2">
          <span className="text-xs text-muted-foreground">Metryka</span>
          <SegmentedControl<ChoroplethMetric>
            ariaLabel="Metryka choropletu"
            value={metric}
            onValueChange={setMetric}
            options={METRIC_OPTIONS}
          />
          <span className="text-xs text-muted-foreground">Poziom</span>
          <SegmentedControl<CoverageRegionLevel>
            ariaLabel="Poziom choropletu"
            value={activeLevel === 2 ? '2' : '1'}
            onValueChange={handleLevelChange}
            options={LEVEL_OPTIONS}
          />
        </div>
        {selectedRegion ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            onClick={() => onSelectRegion?.(undefined)}
          >
            Wyczyść wybór regionu
          </Button>
        ) : null}
      </div>

      {isFetching && data ? (
        <p
          role="status"
          aria-live="polite"
          data-testid="choropleth-updating"
          className="text-xs text-muted-foreground"
        >
          Aktualizowanie choropletu…
        </p>
      ) : null}

      <QueryState
        isPending={isPending && !data}
        isError={isError && !data}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać choropletu regionów."
        isEmpty={!isError && data !== undefined && features.length === 0}
        loading={<LoadingState />}
        empty={
          <EmptyState
            title={
              isCounties
                ? 'Brak granic powiatów w bazie — pokazano tabelę regionów'
                : 'Brak granic administracyjnych w bazie — pokazano tabelę regionów'
            }
          />
        }
      >
        {data ? (
          <>
            {isError ? (
              <ErrorState
                message="Nie udało się odświeżyć choropletu regionów. Pokazuję ostatnie znane dane."
                onRetry={() => refetch({ throwOnError: true })}
              />
            ) : null}

            {features.length === 0 ? (
              <EmptyState
                title={
                  isCounties
                    ? 'Brak granic powiatów w bazie — pokazano tabelę regionów'
                    : 'Brak granic administracyjnych w bazie — pokazano tabelę regionów'
                }
              />
            ) : (
              <div className="grid min-w-0 gap-3 @3xl:grid-cols-[minmax(0,1fr)_minmax(0,18rem)]">
              <div className="min-w-0 rounded-lg border border-border bg-card p-2">
                <svg
                  data-testid="region-choropleth-svg"
                  role="img"
                  aria-label={mapLabel}
                  viewBox={`0 0 ${CHOROPLETH_WIDTH} ${CHOROPLETH_HEIGHT}`}
                  preserveAspectRatio="xMidYMid meet"
                  className="block h-auto w-full min-w-0 text-foreground"
                >
                  {projected.map(({ feature, path }) => {
                    if (!path) {
                      return null
                    }
                    const selected = feature.teryt_code === selectedRegion
                    const value = metricValue(feature, metric)
                    const classIndex = choroplethClass(value, maximum)

                    return (
                      <path
                        key={feature.teryt_code}
                        data-testid={`choropleth-region-${feature.teryt_code}`}
                        data-region-code={feature.teryt_code}
                        data-selected={selected ? 'true' : 'false'}
                        data-class={classIndex}
                        d={path}
                        fill={palette.choropleth[classIndex]}
                        fillRule="evenodd"
                        clipRule="evenodd"
                        stroke={
                          selected ? 'currentColor' : palette.background
                        }
                        strokeWidth={selected ? 2.5 : 1}
                        className="cursor-pointer transition-opacity hover:opacity-80"
                        onClick={() => onSelectRegion?.(feature.teryt_code)}
                      >
                        <title>{`${feature.name}: ${formatCount(value)} ${metricUnit(metric)}`}</title>
                      </path>
                    )
                  })}
                </svg>
              </div>

              <div className="flex min-w-0 flex-col gap-2">
                <div
                  data-testid="choropleth-legend"
                  role="group"
                  aria-label="Legenda choropletu"
                  className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted-foreground"
                >
                  {CHOROPLETH_CLASS_LABELS.map((label, index) => (
                    <span
                      key={label}
                      className="inline-flex items-center gap-1.5"
                    >
                      <span
                        aria-hidden="true"
                        data-choropleth-class={index}
                        className="size-3 shrink-0 rounded-sm border border-border"
                        style={{
                          backgroundColor: palette.choropleth[index],
                        }}
                      />
                      <span>{label}</span>
                    </span>
                  ))}
                </div>

                <ul
                  data-testid="choropleth-region-list"
                  aria-label={
                    isCounties ? 'Powiaty na mapie' : 'Województwa na mapie'
                  }
                  className={cn(
                    'grid min-w-0 gap-1 sm:grid-cols-2 lg:grid-cols-1',
                    isCounties &&
                      'max-h-96 overflow-y-auto pr-1 focus-within:ring-2 focus-within:ring-ring/50',
                  )}
                >
                  {features.map((feature) => {
                    const selected =
                      feature.teryt_code === selectedRegion
                    const value = metricValue(feature, metric)

                    return (
                      <li
                        key={feature.teryt_code}
                        className="min-w-0"
                      >
                        <button
                          type="button"
                          aria-pressed={selected}
                          data-testid={`choropleth-region-button-${feature.teryt_code}`}
                          onClick={() =>
                            onSelectRegion?.(feature.teryt_code)
                          }
                          className={cn(
                            'pointer-coarse:min-h-11 flex w-full min-w-0 items-center justify-between gap-2 rounded-md border px-2 py-1.5 text-left text-sm transition-colors outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50',
                            selected
                              ? 'border-primary bg-muted font-semibold'
                              : 'border-border bg-background hover:bg-muted/50',
                          )}
                        >
                          <span className="min-w-0 break-words">
                            {feature.name}
                          </span>
                          <span className="shrink-0 text-xs tabular-nums text-muted-foreground">
                            {formatCount(value)} {metricUnit(metric)}
                          </span>
                        </button>
                      </li>
                    )
                  })}
                </ul>
              </div>
            </div>
            )}
          </>
        ) : null}
      </QueryState>
    </div>
  )
}
