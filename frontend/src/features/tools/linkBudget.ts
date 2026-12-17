/**
 * Free-space link-budget math mirrored from
 * `backend/crates/rf-engine/src/propagation.rs`.
 *
 * Keep these formulas and constants in lockstep with the Rust engine: the
 * scanner, LOS endpoint, and the client-side toolbox must produce the same
 * numbers for the same inputs.
 */

import type { Audibility } from '@/types/api'

/** Extra path loss below sensitivity that still counts as marginal reception. */
export const MARGINAL_MARGIN_DB = 6.0

/**
 * Free-space path loss in dB for a distance in kilometres and a frequency in
 * hertz: `20*log10(distance_km) + 20*log10(freq_mhz) + 32.44`.
 */
export function fsplDb(distanceKm: number, freqHz: number): number {
  const freqMhz = freqHz / 1_000_000

  return 20 * Math.log10(distanceKm) + 20 * Math.log10(freqMhz) + 32.44
}

/**
 * Convert ERP in dBW to EIRP in dBm. A half-wave dipole has 2.15 dB gain over
 * an isotropic radiator and dBW→dBm adds 30 dB.
 */
export function erpDbwToEirpDbm(erpDbw: number): number {
  return erpDbw + 32.15
}

export interface ReceivedPowerInput {
  eirpDbm: number
  distanceKm: number
  freqHz: number
  gainDbi: number
  lossDb: number
}

/** Received power in dBm: EIRP − FSPL + receive gain − feedline loss. */
export function receivedPowerDbm({
  eirpDbm,
  distanceKm,
  freqHz,
  gainDbi,
  lossDb,
}: ReceivedPowerInput): number {
  return eirpDbm - fsplDb(distanceKm, freqHz) + gainDbi - lossDb
}

/**
 * Classify received power against receiver sensitivity: audible at or above
 * sensitivity, marginal down to 6 dB below, and out of range beyond that.
 */
export function classifyAudibility(
  receivedDbm: number,
  sensitivityDbm: number,
): Audibility {
  if (receivedDbm >= sensitivityDbm) {
    return 'AUDIBLE'
  }
  if (receivedDbm >= sensitivityDbm - MARGINAL_MARGIN_DB) {
    return 'MARGINAL'
  }

  return 'OUT_OF_RANGE'
}
