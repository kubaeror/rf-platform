import { keepPreviousData, useQuery } from '@tanstack/react-query'
import { useEffect, useState } from 'react'

import { apiFetch } from '@/lib/api'
import { EMPTY_VALUE } from '@/lib/format'
import type {
  EquipmentDetail,
  EquipmentResponse,
  ExternalOperatorsResponse,
  LorawanGatewayParams,
  LorawanGatewaysResponse,
  NumberingPlansResponse,
  SatellitesResponse,
} from '@/types/api'

/** Rows requested per page on every Open Data tab. */
export const OPEN_DATA_PAGE_SIZE = 50

/** Search and filter changes are only sent to the API after this pause. */
export const OPEN_DATA_SEARCH_DEBOUNCE_MS = 250

/** Every operator status written by the telecom-register worker. */
export const OPERATOR_STATUSES = ['active', 'removed'] as const

/**
 * Equipment statuses currently written by the register worker. The API accepts
 * free text because the source has no removal flag; this list only drives the
 * filter options, not validation.
 */
export const EQUIPMENT_STATUSES = ['aktualny'] as const

/** Every numbering category accepted by the database check constraint. */
export const NUMBERING_CATEGORIES = [
  'PSTN',
  'PLMN',
  'MNC',
  'NDSI',
  'AUS',
  'HESC',
  'NDIN',
  'NDS',
  'ISPC',
  'NSPC',
  'VOIP',
  'NRNP',
  'M2M',
  'ORVC',
] as const

/** CelesTrak group memberships exposed by the satellite list. */
export const SATELLITE_CATEGORIES = [
  'active',
  'amateur',
  'weather',
  'stations',
] as const

/** Satellite statuses written by the CelesTrak/SatNOGS workers. */
export const SATELLITE_STATUSES = [
  'IN_ORBIT',
  'FUTURE',
  'RE_ENTERED',
  'LAUNCH_FAILED',
  'UNKNOWN',
] as const

/** Attribution shown on every open-data tab. */
export const OPEN_DATA_ATTRIBUTION =
  'Urząd Komunikacji Elektronicznej (UKE)'

/** Satellite catalog attribution; SatNOGS data carries a share-alike licence. */
export const SATELLITE_ATTRIBUTION =
  'CelesTrak / Dr. T.S. Kelso · SatNOGS DB contributors / Libre Space Foundation'
export const SATELLITE_LICENSE = 'CC BY-SA 4.0 (SatNOGS); USSF GP public data (CelesTrak)'
export const SATELLITE_SOURCE_LABEL = 'CelesTrak GP + SatNOGS DB'

/** Fallback licence for the CC0 UKE registers (operators and numbering). */
export const OPEN_DATA_LICENSE = 'CC0 1.0'

/** The equipment register is published under CC BY 4.0, not CC0. */
export const EQUIPMENT_LICENSE = 'CC BY 4.0'

/** Source labels used in the provenance line. */
export const OPERATORS_SOURCE_LABEL =
  'UKE — rejestr przedsiębiorców telekomunikacyjnych'
export const EQUIPMENT_SOURCE_LABEL =
  'UKE — rejestr urządzeń niezlicencjonowanych'
export const NUMBERING_SOURCE_LABEL =
  'UKE — tablice zagospodarowania numeracji'

const OPERATOR_STATUS_LABELS: Record<string, string> = {
  active: 'Aktywny',
  removed: 'Usunięty',
}

/** Polish label for a telecom-operator status. */
export function operatorStatusLabel(status: string | null): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return OPERATOR_STATUS_LABELS[status] ?? status
}

/** Badge variant for a telecom-operator status. */
export function operatorStatusVariant(status: string | null) {
  if (status === 'active') {
    return 'success' as const
  }

  return status === 'removed' ? ('secondary' as const) : ('outline' as const)
}

const SATELLITE_STATUS_LABELS: Record<string, string> = {
  IN_ORBIT: 'Na orbicie',
  FUTURE: 'Przyszły',
  RE_ENTERED: 'Wrócił do atmosfery',
  LAUNCH_FAILED: 'Nieudany start',
  UNKNOWN: 'Nieznany',
}

/** Polish label for a satellite catalog status. */
export function satelliteStatusLabel(status: string | null): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return SATELLITE_STATUS_LABELS[status] ?? status
}

/** Badge variant for a satellite catalog status. */
export function satelliteStatusVariant(status: string | null) {
  if (status === 'IN_ORBIT') {
    return 'success' as const
  }

  return status === 'RE_ENTERED' || status === 'LAUNCH_FAILED'
    ? ('destructive' as const)
    : ('outline' as const)
}

const EQUIPMENT_STATUS_LABELS: Record<string, string> = {
  aktualny: 'Aktualny',
}

/** Polish label for an equipment-register status. */
export function equipmentStatusLabel(status: string | null): string {
  if (!status) {
    return EMPTY_VALUE
  }

  return EQUIPMENT_STATUS_LABELS[status] ?? status
}

/** Badge variant for an equipment-register status. */
export function equipmentStatusVariant(status: string | null) {
  return status === 'aktualny' ? ('success' as const) : ('outline' as const)
}

function primitiveLabel(value: unknown): string | null {
  if (typeof value === 'string') {
    return value
  }

  if (typeof value === 'number' || typeof value === 'boolean') {
    return String(value)
  }

  return null
}

/**
 * Render an opaque JSONB value from the operator register without assuming a
 * schema. Arrays of primitives become a compact comma-separated list; other
 * structures keep their JSON text so no source data is silently dropped.
 */
export function formatJsonSummary(value: unknown): string {
  if (value === null || value === undefined) {
    return EMPTY_VALUE
  }

  const primitive = primitiveLabel(value)
  if (primitive !== null) {
    return primitive || EMPTY_VALUE
  }

  if (Array.isArray(value)) {
    const parts = value
      .map((entry) => primitiveLabel(entry) ?? JSON.stringify(entry) ?? '')
      .filter((entry) => entry.length > 0)

    return parts.length > 0 ? parts.join(', ') : EMPTY_VALUE
  }

  const serialized = JSON.stringify(value)

  return serialized && serialized !== '{}' ? serialized : EMPTY_VALUE
}

/** Render an optional numeric detail (ERP or coordinate) without rounding. */
export function formatNumber(value: number | null | undefined): string {
  return value === null || value === undefined || !Number.isFinite(value)
    ? EMPTY_VALUE
    : String(value)
}

/** Debounce a text input before it becomes an API query. */
export function useDebouncedValue(
  value: string,
  delay = OPEN_DATA_SEARCH_DEBOUNCE_MS,
): string {
  const [debounced, setDebounced] = useState(value)

  useEffect(() => {
    if (value === debounced) {
      return
    }

    const timer = setTimeout(() => setDebounced(value), delay)

    return () => clearTimeout(timer)
  }, [debounced, delay, value])

  return debounced
}

export interface ExternalOperatorsParams {
  source?: string
  status?: string
  q?: string
  nip?: string
  limit?: number
  offset?: number
}

export interface EquipmentParams {
  source?: string
  status?: string
  q?: string
  limit?: number
  offset?: number
}

export interface NumberingPlansParams {
  category?: string
  provider?: string
  zone?: string
  q?: string
  limit?: number
  offset?: number
}

export interface SatellitesParams {
  q?: string
  category?: string
  status?: string
  freq_hz?: number
  limit?: number
  offset?: number
}

export type LorawanGatewaysParams = LorawanGatewayParams

/** Paginated telecom-operator register rows. */
export function useExternalOperators(params: ExternalOperatorsParams) {
  return useQuery<ExternalOperatorsResponse>({
    queryKey: ['open-data-operators', params],
    queryFn: ({ signal }) =>
      apiFetch<ExternalOperatorsResponse>('/api/v1/external-operators', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated unlicensed-equipment register rows. */
export function useEquipment(params: EquipmentParams) {
  return useQuery<EquipmentResponse>({
    queryKey: ['open-data-equipment', params],
    queryFn: ({ signal }) =>
      apiFetch<EquipmentResponse>('/api/v1/equipment', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** One equipment entry plus up to 500 station conditions. */
export function useEquipmentDetail(id: string | null) {
  return useQuery<EquipmentDetail>({
    queryKey: ['open-data-equipment-detail', id],
    queryFn: ({ signal }) =>
      apiFetch<EquipmentDetail>(
        `/api/v1/equipment/${encodeURIComponent(id ?? '')}`,
        { signal },
      ),
    enabled: id !== null,
  })
}

/** Paginated numbering-plan rows with raw number strings preserved. */
export function useNumberingPlans(params: NumberingPlansParams) {
  return useQuery<NumberingPlansResponse>({
    queryKey: ['open-data-numbering', params],
    queryFn: ({ signal }) =>
      apiFetch<NumberingPlansResponse>('/api/v1/numbering-plans', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/** Paginated satellite catalog rows with frequency and category filters. */
export function useSatellites(params: SatellitesParams) {
  return useQuery<SatellitesResponse>({
    queryKey: ['open-data-satellites', params],
    queryFn: ({ signal }) =>
      apiFetch<SatellitesResponse>('/api/v1/satellites', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}

/**
 * Paginated Packet Broker gateways. The API returns an empty page while the
 * source is disabled/pending, not an error.
 */
export function useLorawanGateways(params: LorawanGatewaysParams) {
  return useQuery<LorawanGatewaysResponse>({
    queryKey: ['open-data-lorawan', params],
    queryFn: ({ signal }) =>
      apiFetch<LorawanGatewaysResponse>('/api/v1/lorawan/gateways', {
        query: params,
        signal,
      }),
    placeholderData: keepPreviousData,
  })
}
