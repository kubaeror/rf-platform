import type { ExpressionSpecification } from '@maplibre/maplibre-gl-style-spec'

import type { StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE } from '@/lib/format'
import { LABEL_GROUPS, UNKNOWN_LABEL, labelOf } from '@/lib/labels'

/**
 * Exact Phase C12a attribution strings. The SIPAM free-text fields are
 * CC BY-NC-SA 3.0 PL and are removed by the API; these strings are the only
 * provenance the maritime UI may show.
 */
export const MARITIME_SIPAM_ATTRIBUTION =
  'Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)'
export const MARITIME_BATHYMETRY_ATTRIBUTION =
  'EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.'
export const MARITIME_HABITATS_ATTRIBUTION =
  'Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.'
export const MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION =
  'This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.'

export const MARITIME_SIPAM_LICENSE = 'CC BY 3.0 PL'
export const MARITIME_BATHYMETRY_LICENSE = 'CC BY 4.0'
export const MARITIME_EMODNET_LICENSE = 'CC BY 4.0'

export const MARITIME_BATHYMETRY_WARNING =
  'Dane batymetryczne — nie do nawigacji.'
export const MARITIME_HABITATS_MODELLED =
  'Siedliska modelowane (EUSeaMap) — nie są wynikiem bezpośredniego pomiaru.'
export const MARITIME_PENDING_NOTE =
  'EFIS (widmo) i GFW (aktywność połowowa) — źródła wyłączone i oczekujące na licencję. Brak danych w tej wersji.'

export const MARITIME_SIPAM_SOURCE_URL = 'https://sipam.gov.pl/'
export const MARITIME_BATHYMETRY_SOURCE_URL =
  'https://emodnet.ec.europa.eu/en/bathymetry'
export const MARITIME_HABITATS_SOURCE_URL =
  'https://emodnet.ec.europa.eu/en/seabed-habitats'
export const MARITIME_HUMAN_ACTIVITIES_SOURCE_URL =
  'https://emodnet.ec.europa.eu/en/'

/** The five sections of the Morze tab. */
export type MaritimeSection =
  | 'zones-ports'
  | 'safety'
  | 'infrastructure'
  | 'seabed'
  | 'human-activity'

export const MARITIME_SECTIONS: readonly {
  key: MaritimeSection
  label: string
}[] = [
  { key: 'zones-ports', label: 'Strefy i porty' },
  { key: 'safety', label: 'Bezpieczeństwo' },
  { key: 'infrastructure', label: 'Infrastruktura' },
  { key: 'seabed', label: 'Dno morskie' },
  { key: 'human-activity', label: 'Aktywność człowieka' },
]

export const MARITIME_ZONE_TYPES = [
  'EEZ',
  'TERRITORIAL_SEA',
  'CONTIGUOUS_ZONE',
  'BASELINE',
  'COASTLINE',
] as const

export const MARITIME_PORT_TYPES = ['PORT', 'ROADSTEAD', 'MARINA'] as const

export const MARITIME_SAFETY_TYPES = [
  'WRECK',
  'RESTRICTED_ZONE',
  'TRAFFIC_ROUTE',
  'SAFETY_ZONE',
] as const

/**
 * SIPAM worker coverage only. `a_view_investment_permit` is not ingested in
 * C12a, so no dead investment-permit filter or legend entry is exposed.
 */
export const MARITIME_INFRASTRUCTURE_TYPES = [
  'CABLE_PIPELINE',
  'WIND_FARM',
] as const

export const MARITIME_HUMAN_ACTIVITY_TYPES = [
  'WIND_FARM_POINT',
  'WIND_FARM_AREA',
  'PIPELINE',
  'PORT_POINT',
] as const

/** Human-activities filter values accepted by the API. */
export const MARITIME_HUMAN_ACTIVITY_FILTERS = [
  { value: 'wind_farm', label: 'Farma wiatrowa' },
  { value: 'pipeline', label: 'Rurociąg' },
  { value: 'port', label: 'Port' },
] as const

/** EMODnet Human Activities statuses exposed by the status filter. */
export const MARITIME_HUMAN_ACTIVITY_STATUSES = [
  'Operational',
  'Construction',
  'Planned',
  'Approved',
  'Active',
] as const

/** Polish label for a stored feature-type code; unknown codes stay labelled. */
export function maritimeFeatureTypeLabel(value: unknown): string {
  const code = text(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('maritimeFeatureType', code)
}

function normalizedCode(value: unknown): string | null {
  const raw = text(value)

  return raw ? raw.toLowerCase() : null
}

/** Polish label for a SIPAM or EMODnet status value. */
export function maritimeStatusLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('maritimeStatus', code)
}

/** Semantic badge tone for a maritime status. */
export function maritimeStatusTone(value: unknown): StatusTone {
  switch (normalizedCode(value)) {
    case 'operational':
    case 'active':
    case 'obowiązujący':
    case 'obowiązująca':
    case 'obowiązujące':
      return 'success'
    case 'construction':
    case 'planned':
    case 'planowany':
    case 'planowana':
    case 'planowane':
      return 'warning'
    case 'approved':
      return 'info'
    default:
      return 'neutral'
  }
}

/** Polish label for an EUSeaMap substrate code. */
export function maritimeSubstrateLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('maritimeSubstrate', code)
}

/**
 * Convert a user-entered substrate filter to the stored EMODnet value.
 * Recognizes Polish labels as well as raw source values.
 */
export function maritimeSubstrateQuery(value: unknown): string | undefined {
  const raw = text(value)

  if (!raw) {
    return undefined
  }

  const folded = raw.toLocaleLowerCase('pl')

  for (const [code, label] of Object.entries(
    LABEL_GROUPS.maritimeSubstrate,
  )) {
    if (label.toLocaleLowerCase('pl') === folded) {
      return code.charAt(0).toLocaleUpperCase('pl') + code.slice(1)
    }
  }

  return raw
}

/**
 * Polish label for the EUNIS level-2 habitat class carried by
 * `eunis_level2` (for example `MB3: Infralittoral coarse sediment`). The
 * leading class code selects the shared Polish legend label; unknown classes
 * use the standard unknown-label fallback.
 */
export function maritimeEunisLevel2Label(value: unknown): string {
  const raw = text(value)

  if (!raw) {
    return EMPTY_VALUE
  }

  const code = /^([A-Za-z]{2}\d)/.exec(raw)?.[1]?.toUpperCase()
  const entry = code
    ? MARITIME_EUNIS_LEVEL2_LEGEND.find((item) => item.code === code)
    : undefined

  return entry?.label ?? UNKNOWN_LABEL
}

/** Primary fallback for an MSFD benthic broad habitat descriptor not mapped. */
export const MARITIME_MSFD_UNKNOWN_LABEL = 'Nieznany opis siedliska'

export interface MaritimeMsfdBbhtDisplay {
  /** Polish primary label; `EMPTY_VALUE` when the source field is blank. */
  label: string
  /** Raw source descriptor retained only as secondary text for unknown input. */
  raw: string | null
}

/**
 * Longest-first zone phrases with their Polish nominative labels (for
 * zone-only descriptors) and genitive labels. The descriptor becomes the head
 * noun phrase followed by the zone, matching the shared EUNIS level-2 labels
 * („grube osady infralitoralu”).
 */
const MARITIME_MSFD_ZONES: readonly {
  prefix: string
  label: string
  genitive: string
}[] = [
  {
    prefix: 'offshore circalittoral',
    label: 'Cyrkalitoral głęboki',
    genitive: 'cyrkalitoralu głębokiego',
  },
  { prefix: 'infralittoral', label: 'Infralitoral', genitive: 'infralitoralu' },
  { prefix: 'circalittoral', label: 'Cyrkalitoral', genitive: 'cyrkalitoralu' },
  {
    prefix: 'upper bathyal',
    label: 'Batial górny',
    genitive: 'batialu górnego',
  },
  {
    prefix: 'lower bathyal',
    label: 'Batial dolny',
    genitive: 'batialu dolnego',
  },
  { prefix: 'bathyal', label: 'Batial', genitive: 'batialu' },
  { prefix: 'abyssal', label: 'Abysal', genitive: 'abysalu' },
  {
    prefix: 'supralittoral',
    label: 'Supralitoral',
    genitive: 'supralitoralu',
  },
  {
    prefix: 'mediolittoral',
    label: 'Mediolitoral',
    genitive: 'mediolitoralu',
  },
]

const MARITIME_MSFD_DEEP_SEA_ZONES = new Set([
  'deep sea',
  'deepsea',
  'offshore deep sea',
  'offshore deepsea',
])
const MARITIME_MSFD_DEEP_SEA_ZONE_LABEL = 'Strefa głębokomorska'

const MARITIME_MSFD_DESCRIPTORS: ReadonlyMap<string, string> = new Map([
  ['rock and biogenic reef', 'skały i rafy biogeniczne'],
  ['biogenic reef', 'rafy biogeniczne'],
  ['coarse sediment', 'grube osady'],
  ['mixed sediment', 'osady mieszane'],
  ['fine sediment', 'drobne osady'],
  ['coarse sand', 'grube piaski'],
  ['mud', 'muły'],
  ['sand', 'piaski'],
  ['gravel', 'żwir'],
  ['rock', 'skały'],
  ['sediment', 'osady'],
])

function normalizeMsfdDescriptor(value: string): string {
  return value
    .toLowerCase()
    .replace(/[-_/]+/g, ' ')
    .replace(/\s+/g, ' ')
    .trim()
}

function translateMsfdBbht(value: string): string | null {
  let rest = normalizeMsfdDescriptor(value)
  if (!rest) {
    return null
  }

  if (MARITIME_MSFD_DEEP_SEA_ZONES.has(rest)) {
    return MARITIME_MSFD_DEEP_SEA_ZONE_LABEL
  }

  let zone: string | null = null
  for (const { prefix, label, genitive } of MARITIME_MSFD_ZONES) {
    if (rest === prefix) {
      return label
    }
    if (rest.startsWith(`${prefix} `)) {
      zone = genitive
      rest = rest.slice(prefix.length + 1).trim()
      break
    }
  }

  let deepWater = false
  let stripped = true
  while (stripped) {
    stripped = false
    for (const prefix of ['deep sea ', 'deepsea ', 'offshore ']) {
      if (rest.startsWith(prefix)) {
        deepWater = true
        rest = rest.slice(prefix.length).trim()
        stripped = true
        break
      }
    }
  }

  const descriptor = MARITIME_MSFD_DESCRIPTORS.get(rest)
  if (!descriptor) {
    return null
  }

  let translated = descriptor
  if (deepWater) {
    translated = `głębokomorskie ${translated}`
  }
  if (zone) {
    translated = `${translated} ${zone}`
  }

  return (
    translated.charAt(0).toLocaleUpperCase('pl') + translated.slice(1)
  )
}

/**
 * Translate an MSFD benthic broad habitat descriptor to Polish. Known
 * descriptors compose from zone and substrate tokens; unknown free text keeps
 * a Polish fallback primary label and exposes the raw value separately for
 * secondary display only.
 */
export function maritimeMsfdBbht(value: unknown): MaritimeMsfdBbhtDisplay {
  const raw = text(value)
  if (raw === null) {
    return { label: EMPTY_VALUE, raw: null }
  }

  const translated = translateMsfdBbht(raw)
  if (translated !== null) {
    return { label: translated, raw: null }
  }

  return { label: MARITIME_MSFD_UNKNOWN_LABEL, raw }
}

/** Polish primary label for an MSFD BBHT descriptor. */
export function maritimeMsfdBbhtLabel(value: unknown): string {
  return maritimeMsfdBbht(value).label
}

/** Polish label for an EUSeaMap biozone code. */
export function maritimeBiozoneLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('maritimeBiozone', code)
}

/** Polish label for a record confidence code. */
export function maritimeConfidenceLabel(value: unknown): string {
  return labelOf('dataQuality', text(value))
}

/** Polish label for a maritime source code. */
export function maritimeSourceLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('maritimeSource', code)
}

/** Polish label for an EMODnet/EUSeaMap energy class. */
export function maritimeHabitatEnergyLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('habitatEnergyClass', code)
}

/** Polish label for an EMODnet/EUSeaMap salinity class. */
export function maritimeHabitatSalinityLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('habitatSalinity', code)
}

/** Polish label for an EMODnet/EUSeaMap oxygen class. */
export function maritimeHabitatOxygenLabel(value: unknown): string {
  const code = normalizedCode(value)

  if (!code) {
    return EMPTY_VALUE
  }

  return labelOf('habitatOxygen', code)
}

/** Attribution for a source key; EFIS/GFW deliberately have none. */
export function maritimeAttribution(source: unknown): string | null {
  switch (text(source)?.toUpperCase()) {
    case 'SIPAM':
      return MARITIME_SIPAM_ATTRIBUTION
    case 'EMODNET_BATHY':
      return MARITIME_BATHYMETRY_ATTRIBUTION
    case 'EMODNET_HABITATS':
      return MARITIME_HABITATS_ATTRIBUTION
    case 'EMODNET_HA':
      return MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION
    default:
      return null
  }
}

/** Licence for a source key; EFIS/GFW deliberately have none (pending). */
export function maritimeLicense(source: unknown): string | null {
  switch (text(source)?.toUpperCase()) {
    case 'SIPAM':
      return MARITIME_SIPAM_LICENSE
    case 'EMODNET_BATHY':
      return MARITIME_BATHYMETRY_LICENSE
    case 'EMODNET_HABITATS':
    case 'EMODNET_HA':
      return MARITIME_EMODNET_LICENSE
    default:
      return null
  }
}

function text(value: unknown): string | null {
  if (value === null || value === undefined) {
    return null
  }

  if (typeof value === 'string') {
    const trimmed = value.trim()

    return trimmed === '' ? null : trimmed
  }

  if (typeof value === 'number') {
    return Number.isFinite(value) ? String(value) : null
  }

  if (typeof value === 'boolean') {
    return String(value)
  }

  return null
}

/** Parse a numeric value that may arrive as a string from an MVT tile. */
export function parseMaritimeNumber(value: unknown): number | null {
  if (value === null || value === undefined || value === '') {
    return null
  }

  const number = typeof value === 'number' ? value : Number(value)

  return Number.isFinite(number) ? number : null
}

/**
 * Format a possibly string-encoded number with Polish separators. Missing or
 * non-numeric values render an em dash, never `NaN`.
 */
export function formatMaritimeNumber(
  value: unknown,
  maximumFractionDigits = 2,
): string {
  const number = parseMaritimeNumber(value)

  if (number === null) {
    return EMPTY_VALUE
  }

  return new Intl.NumberFormat('pl-PL', {
    maximumFractionDigits,
  }).format(number)
}

function formatMaritimeMetric(
  value: unknown,
  unit: string,
  maximumFractionDigits = 2,
): string {
  const number = parseMaritimeNumber(value)

  if (number === null) {
    return EMPTY_VALUE
  }

  return `${formatMaritimeNumber(number, maximumFractionDigits)} ${unit}`
}

/** A compact dimensions column: only the dimensions actually present. */
export function maritimeDimensionsSummary(
  properties: Record<string, unknown>,
): string {
  const parts: string[] = []
  const depth = parseMaritimeNumber(
    properties.min_wreck_depth ?? properties.depth_m,
  )
  // The worker stores bare keys (`length`, `width`, …); the MVT coalesces some
  // of them to `_m`/`_mw` names. Read both so old and new tiles render alike.
  const length = parseMaritimeNumber(properties.length_m ?? properties.length)
  const power = parseMaritimeNumber(
    properties.power_mw ?? properties.target_mw,
  )
  const turbines = parseMaritimeNumber(
    properties.n_turbines ??
      properties.turbine_count ??
      properties.number_of_turbines ??
      properties.turbines,
  )
  const area = parseMaritimeNumber(
    properties.area_sqkm ??
      properties.area ??
      properties.area_official ??
      properties.area_calculated,
  )

  if (depth !== null) {
    parts.push(`gł. ${formatMaritimeNumber(depth)} m`)
  }
  if (length !== null) {
    parts.push(`dł. ${formatMaritimeNumber(length)} m`)
  }
  if (power !== null) {
    parts.push(`${formatMaritimeNumber(power)} MW`)
  }
  if (turbines !== null) {
    parts.push(`turbin: ${formatMaritimeNumber(turbines, 0)}`)
  }
  if (area !== null) {
    parts.push(`${formatMaritimeNumber(area)} km²`)
  }

  return parts.length > 0 ? parts.join(' · ') : EMPTY_VALUE
}

const HTML_ESCAPES: Record<string, string> = {
  '&': '&amp;',
  '<': '&lt;',
  '>': '&gt;',
  '"': '&quot;',
  "'": '&#39;',
}

function escapeHtml(value: unknown): string {
  const raw = text(value)

  if (raw === null) {
    return EMPTY_VALUE
  }

  return raw.replace(/[&<>"']/g, (character) => HTML_ESCAPES[character] ?? character)
}

/** Shared detail row shape: label, Polish primary value, optional raw value. */
export type MaritimeDetailRow = [
  label: string,
  value: string,
  rawValue?: string,
]

function popupRowsHtml(rows: readonly MaritimeDetailRow[]): string {
  return rows
    .map(([label, value, rawValue]) => {
      const raw = text(rawValue)
      const secondary =
        raw === null
          ? ''
          : `<code class="rf-popup__raw">${escapeHtml(raw)}</code>`

      return `<dt>${escapeHtml(label)}</dt><dd>${escapeHtml(value)}${secondary}</dd>`
    })
    .join('')
}

function rowText(value: unknown): string {
  return text(value) ?? EMPTY_VALUE
}

function sourceRows(properties: Record<string, unknown>): MaritimeDetailRow[] {
  const source = text(properties.source)

  return [
    ['Źródło', maritimeSourceLabel(source)],
    [
      'Licencja',
      rowText(text(properties.license) ?? maritimeLicense(source)),
    ],
    [
      'Atrybucja',
      rowText(text(properties.attribution) ?? maritimeAttribution(source)),
    ],
  ]
}

/** Polish rows shared by the map popup and accessible feature panel. */
export function maritimeFeatureDetailRows(
  properties: Record<string, unknown>,
): MaritimeDetailRow[] {
  return [
    ['Nazwa', rowText(properties.name)],
    ['Nazwa skrócona', rowText(properties.name_short)],
    ['Typ', maritimeFeatureTypeLabel(properties.feature_type)],
    ['Status', maritimeStatusLabel(properties.status)],
    ['Kod typu portu', rowText(properties.port_type_code)],
    [
      'Głębokość',
      formatMaritimeMetric(
        properties.min_wreck_depth ?? properties.depth_m,
        'm',
      ),
    ],
    [
      'Długość',
      formatMaritimeMetric(properties.length_m ?? properties.length, 'm'),
    ],
    [
      'Szerokość',
      formatMaritimeMetric(properties.width_m ?? properties.width, 'm'),
    ],
    [
      'Wysokość',
      formatMaritimeMetric(properties.height_m ?? properties.height, 'm'),
    ],
    [
      'Powierzchnia',
      formatMaritimeMetric(
        properties.area_official ?? properties.area_calculated,
        'km²',
      ),
    ],
    [
      'Powierzchnia (km²)',
      formatMaritimeMetric(properties.area_sqkm ?? properties.area, 'km²'),
    ],
    [
      'Moc',
      formatMaritimeMetric(properties.power_mw ?? properties.target_mw, 'MW'),
    ],
    [
      'Turbiny',
      formatMaritimeNumber(
        properties.n_turbines ??
          properties.turbine_count ??
          properties.number_of_turbines ??
          properties.turbines,
        0,
      ),
    ],
    ...sourceRows(properties),
  ]
}

/**
 * Popup for any `maritime_features` / `maritime_ports` / `maritime_zones` /
 * `human_activities` feature. Dimensions are read as strings from the MVT and
 * parsed here; absent values stay an em dash. SIPAM free-text keys are never
 * read, even if an old tile happened to carry them.
 */
export function maritimeFeaturePopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows = maritimeFeatureDetailRows(properties)

  return `<div class="rf-popup"><dl>${popupRowsHtml(rows)}</dl></div>`
}

/** Polish rows shared by the bathymetry popup and accessible feature panel. */
export function bathymetryDetailRows(
  properties: Record<string, unknown>,
): MaritimeDetailRow[] {
  return [
    ['Identyfikator', rowText(properties.external_id)],
    ['Wysokość', formatMaritimeMetric(properties.elevation_m, 'm', 0)],
    ...sourceRows(properties),
  ]
}

/** Bathymetry contour popup. The not-for-navigation warning is mandatory. */
export function bathymetryPopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows = bathymetryDetailRows(properties)

  return (
    `<div class="rf-popup">` +
    `<p class="rf-popup__warning">${MARITIME_BATHYMETRY_WARNING}</p>` +
    `<dl>${popupRowsHtml(rows)}</dl>` +
    `</div>`
  )
}

/** Polish rows shared by the habitat popup and accessible feature panel. */
export function habitatDetailRows(
  properties: Record<string, unknown>,
): MaritimeDetailRow[] {
  const msfd = maritimeMsfdBbht(properties.msfd_bbht)
  const msfdRow: MaritimeDetailRow =
    msfd.raw === null
      ? ['MSFD BBHT', msfd.label]
      : ['MSFD BBHT', msfd.label, msfd.raw]

  return [
    ['Kod EUNIS', rowText(properties.eunis2019_code)],
    ['Poziom 2', maritimeEunisLevel2Label(properties.eunis_level2)],
    ['Substrat', maritimeSubstrateLabel(properties.substrate)],
    ['Biozona', maritimeBiozoneLabel(properties.biozone)],
    ['Klasa energii', maritimeHabitatEnergyLabel(properties.energy_class)],
    ['Zasolenie', maritimeHabitatSalinityLabel(properties.salinity)],
    ['Tlen', maritimeHabitatOxygenLabel(properties.oxygen)],
    msfdRow,
    ['Pewność', maritimeConfidenceLabel(properties.confidence)],
    ...sourceRows(properties),
  ]
}

/** Modelled EUSeaMap habitat polygon popup. */
export function habitatPopupHtml(
  properties: Record<string, unknown>,
): string {
  const rows = habitatDetailRows(properties)

  return (
    `<div class="rf-popup">` +
    `<p class="rf-popup__warning">${MARITIME_HABITATS_MODELLED}</p>` +
    `<dl>${popupRowsHtml(rows)}</dl>` +
    `</div>`
  )
}

/** Depth bands used by the bathymetry line colour and the map legend. */
export const MARITIME_DEPTH_LEGEND: readonly {
  key: string
  label: string
  color: string
}[] = [
  { key: '0-20', label: '0–20 m', color: '#a5f3fc' },
  { key: '20-50', label: '20–50 m', color: '#22d3ee' },
  { key: '50-100', label: '50–100 m', color: '#0ea5e9' },
  { key: '100+', label: 'powyżej 100 m', color: '#1d4ed8' },
]

/**
 * `elevation_m` is the signed contour height: -100 is a 100 m depth. The step
 * expression therefore paints shallower (less negative) contours lighter.
 */
export const MARITIME_BATHYMETRY_COLOR_EXPRESSION: ExpressionSpecification = [
  'step',
  ['coalesce', ['get', 'elevation_m'], 0],
  '#1d4ed8',
  -100,
  '#0ea5e9',
  -50,
  '#22d3ee',
  -20,
  '#a5f3fc',
] as unknown as ExpressionSpecification

/** EUNIS level-2 classes present in the Baltic EUSeaMap product. */
export const MARITIME_EUNIS_LEVEL2_LEGEND: readonly {
  code: string
  label: string
  color: string
}[] = [
  { code: 'MB1', label: 'MB1 — twarde dno infralitoralu', color: '#22c55e' },
  { code: 'MB2', label: 'MB2 — osady mieszane infralitoralu', color: '#84cc16' },
  { code: 'MB3', label: 'MB3 — grube osady infralitoralu', color: '#eab308' },
  { code: 'MB4', label: 'MB4 — piaski infralitoralu', color: '#f59e0b' },
  { code: 'MB5', label: 'MB5 — muły infralitoralu', color: '#b45309' },
  { code: 'MC1', label: 'MC1 — twarde dno cyrkalitoralu', color: '#06b6d4' },
  { code: 'MC2', label: 'MC2 — osady mieszane cyrkalitoralu', color: '#3b82f6' },
  { code: 'MC3', label: 'MC3 — grube osady cyrkalitoralu', color: '#8b5cf6' },
  { code: 'MC4', label: 'MC4 — piaski cyrkalitoralu', color: '#ec4899' },
  { code: 'MC5', label: 'MC5 — muły cyrkalitoralu', color: '#f43f5e' },
]

function eunisCase(entry: { code: string; color: string }): unknown[] {
  return [
    [
      '==',
      ['index-of', entry.code, ['coalesce', ['get', 'eunis_level2'], '']],
      0,
    ],
    entry.color,
  ]
}

/** Fill expression for `seabed_habitats`; unknown classes stay grey. */
export const MARITIME_HABITAT_COLOR_EXPRESSION: ExpressionSpecification = [
  'case',
  ...MARITIME_EUNIS_LEVEL2_LEGEND.flatMap(eunisCase),
  '#94a3b8',
] as unknown as ExpressionSpecification

/** Feature-type colours shared by the SIPAM safety and infrastructure layers. */
export const MARITIME_RESTRICTION_LEGEND: readonly {
  type: string
  label: string
  color: string
}[] = [
  { type: 'RESTRICTED_ZONE', label: 'Strefa ograniczeń', color: '#ef4444' },
  { type: 'SAFETY_ZONE', label: 'Strefa bezpieczeństwa', color: '#f97316' },
  { type: 'TRAFFIC_ROUTE', label: 'Szlak żeglugowy', color: '#38bdf8' },
  { type: 'WRECK', label: 'Wrak', color: '#f472b6' },
  { type: 'CABLE_PIPELINE', label: 'Kabel/rurociąg', color: '#eab308' },
  { type: 'WIND_FARM', label: 'Morska farma wiatrowa', color: '#a78bfa' },
]

export const MARITIME_RESTRICTION_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'feature_type'],
  ...MARITIME_RESTRICTION_LEGEND.flatMap((entry) => [
    entry.type,
    entry.color,
  ]),
  '#94a3b8',
] as unknown as ExpressionSpecification

/** EMODnet Human Activities wind-farm status colours. */
export const MARITIME_WIND_STATUS_LEGEND: readonly {
  status: string
  label: string
  color: string
}[] = [
  { status: 'Operational', label: 'Eksploatowana', color: '#22c55e' },
  { status: 'Construction', label: 'W budowie', color: '#f59e0b' },
  { status: 'Planned', label: 'Planowana', color: '#38bdf8' },
  { status: 'Approved', label: 'Zatwierdzona', color: '#a78bfa' },
  { status: 'unknown', label: 'Inna', color: '#94a3b8' },
]

export const MARITIME_WIND_STATUS_COLOR_EXPRESSION: ExpressionSpecification = [
  'match',
  ['get', 'status'],
  ...MARITIME_WIND_STATUS_LEGEND.filter(
    (entry) => entry.status !== 'unknown',
  ).flatMap((entry) => [entry.status, entry.color]),
  '#94a3b8',
] as unknown as ExpressionSpecification
