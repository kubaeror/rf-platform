import { describe, expect, it } from 'vitest'

import {
  CELESTRAK_ATTRIBUTION,
  SATELLITE_POSITIONS_LAYER_LABEL,
  SATELLITE_POSITIONS_MIN_ZOOM,
  SATELLITE_POSITIONS_NOTE,
  satellitePositionPopupHtml,
  satellitePositionProperties,
} from './satellitePositions'

describe('satellite positions', () => {
  it('keeps the CelesTrak attribution, zoom floor and prediction caveat', () => {
    expect(CELESTRAK_ATTRIBUTION).toBe('CelesTrak / Dr. T.S. Kelso')
    expect(SATELLITE_POSITIONS_LAYER_LABEL).toBe('Pozycje satelitów (SGP4)')
    expect(SATELLITE_POSITIONS_MIN_ZOOM).toBe(4)
    expect(SATELLITE_POSITIONS_NOTE).toContain('SGP4')
    expect(SATELLITE_POSITIONS_NOTE).toContain('TLE')
  })

  it('renders the MVT fields and escapes untrusted names', () => {
    const html = satellitePositionPopupHtml({
      name: '<ISS & "ZARYA">',
      norad_cat_id: 25544,
      altitude_km: 420.4,
      velocity_km_s: 7.66,
      tle_age_hours: 1.5,
    })

    expect(html).toContain('&lt;ISS &amp; &quot;ZARYA&quot;&gt;')
    expect(html).not.toContain('<ISS')
    expect(html).toContain('<dt>NORAD</dt><dd>25544</dd>')
    expect(html).toContain('420')
    expect(html).toContain('km')
    expect(html).toContain('7,66 km/s')
    expect(html).toContain('1,5 h')
    expect(html).toContain('href="https://celestrak.org"')
    expect(html).toContain(CELESTRAK_ATTRIBUTION)
    expect(html).toContain(SATELLITE_POSITIONS_NOTE)
  })

  it('hides absent optional values instead of inventing them', () => {
    const html = satellitePositionPopupHtml({
      norad_cat_id: 25544,
      name: 'ISS',
      altitude_km: null,
      velocity_km_s: undefined,
      tle_age_hours: Number.NaN,
    })

    expect(html).not.toContain('Wysokość')
    expect(html).not.toContain('Prędkość')
    expect(html).not.toContain('Wiek TLE')
    expect(html).toContain('<dt>NORAD</dt><dd>25544</dd>')
  })

  it('pins the exact tile property allowlist', () => {
    expect(satellitePositionProperties()).toEqual([
      'norad_cat_id',
      'name',
      'altitude_km',
      'velocity_km_s',
      'tle_age_hours',
    ])
  })
})
