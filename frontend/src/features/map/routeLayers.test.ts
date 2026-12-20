import { describe, expect, it } from 'vitest'

import { APPROXIMATE_ROUTE_WARNING } from '@/features/network/network'

import { getMapPalette } from './mapPalette'
import {
  NETWORK_LANDING_POINTS_MIN_ZOOM,
  NETWORK_ROUTES_MIN_ZOOM,
  OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
  ROUTE_APPROXIMATION_NOTE,
  ROUTE_EMODNET_ATTRIBUTION,
  ROUTE_EMODNET_LICENSE,
  ROUTE_EMODNET_TERMS_URL,
  ROUTE_LAYER_LABELS,
  ROUTE_OSM_ATTRIBUTION,
  ROUTE_OSM_URL,
  ROUTE_WIKIDATA_ATTRIBUTION,
  ROUTE_WIKIDATA_LICENSE,
  ROUTE_WIKIDATA_LICENSE_URL,
  routeLayerLegend,
} from './routeLayers'

function relativeLuminance(hex: string): number {
  const value = hex.replace('#', '')
  const channels = [0, 2, 4].map((offset) => {
    const channel = Number.parseInt(value.slice(offset, offset + 2), 16) / 255

    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4
  })

  return channels[0]! * 0.2126 + channels[1]! * 0.7152 + channels[2]! * 0.0722
}

function contrastRatio(first: string, second: string): number {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second))
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second))

  return (lighter + 0.05) / (darker + 0.05)
}

describe('route layer metadata', () => {
  it('uses the documented zoom gates and Polish layer labels', () => {
    expect(NETWORK_ROUTES_MIN_ZOOM).toBe(2)
    expect(NETWORK_LANDING_POINTS_MIN_ZOOM).toBe(4)
    expect(ROUTE_LAYER_LABELS).toEqual({
      fiberRoutes: 'Światłowody lądowe',
      submarineCables: 'Kable podmorskie',
      submarineLandings: 'Punkty lądowania kabli',
    })
  })

  it('documents the approximation warning and attribution sources', () => {
    expect(ROUTE_APPROXIMATION_NOTE).toContain('przerywan')
    expect(ROUTE_APPROXIMATION_NOTE).toContain('przybliżenie')
    expect(ROUTE_APPROXIMATION_NOTE).toContain('miasto–miasto')
    expect(ROUTE_OSM_ATTRIBUTION).toContain('OpenStreetMap')
    expect(ROUTE_OSM_ATTRIBUTION).toContain('ODbL')
    expect(ROUTE_OSM_URL).toBe('https://www.openstreetmap.org/copyright')
    expect(ROUTE_EMODNET_ATTRIBUTION).toContain('EMODnet')
    expect(ROUTE_EMODNET_ATTRIBUTION).toContain('originator')
    expect(ROUTE_EMODNET_LICENSE).toBe('CC BY 4.0')
    expect(ROUTE_EMODNET_TERMS_URL).toBe(
      'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
    )
    expect(ROUTE_WIKIDATA_ATTRIBUTION).toContain('Wikidata')
    expect(ROUTE_WIKIDATA_LICENSE).toBe('CC0')
    expect(ROUTE_WIKIDATA_LICENSE_URL).toBe(
      'https://www.wikidata.org/wiki/Wikidata:Licensing',
    )
    expect(OPEN_FIBRE_DATA_ATTRIBUTION_NOTE).toContain(
      'dane tylko po weryfikacji licencji konkretnego zbioru; brak danych w trybie pending',
    )
  })

  it('never names restricted or pending commercial sources in the route metadata', () => {
    const text = [
      ROUTE_APPROXIMATION_NOTE,
      ROUTE_OSM_ATTRIBUTION,
      ROUTE_EMODNET_ATTRIBUTION,
      ROUTE_WIKIDATA_ATTRIBUTION,
      OPEN_FIBRE_DATA_ATTRIBUTION_NOTE,
    ].join(' ')

    for (const forbidden of [
      'TeleGeography',
      'Infrapedia',
      'Submarine Networks',
      'ITU',
      'IX-F',
    ]) {
      expect(text).not.toContain(forbidden)
    }
  })
})

describe('route layer palette tokens', () => {
  it('provides distinct, valid light and dark tokens with background contrast', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const tokens = [
        palette.fiberRoute,
        palette.submarineCable,
        palette.landingPoint,
      ]

      for (const token of tokens) {
        expect(token).toMatch(/^#[0-9a-f]{6}$/i)
        expect(contrastRatio(token, palette.background)).toBeGreaterThanOrEqual(
          3,
        )
      }
      expect(new Set(tokens).size).toBe(3)
    }

    expect(getMapPalette('light').fiberRoute).not.toBe(
      getMapPalette('dark').fiberRoute,
    )
    expect(getMapPalette('light').submarineCable).not.toBe(
      getMapPalette('dark').submarineCable,
    )
    expect(getMapPalette('light').landingPoint).not.toBe(
      getMapPalette('dark').landingPoint,
    )
  })
})

describe('routeLayerLegend', () => {
  it('builds Polish legends for fiber, submarine cables and landing points', () => {
    const palette = getMapPalette('light')
    const sections = routeLayerLegend(palette)

    expect(sections.map((section) => section.key)).toEqual([
      'fiberRoutes',
      'submarineCables',
      'submarineLandings',
    ])
    expect(sections.map((section) => section.title)).toEqual([
      'Światłowody lądowe',
      'Kable podmorskie',
      'Punkty lądowania kabli',
    ])
    expect(sections.map((section) => section.testId)).toEqual([
      'fiber-routes-legend',
      'submarine-cables-legend',
      'submarine-landings-legend',
    ])

    const fiber = sections[0]!
    expect(fiber.items.map((item) => item.shape)).toEqual(['bar', 'dashed'])
    expect(fiber.items[0]?.swatch).toBe(palette.fiberRoute)
    expect(fiber.items[1]?.swatch).toBe(palette.fiberRoute)
    expect(fiber.items[0]?.label).toContain('ciągła')
    expect(fiber.items[1]?.label).toContain('przerywana')
    expect(fiber.notes.join(' ')).toContain(ROUTE_APPROXIMATION_NOTE)
    expect(fiber.notes.join(' ')).toContain(APPROXIMATE_ROUTE_WARNING)

    const submarine = sections[1]!
    expect(submarine.items.map((item) => item.shape)).toEqual(['bar', 'dashed'])
    expect(submarine.items[0]?.swatch).toBe(palette.submarineCable)
    expect(submarine.items[0]?.swatch).not.toBe(palette.fiberRoute)
    expect(submarine.notes.join(' ')).toContain(APPROXIMATE_ROUTE_WARNING)

    const landings = sections[2]!
    expect(landings.items[0]?.shape).toBe('dot')
    expect(landings.items[0]?.swatch).toBe(palette.landingPoint)
    expect(landings.items[0]?.swatch).not.toBe(palette.submarineCable)
    const landingText = [
      ...landings.items.map((item) => item.label),
      ...landings.notes,
    ].join(' ')
    for (const label of [
      'Dokładna publiczna',
      'Przybliżona',
      'Miasto',
      'Nieznana',
    ]) {
      expect(landingText).toContain(label)
    }
    for (const rawCode of [
      'EXACT_PUBLIC',
      'APPROXIMATE',
      'CITY',
      'UNKNOWN',
    ]) {
      expect(landingText).not.toContain(rawCode)
    }
    expect(landingText).toContain('Punkt zewnętrzny')
  })
})


describe('external landing styling metadata', () => {
  it('includes a distinct external landing swatch and label outside Europe', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      expect(palette.externalLanding).toMatch(/^#[0-9a-f]{6}$/i)
      expect(palette.externalLanding).not.toBe(palette.landingPoint)
      expect(
        contrastRatio(palette.externalLanding, palette.background),
      ).toBeGreaterThanOrEqual(3)
      const landings = routeLayerLegend(palette).find(
        (section) => section.key === 'submarineLandings',
      )!
      const external = landings.items.find((item) =>
        item.label.includes('Punkt zewnętrzny'),
      )
      expect(external).toMatchObject({
        label: 'Punkt zewnętrzny poza Europą',
        swatch: palette.externalLanding,
        shape: 'dot',
      })
    }
  })
})
