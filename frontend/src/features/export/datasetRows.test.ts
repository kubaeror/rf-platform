import { describe, expect, it } from 'vitest'

import type { ExportParam, ExportResource } from '@/types/api'

import {
  AQI_RANGE_ERROR,
  BBOX_FORMAT_ERROR,
  BBOX_ORDER_ERROR,
  BBOX_RANGE_ERROR,
  DATASET_FORMATS,
  DATASET_FORMAT_ACCEPT,
  DATASET_FORMAT_LABELS,
  DATE_ERROR,
  DATE_MIN_ERROR,
  NUMBER_ERROR,
  SINCE_RANGE_ERROR,
  formatLabel,
  isValidIsoDate,
  paramDescription,
  paramLabel,
  paramValueLabel,
  resourceDescription,
  validateBbox,
  validateParamValue,
} from './datasetRows'

function param(
  name: string,
  kind: ExportParam['kind'],
  values: string[] = [],
): ExportParam {
  return { name, kind, required: false, values }
}

function resource(key: string): ExportResource {
  return {
    key,
    label: key,
    formats: ['json', 'csv'],
    max_rows: 5000,
    default_rows: 1000,
    params: [],
    geometry: false,
    license: null,
    attribution: null,
    available: true,
    unavailable_reason: null,
  }
}

describe('datasetRows Polish labels and descriptions', () => {
  it('has labels and Accept headers for every dataset format', () => {
    for (const format of DATASET_FORMATS) {
      expect(DATASET_FORMAT_LABELS[format]).not.toBe('')
      expect(DATASET_FORMAT_ACCEPT[format]).toMatch(/^application\/|^text\//)
      expect(formatLabel(format)).toBe(DATASET_FORMAT_LABELS[format])
    }
    expect(formatLabel('xml')).toBe('XML')
  })

  it('provides Polish descriptions for every manifest resource', () => {
    for (const key of [
      'stations',
      'live-repeaters',
      'live-sondes',
      'live-aprs',
      'live-mesh',
      'web-sdrs',
      'open-data/operators',
      'open-data/equipment',
      'open-data/numbering',
      'open-data/dab',
      'open-data/dvb',
      'open-data/air-quality',
      'open-data/amateur',
      'open-data/maritime',
      'open-data/atlas',
      'satellites',
      'analytics/coverage',
    ]) {
      const description = resourceDescription(resource(key))
      expect(description, key).not.toBe('')
      expect(description, key).not.toContain(`Bezpieczne pola zasobu ${key}`)
      expect(description, key).toMatch(/[ąćęłńóśźżA-Za-z]/)
    }
    expect(resourceDescription(resource('future/resource'))).toContain(
      'future/resource',
    )
  })

  it('provides Polish param labels, hints, and value labels', () => {
    for (const name of ['bbox', 'q', 'as_of', 'aqi', 'since', 'limit']) {
      expect(paramLabel('stations', param(name, 'string')), name).not.toBe('')
    }
    expect(paramLabel('open-data/atlas', param('status', 'enum'))).toBe(
      'Status sondy',
    )
    expect(paramLabel('open-data/maritime', param('status', 'string'))).toBe(
      'Status prawny',
    )
    expect(paramDescription('stations', param('aqi', 'number'))).toContain(
      '0–5',
    )
    expect(paramDescription('stations', param('since', 'number'))).toContain(
      '1–48',
    )
    expect(paramDescription('live-mesh', param('status', 'enum'))).toContain(
      'Alias',
    )
    expect(paramValueLabel('open-data/operators', param('status', 'enum'), 'active')).toBe(
      'Aktywny',
    )
    expect(paramValueLabel('analytics/coverage', param('region', 'enum'), '14')).toBe(
      'mazowieckie',
    )
  })
})

describe('validateParamValue ranges and formats', () => {
  it('accepts AQI only as an integer 0..5', () => {
    const aqi = param('aqi', 'number')
    expect(validateParamValue(aqi, '')).toBeNull()
    expect(validateParamValue(aqi, '0')).toBeNull()
    expect(validateParamValue(aqi, '5')).toBeNull()
    expect(validateParamValue(aqi, '6')).toBe(AQI_RANGE_ERROR)
    expect(validateParamValue(aqi, '-1')).toBe(AQI_RANGE_ERROR)
    expect(validateParamValue(aqi, '1.5')).toBe(NUMBER_ERROR)
    expect(validateParamValue(aqi, 'abc')).toBe(NUMBER_ERROR)
  })

  it('accepts APRS since only as an integer 1..48', () => {
    const since = param('since', 'number')
    expect(validateParamValue(since, '')).toBeNull()
    expect(validateParamValue(since, '1')).toBeNull()
    expect(validateParamValue(since, '48')).toBeNull()
    expect(validateParamValue(since, '0')).toBe(SINCE_RANGE_ERROR)
    expect(validateParamValue(since, '49')).toBe(SINCE_RANGE_ERROR)
    expect(validateParamValue(since, '-5')).toBe(SINCE_RANGE_ERROR)
    expect(validateParamValue(since, '2.5')).toBe(NUMBER_ERROR)
  })

  it('validates dates and bbox strings with Polish messages', () => {
    expect(isValidIsoDate('2026-09-30')).toBe(true)
    expect(isValidIsoDate('2026-02-30')).toBe(false)
    expect(validateParamValue(param('as_of', 'date'), '2025-12-31')).toBe(
      DATE_MIN_ERROR,
    )
    expect(validateParamValue(param('as_of', 'date'), '2026-13-01')).toBe(
      DATE_ERROR,
    )
    expect(validateBbox('14,49,24.2,54.9')).toBeNull()
    expect(validateBbox('1,2,3')).toBe(BBOX_FORMAT_ERROR)
    expect(validateBbox('181,0,182,1')).toBe(BBOX_RANGE_ERROR)
    expect(validateBbox('20,50,10,55')).toBe(BBOX_ORDER_ERROR)
    expect(validateParamValue(param('bbox', 'bbox'), 'a,b,c,d')).toBe(
      BBOX_FORMAT_ERROR,
    )
  })
})
