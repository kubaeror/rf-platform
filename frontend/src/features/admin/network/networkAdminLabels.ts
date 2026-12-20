import { facilityStatusLabel } from '@/features/network/network'
import { EMPTY_VALUE, formatCount } from '@/lib/format'

const CONFLICT_REASON_LABELS: Record<string, string> = {
  SAME_COUNTRY_NORMALIZED_NAME:
    'Ta sama nazwa po normalizacji w kraju',
  WITHIN_10KM: 'Odległość do 10 km',
  SAME_COUNTRY_NORMALIZED_NAME_AND_CITY:
    'Ta sama nazwa i miasto po normalizacji w kraju',
  WITHIN_200M: 'Odległość do 200 m',
  SAME_NORMALIZED_NAME_AND_TYPE:
    'Ta sama nazwa i typ po normalizacji',
}

const CURATION_ENTITY_TYPE_LABELS: Record<string, string> = {
  CITY: 'Miasto',
  FACILITY: 'Obiekt',
  IXP: 'IXP',
  OPERATOR: 'Operator',
  ROUTE: 'Trasa',
  LANDING: 'Punkt lądowania',
  ASN: 'ASN',
  CONFLICT: 'Konflikt',
}

const IMPORT_KIND_LABELS: Record<string, string> = {
  INGEST: 'Import danych',
  CITIES: 'Miasta',
  BOUNDARIES: 'Granice',
  FACILITIES: 'Obiekty',
  ROUTES: 'Trasy',
  LANDINGS: 'Punkty lądowania',
  PERFORMANCE: 'Wydajność',
  ROUTING: 'Routing',
  METRICS: 'Metryki',
  COVERAGE: 'Pokrycie',
  ENERGY: 'Energia',
  HISTORY: 'Historia',
  CURATION: 'Korekta danych',
}

const RECORD_COUNT_KEY_LABELS: Record<string, string> = {
  accepted: 'Zaakceptowane',
  rejected: 'Odrzucone',
  skipped: 'Pominięte',
  deactivated: 'Dezaktywowane',
  cities: 'Miasta',
  routes: 'Trasy',
  segments: 'Odcinki',
  route_landings: 'Powiązania tras z lądowaniami',
  routes_with_capacity: 'Trasy z pojemnością',
  landing_points: 'Punkty lądowania',
  landings: 'Punkty lądowania',
  facilities: 'Obiekty',
  ixps: 'IXP',
  asns: 'ASN',
  observations: 'Obserwacje',
  edges: 'Powiązania',
  units: 'Jednostki',
  stats: 'Statystyki',
  outage_events: 'Zdarzenia awarii',
  metric_points: 'Punkty metryk',
  cities_resolved: 'Rozwiązane miasta',
  cities_created: 'Utworzone miasta',
  city_conflicts: 'Konflikty miast',
  city_match_primary: 'Dopasowania miast (podstawowe)',
  city_match_admin_code:
    'Dopasowania miast (kod administracyjny)',
  city_match_name_distance:
    'Dopasowania miast (nazwa i odległość)',
  city_match_manual: 'Dopasowania miast (ręczne)',
  fac: 'Obiekty',
  ix: 'IXP',
  org: 'Organizacje',
  net: 'Sieci',
  carrier: 'Operatorzy',
  netfac: 'Powiązania sieci i obiektów',
  netixlan: 'Powiązania sieci i IXP',
  carrierfac: 'Powiązania operatorów i obiektów',
  ixfac: 'Powiązania IXP i obiektów',
  ixp_facilities: 'Powiązania IXP i obiektów',
  ixp_member_aggregates: 'Agregaty członków IXP',
  samples: 'Próbki',
  points: 'Punkty',
  rows: 'Wiersze',
  links: 'Łącza',
}

const ROUTE_TYPE_ADMIN_LABELS: Record<string, string> = {
  SUBMARINE_CABLE: 'Kabel podmorski',
  TERRESTRIAL_FIBER: 'Światłowód lądowy',
}

const ROUTE_STATUS_ADMIN_LABELS: Record<string, string> = {
  ACTIVE: 'Aktywny',
  PLANNED: 'Planowany',
  UNDER_CONSTRUCTION: 'W budowie',
  DECOMMISSIONED: 'Wyłączony',
  UNKNOWN: 'Nieznany',
}

function lookup(
  labels: Readonly<Record<string, string>>,
  value: string,
  fallback: string,
): string {
  const key = value.trim().toUpperCase()
  if (key === '') {
    return EMPTY_VALUE
  }
  return Object.prototype.hasOwnProperty.call(labels, key)
    ? (labels[key] as string)
    : fallback
}

/** Polish label for a deterministic conflict candidate reason. */
export function conflictReasonLabel(reason: string): string {
  return lookup(CONFLICT_REASON_LABELS, reason, 'Nieznany powód')
}

/** Polish label for a curation rule entity type. */
export function curationEntityTypeLabel(entityType: string): string {
  return lookup(
    CURATION_ENTITY_TYPE_LABELS,
    entityType,
    'Nieznana encja',
  )
}

/** Polish label for a network import run kind. */
export function importKindLabel(importKind: string): string {
  return lookup(IMPORT_KIND_LABELS, importKind, 'Nieznany import')
}

/** Polish label for a known record-counts key, never the raw key. */
export function recordCountKeyLabel(key: string): string {
  const normalized = key.trim().toLowerCase()
  if (normalized === '') {
    return 'Nieznany wskaźnik'
  }
  return Object.prototype.hasOwnProperty.call(
    RECORD_COUNT_KEY_LABELS,
    normalized,
  )
    ? (RECORD_COUNT_KEY_LABELS[normalized] as string)
    : 'Nieznany wskaźnik'
}

function formatRecordCountValue(value: unknown): string {
  if (typeof value === 'number' && Number.isFinite(value)) {
    return formatCount(value)
  }
  if (typeof value === 'boolean') {
    return value ? 'Tak' : 'Nie'
  }
  return EMPTY_VALUE
}

/** Safe text summary of `record_counts` without raw keys or JSON. */
export function summarizeRecordCounts(
  counts: Record<string, unknown>,
): string {
  const entries = Object.entries(counts)
  if (entries.length === 0) {
    return EMPTY_VALUE
  }
  return entries
    .map(
      ([key, value]) =>
        `${recordCountKeyLabel(key)}: ${formatRecordCountValue(value)}`,
    )
    .join(' · ')
}

/** Polish route type label with a safe fallback for conflict entities. */
export function adminRouteTypeLabel(routeType: string): string {
  return lookup(
    ROUTE_TYPE_ADMIN_LABELS,
    routeType,
    'Nieznany typ',
  )
}

/**
 * Polish status label for a conflict entity. Routes use the route status
 * allowlist (including `UNDER_CONSTRUCTION`); other types use the shared
 * facility/network status labels with a safe unknown fallback.
 */
export function conflictEntityStatusLabel(
  entityType: string,
  status: string,
): string {
  if (entityType.trim().toUpperCase() === 'ROUTE') {
    return lookup(
      ROUTE_STATUS_ADMIN_LABELS,
      status,
      'Nieznana wartość',
    )
  }
  return facilityStatusLabel(status)
}

/**
 * Short, non-identifying display for the curation rule actor. The full user
 * UUID is never rendered in visible text.
 */
export function formatCurationActor(
  actorUserId: string | null | undefined,
): string {
  const trimmed = actorUserId?.trim() ?? ''
  if (trimmed === '') {
    return EMPTY_VALUE
  }
  const short = trimmed.slice(0, 8)
  return `Administrator (${short}${trimmed.length > 8 ? '…' : ''})`
}
