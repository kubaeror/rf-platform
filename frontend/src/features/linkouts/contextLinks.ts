import { safeExternalUrl } from '@/lib/format'

/**
 * External map/context link-outs for a WGS84 point. The URLs use the public
 * services already inventoried in `externalSources.ts` (plus SOTLAS, GPSJam
 * and OpenStreetMap map views). Nothing here performs a network request: the
 * UI only opens links in a new tab with `noopener noreferrer`.
 */
export interface ContextLinkPoint {
  lat: number
  lon: number
  zoom?: number
}

export interface ContextLink {
  id: string
  label: string
  url: string
}

export const CONTEXT_LINK_MIN_ZOOM = 3
export const CONTEXT_LINK_MAX_ZOOM = 18
export const CONTEXT_LINK_DEFAULT_ZOOM = 10

function isValidPoint(lat: number, lon: number): boolean {
  return (
    Number.isFinite(lat) &&
    Number.isFinite(lon) &&
    lat >= -90 &&
    lat <= 90 &&
    lon >= -180 &&
    lon <= 180
  )
}

function normalizeZoom(zoom: number | undefined): number {
  if (typeof zoom !== 'number' || !Number.isFinite(zoom)) {
    return CONTEXT_LINK_DEFAULT_ZOOM
  }

  return Math.min(
    CONTEXT_LINK_MAX_ZOOM,
    Math.max(CONTEXT_LINK_MIN_ZOOM, Math.round(zoom)),
  )
}

function coordinateSearch(
  lat: number,
  lon: number,
  zoom: number,
): string {
  const params = new URLSearchParams()
  params.set('lat', lat.toFixed(5))
  params.set('lon', lon.toFixed(5))
  params.set('z', String(zoom))

  return params.toString()
}

function buildContextLinks(
  lat: number,
  lon: number,
  zoom: number,
): ContextLink[] {
  const latText = lat.toFixed(5)
  const lonText = lon.toFixed(5)
  const gpsjamParams = coordinateSearch(lat, lon, zoom)
  const osmParams = new URLSearchParams()
  osmParams.set('mlat', latText)
  osmParams.set('mlon', lonText)

  return [
    {
      id: 'gpsjam',
      label: 'GPSJam — zakłócenia GNSS',
      url: `https://gpsjam.org/?${gpsjamParams}`,
    },
    {
      id: 'osm',
      label: 'OpenStreetMap',
      url:
        `https://www.openstreetmap.org/?${osmParams.toString()}` +
        `#map=${zoom}/${latText}/${lonText}`,
    },
    {
      id: 'sota',
      label: 'SOTA / SOTLAS — szczyty',
      url: 'https://sotl.as/map',
    },
    {
      id: 'pota',
      label: 'POTA — parki',
      url: 'https://pota.app',
    },
    {
      id: 'iota',
      label: 'IOTA — wyspy',
      url: 'https://www.iota-world.org',
    },
    {
      id: 'hamqth',
      label: 'HamQTH — callbook',
      url: 'https://www.hamqth.com',
    },
    {
      id: 'qrz',
      label: 'QRZ — callbook',
      url: 'https://www.qrz.com',
    },
    {
      id: 'openaip',
      label: 'OpenAIP — lotnictwo',
      url: 'https://www.openaip.net',
    },
    {
      id: 'imgw',
      label: 'IMGW — pogoda i hydrologia',
      url: 'https://danepubliczne.imgw.pl',
    },
  ]
}

/**
 * Build safe https-only context links for a coordinate. Invalid or
 * out-of-range coordinates return an empty list; every emitted URL is
 * re-validated through `safeExternalUrl` and must use HTTPS.
 */
export function contextLinksForPoint(
  point: ContextLinkPoint | null | undefined,
): ContextLink[] {
  if (!point || !isValidPoint(point.lat, point.lon)) {
    return []
  }

  const zoom = normalizeZoom(point.zoom)
  const links = buildContextLinks(point.lat, point.lon, zoom)

  return links.flatMap((link) => {
    const safe = safeExternalUrl(link.url)
    if (!safe || !safe.startsWith('https://')) {
      return []
    }

    return [{ ...link, url: safe }]
  })
}
