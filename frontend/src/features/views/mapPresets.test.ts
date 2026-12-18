import { describe, expect, it } from 'vitest'

import { mapHref } from '@/features/map/mapLinks'
import {
  isMapLayerKey,
  normalizeLayerKeys,
  parseMapSearch,
} from '@/features/map/mapSearch'

import { LAYER_PRESETS } from './mapPresets'

describe('LAYER_PRESETS', () => {
  it('defines the four curated presets with exact labels and layer keys', () => {
    expect(
      LAYER_PRESETS.map((preset) => ({
        key: preset.key,
        label: preset.label,
        layers: preset.layers,
      })),
    ).toEqual([
      { key: 'bts', label: 'BTS', layers: ['bts'] },
      {
        key: 'live',
        label: 'Live',
        layers: ['repeaters', 'sondes', 'websdrs'],
      },
      {
        key: 'open-data',
        label: 'Dane otwarte',
        layers: [
          'airports',
          'navaids',
          'broadcast-dab',
          'broadcast-dvb',
          'air-quality',
        ],
      },
      {
        key: 'radio',
        label: 'Radioamatorskie',
        layers: ['stations', 'repeaters', 'amateur-nodes', 'aprs'],
      },
    ])
  })

  it('uses only valid, unique MapLayerKey values', () => {
    const keys = LAYER_PRESETS.map((preset) => preset.key)
    expect(new Set(keys).size).toBe(keys.length)

    for (const preset of LAYER_PRESETS) {
      expect(preset.layers.length).toBeGreaterThan(0)
      for (const layer of preset.layers) {
        expect(isMapLayerKey(layer), `${preset.key}:${layer}`).toBe(true)
      }
      expect(new Set(preset.layers).size).toBe(preset.layers.length)
    }
  })

  it('applies each preset through mapHref and preserves the current asOf', () => {
    for (const preset of LAYER_PRESETS) {
      const href = mapHref({
        layers: preset.layers,
        asOf: '2026-09-30',
      })
      const parsed = parseMapSearch(href.split('?')[1] ?? '')

      expect(parsed.invalidKeys).toEqual([])
      expect(parsed.value.asOf).toBe('2026-09-30')
      expect(parsed.value.layers).toEqual(
        normalizeLayerKeys(preset.layers),
      )
    }
  })

  it('omits as_of when the map is live', () => {
    expect(mapHref({ layers: ['bts'], asOf: null })).toBe('/map?layers=bts')
  })
})
