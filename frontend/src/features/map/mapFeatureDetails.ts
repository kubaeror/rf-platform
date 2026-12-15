import { EMPTY_VALUE, formatDate, safeExternalUrl } from '@/lib/format'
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

import { LAYER_IDS } from './mapLayers'

/** One translated label/value row in a map feature popup or details panel. */
export interface FeatureDetail {
  label: string
  value: string
  /** Original tile key, exposed only as secondary copy for raw fallback rows. */
  rawKey?: string
}

/** Options for the HTML popup renderer. */
export interface FeaturePopupOptions {
  title?: string
  warning?: string | readonly string[]
  warnings?: readonly string[]
  source?: string
  link?: { href: string; label: string }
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
    return value ? 'true' : 'false'
  }

  return null
}

function valueOrEmpty(value: unknown): string {
  return textValue(value) ?? EMPTY_VALUE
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
    const parsed = new Date(value)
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
): FeatureDetail[] {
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

  return []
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
  if (rows.length > 0) {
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
    .map(({ label, value }) => {
      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}</dd>`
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

  return `<div class="rf-popup">${parts.join('')}</div>`
}

/** Build the complete popup HTML for a MapView feature click. */
export function buildFeaturePopupHtml(
  layerId: string,
  properties: Record<string, unknown>,
): string {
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

  return renderFeaturePopupHtml(details, { warnings })
}

const LAYER_TITLES: Record<string, string> = {
  [LAYER_IDS.stationCircles]: 'Stacja',
  [LAYER_IDS.stationLabels]: 'Stacja',
  [LAYER_IDS.linkLines]: 'Łącze',
  [LAYER_IDS.expiredLinkLines]: 'Wygasłe łącze',
  [LAYER_IDS.networkSiteCircles]: 'BTS UKE',
  [LAYER_IDS.btsSiteCircles]: 'BTS',
  [LAYER_IDS.btsSiteLabels]: 'BTS',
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
  [LAYER_IDS.maritimePortCircles]: 'Port',
  [LAYER_IDS.maritimeFeatureAreaFill]: 'Obszar morski',
  [LAYER_IDS.bathymetryLines]: 'Batymetria',
  [LAYER_IDS.seabedHabitatFill]: 'Siedlisko denne',
  [LAYER_IDS.drapHaf]: 'D-RAP HAF',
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

const AMATEUR_LAYER_IDS = new Set<string>([LAYER_IDS.amateurNodeCircles])
const ATLAS_LAYER_IDS = new Set<string>([LAYER_IDS.atlasProbeCircles])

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
    if (STATUS_GROUPS[layerId]) {
      return translated(STATUS_GROUPS[layerId]!, status)
    }
    if (AMATEUR_LAYER_IDS.has(layerId)) {
      return translated('amateurStatus', status)
    }
    if (ATLAS_LAYER_IDS.has(layerId)) {
      return translated('atlasStatus', status)
    }
    if (LAYER_TITLES[layerId] === 'Stacja' || LAYER_TITLES[layerId] === 'Łącze' || LAYER_TITLES[layerId] === 'Wygasłe łącze') {
      return translated('stationStatus', status)
    }
    if (LORAWAN_LAYERS.has(layerId)) {
      return formatLorawanOnline(properties.online)
    }
    if (MESH_LAYERS.has(layerId)) {
      return translated('meshRole', properties.role)
    }
    return translated('liveStatus', status)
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
      'site_key',
      'site_id',
      'node_id',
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
    firstText(properties, TITLE_KEYS) ?? LAYER_TITLES[layerId] ?? layerId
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
