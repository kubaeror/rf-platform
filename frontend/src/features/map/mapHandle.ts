import type { GeoPoint } from '@/types/api'

import type { MapFeatureSummary } from './mapFeatureDetails'

export type { MapFeatureSummary } from './mapFeatureDetails'

/**
 * Imperative map surface shared by the routed map page and the floating
 * panels/popovers. The map lives in the routed page while selection/details
 * live in overlays, so the page registers its handle here instead of
 * prop-drilling through the shell.
 */
export interface MapHandle {
  flyTo(point: GeoPoint, zoom?: number): void
  zoomIn(): void
  zoomOut(): void
  resetNorth(): void
  queryVisibleFeatures(): MapFeatureSummary[]
  subscribeViewport(listener: () => void): () => void
}

let activeHandle: Partial<MapHandle> | null = null

export function registerMapHandle(
  handle: Partial<MapHandle> | null,
): void {
  activeHandle = handle
}

export function flyTo(point: GeoPoint, zoom = 12): void {
  activeHandle?.flyTo?.(point, zoom)
}

export function flyToStation(point: GeoPoint, zoom = 14): void {
  activeHandle?.flyTo?.(point, zoom)
}

export function zoomIn(): void {
  activeHandle?.zoomIn?.()
}

export function zoomOut(): void {
  activeHandle?.zoomOut?.()
}

export function resetNorth(): void {
  activeHandle?.resetNorth?.()
}

export function queryVisibleFeatures(): MapFeatureSummary[] {
  return activeHandle?.queryVisibleFeatures?.() ?? []
}

/** Notify the listener when the viewport or rendered sources settle. */
export function subscribeViewport(listener: () => void): () => void {
  if (!activeHandle?.subscribeViewport) {
    return () => {}
  }

  return activeHandle.subscribeViewport(listener)
}
