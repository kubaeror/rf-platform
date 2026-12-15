import {
  formatBearing,
  formatDate,
  formatDateTime,
  formatDb,
  formatDbm,
  formatFrequencyHz,
  formatKm,
  formatMeters,
} from '@/lib/format'
import {
  isKnownLabel,
  labelOf,
  type LabelGroup,
} from '@/lib/labels'

/** Polish labels for `station_history.action` values. */
export const HISTORY_ACTION_LABELS = {
  CREATED: 'Utworzono',
  MODIFIED: 'Zmodyfikowano',
  EXPIRED: 'Wygasła',
  REACTIVATED: 'Reaktywowano',
} as const

/** Polish labels for station and channel history fields. */
export const HISTORY_FIELD_LABELS = {
  station_name: 'Nazwa stacji',
  callsign: 'Znak wywoławczy',
  station_kind: 'Rodzaj stacji',
  network_type: 'Sieć',
  source_type: 'Źródło danych',
  status: 'Status',
  location: 'Lokalizacja',
  location_name: 'Nazwa lokalizacji',
  location_precision: 'Precyzja lokalizacji',
  valid_from: 'Ważne od',
  valid_to: 'Ważne do',
  data_quality: 'Jakość danych',
  permit_number: 'Numer pozwolenia',
  permit_status: 'Status pozwolenia',
  operator_name: 'Operator',
  teryt_code: 'TERYT',
  coverage_radius_km: 'Zasięg',
  point_b_location: 'Punkt B',
  link_group_key: 'Grupa łącza',
  link_length_km: 'Długość łącza',
  link_bearing_deg: 'Azymut łącza',
  first_seen_snapshot: 'Pierwszy snapshot',
  last_seen_snapshot: 'Ostatni snapshot',
  last_confirmed_at: 'Ostatnie potwierdzenie',
  occurrence_count: 'Liczba wystąpień',
  business_key: 'Klucz biznesowy',
  source_record_id: 'Identyfikator rekordu źródłowego',
  source_dataset: 'Zestaw danych źródłowych',
  source_file: 'Plik źródłowy',
  source_url: 'Adres źródłowy',
  source_license: 'Licencja źródłowa',
  retrieved_at: 'Data pobrania',
  channel_key: 'Klucz kanału',
  freq_tx_hz: 'Częstotliwość TX',
  freq_rx_hz: 'Częstotliwość RX',
  bandwidth_hz: 'Szerokość pasma',
  emission_code: 'Kod emisji',
  modulation: 'Modulacja',
  modulation_source: 'Źródło modulacji',
  is_digital: 'Kanał cyfrowy',
  erp_dbw: 'ERP',
  erp_watts: 'ERP',
  eirp_dbm: 'EIRP',
  antenna_height_agl: 'Wysokość anteny',
  azimuth_deg: 'Azymut',
  elevation_deg: 'Kąt elewacji',
  antenna_gain_db: 'Zysk anteny',
  polarization: 'Polaryzacja',
  channel_role: 'Rola kanału',
  lat: 'Szerokość geograficzna',
  latitude: 'Szerokość geograficzna',
  lon: 'Długość geograficzna',
  longitude: 'Długość geograficzna',
} as const

const UNKNOWN_ACTION_LABEL = 'Inna zmiana'
const UNKNOWN_FIELD_LABEL = 'Inne pole'

const FIELD_ENUM_GROUPS: Readonly<Record<string, LabelGroup>> = {
  status: 'stationStatus',
  station_kind: 'stationKind',
  source_type: 'sourceType',
  data_quality: 'dataQuality',
  location_precision: 'locationPrecision',
  modulation: 'modulation',
  modulation_source: 'modulationSource',
  channel_role: 'channelRole',
  polarization: 'polarization',
  audibility: 'audibility',
}

const CHANNEL_SUMMARY_FIELDS = [
  'freq_tx_hz',
  'freq_rx_hz',
  'modulation',
  'channel_role',
  'status',
  'modulation_source',
] as const

/**
 * Pure ingest bookkeeping timestamps that change on every update and add no
 * useful information to the user-facing station timeline.
 */
export const INGEST_BOOKKEEPING_FIELDS: ReadonlySet<string> = new Set([
  'retrieved_at',
  'last_confirmed_at',
])

/** Whether a history field should be hidden as ingest bookkeeping noise. */
export function isIngestBookkeepingField(field: string): boolean {
  return INGEST_BOOKKEEPING_FIELDS.has(field.trim())
}

/** Whether an action code has a dedicated Polish label. */
export function isKnownHistoryAction(action: string): boolean {
  return Object.prototype.hasOwnProperty.call(
    HISTORY_ACTION_LABELS,
    action.trim(),
  )
}

/** Polish primary label for a history action; unknown actions use a fallback. */
export function historyActionLabel(action: string): string {
  const normalized = action.trim()

  if (Object.prototype.hasOwnProperty.call(HISTORY_ACTION_LABELS, normalized)) {
    return HISTORY_ACTION_LABELS[
      normalized as keyof typeof HISTORY_ACTION_LABELS
    ]
  }

  return UNKNOWN_ACTION_LABEL
}

/** Whether a field code has a dedicated Polish label. */
export function isKnownHistoryField(field: string): boolean {
  return Object.prototype.hasOwnProperty.call(
    HISTORY_FIELD_LABELS,
    field.trim(),
  )
}

/** Polish primary label for a station/channel field; unknown fields fall back. */
export function historyFieldLabel(field: string): string {
  const normalized = field.trim()

  if (Object.prototype.hasOwnProperty.call(HISTORY_FIELD_LABELS, normalized)) {
    return HISTORY_FIELD_LABELS[
      normalized as keyof typeof HISTORY_FIELD_LABELS
    ]
  }

  return UNKNOWN_FIELD_LABEL
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function isGeoPoint(value: Record<string, unknown>): boolean {
  return (
    typeof value.lat === 'number' &&
    typeof value.lon === 'number' &&
    Object.keys(value).every((key) => key === 'lat' || key === 'lon')
  )
}

function formatDateTimeLike(value: string): string {
  const trimmed = value.trim()
  if (trimmed === '') {
    return 'brak'
  }

  if (/^\d{4}-\d{2}-\d{2}$/.test(trimmed)) {
    return formatDate(trimmed)
  }

  if (/^\d{4}-\d{2}-\d{2}[T ]/.test(trimmed)) {
    return formatDateTime(trimmed)
  }

  return trimmed
}

function formatNumber(field: string, value: number): string {
  if (field.endsWith('_hz')) {
    return formatFrequencyHz(value)
  }

  if (field.endsWith('_dbm')) {
    return formatDbm(value)
  }

  if (field.endsWith('_dbw')) {
    return `${new Intl.NumberFormat('pl-PL', {
      maximumFractionDigits: 2,
    }).format(value)} dBW`
  }

  if (field.endsWith('_db')) {
    return formatDb(value)
  }

  if (field.endsWith('_km')) {
    return formatKm(value)
  }

  if (field.endsWith('_m')) {
    return formatMeters(value)
  }

  if (field.endsWith('_deg')) {
    return formatBearing(value)
  }

  return new Intl.NumberFormat('pl-PL', {
    maximumFractionDigits: 6,
  }).format(value)
}

function formatTextValue(field: string, value: string): string {
  const trimmed = value.trim()

  if (trimmed === '') {
    return 'brak'
  }

  if (/^\d{4}-\d{2}-\d{2}(?:[T ].*)?$/.test(trimmed)) {
    return formatDateTimeLike(trimmed)
  }

  const group = FIELD_ENUM_GROUPS[field]
  if (group) {
    return labelOf(group, trimmed)
  }

  return trimmed
}

function formatNestedObject(value: Record<string, unknown>): string {
  if (isGeoPoint(value)) {
    const lat = value.lat as number
    const lon = value.lon as number
    return `${formatNumber('lat', lat)}, ${formatNumber('lon', lon)}`
  }

  const entries = Object.entries(value).filter(
    ([, nested]) => nested !== undefined,
  )

  if (entries.length === 0) {
    return 'brak'
  }

  return entries
    .map(
      ([key, nested]) =>
        `${historyFieldLabel(key)}: ${formatHistoryValue(key, nested)}`,
    )
    .join('; ')
}

/** Format one raw history value as Polish text (never JSON or [object Object]). */
export function formatHistoryValue(field: string, value: unknown): string {
  if (value === null || value === undefined) {
    return 'brak'
  }

  if (typeof value === 'boolean') {
    return value ? 'tak' : 'nie'
  }

  if (typeof value === 'number') {
    return Number.isFinite(value) ? formatNumber(field, value) : 'brak'
  }

  if (typeof value === 'string') {
    return formatTextValue(field, value)
  }

  if (Array.isArray(value)) {
    if (value.length === 0) {
      return 'brak'
    }

    return value.map((item) => formatHistoryValue(field, item)).join(', ')
  }

  if (isRecord(value)) {
    return formatNestedObject(value)
  }

  return String(value)
}

export interface HistoryRawCodes {
  fields: string[]
  enumValues: string[]
}

function emptyRawCodes(): HistoryRawCodes {
  return { fields: [], enumValues: [] }
}

function addUniqueCode(list: string[], value: string): void {
  const code = value.trim()
  if (code && !list.includes(code)) {
    list.push(code)
  }
}

function collectValueRawCodes(
  field: string,
  value: unknown,
  codes: HistoryRawCodes,
  includeField: boolean,
): void {
  const normalizedField = field.trim()
  if (
    includeField &&
    normalizedField &&
    !isKnownHistoryField(normalizedField)
  ) {
    addUniqueCode(codes.fields, normalizedField)
  }

  if (typeof value === 'string') {
    const trimmed = value.trim()
    const group = FIELD_ENUM_GROUPS[normalizedField]
    if (
      trimmed &&
      group &&
      !isKnownLabel(group, trimmed)
    ) {
      addUniqueCode(codes.enumValues, trimmed)
    }
    return
  }

  if (Array.isArray(value)) {
    for (const item of value) {
      collectValueRawCodes(field, item, codes, false)
    }
    return
  }

  if (isRecord(value)) {
    if (isGeoPoint(value)) {
      return
    }

    for (const [key, nested] of Object.entries(value)) {
      if (nested === undefined) {
        continue
      }
      collectValueRawCodes(key, nested, codes, true)
    }
  }
}

function collectChangeRawCodes(
  field: string,
  before: unknown,
  after: unknown,
  codes: HistoryRawCodes,
): void {
  const normalizedField = field.trim()
  if (normalizedField && !isKnownHistoryField(normalizedField)) {
    addUniqueCode(codes.fields, normalizedField)
  }

  const pair = unwrapChangePair(before, after)
  collectValueRawCodes(field, pair.before, codes, false)
  collectValueRawCodes(field, pair.after, codes, false)
}

/**
 * Secondary raw field/enum codes for one rendered history change. Primary
 * sentences use Polish labels only; callers render these codes separately.
 */
export function historyChangeRawCodes(
  field: string,
  before: unknown,
  after: unknown,
): HistoryRawCodes {
  if (field.trim() === 'channels') {
    return channelDiffRawCodes(after ?? before)
  }

  const codes = emptyRawCodes()
  collectChangeRawCodes(field, before, after, codes)
  return codes
}

function isEmptyChangeValue(value: unknown): boolean {
  return (
    value === null ||
    value === undefined ||
    (typeof value === 'string' && value.trim() === '')
  )
}

function unwrapChangePair(
  before: unknown,
  after: unknown,
): { before: unknown; after: unknown } {
  if (
    before === undefined &&
    isRecord(after) &&
    Object.prototype.hasOwnProperty.call(after, 'before') &&
    Object.prototype.hasOwnProperty.call(after, 'after') &&
    Object.keys(after).every((key) => key === 'before' || key === 'after')
  ) {
    return { before: after.before, after: after.after }
  }

  return { before, after }
}

/**
 * Format one station-field change as a Polish human-readable line.
 * Handles missing values, booleans, numbers, arrays, nested objects and enum
 * fields without leaking JSON or raw database field names.
 */
export function formatHistoryChange(
  field: string,
  before: unknown,
  after: unknown,
): string {
  const label = historyFieldLabel(field)

  if (field.trim() === 'channels') {
    const channelText = formatChannelDiff(after ?? before)
    return channelText === 'Brak zmian kanałów.'
      ? 'Kanały: brak zmian'
      : `Kanały: ${channelText}`
  }

  const pair = unwrapChangePair(before, after)
  const beforeMissing = isEmptyChangeValue(pair.before)
  const afterMissing = isEmptyChangeValue(pair.after)

  if (beforeMissing && afterMissing) {
    return `${label}: brak`
  }

  if (beforeMissing) {
    return `${label}: ${formatHistoryValue(field, pair.after)}`
  }

  if (afterMissing) {
    return `${label}: usunięto (${formatHistoryValue(field, pair.before)})`
  }

  return `${label}: ${formatHistoryValue(
    field,
    pair.before,
  )} → ${formatHistoryValue(field, pair.after)}`
}

function formatChannelEntry(entry: unknown): string {
  if (entry === null || entry === undefined) {
    return 'brak'
  }

  if (typeof entry === 'string') {
    return entry.trim() || 'brak'
  }

  if (typeof entry === 'number') {
    return String(entry)
  }

  if (typeof entry === 'boolean') {
    return entry ? 'tak' : 'nie'
  }

  if (Array.isArray(entry)) {
    if (entry.length === 0) {
      return 'brak'
    }

    return entry.map((item) => formatChannelEntry(item)).join(', ')
  }

  if (!isRecord(entry)) {
    return String(entry)
  }

  if (
    Object.prototype.hasOwnProperty.call(entry, 'field') &&
    typeof entry.field === 'string' &&
    (Object.prototype.hasOwnProperty.call(entry, 'before') ||
      Object.prototype.hasOwnProperty.call(entry, 'after'))
  ) {
    return formatHistoryChange(entry.field, entry.before, entry.after)
  }

  if (isRecord(entry.before) && isRecord(entry.after)) {
    const before = entry.before
    const after = entry.after
    const keys = Array.from(
      new Set([...Object.keys(before), ...Object.keys(after)]),
    ).filter((key) => before[key] !== after[key])
    const keyPrefix =
      typeof entry.channel_key === 'string' && entry.channel_key.trim()
        ? `${entry.channel_key.trim()}: `
        : ''
    const parts: string[] = []

    if (keys.length > 0) {
      parts.push(
        keys
          .map((key) => formatHistoryChange(key, before[key], after[key]))
          .join('; '),
      )
    }

    const extraParts = Object.entries(entry)
      .filter(
        ([field, value]) =>
          field !== 'channel_key' &&
          field !== 'before' &&
          field !== 'after' &&
          value !== undefined,
      )
      .map(([field, value]) =>
        formatHistoryChange(field, undefined, value),
      )

    parts.push(...extraParts)

    if (parts.length > 0) {
      return `${keyPrefix}${parts.join('; ')}`
    }
  }

  if (
    typeof entry.channel_key === 'string' ||
    CHANNEL_SUMMARY_FIELDS.some((field) =>
      Object.prototype.hasOwnProperty.call(entry, field),
    )
  ) {
    const parts: string[] = []
    const key =
      typeof entry.channel_key === 'string' ? entry.channel_key.trim() : ''

    for (const field of CHANNEL_SUMMARY_FIELDS) {
      if (!Object.prototype.hasOwnProperty.call(entry, field)) {
        continue
      }

      const value = entry[field]
      if (value === null || value === undefined || value === '') {
        continue
      }

      parts.push(formatHistoryValue(field, value))
    }

    const summary =
      key && parts.length > 0
        ? `${key} (${parts.join(', ')})`
        : key || parts.join(', ')
    const summaryFields: readonly string[] = CHANNEL_SUMMARY_FIELDS
    const extraParts = Object.entries(entry)
      .filter(
        ([field, value]) =>
          field !== 'channel_key' &&
          field !== 'before' &&
          field !== 'after' &&
          !summaryFields.includes(field) &&
          value !== undefined,
      )
      .map(([field, value]) =>
        formatHistoryChange(field, undefined, value),
      )
    const output = [summary, ...extraParts].filter(Boolean)

    if (output.length > 0) {
      return output.join('; ')
    }
  }

  const entries = Object.entries(entry).filter(
    ([, value]) => value !== undefined,
  )

  if (entries.length === 0) {
    return 'brak'
  }

  return entries
    .map(([key, value]) => formatHistoryChange(key, undefined, value))
    .join('; ')
}

interface ChannelDiffContainer {
  added: unknown[]
  removed: unknown[]
  changed: unknown[]
}

function toChannelList(value: unknown): unknown[] {
  if (value === null || value === undefined) {
    return []
  }

  return Array.isArray(value) ? value : [value]
}

function channelDiffContainer(
  entry: Record<string, unknown>,
): ChannelDiffContainer | null {
  const hasContainerKey =
    Object.prototype.hasOwnProperty.call(entry, 'added') ||
    Object.prototype.hasOwnProperty.call(entry, 'removed') ||
    Object.prototype.hasOwnProperty.call(entry, 'changed')

  if (!hasContainerKey) {
    return null
  }

  return {
    added: toChannelList(entry.added),
    removed: toChannelList(entry.removed),
    changed: toChannelList(entry.changed),
  }
}

function collectChannelEntryRawCodes(
  entry: unknown,
  codes: HistoryRawCodes,
): void {
  if (
    entry === null ||
    entry === undefined ||
    typeof entry === 'string' ||
    typeof entry === 'number' ||
    typeof entry === 'boolean'
  ) {
    return
  }

  if (Array.isArray(entry)) {
    for (const item of entry) {
      collectChannelEntryRawCodes(item, codes)
    }
    return
  }

  if (!isRecord(entry)) {
    return
  }

  if (
    Object.prototype.hasOwnProperty.call(entry, 'field') &&
    typeof entry.field === 'string' &&
    (Object.prototype.hasOwnProperty.call(entry, 'before') ||
      Object.prototype.hasOwnProperty.call(entry, 'after'))
  ) {
    collectChangeRawCodes(entry.field, entry.before, entry.after, codes)
    return
  }

  if (isRecord(entry.before) && isRecord(entry.after)) {
    const before = entry.before
    const after = entry.after
    const keys = Array.from(
      new Set([...Object.keys(before), ...Object.keys(after)]),
    ).filter((key) => before[key] !== after[key])

    for (const key of keys) {
      collectChangeRawCodes(key, before[key], after[key], codes)
    }

    for (const [field, value] of Object.entries(entry)) {
      if (
        field === 'channel_key' ||
        field === 'before' ||
        field === 'after' ||
        value === undefined
      ) {
        continue
      }
      collectValueRawCodes(field, value, codes, true)
    }
    return
  }

  for (const [field, value] of Object.entries(entry)) {
    if (field === 'channel_key' || value === undefined) {
      continue
    }
    collectValueRawCodes(field, value, codes, true)
  }
}

function collectChannelDiffRawCodes(
  entry: unknown,
  codes: HistoryRawCodes,
): void {
  if (entry === null || entry === undefined) {
    return
  }

  if (Array.isArray(entry)) {
    for (const item of entry) {
      collectChannelEntryRawCodes(item, codes)
    }
    return
  }

  if (!isRecord(entry)) {
    return
  }

  const container = channelDiffContainer(entry)
  if (container) {
    for (const item of [
      ...container.added,
      ...container.removed,
      ...container.changed,
    ]) {
      collectChannelEntryRawCodes(item, codes)
    }
    return
  }

  collectChannelEntryRawCodes(entry, codes)
}

/** Secondary raw field/enum codes for one channel diff entry. */
export function channelDiffRawCodes(entry: unknown): HistoryRawCodes {
  const codes = emptyRawCodes()
  collectChannelDiffRawCodes(entry, codes)
  return codes
}

/**
 * Format a channel diff entry (an added/removed/changed channel key or object,
 * an array of them, or the full `{ added, removed, changed }` container) as
 * Polish human-readable text. Never emits JSON or `[object Object]`.
 */
export function formatChannelDiff(entry: unknown): string {
  if (entry === null || entry === undefined) {
    return 'Brak zmian kanałów.'
  }

  if (Array.isArray(entry)) {
    const parts = entry
      .map((item) => formatChannelEntry(item))
      .filter((text) => text && text !== 'brak')

    return parts.length > 0 ? parts.join(', ') : 'Brak zmian kanałów.'
  }

  if (isRecord(entry)) {
    const container = channelDiffContainer(entry)

    if (container) {
      const lines: string[] = []

      if (container.added.length > 0) {
        lines.push(
          `Dodane kanały: ${container.added
            .map((item) => formatChannelEntry(item))
            .join(', ')}`,
        )
      }

      if (container.removed.length > 0) {
        lines.push(
          `Usunięte kanały: ${container.removed
            .map((item) => formatChannelEntry(item))
            .join(', ')}`,
        )
      }

      if (container.changed.length > 0) {
        lines.push(
          `Zmienione kanały: ${container.changed
            .map((item) => formatChannelEntry(item))
            .join(', ')}`,
        )
      }

      return lines.length > 0 ? lines.join('\n') : 'Brak zmian kanałów.'
    }

    return formatChannelEntry(entry)
  }

  return formatChannelEntry(entry)
}
