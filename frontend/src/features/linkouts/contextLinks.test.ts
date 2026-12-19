import { describe, expect, it } from 'vitest'

import { safeExternalUrl } from '@/lib/format'

import {
  CONTEXT_LINK_DEFAULT_ZOOM,
  contextLinksForPoint,
} from './contextLinks'

describe('contextLinksForPoint', () => {
  const warwick = contextLinksForPoint({
    lat: 52.2297,
    lon: 21.0122,
    zoom: 11,
  })

  it('returns the documented Polish context links with HTTPS URLs only', () => {
    expect(warwick.map((link) => link.id)).toEqual([
      'gpsjam',
      'osm',
      'sota',
      'pota',
      'iota',
      'hamqth',
      'qrz',
      'openaip',
      'imgw',
    ])
    expect(warwick.map((link) => link.label)).toEqual([
      'GPSJam — zakłócenia GNSS',
      'OpenStreetMap',
      'SOTA / SOTLAS — szczyty',
      'POTA — parki',
      'IOTA — wyspy',
      'HamQTH — callbook',
      'QRZ — callbook',
      'OpenAIP — lotnictwo',
      'IMGW — pogoda i hydrologia',
    ])
    for (const link of warwick) {
      expect(link.url.startsWith('https://')).toBe(true)
      expect(safeExternalUrl(link.url)).toBe(link.url)
      expect(link.url).not.toMatch(/javascript:|data:|http:\/\//i)
    }
  })

  it('encodes coordinates and zoom into GPSJam and OSM templates', () => {
    expect(warwick[0]?.url).toBe(
      'https://gpsjam.org/?lat=52.22970&lon=21.01220&z=11',
    )
    expect(warwick[1]?.url).toBe(
      'https://www.openstreetmap.org/?mlat=52.22970&mlon=21.01220#map=11/52.22970/21.01220',
    )

    const southern = contextLinksForPoint({
      lat: -33.86882,
      lon: 151.20929,
      zoom: 12,
    })
    const search = new URL(southern[0]!.url).searchParams
    expect(search.get('lat')).toBe('-33.86882')
    expect(search.get('lon')).toBe('151.20929')
    expect(search.get('z')).toBe('12')
    expect(new URL(southern[1]!.url).searchParams.get('mlat')).toBe(
      '-33.86882',
    )
    expect(new URL(southern[1]!.url).searchParams.get('mlon')).toBe(
      '151.20929',
    )
    expect(southern[1]!.url).toContain('#map=12/-33.86882/151.20929')
  })

  it('uses sensible default zoom and clamps out-of-range zoom values', () => {
    const defaulted = contextLinksForPoint({ lat: 0, lon: 0 })
    expect(defaulted[0]?.url).toContain(
      `z=${CONTEXT_LINK_DEFAULT_ZOOM}`,
    )
    expect(contextLinksForPoint({ lat: 0, lon: 0, zoom: 99 })[0]?.url).toContain(
      'z=18',
    )
    expect(contextLinksForPoint({ lat: 0, lon: 0, zoom: 1 })[0]?.url).toContain(
      'z=3',
    )
    expect(
      contextLinksForPoint({ lat: 0, lon: 0, zoom: Number.NaN })[0]?.url,
    ).toContain(`z=${CONTEXT_LINK_DEFAULT_ZOOM}`)
  })

  it('returns no links for missing, invalid or out-of-range coordinates', () => {
    expect(contextLinksForPoint(null)).toEqual([])
    expect(contextLinksForPoint(undefined)).toEqual([])
    expect(contextLinksForPoint({ lat: Number.NaN, lon: 21 })).toEqual([])
    expect(contextLinksForPoint({ lat: 95, lon: 21 })).toEqual([])
    expect(contextLinksForPoint({ lat: 52, lon: -181 })).toEqual([])
    expect(contextLinksForPoint({ lat: 52, lon: Infinity })).toEqual([])
  })
})
