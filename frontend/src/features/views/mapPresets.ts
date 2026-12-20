import type { MapLayerKey } from '@/features/map/mapSearch'

export interface LayerPreset {
  key: string
  label: string
  layers: MapLayerKey[]
}

/**
 * Curated layer presets applied from the map views menu. Every key must be a
 * valid `MapLayerKey`; the list is intentionally explicit and stable so links
 * and tests can rely on it.
 */
export const LAYER_PRESETS: LayerPreset[] = [
  { key: 'bts', label: 'BTS', layers: ['bts'] },
  { key: 'live', label: 'Live', layers: ['repeaters', 'sondes', 'websdrs'] },
  {
    key: 'open-data',
    label: 'Dane otwarte',
    layers: ['airports', 'navaids', 'broadcast-dab', 'broadcast-dvb', 'air-quality'],
  },
  {
    key: 'radio',
    label: 'Radioamatorskie',
    layers: ['stations', 'repeaters', 'amateur-nodes', 'aprs'],
  },
]
