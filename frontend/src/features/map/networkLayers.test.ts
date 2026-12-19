import { describe, expect, it } from 'vitest'

import { getMapPalette, type MapPalette } from './mapPalette'
import {
  NETWORK_CITIES_MIN_ZOOM,
  NETWORK_CITY_BOUNDARIES_MIN_ZOOM,
  NETWORK_CITY_LABELS_MIN_ZOOM,
  NETWORK_CITY_LOCATION_WARNING,
  NETWORK_DATA_INCOMPLETE_NOTE,
  NETWORK_FACILITIES_MIN_ZOOM,
  NETWORK_GEOGRAPHIC_SOURCE_LINKS,
  NETWORK_GHSL_ATTRIBUTION,
  NETWORK_GISCO_ATTRIBUTION,
  NETWORK_GISCO_NONCOMMERCIAL_NOTE,
  NETWORK_IXPS_MIN_ZOOM,
  NETWORK_LAYER_LABELS,
  NETWORK_OSM_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_NOTE,
  NETWORK_PEERINGDB_ATTRIBUTION,
  NETWORK_PEERINGDB_AUP_URL,
  NETWORK_WIKIDATA_ATTRIBUTION,
  NETWORK_GEONAMES_ATTRIBUTION,
  networkLayerLegend,
} from './networkLayers'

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

describe('network map palette tokens', () => {
  it('provides distinct light and dark tokens with accessible background contrast', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const tokens = [
        palette.networkCity,
        palette.networkBoundary,
        palette.networkFacility,
        palette.networkIxp,
      ]

      expect(new Set(tokens).size).toBe(4)
      for (const token of tokens) {
        expect(token).toMatch(/^#[0-9a-f]{6}$/i)
        expect(contrastRatio(token, palette.background)).toBeGreaterThanOrEqual(3)
      }
    }

    const light = getMapPalette('light')
    const dark = getMapPalette('dark')
    expect(light.networkCity).not.toBe(dark.networkCity)
    expect(light.networkBoundary).not.toBe(dark.networkBoundary)
    expect(light.networkFacility).not.toBe(dark.networkFacility)
    expect(light.networkIxp).not.toBe(dark.networkIxp)
  })
})

describe('network layer metadata', () => {
  it('defines the exact catalog labels and zoom gates', () => {
    expect(NETWORK_LAYER_LABELS).toEqual({
      cities: 'Miasta — sieć',
      cityBoundaries: 'Granice miast / obszary miejskie',
      facilities: 'Centra danych i obiekty',
      ixps: 'Punkty wymiany (IXP)',
    })
    expect(NETWORK_CITIES_MIN_ZOOM).toBe(4)
    expect(NETWORK_CITY_BOUNDARIES_MIN_ZOOM).toBe(5)
    expect(NETWORK_FACILITIES_MIN_ZOOM).toBe(5)
    expect(NETWORK_IXPS_MIN_ZOOM).toBe(4)
    expect(NETWORK_CITY_LABELS_MIN_ZOOM).toBe(7)
    expect(NETWORK_CITY_LOCATION_WARNING).toBe(
      'Lokalizacja przybliżona — punkt miasta, nie dokładny adres obiektu.',
    )
    expect(NETWORK_DATA_INCOMPLETE_NOTE).toBe(
      'dane źródłowe mogą być niepełne',
    )
  })

  it('defines exact geographic and operator attribution copy and links', () => {
    expect(NETWORK_GEONAMES_ATTRIBUTION).toBe('© GeoNames (CC BY 4.0)')
    expect(NETWORK_GHSL_ATTRIBUTION).toBe(
      '© European Union, JRC — GHSL UCDB R2024A (CC BY 4.0)',
    )
    expect(NETWORK_OSM_ATTRIBUTION).toBe(
      '© OpenStreetMap contributors (ODbL)',
    )
    expect(NETWORK_GISCO_ATTRIBUTION).toBe(
      '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
    )
    expect(NETWORK_GISCO_NONCOMMERCIAL_NOTE).toMatch(/niekomercyjn/i)
    expect(NETWORK_PEERINGDB_ATTRIBUTION).toBe('PeeringDB')
    expect(NETWORK_PEERINGDB_AUP_URL).toBe('https://www.peeringdb.com/aup')
    expect(NETWORK_PEERINGDB_AUP_NOTE).toBe(
      'AUP: użycie badawcze/niekomercyjne, bez bulk pass-on; pełna atrybucja',
    )
    expect(NETWORK_WIKIDATA_ATTRIBUTION).toBe('Wikidata (CC0)')

    expect(NETWORK_GEOGRAPHIC_SOURCE_LINKS).toEqual({
      geonames: 'https://www.geonames.org/',
      ghsl: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
      osm: 'https://www.openstreetmap.org/copyright',
      gisco:
        'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
    })
  })
})

describe('networkLayerLegend', () => {
  it('maps every legend swatch to the active palette token', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette: MapPalette = getMapPalette(theme)
      const sections = networkLayerLegend(palette)

      expect(sections.map((section) => section.key)).toEqual([
        'cities',
        'cityBoundaries',
        'facilities',
        'ixps',
      ])

      const byKey = Object.fromEntries(
        sections.map((section) => [section.key, section]),
      )
      expect(byKey.cities?.title).toBe('Miasta — sieć')
      expect(byKey.cityBoundaries?.title).toBe(
        'Granice miast / obszary miejskie',
      )
      expect(byKey.facilities?.title).toBe('Centra danych i obiekty')
      expect(byKey.ixps?.title).toBe('Punkty wymiany (IXP)')

      expect(byKey.cities?.items.every((item) => item.swatch === palette.networkCity)).toBe(true)
      expect(
        byKey.cityBoundaries?.items.every(
          (item) => item.swatch === palette.networkBoundary,
        ),
      ).toBe(true)
      expect(
        byKey.facilities?.items.every(
          (item) => item.swatch === palette.networkFacility,
        ),
      ).toBe(true)
      expect(
        byKey.ixps?.items.every((item) => item.swatch === palette.networkIxp),
      ).toBe(true)

      for (const section of sections) {
        expect(section.items.length).toBeGreaterThan(0)
        for (const item of section.items) {
          expect(item.label.trim()).not.toBe('')
        }
        expect(section.testId).toMatch(/^network-.+-legend$/)
      }
    }
  })

  it('defaults to the light palette when called without arguments', () => {
    expect(networkLayerLegend()).toEqual(
      networkLayerLegend(getMapPalette('light')),
    )
  })

  it('explains city sizes, boundary type opacity and zoom gates in the notes', () => {
    const text = networkLayerLegend()
      .flatMap((section) => [...section.notes, ...section.items.map((item) => item.label)])
      .join(' ')

    expect(text).toContain('populacj')
    expect(text).toContain('obiekt')
    expect(text).toContain('typu granicy')
    expect(text).toContain('Granica administracyjna')
    expect(text).toContain('Obszar miejski')
    expect(text).toContain('Obszar metropolitalny')
    expect(text).toContain('Gmina')
    for (const rawCode of [
      'ADMIN',
      'URBAN_AREA',
      'METRO',
      'MUNICIPALITY',
    ]) {
      expect(text).not.toContain(rawCode)
    }
    expect(text).toContain('7')
    expect(text).toContain('5')
    expect(text).toContain('4')
  })
})
