import {
  amateurNodeDetailRows,
} from '@/features/amateur/amateur'
import {
  atlasProbeDetailRows,
} from '@/features/atlas/atlas'
import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  dabSiteDetailRows,
} from '@/features/broadcast/dab'
import {
  DVB_ATTRIBUTION,
  DVB_LICENSE,
  dvbSiteDetailRows,
} from '@/features/broadcast/dvb'
import { formatBtsConfidence } from '@/features/bts/bts'
import { cellSiteDetailRows } from '@/features/cells/cells'
import {
  airQualityCategoryLabel,
  airQualityDetailRows,
} from '@/features/environment/airQuality'
import {
  bathymetryDetailRows,
  habitatDetailRows,
  maritimeFeatureDetailRows,
  maritimeFeatureTypeLabel,
  maritimeStatusLabel,
} from '@/features/maritime/maritime'
import { drapDetailRows } from '@/features/propagation/drapLayer'
import {
  contextLinksForPoint,
  type ContextLink,
} from '@/features/linkouts/contextLinks'
import { satellitePositionDetailRows } from '@/features/satellites/satellitePositions'
import {
  APPROXIMATE_ROUTE_WARNING,
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  DECLARED_IXP_CAPACITY_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  LANDING_PRECISION_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_ATTRIBUTION,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  PATH_SOURCE_LABELS,
  ROUTE_CAPACITY_NOTE,
  bandwidthSourceLabel,
  boundaryTypeLabel,
  facilityStatusLabel,
  facilityTypeLabel,
  formatAsn,
  formatCapacityGbps,
  formatCoverageValue,
  formatDeclaredGbps,
  formatKnownLengthKm,
  geometryKindLabel,
  landingPrecisionLabel,
  networkLocationPrecisionLabel,
  outageScopeLabel,
  outageSeverityLabel,
  outageSourceLabel,
  pathSourceLabel,
  routeConfidenceLabel,
  routeStatusLabel,
  routeTypeLabel,
} from '@/features/network/network'
import {
  EMPTY_VALUE,
  formatBearing,
  formatCount,
  formatDate,
  formatMeters,
  safeExternalUrl,
} from '@/lib/format'
import {
  labelOf,
  UNKNOWN_LABEL,
  type LabelGroup,
} from '@/lib/labels'
import {
  formatLorawanAltitude,
  formatLorawanEui,
  formatLorawanFrequencyPlanSource,
  formatLorawanOnline,
  formatLorawanSourceUpdated,
  LORAWAN_ATTRIBUTION,
} from '@/lib/lorawan'

import { layerLabelForStyleLayer } from './layerCatalog'
import { LAYER_IDS } from './mapLayers'
import {
  ASN_PRESENCE_LOGICAL_NOTE,
  EXTERNAL_LANDING_LABEL,
  NETWORK_CITY_LOCATION_WARNING,
  PATH_HIGHLIGHT_NOTICE,
} from './networkLayers'

/** One translated label/value row in a map feature popup or details panel. */
export interface FeatureDetail {
  label: string
  value: string
  /** Original tile key, exposed only as secondary copy for raw fallback rows. */
  rawKey?: string
  /** Untranslated source value, exposed only as secondary copy when needed. */
  rawValue?: string
}

/** Options for the HTML popup renderer. */
export interface FeaturePopupOptions {
  title?: string
  warning?: string | readonly string[]
  warnings?: readonly string[]
  source?: string
  link?: { href: string; label: string }
  /** Point context (e.g. a station/detail popup) for external context links. */
  point?: { lat: number; lon: number } | null
  zoom?: number
}

/** Stable summary used by the accessible feature list and details panel. */
export interface MapFeatureSummary {
  id: string
  layerId: string
  title: string
  subtitle?: string
  properties: Record<string, unknown>
  lngLat: [number, number]
}

export const HOTSPOT_LICENSE = 'CC0 1.0'
export const BROADBAND_ARCHIVAL_NOTE = 'SIIS 2020 — dane archiwalne'
const AIRSPACE_REFERENCE_WARNING = 'Dane referencyjne — nie do nawigacji.'
const LORAWAN_LOCATION_WARNING =
  'Lokalizacja publiczna opublikowana przez operatora sieci. Brak danych właściciela lub kontaktu.'
const MESH_ATTRIBUTION_WARNING =
  'Dane: Meshtastic MQTT via MeshMap.net; MeshCore Map. Niepowiązane z projektami Meshtastic/MeshCore.'

const NETWORK_CITY_LAYERS = new Set<string>([
  LAYER_IDS.networkCityCircles,
  LAYER_IDS.networkCityLabels,
])
const NETWORK_BOUNDARY_LAYERS = new Set<string>([
  LAYER_IDS.networkCityBoundaryFill,
  LAYER_IDS.networkCityBoundaryLines,
])
const NETWORK_FACILITY_LAYERS = new Set<string>([
  LAYER_IDS.networkFacilityCircles,
])
const NETWORK_IXP_LAYERS = new Set<string>([LAYER_IDS.networkIxpCircles])
const ROUTE_LAYERS = new Set<string>([
  LAYER_IDS.fiberRouteLines,
  LAYER_IDS.fiberRouteApproxLines,
  LAYER_IDS.submarineCableLines,
  LAYER_IDS.submarineCableApproxLines,
])
const LANDING_LAYERS = new Set<string>([LAYER_IDS.submarineLandingCircles])
const NETWORK_PERFORMANCE_LAYERS = new Set<string>([
  LAYER_IDS.networkPerformanceDeclared,
  LAYER_IDS.networkPerformanceMeasured,
])
const NETWORK_COVERAGE_LAYERS = new Set<string>([
  LAYER_IDS.networkCoverageFill,
])
const NETWORK_ASN_PRESENCE_LAYERS = new Set<string>([
  LAYER_IDS.networkAsnPresenceCircles,
])
const NETWORK_OUTAGE_EVENT_LAYERS = new Set<string>([
  LAYER_IDS.networkOutageEventsCircles,
])
const PATH_HIGHLIGHT_LAYERS = new Set<string>([
  LAYER_IDS.pathHighlightLines,
  LAYER_IDS.pathHighlightApproxLines,
  LAYER_IDS.pathHighlightEndpoints,
])

/** Whether a style layer is a fiber route or submarine cable line. */
export function isRouteLayer(layerId: string): boolean {
  return ROUTE_LAYERS.has(layerId)
}

/** Whether a style layer is a submarine landing point. */
export function isLandingLayer(layerId: string): boolean {
  return LANDING_LAYERS.has(layerId)
}

/** Whether a style layer belongs to the Europe network layer family. */
export function isNetworkLayer(layerId: string): boolean {
  return (
    NETWORK_CITY_LAYERS.has(layerId) ||
    NETWORK_BOUNDARY_LAYERS.has(layerId) ||
    NETWORK_FACILITY_LAYERS.has(layerId) ||
    NETWORK_IXP_LAYERS.has(layerId) ||
    ROUTE_LAYERS.has(layerId) ||
    LANDING_LAYERS.has(layerId) ||
    NETWORK_PERFORMANCE_LAYERS.has(layerId) ||
    NETWORK_COVERAGE_LAYERS.has(layerId) ||
    NETWORK_ASN_PRESENCE_LAYERS.has(layerId) ||
    NETWORK_OUTAGE_EVENT_LAYERS.has(layerId) ||
    PATH_HIGHLIGHT_LAYERS.has(layerId)
  )
}

const NETWORK_SITE_LAYERS = new Set<string>([LAYER_IDS.networkSiteCircles])
const HOTSPOT_LAYERS = new Set<string>([LAYER_IDS.externalSiteCircles])
const OSM_LAYERS = new Set<string>([LAYER_IDS.osmSiteCircles])
const BROADBAND_LAYERS = new Set<string>([LAYER_IDS.broadbandSiteCircles])
const AIRPORT_LAYERS = new Set<string>([
  LAYER_IDS.airportCircles,
  LAYER_IDS.airportLabels,
])
const NAVAID_LAYERS = new Set<string>([
  LAYER_IDS.navaidCircles,
  LAYER_IDS.navaidLabels,
])
const AIRSPACE_LAYERS = new Set<string>([
  LAYER_IDS.airspaceFill,
  LAYER_IDS.airspaceLines,
  LAYER_IDS.airspaceLabels,
])
const LORAWAN_LAYERS = new Set<string>([
  LAYER_IDS.lorawanGatewayCircles,
  LAYER_IDS.lorawanGatewayClusters,
])
const MESH_LAYERS = new Set<string>([
  LAYER_IDS.meshNodeCirclesMeshtastic,
  LAYER_IDS.meshNodeCirclesMeshcore,
  LAYER_IDS.meshNodeLabelsMeshtastic,
  LAYER_IDS.meshNodeLabelsMeshcore,
])
const STATION_LAYERS = new Set<string>([
  LAYER_IDS.stationCircles,
  LAYER_IDS.stationLabels,
])
const LINK_LAYERS = new Set<string>([
  LAYER_IDS.linkLines,
  LAYER_IDS.expiredLinkLines,
])
const BTS_SITE_LAYERS = new Set<string>([
  LAYER_IDS.btsSiteCircles,
  LAYER_IDS.btsSiteLabels,
  LAYER_IDS.btsHeatmap,
])
const BTS_CLUSTER_LAYERS = new Set<string>([
  LAYER_IDS.btsClusterCircles,
  LAYER_IDS.btsClusterLabels,
])
const LIVE_REPEATER_LAYERS = new Set<string>([
  LAYER_IDS.liveRepeaterCircles,
  LAYER_IDS.liveRepeaterLabels,
])
const LIVE_SONDE_LAYERS = new Set<string>([
  LAYER_IDS.liveSondeCircles,
  LAYER_IDS.liveSondeLabels,
])
const LIVE_APRS_LAYERS = new Set<string>([
  LAYER_IDS.liveAprsCircles,
  LAYER_IDS.liveAprsLabels,
])
const WEBSDR_LAYERS = new Set<string>([
  LAYER_IDS.webSdrCircles,
  LAYER_IDS.webSdrLabels,
])
const AIR_QUALITY_LAYERS = new Set<string>([
  LAYER_IDS.airQualityCircles,
])
const BROADCAST_DAB_LAYERS = new Set<string>([
  LAYER_IDS.broadcastSiteCircles,
])
const BROADCAST_DVB_LAYERS = new Set<string>([
  LAYER_IDS.broadcastDvbSiteCircles,
])
const AMATEUR_LAYERS = new Set<string>([LAYER_IDS.amateurNodeCircles])
const ATLAS_LAYERS = new Set<string>([LAYER_IDS.atlasProbeCircles])
const CELL_LAYERS = new Set<string>([LAYER_IDS.cellSiteCircles])
const SATELLITE_LAYERS = new Set<string>([
  LAYER_IDS.satellitePositionCircles,
])
const DRAP_LAYERS = new Set<string>([LAYER_IDS.drapHaf])
const MARITIME_FEATURE_LAYERS = new Set<string>([
  LAYER_IDS.maritimeZoneFill,
  LAYER_IDS.maritimeZoneLines,
  LAYER_IDS.maritimePortFill,
  LAYER_IDS.maritimePortLines,
  LAYER_IDS.maritimePortCircles,
  LAYER_IDS.maritimeFeatureAreaFill,
  LAYER_IDS.maritimeFeatureAreaLines,
  LAYER_IDS.maritimeFeatureRouteLines,
  LAYER_IDS.maritimeFeatureCableLines,
  LAYER_IDS.maritimeFeatureWreckCircles,
  LAYER_IDS.humanActivityAreaFill,
  LAYER_IDS.humanActivityAreaLines,
  LAYER_IDS.humanActivityPipelineLines,
  LAYER_IDS.humanActivityPointCircles,
])
const MARITIME_BATHYMETRY_LAYERS = new Set<string>([
  LAYER_IDS.bathymetryLines,
])
const MARITIME_HABITAT_LAYERS = new Set<string>([
  LAYER_IDS.seabedHabitatFill,
  LAYER_IDS.seabedHabitatLines,
])
const OVERLAY_LAYERS = new Set<string>([
  LAYER_IDS.selectedHalo,
  LAYER_IDS.scanCircle,
  LAYER_IDS.sondeTrackLine,
  LAYER_IDS.sondeHalo,
  LAYER_IDS.losLine,
  LAYER_IDS.losTarget,
  LAYER_IDS.measureLine,
  LAYER_IDS.measureCircle,
  LAYER_IDS.measurePoints,
  LAYER_IDS.maidenheadGridLines,
  LAYER_IDS.maidenheadGridLabels,
])

const OSM_CATEGORY_LABELS: Record<string, string> = {
  TOWER: 'Wieża',
  ANTENNA: 'Antena',
  BTS: 'BTS',
  REPEATER: 'Przemiennik',
}

const AIRPORT_TYPE_LABELS: Record<string, string> = {
  large_airport: 'Duże lotnisko',
  medium_airport: 'Średnie lotnisko',
  small_airport: 'Małe lotnisko',
  heliport: 'Lądowisko dla śmigłowców',
  seaplane_base: 'Baza wodnosamolotów',
  closed_airport: 'Lotnisko zamknięte',
  balloonport: 'Port balonowy',
}

const ANTENNA_PLACEMENT_LABELS: Record<string, string> = {
  OUTDOOR: 'Zewnętrzna',
  INDOOR: 'Wewnętrzna',
  UNKNOWN: 'Nieznana',
}

function textValue(value: unknown): string | null {
  if (typeof value === 'string') {
    return value.trim() === '' ? null : value
  }

  if (typeof value === 'number' && Number.isFinite(value)) {
    return String(value)
  }

  if (typeof value === 'boolean') {
    return value ? 'Tak' : 'Nie'
  }

  return null
}

function numericValue(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const numeric = typeof value === 'number' ? value : Number(value)
  return Number.isFinite(numeric) ? numeric : null
}

function booleanLabel(value: unknown): string {
  if (typeof value === 'boolean') {
    return value ? 'Tak' : 'Nie'
  }

  if (value === 1 || value === '1' || value === 'true') {
    return 'Tak'
  }

  if (value === 0 || value === '0' || value === 'false') {
    return 'Nie'
  }

  return EMPTY_VALUE
}

function networkTypesLabel(value: unknown): string {
  const values = Array.isArray(value)
    ? value
    : (textValue(value)?.split(',') ?? [])

  const labels = values
    .map((entry) => textValue(entry))
    .filter((entry): entry is string => entry !== null)
    .map((entry) => labelOf('btsNetworkType', entry.trim()))

  return labels.length > 0 ? labels.join(', ') : EMPTY_VALUE
}

function usersLabel(users: unknown, usersMax: unknown): string {
  const current = numericValue(users)
  const maximum = numericValue(usersMax)

  if (current === null) {
    return EMPTY_VALUE
  }

  const currentLabel = formatCount(current)
  return maximum === null
    ? currentLabel
    : `${currentLabel} / ${formatCount(maximum)}`
}

function webSdrApiLabel(value: unknown): string {
  const api = numericValue(value)

  if (api === null) {
    return EMPTY_VALUE
  }

  if (api === 0) {
    return 'Tylko web'
  }

  if (api > 0) {
    return `API: ${api}`
  }

  return 'API: nieznane'
}

function speedKmhLabel(value: unknown): string {
  const speed = numericValue(value)

  if (speed === null) {
    return EMPTY_VALUE
  }

  return `${speed.toLocaleString('pl-PL', {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  })} km/h`
}

function temperatureLabel(value: unknown): string {
  const temperature = numericValue(value)

  if (temperature === null) {
    return EMPTY_VALUE
  }

  return `${temperature.toLocaleString('pl-PL', {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  })} °C`
}

function symbolLabel(table: unknown, code: unknown): string {
  const symbolTable = textValue(table)
  const symbolCode = textValue(code)

  if (symbolTable === null && symbolCode === null) {
    return EMPTY_VALUE
  }

  return `${symbolTable ?? ''}${symbolCode ?? ''}`
}

type DetailRow = readonly [label: string, value: string, rawValue?: string]

function featureRows(rows: readonly DetailRow[]): FeatureDetail[] {
  return rows.map(([label, value, rawValue]) => ({
    label,
    value,
    ...(rawValue ? { rawValue } : {}),
  }))
}

function valueOrEmpty(value: unknown): string {
  return textValue(value) ?? EMPTY_VALUE
}

function countValue(value: unknown): string {
  const count = numericValue(value)
  if (count === null || count < 0) {
    return EMPTY_VALUE
  }

  return formatCount(Math.trunc(count))
}

/**
 * Render the self-reported PeeringDB IXP capacity and optional port counts.
 * The caveat is always attached so the value is never read as measured
 * traffic or backbone capacity.
 */
function declaredCapacityLabel(
  speedMbps: unknown,
  portCount?: unknown,
  operationalSpeedMbps?: unknown,
  operationalPortCount?: unknown,
): string {
  const parts: string[] = []
  const speed = numericValue(speedMbps)
  if (speed !== null) {
    parts.push(formatDeclaredGbps(speed))
  }

  const ports = numericValue(portCount)
  if (ports !== null) {
    const operationalPorts = numericValue(operationalPortCount)
    const portSuffix =
      operationalPorts === null
        ? ''
        : ` (operacyjne: ${formatCount(operationalPorts)})`
    parts.push(`porty: ${formatCount(ports)}${portSuffix}`)
  }

  const operationalSpeed = numericValue(operationalSpeedMbps)
  if (operationalSpeed !== null) {
    parts.push(`operacyjna: ${formatDeclaredGbps(operationalSpeed)}`)
  }

  const value = parts.length > 0 ? parts.join(' · ') : EMPTY_VALUE
  return `${value} — ${DECLARED_IXP_CAPACITY_NOTE}`
}

/**
 * Normalize an MVT boolean flag for approximate geometry. Vector tiles may
 * encode booleans as `true`, `1` or `"true"`.
 */
function readBooleanFlag(value: unknown): boolean {
  return value === true || value === 1 || value === 'true'
}

export function isApproximateFlag(value: unknown): boolean {
  return readBooleanFlag(value)
}

function routeOwnersValue(value: unknown): string {
  if (Array.isArray(value)) {
    const owners = value
      .map((entry) => textValue(entry))
      .filter((entry): entry is string => entry !== null)
    return owners.length > 0 ? owners.join(', ') : 'Brak danych'
  }

  return textValue(value) ?? 'Brak danych'
}

function routeFiberPairsValue(value: unknown): string {
  const pairs = numericValue(value)
  if (pairs === null || pairs < 0) {
    return 'Brak danych'
  }

  return formatCount(Math.trunc(pairs))
}

function landingCountryValue(
  properties: Record<string, unknown>,
): unknown {
  const external =
    textValue(properties.scope)?.toUpperCase() === 'EXTERNAL'
  if (external) {
    return properties.external_country_code
  }

  return properties.country_code ?? properties.external_country_code
}

/** Curated route popup rows; owners are business names, never contacts/raw. */
export function routeDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  return [
    { label: 'Typ', value: routeTypeLabel(properties.route_type) },
    { label: 'Status', value: routeStatusLabel(properties.status) },
    { label: 'Właściciele', value: routeOwnersValue(properties.owners) },
    {
      label: 'Deklarowana przepustowość (dane źródłowe)',
      value: `${formatCapacityGbps(numericValue(properties.capacity_gbps))} — ${ROUTE_CAPACITY_NOTE}`,
    },
    { label: 'Włókna', value: routeFiberPairsValue(properties.fiber_pairs) },
    { label: 'Przebieg', value: geometryKindLabel(properties.geometry_kind) },
    { label: 'Transgraniczna', value: booleanLabel(properties.cross_border) },
    { label: 'Dokładność', value: routeConfidenceLabel(properties.confidence) },
  ]
}

/** Curated landing point popup rows; EXTERNAL points use their country code. */
export function landingDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  const rows: FeatureDetail[] = [
    { label: 'Miasto', value: valueOrEmpty(properties.city_name) },
    { label: 'Kraj', value: valueOrEmpty(landingCountryValue(properties)) },
    {
      label: 'Precyzja lokalizacji',
      value: landingPrecisionLabel(properties.location_precision),
    },
    { label: 'Status', value: routeStatusLabel(properties.status) },
  ]
  if (textValue(properties.scope)?.toUpperCase() === 'EXTERNAL') {
    rows.push({
      label: 'Punkt zewnętrzny',
      value: EXTERNAL_LANDING_LABEL,
    })
  }
  return rows
}

const METRIC_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

function dataValue(value: unknown): string {
  return textValue(value) ?? 'Brak danych'
}

function countOrMissing(value: unknown): string {
  const count = numericValue(value)
  if (count === null || count < 0) {
    return 'Brak danych'
  }
  return formatCount(Math.trunc(count))
}

function formatMbpsOrMissing(value: unknown): string {
  const numeric = numericValue(value)
  if (numeric === null || numeric < 0) {
    return 'Brak danych'
  }
  return `${METRIC_NUMBER_FORMAT.format(numeric)} Mbps`
}

function formatMsOrMissing(value: unknown): string {
  const numeric = numericValue(value)
  if (numeric === null || numeric < 0) {
    return 'Brak danych'
  }
  return `${METRIC_NUMBER_FORMAT.format(numeric)} ms`
}

function formatDateOrMissing(value: unknown): string {
  const raw = textValue(value)
  if (raw === null) {
    return 'Brak danych'
  }
  const formatted = formatDate(raw)
  return formatted === EMPTY_VALUE ? 'Brak danych' : formatted
}

function formatUtcTimestamp(value: unknown): string {
  const raw = textValue(value)
  if (raw === null) {
    return 'Brak danych'
  }
  const date = new Date(raw)
  if (Number.isNaN(date.getTime())) {
    return 'Brak danych'
  }
  const pad = (part: number) => String(part).padStart(2, '0')
  return (
    `${date.getUTCFullYear()}-${pad(date.getUTCMonth() + 1)}-${pad(date.getUTCDate())} ` +
    `${pad(date.getUTCHours())}:${pad(date.getUTCMinutes())} UTC`
  )
}

function normalizedList(value: unknown): string[] {
  if (Array.isArray(value)) {
    return value.map((entry) => textValue(entry)).filter((entry): entry is string => entry !== null)
  }
  const raw = textValue(value)
  if (raw === null) {
    return []
  }
  return raw
    .split(',')
    .map((entry) => entry.trim())
    .filter(Boolean)
}

/**
 * Performance popup rows: declared IXP capacity (Gb/s) and measured
 * last-mile/ISP performance (Mbps/ms) are always rendered separately with
 * their own units and notes, never on a shared scale.
 */
export function performanceDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  const declaredParts: string[] = []
  const speed = numericValue(properties.declared_ixp_speed_mbps)
  if (speed !== null && speed >= 0) {
    declaredParts.push(formatDeclaredGbps(speed))
  }
  const ports = numericValue(properties.declared_ixp_port_count)
  if (ports !== null && ports >= 0) {
    declaredParts.push(`porty: ${formatCount(Math.trunc(ports))}`)
  }
  const declaredValue =
    declaredParts.length > 0 ? declaredParts.join(' · ') : 'Brak danych'
  const sourceLabels = [
    ...new Set(
      normalizedList(properties.source_keys)
        .map((key) => bandwidthSourceLabel(key))
        .filter(
          (label) =>
            label !== EMPTY_VALUE &&
            label !== 'Brak danych' &&
            label !== UNKNOWN_LABEL,
        ),
    ),
  ]
  return [
    { label: 'Miasto', value: dataValue(properties.name) },
    { label: 'Kraj', value: dataValue(properties.country_code) },
    {
      label: 'Deklarowana pojemność IXP (Gb/s)',
      value: `${declaredValue} — ${DECLARED_IXP_METRIC_NOTE}`,
    },
    {
      label: 'Zmierzona przepustowość pobierania (Mbps)',
      value: formatMbpsOrMissing(properties.measured_median_download_mbps),
    },
    {
      label: 'Zmierzona przepustowość wysyłania (Mbps)',
      value: formatMbpsOrMissing(properties.measured_median_upload_mbps),
    },
    {
      label: 'Opóźnienie pomiaru (ms)',
      value: formatMsOrMissing(properties.measured_median_latency_ms),
    },
    {
      label: 'Liczba próbek pomiaru',
      value: countOrMissing(properties.measured_sample_count),
    },
    {
      label: 'Okres pomiaru',
      value: formatDateOrMissing(properties.measured_period_end),
    },
    { label: 'Nota pomiarowa', value: MEASURED_PERF_METRIC_NOTE },
    {
      label: 'Źródła',
      value: sourceLabels.length > 0 ? sourceLabels.join(', ') : 'Brak danych',
    },
  ]
}

/** Coverage popup rows; every technology percentage is explicit and missing is neutral. */
export function coverageDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  const unit = textValue(properties.unit_code) ?? textValue(properties.unit_id)
  const percent = (value: unknown) =>
    formatCoverageValue(numericValue(value), 'percent')
  return [
    { label: 'Jednostka', value: unit ?? 'Brak danych' },
    { label: 'Kraj', value: dataValue(properties.country_code) },
    { label: 'Okres', value: formatDateOrMissing(properties.period_date) },
    { label: 'Gigabit (≥1 Gb/s)', value: percent(properties.gigabit_pct) },
    { label: 'Światłowód FTTH', value: percent(properties.ftth_pct) },
    { label: '5G', value: percent(properties['5g_pct']) },
    { label: 'FWA (dostęp bezprzewodowy)', value: percent(properties.fwa_pct) },
    { label: 'Nota agregacji', value: COVERAGE_AGGREGATE_NOTE },
    { label: 'Źródła', value: COVERAGE_ATTRIBUTION },
  ]
}

function prefixCountLabel(properties: Record<string, unknown>): string {
  const count = numericValue(properties.prefix_count)
  if (count === null || count < 0) {
    return 'Brak danych'
  }
  const kind = textValue(properties.prefix_count_kind)?.toUpperCase()
  const kindLabel =
    kind === 'OBSERVED'
      ? 'obserwowane'
      : kind === 'DECLARED'
        ? 'deklarowane'
        : 'Brak danych'
  return `${formatCount(Math.trunc(count))} (${kindLabel})`
}

/** Logical ASN presence rows; no BGP edges or fabricated zero prefix counts. */
export function asnPresenceDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  return [
    { label: 'ASN', value: formatAsn(numericValue(properties.asn) ?? undefined) },
    { label: 'Operator', value: dataValue(properties.name) },
    { label: 'Miasto', value: dataValue(properties.city_name) },
    { label: 'Kraj', value: dataValue(properties.country_code) },
    { label: 'Liczba IXP', value: countOrMissing(properties.ixp_count) },
    { label: 'Liczba prefiksów', value: prefixCountLabel(properties) },
    {
      label: 'Precyzja lokalizacji',
      value: networkLocationPrecisionLabel(properties.location_precision),
    },
    { label: 'Uwaga', value: ASN_PRESENCE_LOGICAL_NOTE },
  ]
}

/** Outage event rows with sanitized title, scope/time/source and sample note. */
export function outageEventDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  return [
    { label: 'Tytuł', value: dataValue(properties.title) },
    { label: 'Zakres', value: outageScopeLabel(properties.scope) },
    { label: 'Kraj', value: dataValue(properties.country_code) },
    { label: 'ASN', value: formatAsn(numericValue(properties.asn) ?? undefined) },
    { label: 'Ważność', value: outageSeverityLabel(properties.severity) },
    { label: 'Wykryto (UTC)', value: formatUtcTimestamp(properties.detected_at) },
    { label: 'Źródło', value: outageSourceLabel(properties.source_key) },
    { label: 'Nota próbki', value: CLOUDFLARE_RADAR_SAMPLE_NOTE },
  ]
}

const PATH_SOURCE_LABEL_BY_LOWER = new Map(
  Object.values(PATH_SOURCE_LABELS).map((label) => [label.toLowerCase(), label]),
)

/**
 * Normalize path sources whether they come as raw allowlisted API keys or as
 * already-humanized labels from `pathHighlightFeatureCollection`. Unknown raw
 * keys are dropped and never leak into popup text.
 */
function pathSourceDisplayLabels(value: unknown): string[] {
  const labels: string[] = []
  for (const entry of normalizedList(value)) {
    const mapped = pathSourceLabel(entry)
    if (mapped !== 'Brak danych' && mapped !== 'Nieznane źródło') {
      labels.push(mapped)
      continue
    }
    const byLabel = PATH_SOURCE_LABEL_BY_LOWER.get(entry.toLowerCase())
    if (byLabel) {
      labels.push(byLabel)
    }
  }
  return [...new Set(labels)]
}

function isPathApproximate(properties: Record<string, unknown>): boolean {
  return (
    isApproximateFlag(properties.is_approximate) ||
    isApproximateFlag(properties.has_approximate_segment)
  )
}

/** Analytical path-highlight popup rows with strict no-route-plan wording. */
export function pathHighlightDetailRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  const rows: FeatureDetail[] = []
  const kind = textValue(properties.kind)
  if (kind === 'endpoint') {
    rows.push({
      label: 'Punkt końcowy',
      value:
        textValue(properties.endpoint_label) ??
        (textValue(properties.endpoint) === 'to'
          ? 'Koniec ścieżki'
          : 'Początek ścieżki'),
    })
    rows.push({ label: 'Miasto / punkt', value: dataValue(properties.name) })
    rows.push({ label: 'Kraj', value: dataValue(properties.country_code) })
  } else {
    rows.push({ label: 'Trasa', value: dataValue(properties.route_name) })
    rows.push({ label: 'Typ trasy', value: routeTypeLabel(properties.route_type) })
    const from = textValue(properties.from_name)
    const to = textValue(properties.to_name)
    rows.push({
      label: 'Odcinek',
      value: from && to ? `${from} → ${to}` : from ?? to ?? 'Brak danych',
    })
  }
  const hops = numericValue(properties.hops)
  const complete = readBooleanFlag(properties.complete_capacity)
  const sources = pathSourceDisplayLabels(properties.source_keys)
  rows.push({ label: 'Uwaga', value: PATH_HIGHLIGHT_NOTICE })
  rows.push({
    label: 'Przeskoki',
    value: hops !== null && hops >= 0 ? formatCount(Math.trunc(hops)) : 'Brak danych',
  })
  rows.push({
    label: 'Długość',
    value: formatKnownLengthKm(numericValue(properties.total_length_km)),
  })
  rows.push({
    label: 'Bottleneck pojemności',
    value: formatCapacityGbps(
      numericValue(properties.bottleneck_capacity_gbps),
    ),
  })
  rows.push({
    label: 'Pełna pojemność',
    value: complete
      ? PATH_COMPLETE_CAPACITY_NOTE
      : PATH_INCOMPLETE_CAPACITY_NOTE,
  })
  if (kind === 'segment') {
    rows.push({
      label: 'Odcinek przybliżony',
      value: booleanLabel(properties.is_approximate),
    })
  }
  rows.push({
    label: 'Źródła',
    value: sources.length > 0 ? sources.join(', ') : 'Brak danych',
  })
  return rows
}

function enumValue(
  value: unknown,
  labels: Record<string, string>,
): string {
  const raw = textValue(value)
  if (raw === null) {
    return EMPTY_VALUE
  }

  return labels[raw] ?? UNKNOWN_LABEL
}

function translated(
  group: LabelGroup,
  value: unknown,
): string {
  const raw = textValue(value)
  return raw === null ? EMPTY_VALUE : labelOf(group, raw)
}

function frequencyLabel(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  const hertz = Number(value)
  if (!Number.isFinite(hertz) || hertz <= 0) {
    return EMPTY_VALUE
  }

  if (hertz < 30_000_000) {
    const formatter = new Intl.NumberFormat('pl-PL', {
      maximumFractionDigits: 3,
    })
    return `${formatter.format(hertz / 1_000)} kHz`
  }

  return `${(hertz / 1_000_000).toFixed(3)} MHz`
}

function metresLabel(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  const metres = Number(value)
  if (!Number.isFinite(metres)) {
    return EMPTY_VALUE
  }

  return `${metres} m`
}

function lorawanNetworkLabel(properties: Record<string, unknown>): string {
  const netId = textValue(properties.net_id)
  const tenantId = textValue(properties.tenant_id)

  if (netId === null) {
    return tenantId ?? EMPTY_VALUE
  }

  if (tenantId === null) {
    return netId
  }

  return `${netId} / ${tenantId}`
}

function meshLastSeen(value: unknown): string {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return new Date(value * 1000).toLocaleString('pl-PL')
  }

  if (typeof value === 'string' && value.trim() !== '') {
    const trimmed = value.trim()
    if (/^\d+(?:\.\d+)?$/.test(trimmed)) {
      const epoch = Number(trimmed)
      if (Number.isFinite(epoch)) {
        return new Date(epoch * 1000).toLocaleString('pl-PL')
      }
    }

    const parsed = new Date(trimmed)
    if (!Number.isNaN(parsed.getTime())) {
      return parsed.toLocaleString('pl-PL')
    }
  }

  return EMPTY_VALUE
}

function meshPercent(value: unknown): string {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return `${value}%`
  }

  return EMPTY_VALUE
}

function meshConfidence(value: unknown): string {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return value.toFixed(2)
  }

  return EMPTY_VALUE
}

function rowsForLayer(
  layerId: string,
  properties: Record<string, unknown>,
): FeatureDetail[] | null {
  if (ROUTE_LAYERS.has(layerId)) {
    return routeDetailRows(properties)
  }

  if (LANDING_LAYERS.has(layerId)) {
    return landingDetailRows(properties)
  }

  if (NETWORK_PERFORMANCE_LAYERS.has(layerId)) {
    return performanceDetailRows(properties)
  }

  if (NETWORK_COVERAGE_LAYERS.has(layerId)) {
    return coverageDetailRows(properties)
  }

  if (NETWORK_ASN_PRESENCE_LAYERS.has(layerId)) {
    return asnPresenceDetailRows(properties)
  }

  if (NETWORK_OUTAGE_EVENT_LAYERS.has(layerId)) {
    return outageEventDetailRows(properties)
  }

  if (PATH_HIGHLIGHT_LAYERS.has(layerId)) {
    return pathHighlightDetailRows(properties)
  }

  if (NETWORK_CITY_LAYERS.has(layerId)) {
    return [
      { label: 'Kraj', value: valueOrEmpty(properties.country_code) },
      { label: 'Populacja', value: countValue(properties.population) },
      { label: 'Obiekty', value: countValue(properties.facility_count) },
      { label: 'IXP', value: countValue(properties.ixp_count) },
      {
        label: 'Deklarowana pojemność IXP',
        value: declaredCapacityLabel(
          properties.declared_ixp_speed_mbps,
          properties.declared_ixp_port_count,
        ),
      },
      { label: 'Źródła', value: NETWORK_ATTRIBUTION },
    ]
  }

  if (NETWORK_BOUNDARY_LAYERS.has(layerId)) {
    const code = firstText(properties, [
      'admin_code',
      'nuts_code',
      'lau_code',
      'teryt_code',
      'boundary_id',
      'city_id',
    ])
    return [
      {
        label: 'Typ granicy',
        value: boundaryTypeLabel(properties.boundary_type),
      },
      { label: 'Kod', value: code ?? EMPTY_VALUE },
      { label: 'Kraj', value: valueOrEmpty(properties.country_code) },
      { label: 'Źródło', value: valueOrEmpty(properties.source_key) },
    ]
  }

  if (NETWORK_FACILITY_LAYERS.has(layerId)) {
    return [
      {
        label: 'Operator',
        value: valueOrEmpty(
          properties.operator_name ?? properties.operator,
        ),
      },
      { label: 'Miasto', value: valueOrEmpty(properties.city_name) },
      { label: 'Kraj', value: valueOrEmpty(properties.country_code) },
      { label: 'Typ', value: facilityTypeLabel(properties.facility_type) },
      { label: 'Status', value: facilityStatusLabel(properties.status) },
      {
        label: 'Lokalizacja',
        value: networkLocationPrecisionLabel(
          properties.location_precision,
        ),
      },
      {
        label: 'Sieci/IXP/Carrierzy',
        value:
          `Sieci: ${countValue(properties.net_count)} · ` +
          `IXP: ${countValue(properties.ix_count)} · ` +
          `Carrierzy: ${countValue(properties.carrier_count)}`,
      },
      {
        label: 'Deklarowana pojemność IXP',
        value: declaredCapacityLabel(
          properties.declared_ixp_speed_mbps,
          properties.declared_ixp_port_count,
        ),
      },
    ]
  }

  if (NETWORK_IXP_LAYERS.has(layerId)) {
    return [
      {
        label: 'Operator',
        value: valueOrEmpty(
          properties.operator_name ?? properties.operator,
        ),
      },
      { label: 'Miasto', value: valueOrEmpty(properties.city_name) },
      { label: 'Kraj', value: valueOrEmpty(properties.country_code) },
      { label: 'Status', value: facilityStatusLabel(properties.status) },
      {
        label: 'Lokalizacja',
        value: networkLocationPrecisionLabel(
          properties.location_precision,
        ),
      },
      { label: 'Sieci', value: countValue(properties.net_count) },
      { label: 'Obiekty', value: countValue(properties.fac_count) },
      {
        label: 'Deklarowana pojemność portów IXP',
        value: declaredCapacityLabel(
          properties.declared_speed_mbps,
          properties.declared_port_count,
          properties.operational_speed_mbps,
          properties.operational_port_count,
        ),
      },
    ]
  }

  if (NETWORK_SITE_LAYERS.has(layerId)) {
    return [
      { label: 'Kategoria', value: valueOrEmpty(properties.site_category) },
      {
        label: 'Typ sieci',
        value: translated('btsNetworkType', properties.network_type),
      },
      { label: 'Identyfikator', value: valueOrEmpty(properties.site_ref) },
      {
        label: 'Status',
        value: translated('btsStatus', properties.status),
      },
      { label: 'Lokalizacja', value: valueOrEmpty(properties.location_name) },
    ]
  }

  if (HOTSPOT_LAYERS.has(layerId)) {
    const license = textValue(properties.license) ?? HOTSPOT_LICENSE
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Miasto', value: valueOrEmpty(properties.city) },
      { label: 'Gmina', value: valueOrEmpty(properties.commune) },
      { label: 'Ulica', value: valueOrEmpty(properties.street) },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: license },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (OSM_LAYERS.has(layerId)) {
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Operator', value: valueOrEmpty(properties.operator) },
      {
        label: 'Kategoria',
        value: enumValue(properties.category, OSM_CATEGORY_LABELS),
      },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: valueOrEmpty(properties.license) },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (BROADBAND_LAYERS.has(layerId)) {
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Operator', value: valueOrEmpty(properties.operator_name) },
      {
        label: 'Data migawki',
        value:
          typeof properties.snapshot_date === 'string'
            ? formatDate(properties.snapshot_date)
            : valueOrEmpty(properties.snapshot_date),
      },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: valueOrEmpty(properties.license) },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (AIRPORT_LAYERS.has(layerId)) {
    return [
      {
        label: 'ICAO',
        value: valueOrEmpty(properties.icao ?? properties.ident),
      },
      { label: 'IATA', value: valueOrEmpty(properties.iata) },
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      {
        label: 'Typ',
        value: enumValue(properties.airport_type, AIRPORT_TYPE_LABELS),
      },
      { label: 'Gmina', value: valueOrEmpty(properties.municipality) },
      { label: 'Elewacja', value: metresLabel(properties.elevation_m) },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: valueOrEmpty(properties.license) },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (NAVAID_LAYERS.has(layerId)) {
    return [
      { label: 'Identyfikator', value: valueOrEmpty(properties.ident) },
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Typ', value: valueOrEmpty(properties.navaid_type) },
      {
        label: 'Częstotliwość',
        value: frequencyLabel(properties.frequency_hz),
      },
      { label: 'Elewacja', value: metresLabel(properties.elevation_m) },
      {
        label: 'Powiązane lotnisko',
        value: valueOrEmpty(properties.associated_airport),
      },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: valueOrEmpty(properties.license) },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (AIRSPACE_LAYERS.has(layerId)) {
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Typ', value: valueOrEmpty(properties.airspace_type) },
      { label: 'Klasa', value: valueOrEmpty(properties.airspace_class) },
      {
        label: 'Dolna granica',
        value: metresLabel(properties.lower_limit_m),
      },
      {
        label: 'Górna granica',
        value: metresLabel(properties.upper_limit_m),
      },
      { label: 'Źródło', value: valueOrEmpty(properties.source) },
      { label: 'Licencja', value: valueOrEmpty(properties.license) },
      { label: 'Atrybucja', value: valueOrEmpty(properties.attribution) },
    ]
  }

  if (LORAWAN_LAYERS.has(layerId)) {
    return [
      { label: 'Bramka', value: valueOrEmpty(properties.gateway_id) },
      { label: 'Identyfikator', value: valueOrEmpty(properties.external_id) },
      { label: 'Sieć', value: lorawanNetworkLabel(properties) },
      { label: 'EUI', value: formatLorawanEui(properties.eui) },
      { label: 'Status', value: formatLorawanOnline(properties.online) },
      {
        label: 'Umiejscowienie anteny',
        value: enumValue(
          properties.antenna_placement,
          ANTENNA_PLACEMENT_LABELS,
        ),
      },
      { label: 'Liczba anten', value: valueOrEmpty(properties.antenna_count) },
      { label: 'Wysokość', value: formatLorawanAltitude(properties.altitude_m) },
      {
        label: 'Plan częstotliwości',
        value: valueOrEmpty(properties.frequency_plan),
      },
      {
        label: 'Źródło planu',
        value: formatLorawanFrequencyPlanSource(
          properties.frequency_plan_source,
        ),
      },
      {
        label: 'Aktualizacja źródła',
        value: formatLorawanSourceUpdated(properties.source_updated_at),
      },
      { label: 'Atrybucja', value: LORAWAN_ATTRIBUTION },
    ]
  }

  if (MESH_LAYERS.has(layerId)) {
    return [
      {
        label: 'Nazwa',
        value: valueOrEmpty(properties.long_name ?? properties.short_name),
      },
      {
        label: 'Źródło',
        value: translated('meshSource', properties.source),
      },
      { label: 'Rola', value: translated('meshRole', properties.role) },
      { label: 'Node ID', value: valueOrEmpty(properties.node_id) },
      { label: 'Bateria', value: meshPercent(properties.battery_pct) },
      { label: 'Pewność', value: meshConfidence(properties.confidence) },
      {
        label: 'Ostatnio widziany',
        value: meshLastSeen(properties.last_seen),
      },
    ]
  }

  if (STATION_LAYERS.has(layerId)) {
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.station_name) },
      { label: 'Znak wywoławczy', value: valueOrEmpty(properties.callsign) },
      {
        label: 'Status',
        value: translated('stationStatus', properties.status),
      },
      {
        label: 'Rodzaj',
        value: translated('stationKind', properties.station_kind),
      },
      {
        label: 'Źródło',
        value: translated('sourceType', properties.source_type),
      },
    ]
  }

  if (LINK_LAYERS.has(layerId)) {
    return [
      { label: 'Status', value: translated('stationStatus', properties.status) },
      {
        label: 'Częstotliwość',
        value: frequencyLabel(properties.frequency_hz),
      },
      {
        label: 'Źródło',
        value: translated('sourceType', properties.source_type),
      },
    ]
  }

  if (BTS_CLUSTER_LAYERS.has(layerId)) {
    const count = numericValue(properties.count)
    return [
      {
        label: 'Liczba stacji',
        value: formatCount(count !== null && count >= 0 ? Math.floor(count) : 0),
      },
    ]
  }

  if (BTS_SITE_LAYERS.has(layerId)) {
    return [
      { label: 'Klucz stacji', value: valueOrEmpty(properties.site_key) },
      {
        label: 'Operator',
        value: translated('btsOperator', properties.operator_key),
      },
      {
        label: 'Stan dopasowania',
        value: translated('btsMatch', properties.match_state),
      },
      {
        label: 'Pewność',
        value: formatBtsConfidence(numericValue(properties.confidence)),
      },
      {
        label: 'Status',
        value: translated('btsStatus', properties.status),
      },
      {
        label: 'Typy sieci',
        value: networkTypesLabel(properties.network_types),
      },
      {
        label: 'Pozwolenie UKE',
        value: booleanLabel(properties.has_uke),
      },
      {
        label: 'Obserwacja OpenCelliD',
        value: booleanLabel(properties.has_opencellid),
      },
    ]
  }

  if (DRAP_LAYERS.has(layerId)) {
    return featureRows(drapDetailRows(properties))
  }

  if (AIR_QUALITY_LAYERS.has(layerId)) {
    return featureRows(airQualityDetailRows(properties))
  }

  if (BROADCAST_DAB_LAYERS.has(layerId)) {
    return featureRows([
      ...dabSiteDetailRows(properties),
      ['Licencja', DAB_LICENSE],
      ['Atrybucja', DAB_ATTRIBUTION],
    ])
  }

  if (BROADCAST_DVB_LAYERS.has(layerId)) {
    return featureRows([
      ...dvbSiteDetailRows(properties),
      ['Licencja', DVB_LICENSE],
      ['Atrybucja', DVB_ATTRIBUTION],
    ])
  }

  if (AMATEUR_LAYERS.has(layerId)) {
    return featureRows(amateurNodeDetailRows(properties))
  }

  if (ATLAS_LAYERS.has(layerId)) {
    return featureRows(atlasProbeDetailRows(properties))
  }

  if (CELL_LAYERS.has(layerId)) {
    return featureRows(cellSiteDetailRows(properties))
  }

  if (SATELLITE_LAYERS.has(layerId)) {
    return featureRows(satellitePositionDetailRows(properties))
  }

  if (MARITIME_FEATURE_LAYERS.has(layerId)) {
    return featureRows(maritimeFeatureDetailRows(properties))
  }

  if (MARITIME_BATHYMETRY_LAYERS.has(layerId)) {
    return featureRows(bathymetryDetailRows(properties))
  }

  if (MARITIME_HABITAT_LAYERS.has(layerId)) {
    return featureRows(habitatDetailRows(properties))
  }

  if (LIVE_REPEATER_LAYERS.has(layerId)) {
    return [
      { label: 'Identyfikator', value: valueOrEmpty(properties.id) },
      {
        label: 'Znak wywoławczy',
        value: valueOrEmpty(properties.callsign),
      },
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      {
        label: 'Rodzaj',
        value: translated('repeaterKind', properties.repeater_kind),
      },
      { label: 'Status', value: translated('liveStatus', properties.status) },
      {
        label: 'Źródło',
        value: translated('liveSource', properties.source_type),
      },
      {
        label: 'Częstotliwość TX',
        value: frequencyLabel(properties.freq_tx_hz),
      },
    ]
  }

  if (LIVE_SONDE_LAYERS.has(layerId)) {
    return [
      { label: 'Serial', value: valueOrEmpty(properties.serial) },
      { label: 'Status', value: translated('liveStatus', properties.status) },
      { label: 'Typ sondy', value: valueOrEmpty(properties.sonde_type) },
      {
        label: 'Częstotliwość',
        value: frequencyLabel(properties.frequency_hz),
      },
      {
        label: 'Wysokość',
        value: formatMeters(numericValue(properties.latest_alt_m)),
      },
    ]
  }

  if (LIVE_APRS_LAYERS.has(layerId)) {
    const rows: FeatureDetail[] = [
      {
        label: 'Znak wywoławczy',
        value: valueOrEmpty(properties.callsign),
      },
      {
        label: 'Typ pakietu',
        value: translated('aprsPacketType', properties.packet_type),
      },
      {
        label: 'Wysokość',
        value: formatMeters(numericValue(properties.altitude_m)),
      },
      { label: 'Prędkość', value: speedKmhLabel(properties.speed_kmh) },
      {
        label: 'Kurs',
        value: formatBearing(numericValue(properties.course_deg)),
      },
      {
        label: 'Symbol',
        value: symbolLabel(properties.symbol_table, properties.symbol_code),
      },
      {
        label: 'Pewność',
        value: translated('dataQuality', properties.confidence),
      },
      {
        label: 'Ostatnio widziany',
        value: meshLastSeen(properties.last_seen),
      },
      { label: 'Pogoda', value: booleanLabel(properties.has_weather) },
    ]

    if (properties.temp_c !== null && properties.temp_c !== undefined) {
      rows.push({
        label: 'Temperatura',
        value: temperatureLabel(properties.temp_c),
      })
    }

    return rows
  }

  if (WEBSDR_LAYERS.has(layerId)) {
    return [
      { label: 'Nazwa', value: valueOrEmpty(properties.name) },
      { label: 'Identyfikator', value: valueOrEmpty(properties.id) },
      { label: 'Typ', value: translated('webSdrType', properties.sdr_type) },
      { label: 'Status', value: translated('liveStatus', properties.status) },
      { label: 'Pasma', value: valueOrEmpty(properties.bands) },
      {
        label: 'Użytkownicy',
        value: usersLabel(properties.users, properties.users_max),
      },
      { label: 'API', value: webSdrApiLabel(properties.ext_api) },
    ]
  }

  if (OVERLAY_LAYERS.has(layerId)) {
    return []
  }

  return null
}

/** Turn a raw tile key into a human-readable, non-raw primary label. */
export function humanizePropertyKey(key: string): string {
  const words = key
    .replace(/[_-]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
  if (!words) {
    return EMPTY_VALUE
  }

  return words.charAt(0).toLocaleUpperCase('pl') + words.slice(1)
}

function rawFallbackRows(
  properties: Record<string, unknown>,
): FeatureDetail[] {
  return Object.entries(properties).flatMap(([key, value]) => {
    if (value === null || value === undefined || value === '') {
      return []
    }

    if (
      typeof value !== 'string' &&
      typeof value !== 'number' &&
      typeof value !== 'boolean'
    ) {
      return []
    }

    return [
      {
        label: humanizePropertyKey(key),
        value: valueOrEmpty(value),
        rawKey: key,
      },
    ]
  })
}

/**
 * Map a tile feature to Polish label/value rows.
 *
 * Known tile keys are translated with `labelOf`/format helpers; raw keys are
 * only used as a fallback when the layer has no curated mapping.
 */
export function buildFeatureDetail(
  layerId: string,
  properties: Record<string, unknown>,
): FeatureDetail[] {
  const rows = rowsForLayer(layerId, properties)
  if (rows !== null) {
    return rows
  }

  return rawFallbackRows(properties)
}

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

/** Escape text before inserting it into MapLibre popup HTML. */
export function escapeHtml(value: unknown): string {
  if (value === null || value === undefined || value === '') {
    return EMPTY_VALUE
  }

  return String(value).replace(/[&<>"']/g, (character) => {
    return HTML_ESCAPES[character] ?? character
  })
}

/**
 * Render popup rows with the token-styled `.rf-popup` class family.
 * Every label, value, option and URL is escaped.
 */
export function renderFeaturePopupHtml(
  details: readonly FeatureDetail[],
  options: FeaturePopupOptions = {},
): string {
  const parts: string[] = []

  if (options.title) {
    parts.push(
      `<p class="rf-popup__title">${escapeHtml(options.title)}</p>`,
    )
  }

  const warnings = [
    ...(options.warning
      ? Array.isArray(options.warning)
        ? options.warning
        : [options.warning]
      : []),
    ...(options.warnings ?? []),
  ]

  for (const warning of warnings) {
    parts.push(
      `<p class="rf-popup__warning">${escapeHtml(warning)}</p>`,
    )
  }

  const body = details
    .map(({ label, value, rawValue }) => {
      const raw =
        typeof rawValue === 'string' && rawValue.trim() !== ''
          ? `<code class="rf-popup__raw">${escapeHtml(rawValue.trim())}</code>`
          : ''

      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}${raw}</dd>`
    })
    .join('')
  parts.push(`<dl>${body}</dl>`)

  if (options.source) {
    parts.push(
      `<p class="rf-popup__source">${escapeHtml(options.source)}</p>`,
    )
  }

  if (options.link) {
    const href = safeExternalUrl(options.link.href)
    if (href) {
      parts.push(
        `<p class="rf-popup__link"><a href="${escapeHtml(href)}" ` +
          `target="_blank" rel="noopener noreferrer">` +
          `${escapeHtml(options.link.label)}</a></p>`,
      )
    }
  }

  const contextLinks = contextLinksForPoint(
    options.point ? { ...options.point, zoom: options.zoom } : null,
  )
  if (contextLinks.length > 0) {
    parts.push(renderContextLinksHtml(contextLinks))
  }

  return `<div class="rf-popup">${parts.join('')}</div>`
}

function renderContextLinksHtml(
  links: readonly ContextLink[],
): string {
  const items = links
    .flatMap((link) => {
      const href = safeExternalUrl(link.url)
      if (!href || !href.startsWith('https://')) {
        return []
      }

      const label = escapeHtml(link.label)
      return [
        `<li><a href="${escapeHtml(href)}" target="_blank" ` +
          `rel="noopener noreferrer" ` +
          `aria-label="${escapeHtml(`${link.label} (otwiera nową kartę)`)}">` +
          `<span>${label}</span>` +
          '<svg class="rf-popup__link-icon" aria-hidden="true" ' +
          'focusable="false" width="12" height="12" viewBox="0 0 24 24" ' +
          'fill="none" stroke="currentColor" stroke-width="2" ' +
          'stroke-linecap="round" stroke-linejoin="round">' +
          '<path d="M15 3h6v6"></path>' +
          '<path d="M10 14 21 3"></path>' +
          '<path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"></path>' +
          '</svg></a></li>',
      ]
    })
    .join('')

  if (!items) {
    return ''
  }

  return (
    '<section class="rf-popup__links" data-popup-context-links="true" ' +
    'aria-label="Linki zewnętrzne">' +
    '<h3 class="rf-popup__links-title">Linki zewnętrzne</h3>' +
    `<ul>${items}</ul>` +
    '</section>'
  )
}

/**
 * Append the external context-link section to any popup builder's HTML that
 * does not already contain one (e.g. specialized popups). The click point is
 * used as fallback when the caller did not pass a feature point.
 */
export function withPopupContextLinks(
  html: string,
  options: { point?: { lat: number; lon: number } | null; zoom?: number } = {},
): string {
  if (html.includes('data-popup-context-links="true"')) {
    return html
  }

  const links = contextLinksForPoint(
    options.point ? { ...options.point, zoom: options.zoom } : null,
  )
  if (links.length === 0) {
    return html
  }

  const section = renderContextLinksHtml(links)
  if (!section || !html.endsWith('</div>')) {
    return html
  }

  return `${html.slice(0, -'</div>'.length)}${section}</div>`
}

/** Data attribute attached to the cluster popup "Przybliż" action button. */
export const BTS_CLUSTER_ZOOM_ACTION_ATTR = 'data-bts-cluster-zoom'

/** Popup for a low-zoom BTS cluster: count plus a "Przybliż" action. */
export function buildBtsClusterPopupHtml(
  properties: Record<string, unknown>,
): string {
  const count = numericValue(properties.count)
  const countLabel = formatCount(
    count !== null && count >= 0 ? Math.floor(count) : 0,
  )
  const title = `Klaster BTS: ${countLabel} stacji — przybliż`

  return (
    '<div class="rf-popup rf-popup--cluster">' +
    `<p class="rf-popup__title">${escapeHtml(title)}</p>` +
    `<dl><dt>Liczba stacji</dt><dd>${escapeHtml(countLabel)}</dd></dl>` +
    `<p class="rf-popup__link"><button type="button" class="rf-popup__action" ` +
    `${BTS_CLUSTER_ZOOM_ACTION_ATTR}="true">Przybliż</button></p>` +
    '</div>'
  )
}

/** Build the complete popup HTML for a MapView feature click. */
export function buildFeaturePopupHtml(
  layerId: string,
  properties: Record<string, unknown>,
  options: { point?: { lat: number; lon: number } | null; zoom?: number } = {},
): string {
  if (BTS_CLUSTER_LAYERS.has(layerId)) {
    return buildBtsClusterPopupHtml(properties)
  }

  const details = buildFeatureDetail(layerId, properties)
  const warnings: string[] = []

  if (BROADBAND_LAYERS.has(layerId)) {
    warnings.push(BROADBAND_ARCHIVAL_NOTE)
  } else if (AIRSPACE_LAYERS.has(layerId)) {
    warnings.push(AIRSPACE_REFERENCE_WARNING)
  } else if (LORAWAN_LAYERS.has(layerId)) {
    warnings.push(LORAWAN_LOCATION_WARNING)
  } else if (MESH_LAYERS.has(layerId)) {
    warnings.push(MESH_ATTRIBUTION_WARNING)
  }

  if (
    (NETWORK_FACILITY_LAYERS.has(layerId) ||
      NETWORK_IXP_LAYERS.has(layerId)) &&
    textValue(properties.location_precision)?.toUpperCase() === 'CITY'
  ) {
    warnings.push(NETWORK_CITY_LOCATION_WARNING)
  }

  if (
    ROUTE_LAYERS.has(layerId) &&
    isApproximateFlag(properties.is_approximate)
  ) {
    warnings.push(APPROXIMATE_ROUTE_WARNING)
  }

  if (
    LANDING_LAYERS.has(layerId) &&
    textValue(properties.location_precision)?.toUpperCase() !== 'EXACT_PUBLIC'
  ) {
    warnings.push(LANDING_PRECISION_NOTE)
  }

  if (NETWORK_ASN_PRESENCE_LAYERS.has(layerId)) {
    warnings.push(ASN_PRESENCE_LOGICAL_NOTE)
  }

  if (PATH_HIGHLIGHT_LAYERS.has(layerId) && isPathApproximate(properties)) {
    warnings.push(PATH_APPROXIMATE_WARNING)
  }

  const networkName = isNetworkLayer(layerId)
    ? textValue(properties.name)
    : null
  const title = NETWORK_CITY_LAYERS.has(layerId)
    ? 'Miasto — sieć'
    : NETWORK_COVERAGE_LAYERS.has(layerId)
      ? textValue(properties.unit_code) ?? 'Pokrycie krajowe'
      : NETWORK_OUTAGE_EVENT_LAYERS.has(layerId)
        ? textValue(properties.title) ?? 'Awaria/ruch'
        : PATH_HIGHLIGHT_LAYERS.has(layerId)
          ? networkName ?? 'Podświetlenie ścieżki'
          : networkName ?? undefined

  return renderFeaturePopupHtml(details, {
    ...(title === undefined ? {} : { title }),
    warnings,
    point: options.point ?? null,
    zoom: options.zoom,
  })
}

const LAYER_TITLES: Record<string, string> = {
  [LAYER_IDS.stationCircles]: 'Stacja',
  [LAYER_IDS.stationLabels]: 'Stacja',
  [LAYER_IDS.linkLines]: 'Łącze',
  [LAYER_IDS.expiredLinkLines]: 'Wygasłe łącze',
  [LAYER_IDS.networkSiteCircles]: 'BTS UKE',
  [LAYER_IDS.btsSiteCircles]: 'BTS',
  [LAYER_IDS.btsSiteLabels]: 'BTS',
  [LAYER_IDS.btsClusterCircles]: 'Klaster BTS',
  [LAYER_IDS.btsClusterLabels]: 'Klaster BTS',
  [LAYER_IDS.btsHeatmap]: 'BTS — zagęszczenie',
  [LAYER_IDS.externalSiteCircles]: 'Hotspot JST',
  [LAYER_IDS.osmSiteCircles]: 'Obiekt OSM',
  [LAYER_IDS.broadbandSiteCircles]: 'SIIS 2020',
  [LAYER_IDS.airportCircles]: 'Lotnisko',
  [LAYER_IDS.airportLabels]: 'Lotnisko',
  [LAYER_IDS.navaidCircles]: 'Nawaid',
  [LAYER_IDS.navaidLabels]: 'Nawaid',
  [LAYER_IDS.airspaceFill]: 'Przestrzeń powietrzna',
  [LAYER_IDS.airspaceLines]: 'Przestrzeń powietrzna',
  [LAYER_IDS.airspaceLabels]: 'Przestrzeń powietrzna',
  [LAYER_IDS.lorawanGatewayCircles]: 'Bramka LoRaWAN',
  [LAYER_IDS.lorawanGatewayClusters]: 'Bramka LoRaWAN',
  [LAYER_IDS.airQualityCircles]: 'Stacja jakości powietrza',
  [LAYER_IDS.broadcastSiteCircles]: 'Stacja DAB+',
  [LAYER_IDS.broadcastDvbSiteCircles]: 'Stacja DVB-T',
  [LAYER_IDS.amateurNodeCircles]: 'Przemiennik PZK',
  [LAYER_IDS.atlasProbeCircles]: 'Sonda RIPE Atlas',
  [LAYER_IDS.networkCityCircles]: 'Miasto — sieć',
  [LAYER_IDS.networkCityLabels]: 'Miasto — sieć',
  [LAYER_IDS.networkCityBoundaryFill]: 'Granica miasta',
  [LAYER_IDS.networkCityBoundaryLines]: 'Granica miasta',
  [LAYER_IDS.networkFacilityCircles]: 'Obiekt sieciowy',
  [LAYER_IDS.networkIxpCircles]: 'Punkt wymiany (IXP)',
  [LAYER_IDS.fiberRouteLines]: 'Światłowód lądowy',
  [LAYER_IDS.fiberRouteApproxLines]: 'Światłowód lądowy (przybliżony)',
  [LAYER_IDS.submarineCableLines]: 'Kabel podmorski',
  [LAYER_IDS.submarineCableApproxLines]: 'Kabel podmorski (przybliżony)',
  [LAYER_IDS.submarineLandingCircles]: 'Punkt lądowania kabla',
  [LAYER_IDS.networkPerformanceDeclared]: 'Wydajność i pojemność IXP',
  [LAYER_IDS.networkPerformanceMeasured]: 'Wydajność i pojemność IXP',
  [LAYER_IDS.networkCoverageFill]: 'Pokrycie krajowe',
  [LAYER_IDS.networkAsnPresenceCircles]: 'Obecność ASN (logiczna)',
  [LAYER_IDS.networkOutageEventsCircles]: 'Awarie/ruch',
  [LAYER_IDS.pathHighlightLines]: 'Ścieżka analityczna',
  [LAYER_IDS.pathHighlightApproxLines]: 'Ścieżka analityczna (przybliżona)',
  [LAYER_IDS.pathHighlightEndpoints]: 'Punkt końcowy ścieżki',
  [LAYER_IDS.cellSiteCircles]: 'Stacja bazowa OpenCelliD',
  [LAYER_IDS.satellitePositionCircles]: 'Satelita',
  [LAYER_IDS.liveRepeaterCircles]: 'Przemiennik',
  [LAYER_IDS.liveRepeaterLabels]: 'Przemiennik',
  [LAYER_IDS.liveSondeCircles]: 'Sonda',
  [LAYER_IDS.liveSondeLabels]: 'Sonda',
  [LAYER_IDS.liveAprsCircles]: 'APRS',
  [LAYER_IDS.liveAprsLabels]: 'APRS',
  [LAYER_IDS.meshNodeCirclesMeshtastic]: 'Węzeł Meshtastic',
  [LAYER_IDS.meshNodeCirclesMeshcore]: 'Węzeł MeshCore',
  [LAYER_IDS.meshNodeLabelsMeshtastic]: 'Węzeł Meshtastic',
  [LAYER_IDS.meshNodeLabelsMeshcore]: 'Węzeł MeshCore',
  [LAYER_IDS.webSdrCircles]: 'WebSDR',
  [LAYER_IDS.webSdrLabels]: 'WebSDR',
  [LAYER_IDS.maritimeZoneFill]: 'Strefa morska',
  [LAYER_IDS.maritimeZoneLines]: 'Strefa morska',
  [LAYER_IDS.maritimePortFill]: 'Port',
  [LAYER_IDS.maritimePortLines]: 'Port',
  [LAYER_IDS.maritimePortCircles]: 'Port',
  [LAYER_IDS.maritimeFeatureAreaFill]: 'Obszar morski',
  [LAYER_IDS.maritimeFeatureAreaLines]: 'Obszar morski',
  [LAYER_IDS.maritimeFeatureRouteLines]: 'Szlak żeglugowy',
  [LAYER_IDS.maritimeFeatureCableLines]: 'Kabel/rurociąg',
  [LAYER_IDS.maritimeFeatureWreckCircles]: 'Wrak',
  [LAYER_IDS.bathymetryLines]: 'Batymetria',
  [LAYER_IDS.seabedHabitatFill]: 'Siedlisko denne',
  [LAYER_IDS.seabedHabitatLines]: 'Siedlisko denne',
  [LAYER_IDS.humanActivityAreaFill]: 'Aktywność człowieka',
  [LAYER_IDS.humanActivityAreaLines]: 'Aktywność człowieka',
  [LAYER_IDS.humanActivityPipelineLines]: 'Rurociąg',
  [LAYER_IDS.humanActivityPointCircles]: 'Punkt aktywności człowieka',
  [LAYER_IDS.drapHaf]: 'D-RAP HAF',
  [LAYER_IDS.sondeTrackLine]: 'Trasa sondy',
  [LAYER_IDS.sondeHalo]: 'Sonda',
  [LAYER_IDS.selectedHalo]: 'Zaznaczenie',
  [LAYER_IDS.scanCircle]: 'Obszar skanu',
  [LAYER_IDS.losLine]: 'Linia LOS',
  [LAYER_IDS.losTarget]: 'Cel LOS',
  [LAYER_IDS.maidenheadGridLines]: 'Siatka Maidenhead',
  [LAYER_IDS.maidenheadGridLabels]: 'Siatka Maidenhead',
}

const TITLE_KEYS = [
  'name',
  'station_name',
  'long_name',
  'short_name',
  'site_name',
  'callsign',
  'gateway_id',
  'site_key',
  'site_ref',
  'ident',
  'icao',
  'serial',
  'external_id',
  'node_id',
  'operator_name',
  'operator_key',
  'title',
] as const

function firstText(
  properties: Record<string, unknown>,
  keys: readonly string[],
): string | null {
  for (const key of keys) {
    const value = textValue(properties[key])
    if (value !== null) {
      return value
    }
  }

  return null
}

const STATUS_GROUPS: Record<string, LabelGroup> = {
  [LAYER_IDS.networkSiteCircles]: 'btsStatus',
  [LAYER_IDS.btsSiteCircles]: 'btsStatus',
  [LAYER_IDS.btsSiteLabels]: 'btsStatus',
}

function subtitleForLayer(
  layerId: string,
  properties: Record<string, unknown>,
): string | undefined {
  const status = textValue(properties.status)
  if (status !== null) {
    if (NETWORK_FACILITY_LAYERS.has(layerId) || NETWORK_IXP_LAYERS.has(layerId)) {
      return facilityStatusLabel(status)
    }
    if (ROUTE_LAYERS.has(layerId) || LANDING_LAYERS.has(layerId)) {
      return routeStatusLabel(status)
    }
    if (STATUS_GROUPS[layerId]) {
      return translated(STATUS_GROUPS[layerId]!, status)
    }
    if (AMATEUR_LAYERS.has(layerId)) {
      return translated('amateurStatus', status)
    }
    if (ATLAS_LAYERS.has(layerId)) {
      return translated('atlasStatus', status)
    }
    if (
      STATION_LAYERS.has(layerId) ||
      LINK_LAYERS.has(layerId)
    ) {
      return translated('stationStatus', status)
    }
    if (MARITIME_FEATURE_LAYERS.has(layerId)) {
      return maritimeStatusLabel(status)
    }
    if (LORAWAN_LAYERS.has(layerId)) {
      return formatLorawanOnline(properties.online)
    }
    if (MESH_LAYERS.has(layerId)) {
      return translated('meshRole', properties.role)
    }
    return translated('liveStatus', status)
  }

  if (BTS_CLUSTER_LAYERS.has(layerId)) {
    const count = numericValue(properties.count)
    if (count !== null && count >= 0) {
      return `${formatCount(Math.floor(count))} stacji`
    }
  }

  if (AIR_QUALITY_LAYERS.has(layerId)) {
    const aqi = numericValue(properties.aqi)
    const category =
      typeof properties.category === 'string' ? properties.category : null
    if (aqi !== null || category) {
      return airQualityCategoryLabel(category, aqi)
    }
  }

  if (MARITIME_FEATURE_LAYERS.has(layerId)) {
    const type = maritimeFeatureTypeLabel(properties.feature_type)
    if (type !== EMPTY_VALUE) {
      return type
    }
  }

  if (AIRPORT_LAYERS.has(layerId)) {
    const type = textValue(properties.airport_type)
    if (type !== null) {
      return enumValue(type, AIRPORT_TYPE_LABELS)
    }
  }

  if (OSM_LAYERS.has(layerId)) {
    const category = textValue(properties.category)
    if (category !== null) {
      return enumValue(category, OSM_CATEGORY_LABELS)
    }
  }

  if (NETWORK_BOUNDARY_LAYERS.has(layerId)) {
    const boundaryType = textValue(properties.boundary_type)
    if (boundaryType !== null) {
      return boundaryTypeLabel(boundaryType)
    }
  }

  if (MESH_LAYERS.has(layerId)) {
    const role = textValue(properties.role)
    if (role !== null) {
      return translated('meshRole', role)
    }
  }

  if (LORAWAN_LAYERS.has(layerId)) {
    const online = properties.online
    if (online !== undefined && online !== null) {
      return formatLorawanOnline(online)
    }
  }

  return undefined
}

/** Build a stable list row summary from a rendered feature. */
export function buildFeatureSummary(
  layerId: string,
  properties: Record<string, unknown>,
  lngLat: [number, number],
  fallbackId?: string,
): MapFeatureSummary {
  const id =
    firstText(properties, [
      'id',
      'segment_id',
      'route_id',
      'landing_id',
      'site_key',
      'site_id',
      'node_id',
      'event_id',
      'external_id',
      'gateway_id',
      'serial',
      'callsign',
      'ident',
      'icao',
      'site_ref',
    ]) ??
    fallbackId ??
    `${layerId}:${lngLat[0]},${lngLat[1]}`

  const title =
    firstText(properties, TITLE_KEYS) ??
    LAYER_TITLES[layerId] ??
    layerLabelForStyleLayer(layerId) ??
    'Obiekt mapy'
  const subtitle = subtitleForLayer(layerId, properties)

  return {
    id,
    layerId,
    title,
    ...(subtitle === undefined ? {} : { subtitle }),
    properties: { ...properties },
    lngLat: [lngLat[0], lngLat[1]],
  }
}
