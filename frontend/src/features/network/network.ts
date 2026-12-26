import type { StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE, formatDate, formatDateTime } from '@/lib/format'
import { LABEL_GROUPS, labelOf } from '@/lib/labels'
import type {
  NetworkPathSegment,
  NetworkRouteSummary,
  NetworkSource,
} from '@/types/api'

/** Exact Wave 6 attribution string shown wherever network data is rendered. */
export const NETWORK_ATTRIBUTION =
  'Dane: GeoNames (CC BY 4.0), GHSL UCDB (CC BY 4.0), Eurostat GISCO / © EuroGeographics dla granic administracyjnych (użycie niekomercyjne), OpenStreetMap (ODbL), PeeringDB (AUP, użycie badawcze/niekomercyjne), Wikidata (CC0)'

/** Non-commercial / research scope statement for the network layer. */
export const NETWORK_NONCOMMERCIAL_NOTE =
  'Warstwa sieciowa działa w zakresie niekomercyjnym/badawczym; dane komercyjne i bulk pass-on są wyłączone.'

/** Shown when a source awaits licence verification and exposes no data. */
export const NETWORK_PENDING_NOTE =
  'Źródło oczekuje na weryfikację licencji — dane nie są wyświetlane.'

/** Clarifies that IXP port capacity is self-reported, not measured traffic. */
export const DECLARED_IXP_CAPACITY_NOTE =
  'Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.'

/** Empty-state note when every network data source is disabled or pending. */
export const NETWORK_GATED_NOTE =
  'Dane sieciowe są wyłączone — źródła sieciowe nie są aktywne lub oczekują na weryfikację licencji.'

/** PeeringDB attribution copy required by its AUP labelling. */
export const PEERINGDB_ATTRIBUTION_NOTE =
  'PeeringDB — AUP, użycie badawcze/niekomercyjne'

/** EuroGeographics boundary attribution required by GISCO terms. */
export const EUROSTAT_GISCO_BOUNDARY_ATTRIBUTION =
  '© EuroGeographics for the administrative boundaries'

/** Polish descriptions of the PeeringDB `info_traffic` traffic classes. */
export const TRAFFIC_CLASS_LABELS = {
  '0-20Mbps': '0–20 Mb/s',
  '20-100Mbps': '20–100 Mb/s',
  '100-1000Mbps': '100–1000 Mb/s',
  '1-5Gbps': '1–5 Gb/s',
  '5-10Gbps': '5–10 Gb/s',
  '10-20Gbps': '10–20 Gb/s',
  '20-50Gbps': '20–50 Gb/s',
  '50-100Gbps': '50–100 Gb/s',
  '100-200Gbps': '100–200 Gb/s',
  '200-300Gbps': '200–300 Gb/s',
  '300-500Gbps': '300–500 Gb/s',
  '500-1000Gbps': '500–1000 Gb/s',
  '1-5Tbps': '1–5 Tb/s',
  '5-10Tbps': '5–10 Tb/s',
  '10-20Tbps': '10–20 Tb/s',
  '20-50Tbps': '20–50 Tb/s',
  '50-100Tbps': '50–100 Tb/s',
  '100+Tbps': '100+ Tb/s',
} as const

export const NETWORK_SCOPE_LABELS = {
  Global: 'Globalny',
  Regional: 'Regionalny',
  Europe: 'Europa',
  Africa: 'Afryka',
  'Asia Pacific': 'Azja i Pacyfik',
  Australia: 'Australia',
  'Middle East': 'Bliski Wschód',
  'North America': 'Ameryka Północna',
  'South America': 'Ameryka Południowa',
  'Not Disclosed': 'Nie podano',
} as const

/** Single source of truth: alias of the shared operator-type label map. */
export const NETWORK_TYPE_LABELS = LABEL_GROUPS.networkOperatorType

function lookupLabel(
  map: Readonly<Record<string, string>>,
  value: unknown,
): string {
  if (typeof value !== 'string') {
    return value === null || value === undefined ? EMPTY_VALUE : labelOf('networkFacilityType', 'UNKNOWN')
  }

  const trimmed = value.trim()
  if (trimmed === '') {
    return EMPTY_VALUE
  }

  return Object.prototype.hasOwnProperty.call(map, trimmed)
    ? (map[trimmed] as string)
    : labelOf('networkFacilityType', 'UNKNOWN')
}

/** Polish label for a facility type (`DATACENTER`, `COLOCATION`, ...). */
export function facilityTypeLabel(value: unknown): string {
  return labelOf('networkFacilityType', typeof value === 'string' ? value : null)
}

/** Polish label for a facility or IXP status. */
export function facilityStatusLabel(value: unknown): string {
  return labelOf('networkStatus', typeof value === 'string' ? value : null)
}

/** Polish label for a city boundary type. */
export function boundaryTypeLabel(value: unknown): string {
  return labelOf('networkBoundaryType', typeof value === 'string' ? value : null)
}

/** Polish label for a network operator type. */
export function operatorTypeLabel(value: unknown): string {
  return labelOf('networkOperatorType', typeof value === 'string' ? value : null)
}

/** Polish label for a PeeringDB traffic class range. */
export function trafficClassLabel(value: unknown): string {
  return lookupLabel(TRAFFIC_CLASS_LABELS, value)
}

/** Polish label for a PeeringDB scope value. */
export function networkScopeLabel(value: unknown): string {
  return lookupLabel(NETWORK_SCOPE_LABELS, value)
}

/** Polish label for a network location precision value. */
export function networkLocationPrecisionLabel(value: unknown): string {
  return labelOf('networkLocationPrecision', typeof value === 'string' ? value : null)
}

export type NetworkSourceStatusInput =
  | Pick<NetworkSource, 'enabled' | 'license_status'>
  | string
  | null
  | undefined

/**
 * Polish source status. Pending and rejected licences always read as awaiting
 * consent, even when the source is also disabled; only an approved, enabled
 * source is ever shown as active.
 */
export function networkSourceStatusLabel(
  source: NetworkSourceStatusInput,
): string {
  if (typeof source === 'string') {
    const normalized = source.trim().toLowerCase()
    if (normalized === 'pending' || normalized === 'rejected') {
      return 'Oczekuje na zgodę'
    }
    if (normalized === 'active' || normalized === 'approved') {
      return 'Aktywne'
    }
    return 'Wyłączone'
  }

  if (!source) {
    return 'Wyłączone'
  }

  const licenseStatus = (source.license_status ?? '').trim().toLowerCase()
  if (licenseStatus === 'pending' || licenseStatus === 'rejected') {
    return 'Oczekuje na zgodę'
  }
  if (source.enabled && licenseStatus === 'approved') {
    return 'Aktywne'
  }

  return 'Wyłączone'
}

/** Semantic badge tone for a network source lifecycle state. */
export function networkSourceStatusTone(
  source: NetworkSourceStatusInput,
): StatusTone {
  if (typeof source === 'string') {
    const normalized = source.trim().toLowerCase()
    if (normalized === 'pending' || normalized === 'rejected') {
      return 'warning'
    }
    if (normalized === 'active' || normalized === 'approved') {
      return 'success'
    }
    return 'neutral'
  }

  if (!source) {
    return 'neutral'
  }

  const licenseStatus = (source.license_status ?? '').trim().toLowerCase()
  if (licenseStatus === 'pending' || licenseStatus === 'rejected') {
    return 'warning'
  }
  if (source.enabled && licenseStatus === 'approved') {
    return 'success'
  }

  return 'neutral'
}

/** Whether a source is waiting for licence verification or rejected. */
export function isNetworkSourcePending(
  source: Pick<NetworkSource, 'license_status'>,
): boolean {
  const status = source.license_status.trim().toLowerCase()
  return status === 'pending' || status === 'rejected'
}

/** Semantic badge tone for a facility/IXP status value. */
export function networkStatusTone(value: unknown): StatusTone {
  switch (typeof value === 'string' ? value.trim().toUpperCase() : value) {
    case 'ACTIVE':
      return 'success'
    case 'PLANNED':
    case 'UNDER_CONSTRUCTION':
      return 'warning'
    case 'DECOMMISSIONED':
      return 'danger'
    default:
      return 'neutral'
  }
}

const GBPS_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

/**
 * Format a speed supplied in Mbps as Gb/s with Polish decimal formatting
 * (`140000` → `140 Gb/s`, `1200` → `1,2 Gb/s`).
 */
export function formatDeclaredGbps(mbps: number): string {
  if (!Number.isFinite(mbps) || mbps < 0) {
    return EMPTY_VALUE
  }

  return `${GBPS_FORMAT.format(mbps / 1000)} Gb/s`
}

/** Link to the map focused on a city with the network layers enabled. */
export function cityMapHref(city: { lat: number | null; lon: number | null }): string {
  return `/map?lat=${city.lat}&lon=${city.lon}&z=10&layers=network-cities,network-facilities`
}

// ---------------------------------------------------------------------------
// Wave 7: routes, landing points, connectivity and bandwidth
// ---------------------------------------------------------------------------

export const ROUTE_TYPE_LABELS = {
  TERRESTRIAL_FIBER: 'Światłowód lądowy',
  SUBMARINE_CABLE: 'Kabel podmorski',
} as const

export const ROUTE_STATUS_LABELS = {
  ACTIVE: 'Aktywny',
  PLANNED: 'Planowany',
  UNDER_CONSTRUCTION: 'W budowie',
  DECOMMISSIONED: 'Wyłączony',
  UNKNOWN: 'Nieznany',
} as const

export const GEOMETRY_KIND_LABELS = {
  SOURCE_GEOMETRY: 'Geometria źródłowa',
  SIMPLIFIED_GEOMETRY: 'Geometria uproszczona',
  STRAIGHT_APPROX: 'Przybliżenie proste (miasto–miasto)',
  CURVED_APPROX: 'Przybliżenie łukowe (miasto–miasto)',
} as const

export const ROUTE_CONFIDENCE_LABELS = {
  HIGH: 'Wysoka',
  MEDIUM: 'Średnia',
  LOW: 'Niska',
  UNKNOWN: 'Nieznana',
} as const

export const LANDING_PRECISION_LABELS = {
  EXACT_PUBLIC: 'Dokładna publiczna',
  APPROXIMATE: 'Przybliżona',
  CITY: 'Miasto',
  UNKNOWN: 'Nieznana',
} as const

export const NETWORK_KIND_LABELS = {
  FIXED: 'Stacjonarna',
  MOBILE: 'Mobilna',
  ALL: 'Zagregowany',
} as const

export const BANDWIDTH_SOURCE_LABELS = {
  PEERINGDB: 'PeeringDB',
  PCH_IXP_DIRECTORY: 'PCH IXP Directory',
  WORLD_BANK_BANDWIDTH: 'World Bank (archiwum ITU)',
  ITU_DATAHUB_BANDWIDTH: 'ITU DataHub',
  MLAB_NDT: 'M-Lab NDT',
  OOKLA_OPEN: 'Speedtest by Ookla',
} as const

export const BANDWIDTH_INDICATOR_LABELS = {
  'IT.NET.BNDW': 'Międzynarodowa przepustowość internetowa',
  'IT.NET.BNDW.PC': 'Przepustowość na użytkownika',
} as const

export const APPROXIMATE_ROUTE_WARNING =
  'Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla.'

export const LANDING_PRECISION_NOTE =
  'Lokalizacja punktu lądowania pochodzi ze źródła lub jest nieznana; nie jest zaokrąglana ani fabrykowana.'

export const NETWORK_ROUTES_ATTRIBUTION =
  'Dane: OpenStreetMap (ODbL), EMODnet Human Activities (CC BY 4.0; originator per warstwa), Wikidata (CC0); OPEN_FIBRE_DATA tylko po weryfikacji licencji zbioru'

export const NETWORK_ROUTING_NONCOMMERCIAL_NOTE =
  'Warstwa łączności działa w zakresie niekomercyjnym/badawczym; źródła restrykcyjne nie są używane w rdzeniu, a przywrócone źródła badawcze pozostają pending/disabled lub approved+disabled bez danych w repo.'

export const BANDWIDTH_ATTRIBUTION =
  'Deklarowana pojemność IXP: PeeringDB (AUP, self-reported) · Międzynarodowa przepustowość: ITU DataHub (CC BY-NC-SA 3.0 IGO) i archiwum World Bank Open Data (CC BY 4.0) · Zmierzona przepustowość: The M-Lab NDT Dataset (CC0 1.0), Speedtest by Ookla (CC BY-NC-SA 4.0)'

export const DECLARED_IXP_METRIC_NOTE =
  'Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.'

/** Clarifies that the analytics port KPI is a self-reported declared count. */
export const NETWORK_ANALYTICS_PORT_COUNT_NOTE =
  'Deklarowane porty IXP (PeeringDB / PCH IXP Directory, samodzielnie zgłaszana liczba portów) — nie jest zmierzonym ruchem ani liczbą aktywnych połączeń.'

/**
 * Scope note for `/network` filters: the API exposes traffic-class and
 * operator filters on city/facility/IXP queries, but there is no separate
 * operators table/section in this UI.
 */
export const NETWORK_FILTER_SCOPE_NOTE =
  'Filtry klasy ruchu i operatora dotyczą list miast, obiektów i IXP — ten widok nie zawiera osobnej sekcji/lista operatorów.'

export const COUNTRY_BANDWIDTH_METRIC_NOTE =
  'Międzynarodowa przepustowość internetowa kraju (ITU DataHub / archiwum World Bank) — roczna, krajowa, deklarowana/używana pojemność łączy międzynarodowych; nie jest pomiarem last-mile ani pojedynczej trasy.'

export const MEASURED_PERF_METRIC_NOTE =
  'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla) — pomiar last-mile/ISP w okresie, nie pojemność tras backbone; metodologie i okresy różnią się między źródłami.'

export const ROUTE_CAPACITY_NOTE =
  'Deklarowana przepustowość (dane źródłowe) — tylko gdy zatwierdzony zbiór ją podaje; brak danych nie jest uzupełniany szacunkiem.'

/** Polish label for a route type. */
export function routeTypeLabel(value: unknown): string {
  return lookupLabel(ROUTE_TYPE_LABELS, value)
}

/** Polish label for a route status (masculine, unlike facility status). */
export function routeStatusLabel(value: unknown): string {
  return lookupLabel(ROUTE_STATUS_LABELS, value)
}

/** Polish label for a route segment geometry kind. */
export function geometryKindLabel(value: unknown): string {
  return lookupLabel(GEOMETRY_KIND_LABELS, value)
}

/** Polish label for a route/segment confidence value. */
export function routeConfidenceLabel(value: unknown): string {
  return lookupLabel(ROUTE_CONFIDENCE_LABELS, value)
}

/** Polish label for a landing point location precision. */
export function landingPrecisionLabel(value: unknown): string {
  return lookupLabel(LANDING_PRECISION_LABELS, value)
}

/** Polish label for a measured network kind. */
export function networkKindLabel(value: unknown): string {
  return lookupLabel(NETWORK_KIND_LABELS, value)
}

/** Friendly source name for a bandwidth source key. */
export function bandwidthSourceLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return EMPTY_VALUE
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return EMPTY_VALUE
  }
  return Object.prototype.hasOwnProperty.call(BANDWIDTH_SOURCE_LABELS, trimmed)
    ? (BANDWIDTH_SOURCE_LABELS[trimmed as keyof typeof BANDWIDTH_SOURCE_LABELS] as string)
    : labelOf('sourceCategory', 'UNKNOWN')
}

/** Friendly Polish label for a World Bank bandwidth indicator. */
export function bandwidthIndicatorLabel(value: unknown): string {
  return lookupLabel(BANDWIDTH_INDICATOR_LABELS, value)
}

const KNOWN_LENGTH_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 1,
})

const SPEED_MBPS_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

/** Format a known route length in km, showing `Brak danych` when missing. */
export function formatKnownLengthKm(value: number | null): string {
  if (value === null || !Number.isFinite(value) || value < 0) {
    return 'Brak danych'
  }

  return `${KNOWN_LENGTH_FORMAT.format(value)} km`
}

/**
 * Format declared route capacity from source data. Missing values are never
 * estimated or filled with zero.
 */
export function formatCapacityGbps(value: number | null): string {
  if (value === null || !Number.isFinite(value) || value < 0) {
    return 'Brak danych'
  }

  return `${GBPS_FORMAT.format(value)} Gb/s`
}

/** Format a speed in Mbps, switching to Gb/s at 1000 Mbps. */
export function formatSpeedMbps(value: number): string {
  if (!Number.isFinite(value) || value < 0) {
    return 'Brak danych'
  }

  if (value >= 1000) {
    return `${SPEED_MBPS_FORMAT.format(value / 1000)} Gb/s`
  }

  return `${SPEED_MBPS_FORMAT.format(value)} Mb/s`
}

/** Link to the map with the matching route and landing layers enabled. */
export function routeMapHref(
  route: Pick<NetworkRouteSummary, 'route_type'>,
): string {
  return route.route_type === 'SUBMARINE_CABLE'
    ? '/map?layers=submarine-cables,submarine-landings'
    : '/map?layers=fiber-routes,submarine-landings'
}

// ---------------------------------------------------------------------------
// Wave 7: logical ASN routing (BGP topology)
// ---------------------------------------------------------------------------

export const ROUTING_ATTRIBUTION =
  'RouteViews (CC BY 4.0, University of Oregon); PeeringDB (AUP, research/non-commercial)'

export const ROUTING_LOGICAL_NOTICE =
  'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.'

export const ROUTING_PENDING_NOTE =
  'RIPE RIS / RIPEstat oczekują na weryfikację warunków — dane nie są wyświetlane.'

export const RELATIONSHIP_LABELS = {
  UPSTREAM: 'Upstream',
  DOWNSTREAM: 'Downstream',
  PEER: 'Peer',
  UNKNOWN: 'Nieznany',
} as const

export const RPKI_STATUS_LABELS = {
  UNKNOWN: 'Nieznany',
  VALID: 'Ważny',
  INVALID: 'Nieważny',
} as const

export const RPKI_STATUS_NOTE =
  'Brak aktywnego źródła RPKI — statusy RPKI pozostają domyślnie nieznane („Nieznany”) i nie stanowią walidacji.'

export const ROUTING_SOURCE_LABELS = {
  ROUTEVIEWS: 'RouteViews',
  RIPE_RIS: 'RIPE RIS',
  RIPESTAT: 'RIPEstat',
  RPKI_RIPE: 'RPKI RIPE',
  CAIDA_AS_RANK: 'CAIDA ASRank',
  CAIDA_ITDK: 'CAIDA ITDK',
  BGP_TOOLS: 'bgp.tools',
  TOPOLOGY_ZOO: 'Topology Zoo',
  PEERINGDB: 'PeeringDB',
} as const

/** Polish label for a logical BGP peering relationship. */
export function relationshipLabel(value: unknown): string {
  return lookupLabel(RELATIONSHIP_LABELS, value)
}

/** Polish label for a stored RPKI validation status. */
export function rpkiStatusLabel(value: unknown): string {
  return lookupLabel(RPKI_STATUS_LABELS, value)
}

/** Friendly label for a routing source key. */
export function routingSourceLabel(value: unknown): string {
  return lookupLabel(ROUTING_SOURCE_LABELS, value)
}

/** Format an Autonomous System Number as `AS64500`. */
export function formatAsn(asn: number | null | undefined): string {
  if (
    typeof asn !== 'number' ||
    !Number.isSafeInteger(asn) ||
    asn < 1 ||
    asn > 4_294_967_295
  ) {
    return 'Brak danych'
  }

  return `AS${asn}`
}

/** Format a routing observation date; missing values fall back to `Brak danych`. */
export function formatObservedDate(
  value: string | null | undefined,
): string {
  return value ? formatDate(value) : 'Brak danych'
}

/** Polish address-family label for a logical prefix (`4` IPv4, `6` IPv6). */
export function prefixFamilyLabel(
  af: number | null | undefined,
): string {
  if (af === 4) return 'IPv4'
  if (af === 6) return 'IPv6'
  return 'Brak danych'
}

// ---------------------------------------------------------------------------
// Wave 7: outages, network metrics/quality and IXP traffic
// ---------------------------------------------------------------------------

export const OUTAGES_ATTRIBUTION =
  'Cloudflare Radar (CC BY-NC 4.0, użycie niekomercyjne/badawcze); OONI (CC BY-NC-SA 4.0, agregaty kraj/ASN, tylko niekomercyjnie); PCH IXP Directory (CC BY-NC-SA 3.0 — dane API, katalog/publiczne statystyki po weryfikacji); IODA (Georgia Tech — tylko po pisemnej zgodzie); IXP_TRAFFIC_OPTIONAL — po umowie'

export const CLOUDFLARE_RADAR_SAMPLE_NOTE =
  'Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.'

export const OONI_ANOMALY_NOTE =
  'Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.'

export const PCH_TRAFFIC_UNIT_NOTE =
  'PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.'

export const IXP_TRAFFIC_PENDING_NOTE =
  'Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.'

export const NETWORK_METRIC_LABELS = {
  TRAFFIC_INDEX: 'Wskaźnik ruchu',
  QUALITY_INDEX: 'Wskaźnik jakości',
  LATENCY_MS: 'Opóźnienie',
  JITTER_MS: 'Jitter',
  PACKET_LOSS_PCT: 'Utrata pakietów',
  OUTAGE_SIGNAL: 'Sygnał awarii',
  ANOMALY_INDEX: 'Wskaźnik anomalii OONI',
} as const

export const NETWORK_METRIC_UNIT_LABELS = {
  percent: '%',
  ms: 'ms',
  index: 'indeks',
  Gbps: 'Gb/s',
} as const

export const OUTAGE_SCOPE_LABELS = {
  COUNTRY: 'Kraj',
  ASN: 'ASN',
} as const

export const OUTAGE_SEVERITY_LABELS = {
  CRITICAL: 'Krytyczny',
  HIGH: 'Wysoki',
  MEDIUM: 'Średni',
  LOW: 'Niski',
  UNKNOWN: 'Nieznany',
} as const

export const OUTAGE_SOURCE_LABELS = {
  CLOUDFLARE_RADAR: 'Cloudflare Radar',
  OONI: 'OONI',
  PCH_IXP_DIRECTORY: 'PCH IXP Directory',
  IODA: 'IODA',
  IXP_TRAFFIC_OPTIONAL: 'Statystyki IXP (opcjonalne)',
  ISOC_PULSE: 'Internet Society Pulse',
} as const

export const IXP_TRAFFIC_METRIC_LABELS = {
  TRAFFIC_GBPS_AVG: 'Ruch średni',
  TRAFFIC_GBPS_PEAK: 'Ruch szczytowy',
  TRAFFIC_GBPS_95TH: 'Ruch 95. percentyl',
} as const

export const IXP_SAMPLE_KIND_LABELS = {
  PUBLIC_STATS: 'Publiczne statystyki',
  CUSTOMER_SCOPED: 'Dane umowne',
} as const

/** Polish label for a Cloudflare Radar / OONI network metric key. */
export function networkMetricLabel(value: unknown): string {
  return lookupLabel(NETWORK_METRIC_LABELS, value)
}

/** Friendly Polish label for a metric unit without exposing raw codes. */
export function metricUnitLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return value === null || value === undefined
      ? EMPTY_VALUE
      : labelOf('networkFacilityType', 'UNKNOWN')
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return EMPTY_VALUE
  }
  if (
    Object.prototype.hasOwnProperty.call(NETWORK_METRIC_UNIT_LABELS, trimmed)
  ) {
    return NETWORK_METRIC_UNIT_LABELS[
      trimmed as keyof typeof NETWORK_METRIC_UNIT_LABELS
    ]
  }
  return labelOf('networkFacilityType', 'UNKNOWN')
}

/** Polish label for an outage scope (`COUNTRY`/`ASN`). */
export function outageScopeLabel(value: unknown): string {
  return lookupLabel(OUTAGE_SCOPE_LABELS, value)
}

/** Polish label for an outage severity value. */
export function outageSeverityLabel(value: unknown): string {
  return lookupLabel(OUTAGE_SEVERITY_LABELS, value)
}

/** Friendly label for an outage/metric source key. */
export function outageSourceLabel(value: unknown): string {
  return lookupLabel(OUTAGE_SOURCE_LABELS, value)
}

/** Polish label for an IXP traffic metric key. */
export function ixpTrafficMetricLabel(value: unknown): string {
  return lookupLabel(IXP_TRAFFIC_METRIC_LABELS, value)
}

/** Polish label for an IXP sample kind (`PUBLIC_STATS`/`CUSTOMER_SCOPED`). */
export function ixpSampleKindLabel(value: unknown): string {
  return lookupLabel(IXP_SAMPLE_KIND_LABELS, value)
}

const METRIC_VALUE_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

const IXP_GBPS_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 3,
})

/** Format a metric value with its contract unit; missing is `Brak danych`. */
export function formatNetworkMetricValue(
  value: number,
  unit: string | null | undefined,
): string {
  if (!Number.isFinite(value)) {
    return 'Brak danych'
  }
  const formatted = METRIC_VALUE_FORMAT.format(value)
  switch ((unit ?? '').trim()) {
    case 'percent':
      return `${formatted}%`
    case 'ms':
      return `${formatted} ms`
    case 'index':
      return formatted
    default: {
      const unitLabel = (unit ?? '').trim()
      return unitLabel ? `${formatted} (jednostka nieznana)` : formatted
    }
  }
}

/** Format an IXP traffic value in Gb/s; missing values are never invented. */
export function formatIxpTrafficGbps(
  value: number | null | undefined,
): string {
  if (
    value === null ||
    value === undefined ||
    !Number.isFinite(value) ||
    value < 0
  ) {
    return 'Brak danych'
  }
  return `${IXP_GBPS_FORMAT.format(value)} Gb/s`
}

/** Format an outage start/end window, falling back to `Brak danych`. */
export function formatOutageWindow(
  startedAt: string | null | undefined,
  endedAt: string | null | undefined,
): string {
  const start = startedAt ? formatDateTime(startedAt) : EMPTY_VALUE
  const end = endedAt ? formatDateTime(endedAt) : EMPTY_VALUE
  const hasStart = start !== EMPTY_VALUE
  const hasEnd = end !== EMPTY_VALUE
  if (hasStart && hasEnd) {
    return `${start} – ${end}`
  }
  if (hasStart) {
    return `od ${start}`
  }
  if (hasEnd) {
    return `do ${end}`
  }
  return 'Brak danych'
}

// ---------------------------------------------------------------------------
// Wave 7: country coverage packs and aggregated coverage indicators
// ---------------------------------------------------------------------------

export const COVERAGE_ATTRIBUTION =
  'ARCEP (Licence Ouverte) · © Ofcom — Connected Nations (OGL v3.0) · Breitbandatlas © RTR-GmbH/Breitbandbüro (CC BY 3.0 AT) · ANACOM — GEO.ANACOM (CC BY 4.0)'

export const COVERAGE_AGGREGATE_NOTE =
  'Dane zagregowane (LAU/gmina/kraj) — bez adresów, punktów, postcode i danych osobowych; brak pokrycia nie oznacza braku usługi.'

export const COVERAGE_GATED_NOTE =
  'Brak zatwierdzonych i włączonych pakietów pokrycia — źródła oczekujące lub wyłączone nie są wyświetlane.'

export const COVERAGE_PENDING_NOTE =
  'Źródła pokrycia są publikowane wyłącznie po zatwierdzeniu licencji i włączeniu — źródła oczekujące lub wyłączone (m.in. IT AGCOM, EU) nie są wyświetlane.'

export const COVERAGE_TECH_LABELS = {
  FIXED: 'Stacjonarna',
  FTTH: 'Światłowód FTTH',
  FTTC: 'Światłowód FTTC',
  DSL: 'DSL',
  HFC: 'Telewizja kablowa (HFC)',
  FWA: 'FWA (dostęp bezprzewodowy)',
  '4G': '4G LTE',
  '5G': '5G',
  '5G_SA': '5G SA (samodzielne)',
  VHCN: 'VHCN (bardzo wysokoprzepustowa sieć)',
  GIGABIT: 'Gigabit (≥1 Gb/s)',
} as const

export const COVERAGE_METRIC_LABELS = {
  COVERAGE_PCT: 'Zasięg pokrycia',
  PREMISES_COVERED: 'Pokryte lokalizacje',
  PREMISES_TOTAL: 'Wszystkie lokalizacje',
  TAKEUP_PCT: 'Wskaźnik penetracji',
  MAX_DOWNLOAD_MBPS: 'Maksymalna przepustowość pobierania',
  MEDIAN_DOWNLOAD_MBPS: 'Mediana przepustowości pobierania',
} as const

export const COVERAGE_LEVEL_LABELS = {
  COUNTRY: 'Kraj',
  NUTS: 'Region NUTS',
  LAU: 'Gmina / LAU',
  MUNICIPALITY: 'Gmina',
} as const

export const COVERAGE_GEOGRAPHY_LABELS = {
  PREMISES: 'Lokalizacje',
  OUTDOOR: 'Na zewnątrz',
  INDOOR: 'Wewnątrz',
} as const

export const COVERAGE_UNIT_LABELS = {
  percent: '%',
  premises: 'lokale',
  Mbps: 'Mbps',
} as const

export const COVERAGE_SOURCE_LABELS = {
  ARCEP_COVERAGE: 'ARCEP',
  OFCOM_CONNECTED_NATIONS: 'Ofcom Connected Nations',
  RTR_BROADBAND_ATLAS: 'RTR Breitbandatlas',
  ANACOM_COVERAGE: 'ANACOM',
  IT_AGCOM_COVERAGE: 'AGCOM BroadbandMap',
  EU_BROADBAND_COVERAGE: 'EU Open Data Portal — pokrycie',
  EU_DESI_DIGITAL_DECADE: 'DESI / Digital Decade',
  EU_NATIONAL_COVERAGE: 'Krajowe portale pokrycia',
} as const

const COVERAGE_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  maximumFractionDigits: 2,
})

/** Polish label for a coverage technology without exposing raw enum values. */
export function coverageTechLabel(value: unknown): string {
  return lookupLabel(COVERAGE_TECH_LABELS, value)
}

/** Polish label for a coverage metric key. */
export function coverageMetricLabel(value: unknown): string {
  return lookupLabel(COVERAGE_METRIC_LABELS, value)
}

/** Polish label for a coverage unit administrative level. */
export function coverageLevelLabel(value: unknown): string {
  return lookupLabel(COVERAGE_LEVEL_LABELS, value)
}

/** Polish label for a coverage geometry geography type. */
export function coverageGeographyLabel(value: unknown): string {
  return lookupLabel(COVERAGE_GEOGRAPHY_LABELS, value)
}

/** Friendly label for a coverage source/pack key. */
export function coverageSourceLabel(value: unknown): string {
  return lookupLabel(COVERAGE_SOURCE_LABELS, value)
}

/** Explicit unit label for a coverage statistic. */
export function coverageUnitLabel(value: unknown): string {
  return lookupLabel(COVERAGE_UNIT_LABELS, value)
}

function coveragePremisesNoun(value: number): string {
  const absolute = Math.abs(value)
  const integer = Math.trunc(absolute)
  if (Number.isInteger(absolute) && integer === 1) {
    return 'lokal'
  }
  const lastTwo = integer % 100
  const last = integer % 10
  if (
    last >= 2 &&
    last <= 4 &&
    (lastTwo < 12 || lastTwo > 14)
  ) {
    return 'lokale'
  }
  return 'lokali'
}

/** Format a coverage value together with its explicit contract unit. */
export function formatCoverageValue(
  value: number | null | undefined,
  unit: unknown,
): string {
  if (
    value === null ||
    value === undefined ||
    !Number.isFinite(value)
  ) {
    return 'Brak danych'
  }
  const formatted = COVERAGE_NUMBER_FORMAT.format(value)
  const normalized = typeof unit === 'string' ? unit.trim() : ''
  switch (normalized) {
    case 'percent':
      return `${formatted}%`
    case 'premises':
      return `${formatted} ${coveragePremisesNoun(value)}`
    case 'Mbps':
      return `${formatted} Mbps`
    default:
      return `${formatted} (nieznana jednostka)`
  }
}

/** Format a nullable coverage period date, falling back to `Brak danych`. */
export function formatCoverageDate(
  value: string | null | undefined,
): string {
  if (!value) {
    return 'Brak danych'
  }
  const formatted = formatDate(value)
  return formatted === EMPTY_VALUE ? 'Brak danych' : formatted
}

// ---------------------------------------------------------------------------
// Wave 7: facility energy/water detail and energy/water context
// ---------------------------------------------------------------------------

export const PROVENANCE_LABELS = {
  SOURCE: 'Dane źródłowe',
  SELF_REPORTED: 'Samodzielnie zgłoszone',
  OPERATOR_DISCLOSURE: 'Ujawnienie operatora',
  DERIVED: 'Wartość pochodna',
} as const

export const FACILITY_METRIC_LABELS = {
  IT_POWER_KW: 'Moc IT',
  TOTAL_POWER_MW: 'Moc całkowita',
  ENERGY_KWH_YEAR: 'Zużycie energii (rocznie)',
  PUE: 'PUE — efektywność wykorzystania energii',
  WUE_L_PER_KWH: 'WUE — zużycie wody',
  ERF: 'ERF — efektywność ponownego wykorzystania energii',
  REF: 'REF — wskaźnik ponownego wykorzystania energii',
  WATER_M3_YEAR: 'Zużycie wody (rocznie)',
  RACK_COUNT: 'Liczba szaf (racków)',
  OCCUPANCY_PCT: 'Obłożenie',
  TIER: 'Klasa niezawodności (Tier)',
} as const

export const FACILITY_CONTEXT_TYPE_LABELS = {
  GRID_PROXIMITY: 'Odległość do sieci elektroenergetycznej (OSM)',
  WATER_RISK: 'Ryzyko wodne (WRI Aqueduct)',
  SOLAR_PVOUT: 'Potencjał fotowoltaiczny (PVOUT)',
  WIND_POWER_DENSITY: 'Gęstość mocy wiatru',
  POWER_PLANT_PROXIMITY:
    'Odległość do najbliższej elektrowni (WRI GPPD)',
} as const

export const FACILITY_UNIT_LABELS = {
  ratio: 'współczynnik',
  percent: '%',
  kW: 'kW',
  MW: 'MW',
  'kWh/year': 'kWh/rok',
  'L/kWh': 'L/kWh',
  m3: 'm³',
  racks: 'szafy',
  tier: 'poziom',
  km: 'km',
  score: 'wynik',
  index: 'indeks',
  level: 'poziom',
  'kWh/kWp/day': 'kWh/kWp/dzień',
  'kWh/kWp/yr': 'kWh/kWp/rok',
  'kWh/m2/day': 'kWh/m²/dzień',
  'kWh/m2/year': 'kWh/m²/rok',
  'W/m2': 'W/m²',
} as const

/** Units whose label is descriptive and must not be appended as a suffix. */
const FACILITY_UNIT_SUFFIXLESS = new Set<string>([
  'ratio',
  'score',
  'tier',
  'index',
  'level',
])

const FACILITY_UNIT_SUFFIXES: Readonly<Record<string, string>> =
  Object.fromEntries(
    Object.entries(FACILITY_UNIT_LABELS).filter(
      ([unit]) => !FACILITY_UNIT_SUFFIXLESS.has(unit),
    ),
  )

export const FACILITY_SOURCE_LABELS = {
  OSM: 'OpenStreetMap',
  PEERINGDB: 'PeeringDB',
  TEST_ENERGY_DISCLOSURE: 'Syntetyczne ujawnienie energetyczne (test)',
  WRI_AQUEDUCT: 'WRI Aqueduct',
  GLOBAL_SOLAR_ATLAS: 'Global Solar Atlas',
  GLOBAL_WIND_ATLAS: 'Global Wind Atlas',
  WRI_POWER_PLANTS: 'WRI Global Power Plant Database',
} as const

export const FACILITY_ENERGY_EMPTY_NOTE = 'Brak danych — nie szacujemy.'

export const FACILITY_NO_ENERGY_NOTICE =
  'Brak danych energii/PUE — nie szacujemy.'

export const FACILITY_OSM_GRID_NOTICE =
  'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.'

export const FACILITY_WRI_POWER_PLANT_NOTICE =
  'Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.'

export const FACILITY_CONTEXT_EMPTY_NOTE =
  'Brak danych kontekstowych — nie szacujemy.'

function facilityLookupLabel(
  map: Readonly<Record<string, string>>,
  value: unknown,
  unknownLabel: string,
): string {
  if (value === null || value === undefined) {
    return 'Brak danych'
  }
  if (typeof value !== 'string') {
    return unknownLabel
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return 'Brak danych'
  }
  return Object.prototype.hasOwnProperty.call(map, trimmed)
    ? (map[trimmed] as string)
    : unknownLabel
}

/** Polish label for an energy/context provenance value without raw enums. */
export function provenanceLabel(value: unknown): string {
  return facilityLookupLabel(
    PROVENANCE_LABELS,
    value,
    'Nieznane pochodzenie',
  )
}

/** Polish label for an energy/water metric key without raw enums. */
export function facilityMetricLabel(value: unknown): string {
  return facilityLookupLabel(
    FACILITY_METRIC_LABELS,
    value,
    'Nieznana metryka',
  )
}

/** Polish label for a facility context type without raw enums. */
export function facilityContextTypeLabel(value: unknown): string {
  return facilityLookupLabel(
    FACILITY_CONTEXT_TYPE_LABELS,
    value,
    'Nieznany typ kontekstu',
  )
}

/** Polish label for a facility metric/context source key. */
export function facilitySourceLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return value === null || value === undefined ? 'Brak danych' : 'Nieznane źródło'
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return 'Brak danych'
  }
  return Object.prototype.hasOwnProperty.call(FACILITY_SOURCE_LABELS, trimmed)
    ? (FACILITY_SOURCE_LABELS[
        trimmed as keyof typeof FACILITY_SOURCE_LABELS
      ] as string)
    : trimmed
}

/** Friendly Polish label for a stored metric/context unit without raw enums. */
export function facilityUnitLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return value === null || value === undefined ? 'Brak danych' : 'Nieznana jednostka'
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return 'Brak danych'
  }
  return Object.prototype.hasOwnProperty.call(FACILITY_UNIT_LABELS, trimmed)
    ? (FACILITY_UNIT_LABELS[
        trimmed as keyof typeof FACILITY_UNIT_LABELS
      ] as string)
    : 'Nieznana jednostka'
}

const FACILITY_VALUE_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 3,
})

/**
 * Format a facility energy/context value with Polish decimal commas and a safe
 * unit suffix. Missing values are never estimated or replaced with zero.
 */
export function formatFacilityValue(
  value: number | null | undefined,
  unit?: unknown,
): string {
  if (
    value === null ||
    value === undefined ||
    !Number.isFinite(value) ||
    value < 0
  ) {
    return 'Brak danych'
  }
  const formatted = FACILITY_VALUE_FORMAT.format(value)
  const normalizedUnit = typeof unit === 'string' ? unit.trim() : ''
  const suffix = Object.prototype.hasOwnProperty.call(
    FACILITY_UNIT_SUFFIXES,
    normalizedUnit,
  )
    ? (FACILITY_UNIT_SUFFIXES[normalizedUnit] as string)
    : ''
  return suffix ? `${formatted} ${suffix}` : formatted
}

// ---------------------------------------------------------------------------
// Wave 7: network history changes, trends and user watchlist
// ---------------------------------------------------------------------------

export const HISTORY_ATTRIBUTION =
  'Źródła historii: PeeringDB (AUP, użycie badawcze/niekomercyjne), RouteViews (CC BY 4.0), ITU DataHub (CC BY-NC-SA 3.0 IGO), World Bank Open Data / ITU (CC BY 4.0), ARCEP (Licence Ouverte), Ofcom (OGL v3.0) — tylko zatwierdzone źródła.'

export const HISTORY_NOTICE =
  'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.'

export const HISTORY_GATED_NOTE =
  'Źródła historii są wyłączone lub oczekują na weryfikację licencji — trendy i zmiany nie są wyświetlane.'

export const HISTORY_RANGE_LABELS = {
  '7d': '7 dni',
  '30d': '30 dni',
  '90d': '90 dni',
  '1y': '1 rok',
  '2y': '2 lata',
} as const

export const CHANGE_KIND_LABELS = {
  CREATED: 'Utworzono',
  UPDATED: 'Zaktualizowano',
  DEACTIVATED: 'Wyłączono',
  REACTIVATED: 'Ponownie aktywowano',
} as const

export const CHANGE_ENTITY_TYPE_LABELS = {
  ROUTE: 'Trasa',
  LANDING: 'Punkt lądowania',
  FACILITY: 'Obiekt',
  IXP: 'IXP',
  MEMBER: 'Członek IXP',
  CITY: 'Miasto',
  OPERATOR: 'Operator',
  COVERAGE_UNIT: 'Jednostka pokrycia',
  ASN: 'ASN',
} as const

export const TREND_METRIC_LABELS = {
  declared_ixp_speed_mbps: 'Deklarowana prędkość IXP (Gb/s)',
  operational_ixp_speed_mbps: 'Operacyjna prędkość IXP (Gb/s)',
  declared_ixp_port_count: 'Deklarowana liczba portów IXP (liczba)',
  routes_active: 'Aktywne trasy (liczba)',
  landings_active: 'Aktywne punkty lądowania (liczba)',
  landings_external: 'Zewnętrzne punkty lądowania (liczba)',
  coverage_gigabit_pct: 'Pokrycie gigabitowe (%)',
  coverage_5g_pct: 'Pokrycie 5G (%)',
  coverage_ftth_pct: 'Pokrycie FTTH (%)',
  country_bandwidth_mbps: 'Międzynarodowa przepustowość kraju (Mbps)',
  country_bandwidth_bps_per_user:
    'Przepustowość kraju na użytkownika (b/s/użytkownika)',
  measured_median_download_mbps: 'Mediana pobierania (Mbps)',
  measured_median_latency_ms: 'Mediana opóźnienia (ms)',
} as const

export const TREND_ENTITY_TYPE_LABELS = {
  COUNTRY: 'Kraj',
  CITY: 'Miasto',
  IXP: 'IXP',
  ROUTE: 'Trasa',
  SOURCE: 'Źródło',
  COVERAGE: 'Pokrycie',
} as const

export const WATCHLIST_ENTITY_TYPE_LABELS = {
  CITY: 'Miasto',
  COUNTRY: 'Kraj',
  IXP: 'IXP',
  ROUTE: 'Trasa',
  SOURCE: 'Źródło',
  ASN: 'ASN',
} as const

export const WATCHLIST_FILTER_LABELS = {
  ANY: 'Dowolna zmiana',
  ROUTE_CHANGED: 'Zmiana trasy',
  CAPACITY_CHANGED: 'Zmiana pojemności',
  COVERAGE_CHANGED: 'Zmiana pokrycia',
  OUTAGE: 'Awaria',
  FRESHNESS_STALE: 'Nieaktualne dane źródła',
} as const

export const WATCHLIST_ENTITY_KEY_HINTS = {
  ROUTE: 'Identyfikator trasy — liczba całkowita (np. 32)',
  CITY: 'Identyfikator miasta — liczba całkowita (np. 1)',
  IXP: 'Identyfikator IXP — liczba całkowita (np. 10)',
  ASN: 'Identyfikator rekordu ASN — liczba całkowita (np. 1)',
  COUNTRY: 'Kod kraju ISO2 (np. PL)',
  SOURCE: 'Klucz źródła (np. OONI)',
} as const

export const WATCHLIST_ENTITY_TYPES = [
  'CITY',
  'COUNTRY',
  'IXP',
  'ROUTE',
  'SOURCE',
  'ASN',
] as const

export const WATCHLIST_CHANGE_FILTERS = [
  'ANY',
  'ROUTE_CHANGED',
  'CAPACITY_CHANGED',
  'COVERAGE_CHANGED',
  'OUTAGE',
  'FRESHNESS_STALE',
] as const

export const WATCHLIST_LIMIT = 50

/** Polish label for a change event kind. */
export function changeKindLabel(value: unknown): string {
  return lookupLabel(CHANGE_KIND_LABELS, value)
}

/** Semantic badge tone for a change event kind. */
export function changeKindTone(value: unknown): StatusTone {
  switch (typeof value === 'string' ? value.trim().toUpperCase() : value) {
    case 'CREATED':
      return 'success'
    case 'UPDATED':
      return 'info'
    case 'DEACTIVATED':
      return 'danger'
    case 'REACTIVATED':
      return 'warning'
    default:
      return 'neutral'
  }
}

/** Polish label for a change event entity type. */
export function changeEntityTypeLabel(value: unknown): string {
  return lookupLabel(CHANGE_ENTITY_TYPE_LABELS, value)
}

/** Polish label for a trend metric key. */
export function trendMetricLabel(value: unknown): string {
  return lookupLabel(TREND_METRIC_LABELS, value)
}

/** Polish label for a trend entity type. */
export function trendEntityTypeLabel(value: unknown): string {
  return lookupLabel(TREND_ENTITY_TYPE_LABELS, value)
}

/** Polish label for a watchlist entity type. */
export function watchlistEntityTypeLabel(value: unknown): string {
  return lookupLabel(WATCHLIST_ENTITY_TYPE_LABELS, value)
}

/** Polish label for a watchlist change filter. */
export function watchlistFilterLabel(value: unknown): string {
  return lookupLabel(WATCHLIST_FILTER_LABELS, value)
}

/** Helper hint documenting the canonical key for each watchlist entity type. */
export function watchlistEntityKeyHint(value: unknown): string {
  if (typeof value !== 'string') {
    return 'Wybierz typ encji.'
  }
  const trimmed = value.trim()
  if (
    Object.prototype.hasOwnProperty.call(WATCHLIST_ENTITY_KEY_HINTS, trimmed)
  ) {
    return WATCHLIST_ENTITY_KEY_HINTS[
      trimmed as keyof typeof WATCHLIST_ENTITY_KEY_HINTS
    ]
  }
  return 'Wybierz typ encji.'
}

const TREND_NUMBER_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

const TREND_GBPS_FORMAT = new Intl.NumberFormat('pl-PL', {
  minimumFractionDigits: 0,
  maximumFractionDigits: 2,
})

const GBPS_SPEED_METRICS = new Set([
  'declared_ixp_speed_mbps',
  'operational_ixp_speed_mbps',
])

function normalizedTrendUnit(unit: unknown): string {
  return typeof unit === 'string' ? unit.trim() : ''
}

/**
 * Explicit display unit for a trend series. Declared/operational IXP speeds
 * stored in Mbps are presented in Gb/s; units are never shown as raw codes.
 */
export function trendUnitLabel(unit: unknown, metric?: unknown): string {
  const normalized = normalizedTrendUnit(unit)
  const metricKey = typeof metric === 'string' ? metric.trim() : ''
  if (
    normalized === 'Mbps' &&
    GBPS_SPEED_METRICS.has(metricKey)
  ) {
    return 'Gb/s'
  }
  switch (normalized) {
    case 'count':
      return 'liczba'
    case 'percent_median_units':
    case 'percent':
      return '%'
    case 'ms':
      return 'ms'
    case 'Mbps':
      return 'Mbps'
    case 'Gbps':
    case 'Gb/s':
      return 'Gb/s'
    case 'bps_per_user':
      return 'b/s/użytkownika'
    default:
      return 'nieznana jednostka'
  }
}

/**
 * Format a trend value with a Polish locale and explicit unit. Missing or
 * non-finite values render as `Brak danych`; unknown units never echo raw
 * contract codes.
 */
export function formatTrendValue(
  value: number | null | undefined,
  unit: unknown,
  metric?: unknown,
): string {
  if (
    value === null ||
    value === undefined ||
    typeof value !== 'number' ||
    !Number.isFinite(value)
  ) {
    return 'Brak danych'
  }
  const normalized = normalizedTrendUnit(unit)
  const metricKey = typeof metric === 'string' ? metric.trim() : ''
  if (normalized === 'Mbps' && GBPS_SPEED_METRICS.has(metricKey)) {
    return `${TREND_GBPS_FORMAT.format(value / 1000)} Gb/s`
  }
  const formatted = TREND_NUMBER_FORMAT.format(value)
  switch (normalized) {
    case 'Mbps':
      return `${formatted} Mbps`
    case 'Gbps':
    case 'Gb/s':
      return `${formatted} Gb/s`
    case 'count':
      return formatted
    case 'percent_median_units':
    case 'percent':
      return `${formatted}%`
    case 'ms':
      return `${formatted} ms`
    case 'bps_per_user':
      return `${formatted} b/s/użytkownika`
    default:
      return `${formatted} (nieznana jednostka)`
  }
}

const CHANGE_SUMMARY_FORBIDDEN_TOKENS = new Set([
  'raw',
  'pii',
  'email',
  'mail',
  'phone',
  'contact',
  'address',
  'postcode',
  'postal',
  'lat',
  'lon',
  'latitude',
  'longitude',
  'geom',
  'geometry',
  'coord',
  'coords',
  'coordinates',
  'secret',
  'token',
  'password',
  'passcode',
  'notes',
  'note',
  'url',
  'uri',
  'href',
  'ip',
  'ipaddr',
  'ipaddr4',
  'ipaddr6',
  'uuid',
  'probe',
  'probes',
])
const CHANGE_SUMMARY_MAX_FIELD_LENGTH = 64

/** Whether a string contains ASCII control characters (including DEL). */
export function hasControlCharacters(value: string): boolean {
  for (let index = 0; index < value.length; index += 1) {
    const code = value.charCodeAt(index)
    if (code < 32 || code === 127) {
      return true
    }
  }
  return false
}
const CHANGE_SUMMARY_MAX_VALUE_LENGTH = 120
const CHANGE_SUMMARY_MAX_ARRAY_ITEMS = 5

function isSafeChangeSummaryField(field: string): boolean {
  if (
    !field ||
    field.length > CHANGE_SUMMARY_MAX_FIELD_LENGTH ||
    field.includes('@') ||
    hasControlCharacters(field)
  ) {
    return false
  }
  const tokens = field.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean)
  return !tokens.some((token) => CHANGE_SUMMARY_FORBIDDEN_TOKENS.has(token))
}

function summarizeChangeScalar(value: unknown): string | null {
  if (typeof value === 'number') {
    return Number.isFinite(value) ? TREND_NUMBER_FORMAT.format(value) : null
  }
  if (typeof value === 'boolean') {
    return value ? 'tak' : 'nie'
  }
  if (typeof value === 'string') {
    const trimmed = value.trim()
    if (
      trimmed === '' ||
      trimmed.includes('@') ||
      hasControlCharacters(trimmed)
    ) {
      return null
    }
    return trimmed.length > CHANGE_SUMMARY_MAX_VALUE_LENGTH
      ? `${trimmed.slice(0, CHANGE_SUMMARY_MAX_VALUE_LENGTH)}…`
      : trimmed
  }
  return null
}

/**
 * Defensive safe summary of a history change `before`/`after` object. Drops
 * forbidden/PII/raw/coordinate keys, nested objects, email-like values and
 * control characters, caps entries and truncates long strings. Never mutates
 * or trusts backend JSON blindly.
 */
export function summarizeChangeState(
  value: unknown,
): Array<{ field: string; value: string }> {
  if (value === null || typeof value !== 'object' || Array.isArray(value)) {
    return []
  }
  const entries: Array<{ field: string; value: string }> = []
  for (const [field, raw] of Object.entries(value as Record<string, unknown>)) {
    if (entries.length >= 8) {
      break
    }
    if (!isSafeChangeSummaryField(field)) {
      continue
    }
    let summary: string | null = null
    if (Array.isArray(raw)) {
      const items = raw
        .slice(0, CHANGE_SUMMARY_MAX_ARRAY_ITEMS)
        .map(summarizeChangeScalar)
        .filter((item): item is string => item !== null)
      if (items.length > 0) {
        summary = items.join(', ')
      }
    } else {
      summary = summarizeChangeScalar(raw)
    }
    if (summary !== null) {
      entries.push({ field, value: summary })
    }
  }
  return entries
}

const NUMERIC_WATCHLIST_ENTITY_TYPES = new Set(['ROUTE', 'CITY', 'IXP', 'ASN'])
const SOURCE_KEY_PATTERN = /^[A-Z0-9][A-Z0-9_-]*$/
const ISO2_CODE_PATTERN = /^[A-Z]{2}$/

/**
 * Canonicalize a watchlist entity key per the worker contract:
 * - ROUTE/CITY/IXP/ASN: decimal table id text (not ASN number, not city slug)
 * - COUNTRY: ISO2 country code
 * - SOURCE: source_catalog.key (uppercase key)
 * Returns null for invalid keys so callers can block submission.
 */
export function canonicalizeWatchlistEntityKey(
  entityType: string,
  raw: string,
): string | null {
  const type = entityType.trim().toUpperCase()
  const key = raw.trim()
  if (!key || key.length > 128) {
    return null
  }
  if (NUMERIC_WATCHLIST_ENTITY_TYPES.has(type)) {
    if (!/^\d+$/.test(key)) {
      return null
    }
    const parsed = Number(key)
    if (!Number.isSafeInteger(parsed) || parsed < 1) {
      return null
    }
    return String(parsed)
  }
  if (type === 'COUNTRY') {
    const canonical = key.toUpperCase()
    return ISO2_CODE_PATTERN.test(canonical) ? canonical : null
  }
  if (type === 'SOURCE') {
    const canonical = key.toUpperCase()
    return SOURCE_KEY_PATTERN.test(canonical) ? canonical : null
  }
  return null
}


// ---------------------------------------------------------------------------
// Wave 7: multi-hop network paths and logical resilience simulation
// ---------------------------------------------------------------------------

/** Exact logical-path notice required on every path-search response/panel. */
export const PATH_LOGICAL_NOTICE =
  'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.'

/** Exact logical-simulation notice required on every resilience result/panel. */
export const RESILIENCE_LOGICAL_NOTICE =
  'To symulacja logiczna, nie przewidywanie rzeczywistej awarii.'

/** Bottleneck note when every path segment has a known route capacity. */
export const PATH_COMPLETE_CAPACITY_NOTE =
  'Bottleneck pojemności wyznaczony z wszystkich odcinków ścieżki — wartość minimalna z deklarowanych pojemności tras.'

/** Bottleneck note when at least one path segment lacks capacity data. */
export const PATH_INCOMPLETE_CAPACITY_NOTE =
  'Bottleneck pojemności dostępny tylko, gdy wszystkie odcinki mają znaną pojemność; brak danych nie jest uzupełniany szacunkiem.'

/** Warning shown when any segment on a path is an approximate connection. */
export const PATH_APPROXIMATE_WARNING =
  'Ścieżka zawiera odcinek przybliżony — połączenie miasto–miasto, nie dokładny przebieg kabla.'

/** Attribution shown with path and resilience graph panels. */
export const PATH_ATTRIBUTION = NETWORK_ROUTES_ATTRIBUTION

/** Attribution shown with resilience simulation results. */
export const RESILIENCE_ATTRIBUTION = NETWORK_ROUTES_ATTRIBUTION

/** Gated/empty note for path search when network graph sources are disabled. */
export const GRAPH_GATED_NOTE =
  'Dane grafu są niedostępne — źródła sieciowe są wyłączone lub oczekują na weryfikację licencji.'

/** Gated note for resilience simulation when network graph sources are off. */
export const RESILIENCE_GATED_NOTE =
  'Dane grafu są wyłączone — symulacja logiczna zwraca puste wyniki.'

/** Polish labels for source keys returned on network paths. */
export const PATH_SOURCE_LABELS = {
  OSM: 'OpenStreetMap',
  EMODNET_HA: 'EMODnet Human Activities',
  WIKIDATA: 'Wikidata',
  GEONAMES: 'GeoNames',
  GHSL_UCDB: 'GHSL UCDB',
  PEERINGDB: 'PeeringDB',
  EUROSTAT_GISCO: 'Eurostat GISCO',
  OPEN_FIBRE_DATA: 'Open Fibre Data Standard',
} as const

/** Polish labels for resilience failure reason codes (never raw codes). */
export const RESILIENCE_REASON_LABELS = {
  CITY_REMOVED: 'Usunięto miasto',
  LANDING_REMOVED: 'Usunięto punkt lądowania',
  ROUTE_REMOVED: 'Usunięto trasę',
  COUNTRY_REMOVED: 'Usunięto kraj',
} as const

/** Polish labels for resilience failure target kinds. */
export const RESILIENCE_KIND_LABELS = {
  CITY: 'Miasto',
  LANDING: 'Punkt lądowania',
  ROUTE: 'Trasa',
  COUNTRY: 'Kraj',
} as const

/** Polish label for a path source key without exposing unknown raw keys. */
export function pathSourceLabel(value: unknown): string {
  if (value === null || value === undefined) {
    return 'Brak danych'
  }
  if (typeof value !== 'string') {
    return 'Nieznane źródło'
  }
  const trimmed = value.trim()
  if (trimmed === '') {
    return 'Brak danych'
  }
  return Object.prototype.hasOwnProperty.call(PATH_SOURCE_LABELS, trimmed)
    ? (PATH_SOURCE_LABELS[
        trimmed as keyof typeof PATH_SOURCE_LABELS
      ] as string)
    : 'Nieznane źródło'
}

/**
 * Friendly label for network source keys used in list/detail badges; never
 * echoes unknown raw keys.
 */
export function networkSourceKeyLabel(value: unknown): string {
  return pathSourceLabel(value)
}

/** Polish label for an affected-route reason code. */
export function resilienceReasonLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return 'Nieznany powód'
  }
  const trimmed = value.trim()
  if (
    trimmed === '' ||
    !Object.prototype.hasOwnProperty.call(
      RESILIENCE_REASON_LABELS,
      trimmed,
    )
  ) {
    return 'Nieznany powód'
  }
  return RESILIENCE_REASON_LABELS[
    trimmed as keyof typeof RESILIENCE_REASON_LABELS
  ]
}

/** Polish label for a resilience failure target kind. */
export function resilienceKindLabel(value: unknown): string {
  if (typeof value !== 'string') {
    return 'Nieznany'
  }
  const trimmed = value.trim()
  if (
    trimmed === '' ||
    !Object.prototype.hasOwnProperty.call(RESILIENCE_KIND_LABELS, trimmed)
  ) {
    return 'Nieznany'
  }
  return RESILIENCE_KIND_LABELS[
    trimmed as keyof typeof RESILIENCE_KIND_LABELS
  ]
}

function segmentEndpointLabel(name: unknown, country: unknown): string {
  const safeName =
    typeof name === 'string' && name.trim() !== ''
      ? name.trim()
      : 'Brak danych'
  const safeCountry =
    typeof country === 'string' && country.trim() !== ''
      ? country.trim()
      : null
  return safeCountry ? `${safeName} (${safeCountry})` : safeName
}

/** Polish endpoint label (name plus ISO2 country when present). */
export function pathSegmentFromLabel(
  segment: Pick<NetworkPathSegment, 'from_name' | 'from_country_code'>,
): string {
  return segmentEndpointLabel(segment.from_name, segment.from_country_code)
}

/** Polish endpoint label (name plus ISO2 country when present). */
export function pathSegmentToLabel(
  segment: Pick<NetworkPathSegment, 'to_name' | 'to_country_code'>,
): string {
  return segmentEndpointLabel(segment.to_name, segment.to_country_code)
}

/** Summary of a segment geometry kind and synthetic point count. */
export function pathSegmentGeometryLabel(
  segment: Pick<NetworkPathSegment, 'geometry_kind' | 'geometry'>,
): string {
  const kind = geometryKindLabel(segment.geometry_kind)
  const geometry = segment.geometry as
    | { type?: unknown; coordinates?: unknown }
    | null
    | undefined
  const coordinates = geometry?.coordinates
  const count =
    geometry?.type === 'LineString' &&
    Array.isArray(coordinates) &&
    coordinates.length > 0
      ? coordinates.length
      : null
  return count === null ? `${kind} · brak geometrii` : `${kind} · ${count} pkt`
}

/** Exact path-highlight map URL consumed by the map layer (Task 25). */
export function pathMapHref(options: {
  fromCityId: number
  toCityId: number
  maxHops: number
  pathIndex: number
}): string {
  const { fromCityId, toCityId, maxHops, pathIndex } = options
  return `/map?layers=path-highlight&pathFrom=${fromCityId}&pathTo=${toCityId}&pathMinHops=${maxHops}&pathIndex=${pathIndex}`
}
