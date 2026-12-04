import { describe, expect, it } from 'vitest'

import type { AirQualityStationDetail } from '@/types/api'

import {
  AIR_QUALITY_ATTRIBUTION,
  AIR_QUALITY_CATEGORIES,
  AIR_QUALITY_COLORS,
  AIR_QUALITY_COLOR_EXPRESSION,
  AIR_QUALITY_LICENSE,
  AIR_QUALITY_MISSING_COLOR,
  AIR_QUALITY_PROCESSED_NOTE,
  AIR_QUALITY_SOURCE_URL,
  airQualityCategoryLabel,
  airQualityColor,
  airQualityPopupHtml,
  formatAirQualityObservedAt,
} from './airQuality'

const OBSERVED_AT_EPOCH = 1_764_840_000 // 2025-12-04T09:20:00Z

function makeDetail(
  overrides: Partial<AirQualityStationDetail> = {},
): AirQualityStationDetail {
  return {
    station: {
      id: '11111111-1111-4111-8111-111111111111',
      source_key: 'GIOS',
      external_id: '52',
      name: 'Warszawa Krucza',
      city: 'Warszawa',
      voivodeship: 'mazowieckie',
      lat: 52.2297,
      lon: 21.0067,
      location_precision: 'EXACT',
      license: AIR_QUALITY_LICENSE,
      attribution: AIR_QUALITY_ATTRIBUTION,
      aqi: 3,
      category: 'Dostateczny',
      observed_at: '2025-12-04T09:20:00Z',
      stale: false,
    },
    current: [
      {
        variable: 'aqi',
        value: 3,
        unit: 'index',
        observed_at: '2025-12-04T09:20:00Z',
        fetched_at: '2025-12-04T09:25:00Z',
        quality: 'OK',
        category: 'Dostateczny',
        critical: 'PM10',
      },
      {
        variable: 'aqi_pm10',
        value: 2,
        unit: 'index',
        observed_at: '2025-12-04T09:20:00Z',
        fetched_at: '2025-12-04T09:25:00Z',
        quality: 'OK',
        category: 'Umiarkowany',
        critical: null,
      },
      {
        variable: 'aqi_pm2_5',
        value: 3,
        unit: 'index',
        observed_at: '2025-12-04T09:20:00Z',
        fetched_at: '2025-12-04T09:25:00Z',
        quality: 'OK',
        category: 'Dostateczny',
        critical: null,
      },
      {
        variable: 'aqi_o3',
        value: null,
        unit: 'index',
        observed_at: null,
        fetched_at: '2025-12-04T09:25:00Z',
        quality: 'MISSING',
        category: null,
        critical: null,
      },
    ],
    ...overrides,
  }
}

describe('air-quality constants', () => {
  it('uses the exact GIOŚ attribution, CC BY 4.0 and source link', () => {
    expect(AIR_QUALITY_ATTRIBUTION).toBe('Źródło danych: GIOŚ - EKOINFONET')
    expect(AIR_QUALITY_LICENSE).toBe('CC BY 4.0')
    expect(AIR_QUALITY_SOURCE_URL).toBe('https://powietrze.gios.gov.pl/')
    expect(AIR_QUALITY_PROCESSED_NOTE).toMatch(/przetworzone i zagregowane/i)
  })

  it('maps the six AQI colours and a grey missing value', () => {
    expect(AIR_QUALITY_CATEGORIES).toEqual([
      'Bardzo dobry',
      'Dobry',
      'Umiarkowany',
      'Dostateczny',
      'Zły',
      'Bardzo zły',
    ])
    expect(AIR_QUALITY_COLORS).toEqual([
      '#22c55e',
      '#a3e635',
      '#facc15',
      '#fb923c',
      '#ef4444',
      '#a855f7',
    ])
    expect([0, 1, 2, 3, 4, 5].map((aqi) => airQualityColor(aqi))).toEqual(
      AIR_QUALITY_COLORS,
    )
    expect(airQualityColor(null)).toBe(AIR_QUALITY_MISSING_COLOR)
    expect(airQualityColor(undefined)).toBe(AIR_QUALITY_MISSING_COLOR)
    expect(AIR_QUALITY_MISSING_COLOR).toBe('#94a3b8')

    const expression = JSON.stringify(AIR_QUALITY_COLOR_EXPRESSION)
    for (const colour of AIR_QUALITY_COLORS) {
      expect(expression).toContain(colour)
    }
    expect(expression).toContain(AIR_QUALITY_MISSING_COLOR)
  })

  it('labels a missing index without inventing category zero', () => {
    expect(airQualityCategoryLabel('Umiarkowany', 2)).toBe('Umiarkowany')
    expect(airQualityCategoryLabel(null, 3)).toBe('Dostateczny')
    expect(airQualityCategoryLabel('Umiarkowany', 3)).toBe('Dostateczny')
    expect(airQualityCategoryLabel(null, null)).toBe('Brak danych')
  })

  it('converts MVT epoch seconds and JSON timestamps to source UTC time', () => {
    expect(formatAirQualityObservedAt(OBSERVED_AT_EPOCH)).toBe(
      '04.12.2025 09:20 UTC',
    )
    expect(formatAirQualityObservedAt('2025-12-04T09:20:00Z')).toBe(
      '04.12.2025 09:20 UTC',
    )
    expect(formatAirQualityObservedAt(null)).toBe('—')
    expect(formatAirQualityObservedAt('not-a-date')).toBe('—')
  })
})

describe('airQualityPopupHtml', () => {
  it('renders the station, city, AQI category, source time and attribution', () => {
    const html = airQualityPopupHtml({
      id: 'station-aq',
      name: 'Warszawa Krucza',
      city: 'Warszawa',
      aqi: 3,
      category: 'Dostateczny',
      observed_at: OBSERVED_AT_EPOCH,
    })

    expect(html).toContain('Warszawa Krucza')
    expect(html).toContain('Warszawa')
    expect(html).toContain('Dostateczny')
    expect(html).toContain('3')
    expect(html).toContain('04.12.2025 09:20 UTC')
    expect(html).toContain(AIR_QUALITY_ATTRIBUTION)
    expect(html).toContain(AIR_QUALITY_LICENSE)
    expect(html).toContain(AIR_QUALITY_PROCESSED_NOTE)
    expect(html).toContain(`href="${AIR_QUALITY_SOURCE_URL}"`)
    expect(html).not.toContain('Brak danych')
  })

  it('normalises a contradictory source category against the numeric AQI', () => {
    const html = airQualityPopupHtml({
      id: 'station-aq',
      name: 'Warszawa Krucza',
      city: 'Warszawa',
      aqi: 3,
      category: 'Umiarkowany',
      observed_at: OBSERVED_AT_EPOCH,
    })

    expect(html).toContain('Dostateczny (3)')
    expect(html).not.toContain('Umiarkowany')
  })

  it('adds present sub-index categories and skips missing ones', () => {
    const html = airQualityPopupHtml(
      {
        id: 'station-aq',
        name: 'Warszawa Krucza',
        city: 'Warszawa',
        aqi: 3,
        category: 'Dostateczny',
        observed_at: OBSERVED_AT_EPOCH,
      },
      makeDetail(),
    )

    expect(html).toContain('<dt>PM10</dt><dd>Umiarkowany (2)</dd>')
    expect(html).toContain('<dt>PM2,5</dt><dd>Dostateczny (3)</dd>')
    expect(html).not.toContain('<dt>O₃</dt>')
    expect(html).not.toContain('MISSING')
  })

  it('renders missing AQI as a grey no-data badge even with a source category', () => {
    const html = airQualityPopupHtml({
      id: 'station-aq',
      name: 'Gdańsk Wrzeszcz',
      city: 'Gdańsk',
      aqi: null,
      category: 'Brak indeksu',
      observed_at: null,
    })

    expect(html).toMatch(
      /data-aqi-missing="true"[^>]*>Brak danych<\/p>/,
    )
    expect(html).toContain(AIR_QUALITY_MISSING_COLOR)
    expect(html).toContain(AIR_QUALITY_ATTRIBUTION)
    expect(html).not.toContain('>Brak indeksu</p>')
    expect(html).not.toContain('>0<')
  })
})
