import type { ReactNode } from 'react'

import { SPACE_WEATHER_ATTRIBUTION } from '@/features/propagation/format'
import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_LICENSE,
} from '@/features/environment/airQuality'
import {
  DAB_ATTRIBUTION,
  DAB_LAYER_LABEL,
  DAB_SCOPE_LEGEND,
} from '@/features/broadcast/dab'
import {
  DVB_ATTRIBUTION,
  DVB_LAYER_LABEL,
  DVB_SCOPE_LEGEND,
} from '@/features/broadcast/dvb'
import {
  AMATEUR_LAYER_LABEL,
  AMATEUR_PZK_ATTRIBUTION,
  AMATEUR_STATUS_LEGEND,
} from '@/features/amateur/amateur'
import {
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_LAYER_LABEL,
  ATLAS_STATUS_LEGEND,
} from '@/features/atlas/atlas'
import { BTS_OPENCELLID_ATTRIBUTION } from '@/features/bts/bts'
import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_LAYER_LABEL,
  CELLS_SCOPE_NOTE,
  CELLS_ZOOM_NOTE,
  CELL_RADIO_LEGEND,
} from '@/features/cells/cells'
import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_NOTE,
} from '@/features/satellites/satellitePositions'
import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_WARNING,
  MARITIME_DEPTH_LEGEND,
  MARITIME_EUNIS_LEVEL2_LEGEND,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HABITATS_MODELLED,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_RESTRICTION_LEGEND,
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_WIND_STATUS_LEGEND,
} from '@/features/maritime/maritime'
import {
  BTS_CLUSTERS_LAYER_LABEL,
  BTS_CLUSTERS_NOTE,
  BTS_HEATMAP_LAYER_LABEL,
  BTS_HEATMAP_NOTE,
} from './btsDensity'
import { useTheme } from '@/theme/ThemeProvider'

import { getMapPalette, type MapPalette } from './mapPalette'
import type { MapFilters } from './mapUiState'
import {
  DEFAULT_COVERAGE_METRIC,
  NETWORK_DATA_INCOMPLETE_NOTE,
  networkEnrichmentLegend,
  networkLayerLegend,
  type CoverageMetric,
  type NetworkEnrichmentLegendKey,
  type NetworkLegendKey,
} from './networkLayers'
import {
  ROUTE_LINE_LEGEND_NOTES,
  ROUTE_SHARED_LEGEND_NOTES,
  routeLayerLegend,
  routeLegendTitle,
  type RouteLegendKey,
} from './routeLayers'
import { NETWORK_ATTRIBUTION } from '@/features/network/network'

export interface MapLegendsProps {
  filters: MapFilters
  asOf: string | null
  coverageMetric?: CoverageMetric
}

/** Whether any active layer has legend/attribution content to show. */
export function hasActiveLegends(
  filters: MapFilters,
  asOf: string | null,
): boolean {
  // The Maidenhead grid is data-independent and stays visible in historical
  // mode; every other legend describes current-only data.
  if (asOf !== null) {
    return Boolean(filters.showMaidenheadGrid)
  }

  return Boolean(
    filters.showMaidenheadGrid ||
      filters.showMaritimeZones ||
      filters.showMaritimePorts ||
      filters.showMaritimeFeatures ||
      filters.showMaritimeBathymetry ||
      filters.showSeabedHabitats ||
      filters.showHumanActivities ||
      filters.showAmateurNodes ||
      filters.showAtlasProbes ||
      filters.showCellSites ||
      filters.showBtsSites ||
      filters.showBtsClusters ||
      filters.showBtsHeatmap ||
      filters.showSatellitePositions ||
      filters.showBroadcastDvbSites ||
      filters.showBroadcastSites ||
      filters.showAirQuality ||
      filters.showDrapHaf ||
      filters.showNetworkCities ||
      filters.showNetworkCityBoundaries ||
      filters.showNetworkFacilities ||
      filters.showNetworkIxps ||
      filters.showFiberRoutes ||
      filters.showSubmarineCables ||
      filters.showSubmarineLandings ||
      filters.showNetworkPerformance ||
      filters.showNetworkCoverage ||
      filters.showNetworkAsnPresence ||
      filters.showNetworkOutageEvents ||
      filters.showPathHighlight,
  )
}

const LEGEND_CLASS =
  'w-full min-w-0 max-w-[calc(100vw-2rem)] rounded-md border border-border bg-card/95 px-2 py-1.5 text-[11px] text-muted-foreground [overflow-wrap:anywhere]'

const SUMMARY_CLASS =
  'flex min-h-8 cursor-pointer list-none items-center justify-between gap-2 rounded-sm font-semibold text-foreground outline-none focus-visible:ring-3 focus-visible:ring-ring/50 pointer-coarse:min-h-11 [&::-webkit-details-marker]:hidden'

function Legend({
  testId,
  title,
  children,
}: {
  testId: string
  title: string
  children: ReactNode
}) {
  return (
    <details open data-testid={testId} className={LEGEND_CLASS}>
      <summary className={SUMMARY_CLASS}>
        <span className="min-w-0 break-words">{title}</span>
      </summary>
      <div className="mt-1 flex min-w-0 flex-col gap-1 break-words">
        {children}
      </div>
    </details>
  )
}

function LegendList({
  items,
}: {
  items: readonly {
    key: string
    label: string
    swatch: string
    shape: 'dot' | 'bar' | 'dashed'
  }[]
}) {
  return (
    <ul className="flex flex-wrap gap-x-3 gap-y-1">
      {items.map((item) => (
        <li key={item.key} className="flex items-center gap-1">
          {item.shape === 'dashed' ? (
            <span
              aria-hidden="true"
              className="inline-block h-0 w-4 shrink-0 border-t-2 border-dashed"
              style={{ borderColor: item.swatch }}
            />
          ) : (
            <span
              aria-hidden="true"
              className={
                item.shape === 'bar'
                  ? 'inline-block h-0.5 w-4 shrink-0'
                  : 'inline-block size-2 shrink-0 rounded-full'
              }
              style={{ backgroundColor: item.swatch }}
            />
          )}
          {item.label}
        </li>
      ))}
    </ul>
  )
}

/**
 * Compact, collapsible legends/attributions for active layers. Rendered
 * inside the layer manager so legends never cover the map (especially on
 * mobile) and disappear as soon as their layer is hidden or historical mode
 * is active for current-only layers.
 */
export function MapLegends({
  filters,
  asOf,
  coverageMetric = DEFAULT_COVERAGE_METRIC,
}: MapLegendsProps) {
  const { theme } = useTheme()
  const palette = getMapPalette(theme)
  const current = asOf === null

  const maritimeVisible =
    current &&
    (filters.showMaritimeZones ||
      filters.showMaritimePorts ||
      filters.showMaritimeFeatures ||
      filters.showMaritimeBathymetry ||
      filters.showSeabedHabitats ||
      filters.showHumanActivities)

  const depthItems = MARITIME_DEPTH_LEGEND.map((entry) => ({
    key: entry.key,
    label: entry.label,
    swatch:
      palette.maritime.depth[
        entry.key as keyof MapPalette['maritime']['depth']
      ] ?? entry.color,
    shape: 'bar' as const,
  }))
  const habitatItems = MARITIME_EUNIS_LEVEL2_LEGEND.map((entry) => ({
    key: entry.code,
    label: entry.label,
    swatch:
      palette.maritime.habitats[
        entry.code as keyof MapPalette['maritime']['habitats']
      ] ?? entry.color,
    shape: 'dot' as const,
  }))
  const restrictionItems = MARITIME_RESTRICTION_LEGEND.map((entry) => ({
    key: entry.type,
    label: entry.label,
    swatch:
      palette.maritime.restrictions[
        entry.type as keyof MapPalette['maritime']['restrictions']
      ] ?? entry.color,
    shape: 'dot' as const,
  }))
  const windItems = MARITIME_WIND_STATUS_LEGEND.map((entry) => ({
    key: entry.status,
    label: entry.label,
    swatch:
      palette.maritime.windStatus[
        entry.status as keyof MapPalette['maritime']['windStatus']
      ] ?? entry.color,
    shape: 'dot' as const,
  }))

  const amateurKey = {
    on_air: 'onAir',
    off_air: 'offAir',
    testing: 'testing',
    building: 'building',
    planned: 'planned',
    unknown: 'unknown',
  } as const
  const amateurItems = AMATEUR_STATUS_LEGEND.map((entry) => ({
    key: entry.status,
    label: entry.label,
    swatch:
      palette.amateurStatus[
        amateurKey[
          entry.status as keyof typeof amateurKey
        ]
      ] ?? entry.color,
    shape: 'dot' as const,
  }))

  const atlasKey = {
    connected: 'connected',
    disconnected: 'disconnected',
    abandoned: 'abandoned',
    never_connected: 'neverConnected',
    written_off: 'writtenOff',
    other: 'other',
  } as const
  const atlasItems = ATLAS_STATUS_LEGEND.map((entry) => ({
    key: entry.status,
    label: entry.label,
    swatch:
      palette.atlasStatus[
        atlasKey[entry.status as keyof typeof atlasKey]
      ] ?? entry.color,
    shape: 'dot' as const,
  }))

  const cellItems = CELL_RADIO_LEGEND.map((entry) => ({
    key: entry.radio,
    label: entry.label,
    swatch: palette.cellRadio[entry.radio] ?? entry.color,
    shape: 'dot' as const,
  }))

  const dvbKey = {
    national: 'national',
    local: 'local',
    experimental: 'experimental',
    cross_border: 'crossBorder',
    unknown: 'unknown',
  } as const
  const dvbItems = DVB_SCOPE_LEGEND.map((entry) => ({
    key: entry.scope,
    label: entry.label,
    swatch:
      palette.dvbScope[dvbKey[entry.scope]] ?? entry.color,
    shape: 'dot' as const,
  }))

  const dabItems = DAB_SCOPE_LEGEND.map((entry) => ({
    key: entry.scope,
    label: entry.label,
    swatch: palette.dabScope[entry.scope] ?? entry.color,
    shape: 'dot' as const,
  }))

  const btsClusterItems = [
    {
      key: 'cluster',
      label: 'Klaster stacji',
      swatch: palette.btsClusters.fill,
      shape: 'dot' as const,
    },
  ]
  const btsHeatmapItems = [
    {
      key: 'low',
      label: 'Niska gęstość',
      swatch: palette.btsHeatmap.low,
      shape: 'dot' as const,
    },
    {
      key: 'medium',
      label: 'Średnia gęstość',
      swatch: palette.btsHeatmap.medium,
      shape: 'dot' as const,
    },
    {
      key: 'high',
      label: 'Wysoka gęstość',
      swatch: palette.btsHeatmap.high,
      shape: 'dot' as const,
    },
    {
      key: 'max',
      label: 'Najwyższa gęstość',
      swatch: palette.btsHeatmap.max,
      shape: 'dot' as const,
    },
  ]

  const networkActive =
    current &&
    (filters.showNetworkCities ||
      filters.showNetworkCityBoundaries ||
      filters.showNetworkFacilities ||
      filters.showNetworkIxps)
  const networkFilters: Record<NetworkLegendKey, boolean> = {
    cities: filters.showNetworkCities,
    cityBoundaries: filters.showNetworkCityBoundaries,
    facilities: filters.showNetworkFacilities,
    ixps: filters.showNetworkIxps,
  }
  const networkLegendSections = networkActive
    ? networkLayerLegend(palette).filter(
        (section) => networkFilters[section.key],
      )
    : []

  const routeActive =
    current &&
    (filters.showFiberRoutes ||
      filters.showSubmarineCables ||
      filters.showSubmarineLandings)
  const routeFilters: Record<RouteLegendKey, boolean> = {
    fiberRoutes: filters.showFiberRoutes,
    submarineCables: filters.showSubmarineCables,
    submarineLandings: filters.showSubmarineLandings,
  }
  const routeLegendSections = routeActive
    ? routeLayerLegend(palette).filter(
        (section) => routeFilters[section.key],
      )
    : []
  const routeLegendHeader = routeLegendTitle(routeFilters)
  const routeLineActive =
    filters.showFiberRoutes || filters.showSubmarineCables

  const enrichmentFilters: Record<NetworkEnrichmentLegendKey, boolean> = {
    performance: filters.showNetworkPerformance,
    coverage: filters.showNetworkCoverage,
    asnPresence: filters.showNetworkAsnPresence,
    outageEvents: filters.showNetworkOutageEvents,
    pathHighlight: filters.showPathHighlight,
  }
  const enrichmentActive =
    current && Object.values(enrichmentFilters).some(Boolean)
  const enrichmentLegendSections = enrichmentActive
    ? networkEnrichmentLegend(palette, coverageMetric).filter(
        (section) => enrichmentFilters[section.key],
      )
    : []

  if (!hasActiveLegends(filters, asOf)) {
    return null
  }

  return (
    <div
      data-testid="map-bottom-legends"
      className="flex min-w-0 max-w-[calc(100vw-2rem)] flex-col gap-2"
    >
      {filters.showMaidenheadGrid ? (
        <Legend testId="maidenhead-map-legend" title="Siatka Maidenhead">
          <p>
            Siatka lokatorów Maidenhead (2/4/6 znaków) — niezależna od danych,
            widoczna także w trybie historycznym.
          </p>
        </Legend>
      ) : null}

      {maritimeVisible ? (
        <Legend testId="maritime-map-attribution" title="Atrybucja morska">
          {filters.showMaritimeZones ||
          filters.showMaritimePorts ||
          filters.showMaritimeFeatures ? (
            <p>{MARITIME_SIPAM_ATTRIBUTION}</p>
          ) : null}
          {filters.showMaritimeBathymetry ? (
            <p>{MARITIME_BATHYMETRY_ATTRIBUTION}</p>
          ) : null}
          {filters.showSeabedHabitats ? (
            <p>{MARITIME_HABITATS_ATTRIBUTION}</p>
          ) : null}
          {filters.showHumanActivities ? (
            <p>{MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION}</p>
          ) : null}
        </Legend>
      ) : null}

      {current && filters.showMaritimeBathymetry ? (
        <Legend testId="maritime-bathymetry-legend" title="Batymetria">
          <LegendList items={depthItems} />
          <p>{MARITIME_BATHYMETRY_WARNING}</p>
        </Legend>
      ) : null}

      {current && filters.showSeabedHabitats ? (
        <Legend
          testId="maritime-habitats-legend"
          title="Siedliska denne (EUNIS)"
        >
          <LegendList items={habitatItems} />
          <p>{MARITIME_HABITATS_MODELLED}</p>
        </Legend>
      ) : null}

      {current && filters.showMaritimeFeatures ? (
        <Legend
          testId="maritime-restrictions-legend"
          title="Bezpieczeństwo i infrastruktura"
        >
          <LegendList items={restrictionItems} />
        </Legend>
      ) : null}

      {current && filters.showHumanActivities ? (
        <Legend
          testId="maritime-wind-legend"
          title="Aktywność człowieka (EMODnet)"
        >
          <LegendList items={windItems} />
        </Legend>
      ) : null}

      {current && filters.showAmateurNodes ? (
        <Legend testId="amateur-map-legend" title={AMATEUR_LAYER_LABEL}>
          <LegendList items={amateurItems} />
          <p>{AMATEUR_PZK_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showAtlasProbes ? (
        <Legend testId="atlas-map-legend" title={ATLAS_LAYER_LABEL}>
          <LegendList items={atlasItems} />
          <p>{ATLAS_APPROXIMATE_NOTE}</p>
          <p>{ATLAS_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showCellSites ? (
        <Legend testId="cells-map-legend" title={CELLS_LAYER_LABEL}>
          <LegendList items={cellItems} />
          <p>{CELLS_ZOOM_NOTE}</p>
          <p>{CELLS_APPROXIMATE_NOTE}</p>
          <p>{CELLS_SCOPE_NOTE}</p>
          <p>{CELLS_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showBtsSites ? (
        <Legend testId="bts-map-legend" title="BTS (połączone)">
          <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showBtsClusters ? (
        <Legend testId="bts-clusters-map-legend" title={BTS_CLUSTERS_LAYER_LABEL}>
          <LegendList items={btsClusterItems} />
          <p>{BTS_CLUSTERS_NOTE}</p>
          <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showBtsHeatmap ? (
        <Legend testId="bts-heatmap-map-legend" title={BTS_HEATMAP_LAYER_LABEL}>
          <LegendList items={btsHeatmapItems} />
          <p>{BTS_HEATMAP_NOTE}</p>
          <p>{BTS_OPENCELLID_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showSatellitePositions ? (
        <Legend
          testId="satellite-positions-legend"
          title={SATELLITE_POSITIONS_LAYER_LABEL}
        >
          <p>{SATELLITE_POSITIONS_NOTE}</p>
          <p>{CELESTRAK_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showBroadcastDvbSites ? (
        <Legend testId="dvb-map-legend" title={DVB_LAYER_LABEL}>
          <LegendList items={dvbItems} />
          <p>{DVB_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showBroadcastSites ? (
        <Legend testId="dab-map-legend" title={DAB_LAYER_LABEL}>
          <LegendList items={dabItems} />
          <p>{DAB_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {current && filters.showAirQuality ? (
        <Legend
          testId="air-quality-map-attribution"
          title="Jakość powietrza"
        >
          <p>
            {`${AIR_QUALITY_ATTRIBUTION} · ${AIR_QUALITY_LICENSE} · dane przetworzone i zagregowane`}
          </p>
        </Legend>
      ) : null}

      {current && filters.showDrapHaf ? (
        <Legend testId="drap-map-attribution" title="D-RAP HAF">
          <p>{SPACE_WEATHER_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {networkActive ? (
        <Legend testId="network-map-legend" title="Warstwa sieciowa Europy">
          {networkLegendSections.map((section) => (
            <div
              key={section.key}
              data-testid={`network-${section.key
                .replace(/([a-z])([A-Z])/g, '$1-$2')
                .toLowerCase()}-map-legend`}
              className="flex min-w-0 flex-col gap-1"
            >
              <div
                data-testid={section.testId}
                className="flex min-w-0 flex-col gap-1"
              >
                <p className="font-semibold text-foreground">
                  {section.title}
                </p>
                <LegendList items={section.items} />
                {section.notes.map((note) => (
                  <p key={note}>{note}</p>
                ))}
              </div>
            </div>
          ))}
          <p>{NETWORK_DATA_INCOMPLETE_NOTE}</p>
          <p>{NETWORK_ATTRIBUTION}</p>
        </Legend>
      ) : null}

      {routeActive ? (
        <Legend
          testId="network-routes-map-legend"
          title={routeLegendHeader}
        >
          {routeLegendSections.map((section) => (
            <div
              key={section.key}
              data-testid={section.testId}
              className="flex min-w-0 flex-col gap-1"
            >
              <p className="font-semibold text-foreground">
                {section.title}
              </p>
              <LegendList items={section.items} />
              {section.notes.map((note) => (
                <p key={note}>{note}</p>
              ))}
            </div>
          ))}
          {routeLineActive
            ? ROUTE_LINE_LEGEND_NOTES.map((note) => (
                <p key={note}>{note}</p>
              ))
            : null}
          {ROUTE_SHARED_LEGEND_NOTES.map((note) => (
            <p key={note}>{note}</p>
          ))}
        </Legend>
      ) : null}

      {enrichmentActive ? (
        <Legend
          testId="network-enriched-map-legend"
          title="Sieć i łączność — wydajność, pokrycie, ASN, awarie, ścieżka"
        >
          {enrichmentLegendSections.map((section) => (
            <div
              key={section.key}
              data-testid={section.testId}
              className="flex min-w-0 flex-col gap-1"
            >
              <p className="font-semibold text-foreground">
                {section.title}
              </p>
              <LegendList items={section.items} />
              {section.notes.map((note) => (
                <p key={note}>{note}</p>
              ))}
            </div>
          ))}
        </Legend>
      ) : null}
    </div>
  )
}
