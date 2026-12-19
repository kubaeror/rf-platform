import type { StatusTone } from '@/components/data/status-badge'
import { EMPTY_VALUE } from '@/lib/format'
import { labelOf } from '@/lib/labels'
import type { NetworkSource } from '@/types/api'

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

export const NETWORK_TYPE_LABELS = {
  NETWORK: 'Sieć',
  ISP: 'Dostawca internetu',
  IXP: 'IXP',
  FACILITY_OPERATOR: 'Operator obiektu',
  CARRIER: 'Operator transmisji',
  OTHER: 'Inny',
} as const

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
