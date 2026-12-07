import { createExpression } from '@maplibre/maplibre-gl-style-spec'
import { describe, expect, it } from 'vitest'

import { EMPTY_VALUE } from '@/lib/format'

import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_DEFAULT_BBOX,
  CELLS_EMPTY_AREA,
  CELLS_EMPTY_POLAND,
  CELLS_EXTERNAL_URL,
  CELLS_LAYER_LABEL,
  CELLS_LAYER_MIN_ZOOM,
  CELLS_LICENSE,
  CELLS_RADIOS,
  CELLS_SCOPE_NOTE,
  CELLS_ZOOM_NOTE,
  CELL_RADIO_COLORS,
  CELL_RADIO_COLOR_EXPRESSION,
  CELL_RADIO_LEGEND,
  CELL_RADIO_RADIUS_EXPRESSION,
  cellRadioLabel,
  cellSitePopupHtml,
  cellsBboxOrDefault,
  emptyCellsMessage,
  formatCellCoordinates,
  formatCellNumber,
} from './cells'

describe('OpenCelliD constants', () => {
  it('keeps the exact CC BY-SA 4.0 attribution and estimated scope', () => {
    expect(CELLS_LICENSE).toBe('CC BY-SA 4.0')
    expect(CELLS_ATTRIBUTION).toBe(
      'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.',
    )
    expect(CELLS_ATTRIBUTION).toContain('MCC 260')
    expect(CELLS_ATTRIBUTION).toContain('CC BY-SA 4.0')
    expect(CELLS_LAYER_LABEL).toBe('Stacje bazowe (OpenCelliD)')
    expect(CELLS_LAYER_MIN_ZOOM).toBe(10)
    expect(CELLS_EXTERNAL_URL).toBe('https://opencellid.org/')
    expect(CELLS_ZOOM_NOTE).toContain(`poziomu zbliżenia ${CELLS_LAYER_MIN_ZOOM}`)
    expect(CELLS_SCOPE_NOTE).toContain('MCC 260')
    expect(CELLS_SCOPE_NOTE).toContain('nie jest pełnym globalnym inwentarzem')
    expect(CELLS_APPROXIMATE_NOTE).toContain('Pozycja szacowana')
  })

  it('defaults to Poland and keeps the current map bbox when it is present', () => {
    expect(CELLS_DEFAULT_BBOX).toBe('14.1,49,24.2,54.9')
    expect(cellsBboxOrDefault('')).toBe(CELLS_DEFAULT_BBOX)
    expect(cellsBboxOrDefault(null)).toBe(CELLS_DEFAULT_BBOX)
    expect(cellsBboxOrDefault(undefined)).toBe(CELLS_DEFAULT_BBOX)
    expect(cellsBboxOrDefault(' 19.8,50,20.1,50.1 ')).toBe(
      '19.8,50,20.1,50.1',
    )
  })

  it('distinguishes an empty visible area from a worker that never ran', () => {
    expect(emptyCellsMessage(false, CELLS_DEFAULT_BBOX)).toBe(
      CELLS_EMPTY_POLAND,
    )
    expect(emptyCellsMessage(true, '')).toBe(
      'Brak wyników spełniających wybrane filtry.',
    )
    expect(emptyCellsMessage(false, '20,40,21,41')).toBe(CELLS_EMPTY_AREA)
    expect(emptyCellsMessage(true, '20,40,21,41')).toBe(CELLS_EMPTY_AREA)
  })

  it('varies the radius by radio to avoid colour-only encoding', () => {
    const radius = JSON.stringify(CELL_RADIO_RADIUS_EXPRESSION)
    expect(radius).toContain('"match"')
    expect(radius).toContain('"radio"')
    for (const radio of CELLS_RADIOS) {
      expect(radius).toContain(radio)
    }
    expect(radius).toContain('1.6')
  })
})

describe('OpenCelliD radio helpers', () => {
  it('lists only the radios accepted by the API', () => {
    expect(CELLS_RADIOS).toEqual(['GSM', 'UMTS', 'LTE', 'NR', 'CDMA'])
    expect(cellRadioLabel('NR')).toBe('5G NR')
    expect(cellRadioLabel('LTE')).toBe('LTE')
    expect(cellRadioLabel(null)).toBe(EMPTY_VALUE)
  })

  it('covers every radio with a unique colour and a compilable expression', () => {
    expect(new Set(Object.values(CELL_RADIO_COLORS)).size).toBe(
      CELLS_RADIOS.length + 1,
    )
    expect(CELL_RADIO_LEGEND.map((entry) => entry.radio)).toEqual(CELLS_RADIOS)

    for (const entry of CELL_RADIO_LEGEND) {
      expect(entry.color).toBe(CELL_RADIO_COLORS[entry.radio])
      expect(CELL_RADIO_COLOR_EXPRESSION).toContain(entry.color)
      expect(CELL_RADIO_COLOR_EXPRESSION).toContain(entry.radio)
    }

    const compiled = createExpression(
      CELL_RADIO_COLOR_EXPRESSION,
      'circle-color',
    )
    expect(compiled.result).toBe('success')
  })
})

describe('OpenCelliD formatting', () => {
  it('keeps cell identifiers as plain numbers and avoids fake coordinates', () => {
    expect(formatCellNumber(123456)).toBe('123456')
    expect(formatCellNumber('7')).toBe('7')
    expect(formatCellNumber(0)).toBe('0')
    expect(formatCellNumber(null)).toBe(EMPTY_VALUE)
    expect(formatCellNumber('abc')).toBe(EMPTY_VALUE)
    expect(formatCellCoordinates(52.2297, 21.0122)).toBe('52.23, 21.01')
    expect(formatCellCoordinates(null, 21.0122)).toBe(EMPTY_VALUE)
    expect(formatCellCoordinates(52.2297, null)).toBe(EMPTY_VALUE)
    expect(formatCellCoordinates(Number.NaN, 21.0122)).toBe(EMPTY_VALUE)
  })
})

describe('cellSitePopupHtml', () => {
  it('reads every MVT field and links the public OpenCelliD site', () => {
    const html = cellSitePopupHtml({
      cell_id: 123456,
      external_id: 'LTE:260:6:123:456',
      radio: 'LTE',
      mcc: 260,
      mnc: 6,
      lac: 123,
      range_m: 1500,
      samples: 42,
    })

    expect(html).toContain('<dt>Radio</dt><dd>LTE</dd>')
    expect(html).toContain('<dt>MCC</dt><dd>260</dd>')
    expect(html).toContain('<dt>MNC</dt><dd>6</dd>')
    expect(html).toContain('<dt>LAC</dt><dd>123</dd>')
    expect(html).toContain('<dt>CID</dt><dd>123456</dd>')
    expect(html).toContain('<dt>Zasięg</dt><dd>1500 m</dd>')
    expect(html).toContain('<dt>Próbki</dt><dd>42</dd>')
    expect(html).toContain('href="https://opencellid.org/"')
    expect(html).toContain('target="_blank"')
    expect(html).toContain('rel="noopener noreferrer"')
    expect(html).toContain(CELLS_APPROXIMATE_NOTE)
    expect(html).toContain('Pozycja szacowana')
    expect(html).toContain(CELLS_ATTRIBUTION)
    expect(html).toContain(CELLS_SCOPE_NOTE)
    expect(html).not.toContain('raw')
  })

  it('hides absent optional values instead of inventing them', () => {
    const html = cellSitePopupHtml({
      cell_id: 7,
      radio: 'GSM',
      mcc: 260,
      mnc: null,
      lac: null,
      range_m: null,
      samples: null,
    })

    expect(html).toContain('<dt>Radio</dt><dd>GSM</dd>')
    expect(html).toContain('<dt>MCC</dt><dd>260</dd>')
    expect(html).toContain('<dt>CID</dt><dd>7</dd>')
    expect(html).not.toContain('<dt>MNC')
    expect(html).not.toContain('<dt>LAC')
    expect(html).not.toContain('<dt>Zasięg')
    expect(html).not.toContain('<dt>Próbki')
    expect(html).toContain(CELLS_APPROXIMATE_NOTE)
    expect(html).toContain(CELLS_ATTRIBUTION)
  })

  it('escapes tile values before interpolating them into HTML', () => {
    const html = cellSitePopupHtml({
      cell_id: 9,
      radio: '<script>alert(1)</script>',
      mcc: 260,
      external_id: 'LTE:260:"6"',
    })

    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;')
    expect(html).toContain('&quot;6&quot;')
  })
})
