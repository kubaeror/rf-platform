import type { GeoPoint } from '@/types/api'

import type { MapHandle } from './MapView'

/**
 * The map lives in the routed page while the station detail lives in the
 * shell's side panel, so the page registers its imperative handle here and
 * the panel asks for a fly-to without prop-drilling through the shell.
 */
let activeHandle: MapHandle | null = null

export function registerMapHandle(handle: MapHandle | null): void {
  activeHandle = handle
}

export function flyTo(point: GeoPoint, zoom = 12): void {
  activeHandle?.flyTo(point, zoom)
}

export function flyToStation(point: GeoPoint, zoom = 14): void {
  activeHandle?.flyTo(point, zoom)
}
