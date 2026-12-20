import type { GeoPoint } from '@/types/api'

import type { MapFeatureSummary } from './mapFeatureDetails'
import type { MapSnapshotOptions } from './mapSnapshot'

export type { MapFeatureSummary } from './mapFeatureDetails'
export type { MapSnapshotOptions } from './mapSnapshot'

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
  captureSnapshot(options: MapSnapshotOptions): Promise<Blob>
}

let activeHandle: Partial<MapHandle> | null = null
let detachViewportBridge: (() => void) | null = null

/**
 * Module-level listeners let panels subscribe before the map handle exists
 * (e.g. a freshly mounted route). The registry stays live across handle
 * replacement instead of snapshotting the handle at subscription time.
 */
const viewportListeners = new Set<() => void>()

function notifyViewportListeners(): void {
  for (const listener of [...viewportListeners]) {
    listener()
  }
}

function bridgeViewportSubscription(): void {
  detachViewportBridge?.()
  detachViewportBridge = null

  if (
    activeHandle?.subscribeViewport &&
    viewportListeners.size > 0
  ) {
    detachViewportBridge =
      activeHandle.subscribeViewport(notifyViewportListeners) ?? null
  }
}

export function registerMapHandle(
  handle: Partial<MapHandle> | null,
): void {
  activeHandle = handle
  bridgeViewportSubscription()
  if (handle) {
    notifyViewportListeners()
  }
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

export function captureSnapshot(
  options: MapSnapshotOptions,
): Promise<Blob> {
  if (!activeHandle?.captureSnapshot) {
    return Promise.reject(new Error('Mapa nie jest gotowa do zapisu.'))
  }

  return activeHandle.captureSnapshot(options)
}

/** Notify the listener when the viewport or rendered sources settle. */
export function subscribeViewport(listener: () => void): () => void {
  viewportListeners.add(listener)
  if (viewportListeners.size === 1) {
    bridgeViewportSubscription()
  }

  return () => {
    viewportListeners.delete(listener)
    if (viewportListeners.size === 0) {
      detachViewportBridge?.()
      detachViewportBridge = null
    }
  }
}
