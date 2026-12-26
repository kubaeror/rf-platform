#!/usr/bin/env node
/**
 * Deterministic fixture server for Playwright app tests and Lighthouse CI.
 *
 * - Serves the built `frontend/dist` bundle with SPA history fallback.
 * - Injects runtime MapLibre style overrides so the map uses local fixture
 *   styles instead of external tile servers. The client honors these globals
 *   only when the bundle is built with `VITE_FIXTURE_MODE=true`
 *   (playwright.config.ts and run-lighthouse.mjs set it for fixture builds).
 * - Serves all `/api/v1/...` (and `/api/infra/v1/...`) endpoints used by the
 *   app with stable JSON data, fixture MVT tiles (one count cluster for
 *   `bts_clusters`, empty for other layers), and cookie-based fixture auth:
 *     - `rf_fixture_auth=admin` (or `user`) marks an authenticated session;
 *     - `/api/v1/auth/login` sets that cookie; without it `/auth/me` is 401.
 *
 * Usage: node scripts/fixtures/fixture-server.mjs [--port 4173] [--host 127.0.0.1]
 */
import { randomUUID } from 'node:crypto'
import { existsSync, readFileSync, statSync } from 'node:fs'
import { createServer } from 'node:http'
import { dirname, extname, join, normalize, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

import * as fixtures from './data.mjs'
import { canonicalizeFixturePrefix } from './network-prefix.mjs'

const HERE = dirname(fileURLToPath(import.meta.url))
const ROOT = resolve(HERE, '..', '..')
const DIST_DIR = join(ROOT, 'dist')

function parseArgs(argv) {
  const options = { port: 4173, host: '127.0.0.1' }

  for (let index = 0; index < argv.length; index += 1) {
    const arg = argv[index]
    const value = argv[index + 1]

    if (arg === '--port' && value) {
      options.port = Number(value)
      index += 1
    } else if (arg.startsWith('--port=')) {
      options.port = Number(arg.slice('--port='.length))
    } else if (arg === '--host' && value) {
      options.host = value
      index += 1
    } else if (arg.startsWith('--host=')) {
      options.host = arg.slice('--host='.length)
    }
  }

  if (process.env.PORT) {
    options.port = Number(process.env.PORT)
  }

  if (!Number.isInteger(options.port) || options.port <= 0) {
    throw new Error(`Invalid fixture server port: ${options.port}`)
  }

  return options
}

const options = parseArgs(process.argv.slice(2))
const origin = `http://${options.host}:${options.port}`
const DEBUG = process.env.FIXTURE_DEBUG === '1'

const MIME_TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.map': 'application/json; charset=utf-8',
  '.webmanifest': 'application/manifest+json; charset=utf-8',
}

function parseCookies(header = '') {
  const cookies = {}

  for (const part of header.split(';')) {
    const separator = part.indexOf('=')
    if (separator === -1) {
      continue
    }

    const name = part.slice(0, separator).trim()
    const value = part.slice(separator + 1).trim()
    if (name) {
      cookies[name] = decodeURIComponent(value)
    }
  }

  return cookies
}

function authUserFromRequest(request) {
  const cookies = parseCookies(request.headers.cookie)
  const role = cookies.rf_fixture_auth

  if (role === 'admin') {
    return fixtures.ADMIN_USER
  }
  if (role === 'user') {
    return fixtures.REGULAR_USER
  }

  return null
}

function sendJson(response, payload, status = 200, extraHeaders = {}) {
  const body = JSON.stringify(payload)
  response.writeHead(status, {
    'Content-Type': 'application/json; charset=utf-8',
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    ...extraHeaders,
  })
  response.end(body)
}

function sendError(response, status, code, message) {
  sendJson(response, { error: { code, message } }, status)
}

function sendNoContent(response, extraHeaders = {}) {
  response.writeHead(204, { 'Cache-Control': 'no-store', ...extraHeaders })
  response.end()
}

function readJsonBody(request) {
  return new Promise((resolveBody, reject) => {
    let raw = ''

    request.setEncoding('utf8')
    request.on('data', (chunk) => {
      raw += chunk
    })
    request.on('end', () => {
      if (!raw) {
        resolveBody({})
        return
      }

      try {
        resolveBody(JSON.parse(raw))
      } catch (error) {
        reject(error)
      }
    })
    request.on('error', reject)
  })
}

const EXPORT_TYPE_META = {
  geojson: { contentType: 'application/geo+json', extension: 'geojson' },
  csv: { contentType: 'text/csv; charset=utf-8', extension: 'csv' },
  kml: {
    contentType: 'application/vnd.google-earth.kml+xml',
    extension: 'kml',
  },
  gpx: { contentType: 'application/gpx+xml', extension: 'gpx' },
}

const EXPORT_BODIES = {
  stations: {
    geojson:
      '{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[21.0122,52.2297]},"properties":{"id":"station-1","station_name":"Warszawa RRL","callsign":"SP5ABC","station_kind":"FB","network_type":"RRL","source_type":"RRL","status":"ACTIVE","lat":52.2297,"lon":21.0122,"location_name":"Warszawa","location_precision":"EXACT","teryt_code":"146501","valid_to":"","data_quality":"HIGH"}}]}',
    csv: 'id,station_name,callsign,station_kind,network_type,source_type,status,lat,lon,location_name,location_precision,teryt_code,valid_to,data_quality\nstation-1,Warszawa RRL,SP5ABC,FB,RRL,RRL,ACTIVE,52.2297,21.0122,Warszawa,EXACT,146501,,HIGH\n',
    kml: '<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>Warszawa RRL</name><description>kind=FB; status=ACTIVE</description><Point><coordinates>21.0122,52.2297,0</coordinates></Point></Placemark></Document></kml>',
    gpx: '<?xml version="1.0" encoding="UTF-8"?><gpx version="1.1" creator="RF Platform" xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="52.2297" lon="21.0122"><name>Warszawa RRL</name><desc>kind=FB; status=ACTIVE</desc></wpt></gpx>',
  },
  repeaters: {
    geojson:
      '{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[21.0122,52.2297]},"properties":{"id":"repeater-1","callsign":"SP5E2E","name":"Warszawa","source_type":"BRANDMEISTER","freq_tx_hz":439375000,"freq_rx_hz":431775000,"mode":"DMR","status":"ONLINE","lat":52.2297,"lon":21.0122,"location_name":"Warszawa","last_seen_at":"2026-12-14T12:00:00Z"}}]}',
    csv: 'id,callsign,name,source_type,freq_tx_hz,freq_rx_hz,mode,status,lat,lon,location_name,last_seen_at\nrepeater-1,SP5E2E,Warszawa,BRANDMEISTER,439375000,431775000,DMR,ONLINE,52.2297,21.0122,Warszawa,2026-12-14T12:00:00Z\n',
    kml: '<?xml version="1.0" encoding="UTF-8"?><kml xmlns="http://www.opengis.net/kml/2.2"><Document><Placemark><name>Warszawa</name><description>mode=DMR; status=ONLINE; freq_tx_hz=439375000; freq_rx_hz=431775000</description><Point><coordinates>21.0122,52.2297,0</coordinates></Point></Placemark></Document></kml>',
    gpx: '<?xml version="1.0" encoding="UTF-8"?><gpx version="1.1" creator="RF Platform" xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="52.2297" lon="21.0122"><name>Warszawa</name><desc>mode=DMR; status=ONLINE; freq_tx_hz=439375000; freq_rx_hz=431775000</desc></wpt></gpx>',
  },
}

function sendExportFile(response, url, resource) {
  if (resource === 'repeaters' && url.searchParams.has('as_of')) {
    sendError(
      response,
      400,
      'bad_request',
      'as_of is not supported for live data',
    )
    return
  }

  const rawFormat = (url.searchParams.get('format') ?? '').trim()
  const format = rawFormat === '' ? 'geojson' : rawFormat
  const meta = EXPORT_TYPE_META[format]
  const body = EXPORT_BODIES[resource][format]

  if (!meta || !body) {
    sendError(
      response,
      400,
      'bad_request',
      'format must be one of geojson, csv, kml, gpx',
    )
    return
  }

  const asOf =
    resource === 'stations' ? (url.searchParams.get('as_of') ?? '').trim() : ''
  const filenameDate =
    /^\d{4}-\d{2}-\d{2}$/.test(asOf)
      ? asOf.replaceAll('-', '')
      : fixtures.FIXTURE_DATE.replaceAll('-', '')
  const filename = `rf-${resource}-${filenameDate}.${meta.extension}`

  response.writeHead(200, {
    'Content-Type': meta.contentType,
    'Content-Disposition': `attachment; filename="${filename}"`,
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
  })
  response.end(body)
}

const DATASET_SAMPLES = {
  stations: {
    items: [
      {
        id: 'station-1',
        station_name: 'Warszawa RRL',
        callsign: 'SP5ABC',
        station_kind: 'FB',
        network_type: 'RRL',
        source_type: 'RRL',
        status: 'ACTIVE',
        lat: '52.2297',
        lon: '21.0122',
        location_name: 'Warszawa',
        location_precision: 'EXACT',
        teryt_code: '146501',
        valid_to: '',
        data_quality: 'HIGH',
        license: 'CC BY 4.0',
        attribution: 'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
      },
    ],
    csv: 'id,station_name,callsign,station_kind,network_type,source_type,status,lat,lon,location_name,location_precision,teryt_code,valid_to,data_quality,license,attribution\nstation-1,Warszawa RRL,SP5ABC,FB,RRL,RRL,ACTIVE,52.2297,21.0122,Warszawa,EXACT,146501,,HIGH,CC BY 4.0,Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.\n',
  },
  'open-data/dab': {
    items: [
      {
        id: '42',
        source_key: 'UKE_DAB',
        external_id: 'DAB-42',
        name: 'Warszawa, al. Jana Pawła II 22',
        city: 'Warszawa',
        address: 'al. Jana Pawła II 22',
        voivodeship: 'mazowieckie',
        site_type: 'RTCN',
        height_amsl_m: '120.5',
        lat: '52.239',
        lon: '20.991',
        transmitter_count: '2',
        networks: 'MUXR3',
        blocks: '11A',
        license: 'CC BY 4.0',
        attribution: 'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.',
      },
    ],
    csv: 'id,source_key,external_id,name,city,address,voivodeship,site_type,height_amsl_m,lat,lon,transmitter_count,networks,blocks,license,attribution\n42,UKE_DAB,DAB-42,"Warszawa, al. Jana Pawła II 22",Warszawa,al. Jana Pawła II 22,mazowieckie,RTCN,120.5,52.239,20.991,2,MUXR3,11A,CC BY 4.0,"Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform."\n',
  },
  'open-data/operators': {
    items: [
      {
        id: 'op-1',
        source: 'UKE_TELECOM_OPERATORS',
        external_id: 'OP-1',
        name: 'Orange Polska S.A.',
        nip: '5261040828',
        legal_form: 'Spółka Akcyjna',
        region: 'mazowieckie',
        status: 'active',
        license: 'CC0 1.0',
        attribution: 'Urząd Komunikacji Elektronicznej',
      },
    ],
    csv: 'id,source,external_id,name,nip,legal_form,region,status,entry_date,removal_date,license,attribution,confidence,fetched_at\nop-1,UKE_TELECOM_OPERATORS,OP-1,Orange Polska S.A.,5261040828,Spółka Akcyjna,mazowieckie,active,2006-01-01,,CC0 1.0,Urząd Komunikacji Elektronicznej,HIGH,2026-12-14T12:00:00Z\n',
  },
  'live-repeaters': {
    items: [
      {
        id: 'repeater-1',
        callsign: 'SP5E2E',
        name: 'Warszawa',
        source_type: 'BRANDMEISTER',
        freq_tx_hz: '439375000',
        freq_rx_hz: '431775000',
        mode: 'DMR',
        status: 'ONLINE',
        lat: '52.2297',
        lon: '21.0122',
        location_name: 'Warszawa',
        last_seen_at: '2026-12-14T12:00:00Z',
        license: 'BrandMeister public data',
        attribution: 'Dane: BrandMeister (https://brandmeister.network/)',
      },
    ],
    csv: 'id,callsign,name,source_type,freq_tx_hz,freq_rx_hz,mode,status,lat,lon,location_name,last_seen_at,license,attribution\nrepeater-1,SP5E2E,Warszawa,BRANDMEISTER,439375000,431775000,DMR,ONLINE,52.2297,21.0122,Warszawa,2026-12-14T12:00:00Z,BrandMeister public data,Dane: BrandMeister (https://brandmeister.network/)\n',
  },
  satellites: {
    items: [
      {
        id: 'sat-1',
        norad_cat_id: 25544,
        name: 'ISS',
        alt_names: 'ZARYA',
        status: 'IN_ORBIT',
        categories: ['active', 'amateur'],
        tle_epoch: '2026-12-03T14:29:06Z',
        tle_age_hours: 120.5,
        active_transponder_count: 1,
        has_transponders: true,
        license: 'CelesTrak GP usage policy / SatNOGS DB CC BY-SA 4.0',
        attribution: 'CelesTrak / Dr. T.S. Kelso; SatNOGS DB contributors / Libre Space Foundation',
      },
    ],
    csv: 'id,norad_cat_id,name,alt_names,status,categories,tle_epoch,tle_age_hours,active_transponder_count,has_transponders,license,attribution\nsat-1,25544,ISS,ZARYA,IN_ORBIT,active; amateur,2026-12-03T14:29:06Z,120.5,1,true,CelesTrak GP usage policy / SatNOGS DB CC BY-SA 4.0,CelesTrak / Dr. T.S. Kelso; SatNOGS DB contributors / Libre Space Foundation\n',
  },
  'analytics/coverage': {
    items: [
      {
        section: 'totals',
        key: 'all',
        label: 'Razem',
        stations: 2,
        geolocated: 2,
        channels: 3,
        operators: 1,
        sources: 1,
        value: null,
        source: null,
        data_freshness: null,
        last_success_at: null,
        stale: null,
        license: 'CC BY 4.0',
        attribution: 'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
      },
    ],
    csv: 'section,key,label,stations,geolocated,channels,operators,sources,value,source,data_freshness,last_success_at,stale,license,attribution\ntotals,all,Razem,2,2,3,1,1,,,,,,CC BY 4.0,"Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform."\n',
  },
}

function datasetSample(resource) {
  if (DATASET_SAMPLES[resource]) {
    return DATASET_SAMPLES[resource]
  }
  return {
    items: [{ id: 'sample-1', name: `Przykładowy wiersz ${resource}` }],
    csv: `id,name\nsample-1,Przykładowy wiersz ${resource}\n`,
  }
}

function sendDatasetFile(response, url) {
  const resourceKey = (url.searchParams.get('resource') ?? '').trim()
  const resource = fixtures.exportManifest.resources.find(
    (candidate) => candidate.key === resourceKey,
  )
  if (!resourceKey || !resource) {
    sendError(response, 400, 'unknown_export_resource', 'unknown export resource')
    return
  }
  if (!resource.available) {
    sendError(
      response,
      409,
      'export_unavailable',
      resource.unavailable_reason ?? 'export unavailable',
    )
    return
  }
  if (resourceKey !== 'stations' && url.searchParams.has('as_of')) {
    sendError(response, 400, 'bad_request', 'as_of is not supported for this resource')
    return
  }
  const allowedKeys = new Set([
    'resource',
    'format',
    'limit',
    ...resource.params.map((param) => param.name),
  ])
  for (const key of url.searchParams.keys()) {
    if (!allowedKeys.has(key)) {
      sendError(response, 400, 'bad_request', `unknown query parameter: ${key}`)
      return
    }
  }
  const rawLimit = url.searchParams.get('limit')
  let limit = resource.default_rows
  if (rawLimit !== null) {
    if (!/^\d+$/.test(rawLimit.trim())) {
      sendError(response, 400, 'bad_request', 'limit must be between 1 and 5000')
      return
    }
    limit = Number(rawLimit)
    if (!Number.isInteger(limit) || limit < 1 || limit > resource.max_rows) {
      sendError(response, 400, 'bad_request', 'limit must be between 1 and 5000')
      return
    }
  }
  const rawFormat = (url.searchParams.get('format') ?? '').trim()
  const format = rawFormat === '' ? 'json' : rawFormat
  if (!resource.formats.includes(format)) {
    sendError(response, 400, 'bad_request', 'format is not supported for this resource')
    return
  }
  if (resourceKey === 'live-aprs') {
    const rawSince = url.searchParams.get('since')
    const trimmedSince = (rawSince ?? '').trim()
    if (trimmedSince !== '') {
      if (!/^[+-]?\d+$/.test(trimmedSince)) {
        sendError(response, 400, 'bad_request', 'since must be an integer')
        return
      }
      const since = Number(trimmedSince)
      if (!Number.isSafeInteger(since) || since < 1 || since > 48) {
        sendError(
          response,
          400,
          'bad_request',
          'since must be an integer between 1 and 48 hours',
        )
        return
      }
    }
  }
  const meta = {
    ...EXPORT_TYPE_META[format],
  }
  if (format === 'json') {
    meta.contentType = 'application/json; charset=utf-8'
    meta.extension = 'json'
  }
  if (!meta.contentType) {
    sendError(response, 400, 'bad_request', 'format is not supported for this resource')
    return
  }
  const sample = datasetSample(resourceKey)
  const items = format === 'json' ? sample.items.slice(0, limit) : []
  let body
  if (format === 'json') {
    body = JSON.stringify({
      resource: resourceKey,
      generated_at: fixtures.FIXTURE_NOW,
      row_count: items.length,
      limit,
      truncated: false,
      license: resource.license,
      attribution: resource.attribution,
      gated: false,
      items,
    })
  } else if (format === 'csv') {
    body = sample.csv
  } else if (format === 'geojson') {
    const first = sample.items[0] ?? {}
    body = JSON.stringify({
      type: 'FeatureCollection',
      features: [
        {
          type: 'Feature',
          geometry:
            first.lat && first.lon
              ? { type: 'Point', coordinates: [Number(first.lon), Number(first.lat)] }
              : null,
          properties: first,
        },
      ],
    })
  } else if (format === 'kml') {
    const first = sample.items[0] ?? {}
    body = `<?xml version="1.0" encoding="UTF-8"?>\n<kml xmlns="http://www.opengis.net/kml/2.2"><Document><name>RF Platform</name><Placemark><name>${first.name ?? resource.label}</name><description>${resource.attribution ?? ''}</description><Point><coordinates>${first.lon ?? ''},${first.lat ?? ''},0</coordinates></Point></Placemark></Document></kml>\n`
  } else {
    const first = sample.items[0] ?? {}
    body = `<?xml version="1.0" encoding="UTF-8"?>\n<gpx version="1.1" creator="RF Platform" xmlns="http://www.topografix.com/GPX/1/1"><wpt lat="${first.lat ?? ''}" lon="${first.lon ?? ''}"><name>${first.name ?? resource.label}</name><desc>${resource.attribution ?? ''}</desc></wpt></gpx>\n`
  }
  const asOf =
    resourceKey === 'stations' ? (url.searchParams.get('as_of') ?? '').trim() : ''
  const filenameDate =
    /^\d{4}-\d{2}-\d{2}$/.test(asOf)
      ? asOf.replaceAll('-', '')
      : fixtures.FIXTURE_DATE.replaceAll('-', '')
  const slug = resourceKey.replaceAll('/', '-')
  const filename = `rf-${slug}-${filenameDate}.${meta.extension}`
  response.writeHead(200, {
    'Content-Type': meta.contentType,
    'Content-Disposition': `attachment; filename="${filename}"`,
    'Content-Length': Buffer.byteLength(body),
    'Cache-Control': 'no-store',
    'X-Content-Type-Options': 'nosniff',
  })
  response.end(body)
}

class FixtureBadRequestError extends Error {}

/**
 * Pagination parity with the API `pagination()` helper: default 50, clamp
 * `limit` to 1..200, and reject non-numeric/negative/overflowing values.
 */
function filterPage(items, url) {
  const rawLimit = normalizedParam(url, 'limit')
  let limit = 50
  if (rawLimit !== null) {
    if (!/^\d+$/.test(rawLimit)) {
      throw new FixtureBadRequestError('limit must be a non-negative integer')
    }
    const parsedLimit = Number(rawLimit)
    if (!Number.isSafeInteger(parsedLimit) || parsedLimit > 4_294_967_295) {
      throw new FixtureBadRequestError('limit must be a non-negative integer')
    }
    limit = Math.min(200, Math.max(1, parsedLimit))
  }
  const rawOffset = normalizedParam(url, 'offset')
  let offset = 0
  if (rawOffset !== null) {
    if (!/^\d+$/.test(rawOffset)) {
      throw new FixtureBadRequestError(
        'offset must be a non-negative integer',
      )
    }
    const parsedOffset = Number(rawOffset)
    if (!Number.isSafeInteger(parsedOffset) || parsedOffset > 4_294_967_295) {
      throw new FixtureBadRequestError(
        'offset must be a non-negative integer',
      )
    }
    offset = parsedOffset
  }
  return fixtures.page(
    items.slice(offset, offset + limit),
    items.length,
    limit,
    offset,
  )
}

function repeatedParamName(url, names) {
  return names.find((name) => url.searchParams.getAll(name).length > 1) ?? null
}

function normalizedParam(url, name) {
  const raw = url.searchParams.get(name)
  if (raw === null) {
    return null
  }
  const trimmed = raw.trim()
  return trimmed === '' ? null : trimmed
}

const REQUEST_LOG_METHODS = [
  'GET',
  'POST',
  'PUT',
  'PATCH',
  'DELETE',
  'HEAD',
  'OPTIONS',
]

function requestLogCsvField(value) {
  const text = value ?? ''
  if (/[",\n\r]/.test(text)) {
    return `"${text.replaceAll('"', '""')}"`
  }
  return text
}

const RFC3339_TIMESTAMP_RE =
  /^(\d{4})-(\d{2})-(\d{2})[Tt ](\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(?:([Zz])|([+-])(\d{2}):(\d{2}))$/

const U32_MAX = 4294967295

function parseRfc3339Timestamp(raw, field) {
  const value = (raw ?? '').trim()
  if (!value) {
    return { value: null }
  }

  const match = RFC3339_TIMESTAMP_RE.exec(value)
  if (!match) {
    return { error: `${field} must be an RFC3339 timestamp` }
  }

  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const hour = Number(match[4])
  const minute = Number(match[5])
  const secondRaw = Number(match[6])
  const fractionMs = Number(`${match[7] ?? ''}000`.slice(0, 3))
  const leapYear =
    year % 4 === 0 && (year % 100 !== 0 || year % 400 === 0)
  const daysInMonth = [
    31,
    leapYear ? 29 : 28,
    31,
    30,
    31,
    30,
    31,
    31,
    30,
    31,
    30,
    31,
  ]

  if (
    month < 1 ||
    month > 12 ||
    day < 1 ||
    day > daysInMonth[month - 1] ||
    hour > 23 ||
    minute > 59 ||
    secondRaw > 60
  ) {
    return { error: `${field} must be an RFC3339 timestamp` }
  }

  let offsetSeconds = 0
  if (match[8] === undefined) {
    const offsetHour = Number(match[10])
    const offsetMinute = Number(match[11])
    if (offsetHour > 23 || offsetMinute > 59) {
      return { error: `${field} must be an RFC3339 timestamp` }
    }
    const sign = match[9] === '-' ? -1 : 1
    offsetSeconds = sign * (offsetHour * 3600 + offsetMinute * 60)
  }

  // RFC 3339 permits a leap second (`:60`); chrono normalizes it to 59 + 1 s.
  const leapMs = secondRaw === 60 ? 1000 : 0
  const date = new Date(0)
  date.setUTCFullYear(year, month - 1, day)
  date.setUTCHours(hour, minute, Math.min(secondRaw, 59), fractionMs)
  const parsed = date.getTime() - offsetSeconds * 1000 + leapMs
  if (!Number.isFinite(parsed)) {
    return { error: `${field} must be an RFC3339 timestamp` }
  }
  return { value: parsed }
}

function parseRequestLogTimestamp(raw, field) {
  return parseRfc3339Timestamp(raw, field)
}

function parsePageQuery(url) {
  const parsePart = (name, fallback) => {
    const raw = url.searchParams.get(name)
    if (raw === null) {
      return { value: fallback }
    }
    if (!/^\+?\d+$/.test(raw)) {
      return { error: `${name} must be a non-negative integer` }
    }
    const parsed = Number(raw)
    if (!Number.isSafeInteger(parsed) || parsed > U32_MAX) {
      return { error: `${name} must be a non-negative integer` }
    }
    return { value: parsed }
  }

  const limit = parsePart('limit', 50)
  if (limit.error) {
    return limit
  }
  const offset = parsePart('offset', 0)
  if (offset.error) {
    return offset
  }
  return {
    limit: Math.min(200, Math.max(1, limit.value)),
    offset: offset.value,
  }
}

function parseRequestLogFilters(url) {
  const usernameRaw = (url.searchParams.get('username') ?? '').trim()
  if (Array.from(usernameRaw).length > 128) {
    return { error: 'username must be at most 128 characters' }
  }
  const routeRaw = (url.searchParams.get('route') ?? '').trim()
  if (Array.from(routeRaw).length > 120) {
    return { error: 'route must be at most 120 characters' }
  }

  const methodRaw = (url.searchParams.get('method') ?? '').trim()
  if (methodRaw && !REQUEST_LOG_METHODS.includes(methodRaw)) {
    return {
      error: `method must be one of ${REQUEST_LOG_METHODS.join(', ')}`,
    }
  }

  const statusRaw = (url.searchParams.get('status') ?? '').trim()
  let status = null
  if (statusRaw) {
    // Match Rust i16::from_str: optional sign and leading zeroes are valid.
    if (!/^[+-]?\d+$/.test(statusRaw)) {
      return { error: 'status must be between 100 and 599' }
    }
    status = Number(statusRaw)
    if (
      !Number.isSafeInteger(status) ||
      status < 100 ||
      status > 599
    ) {
      return { error: 'status must be between 100 and 599' }
    }
  }

  const from = parseRequestLogTimestamp(
    url.searchParams.get('from') ?? '',
    'from',
  )
  if (from.error) {
    return { error: from.error }
  }
  const to = parseRequestLogTimestamp(
    url.searchParams.get('to') ?? '',
    'to',
  )
  if (to.error) {
    return { error: to.error }
  }
  if (from.value !== null && to.value !== null && from.value > to.value) {
    return { error: 'from must be on or before to' }
  }

  return {
    filters: {
      username: usernameRaw || null,
      method: methodRaw || null,
      route: routeRaw || null,
      status,
      from: from.value,
      to: to.value,
    },
  }
}

function toRequestLogIso(timestamp) {
  if (timestamp === null) {
    return null
  }
  return new Date(timestamp).toISOString().replace('.000Z', 'Z')
}

function filteredRequestLogEntries(filters) {
  const username = filters.username?.toLowerCase() ?? ''
  const route = filters.route?.toLowerCase() ?? ''
  return [...fixtures.adminRequestLogEntries]
    .filter((entry) => {
      if (
        username &&
        (entry.username ?? '').toLowerCase() !== username
      ) {
        return false
      }
      if (filters.method && entry.method !== filters.method) return false
      if (route && !entry.route.toLowerCase().includes(route)) return false
      if (filters.status !== null && entry.status !== filters.status) {
        return false
      }
      const createdAt = Date.parse(entry.created_at)
      if (filters.from !== null && createdAt < filters.from) return false
      if (filters.to !== null && createdAt > filters.to) return false
      return true
    })
    .sort((left, right) => {
      const byTime = Date.parse(right.created_at) - Date.parse(left.created_at)
      return byTime !== 0 ? byTime : right.id - left.id
    })
}

const BTS_EVENT_TYPES = [
  'BTS_NEW',
  'BTS_CHANGED',
  'BTS_MATCH_CHANGED',
  'BTS_EXPIRED',
]
const BTS_SITE_KEY_RE = /^(uke:[0-9a-f]{16}|cell:[0-9]+)$/

/** Validate/parse the shared coverage filters (used by /coverage and /regions). */
function parseCoverageQuery(url) {
  if (url.searchParams.has('as_of')) {
    return { error: 'as_of is not supported for current data' }
  }
  const band = (url.searchParams.get('band') ?? '').trim().toUpperCase()
  if (band && !['HF', 'VHF', 'UHF', 'SHF', 'EHF'].includes(band)) {
    return { error: 'band must be one of HF, VHF, UHF, SHF, EHF' }
  }
  const region = (url.searchParams.get('region') ?? '').trim()
  if (region && region !== 'none' && !/^(\d{2}|\d{4})$/.test(region)) {
    return { error: 'region must be a two- or four-digit TERYT code or none' }
  }
  const operator = (url.searchParams.get('operator') ?? '').trim()
  if (operator.length > 255) {
    return { error: 'operator must be at most 255 characters' }
  }
  const source = (url.searchParams.get('source') ?? '').trim()
  if (source.length > 30) {
    return { error: 'source must be at most 30 characters' }
  }

  return {
    filters: {
      band: band || undefined,
      region: region || undefined,
      operator: operator || undefined,
      source: source || undefined,
    },
  }
}

function isValidIsoDateValue(value) {
  if (!/^\d{4}-\d{2}-\d{2}$/.test(value)) {
    return false
  }

  const date = new Date(`${value}T00:00:00Z`)
  return (
    !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === value
  )
}

function encodeVarint(value) {
  let remaining = BigInt(value)
  const bytes = []
  do {
    let byte = Number(remaining & 0x7fn)
    remaining >>= 7n
    if (remaining > 0n) {
      byte |= 0x80
    }
    bytes.push(byte)
  } while (remaining > 0n)
  return Buffer.from(bytes)
}

function pbfLengthDelimited(field, payload) {
  return Buffer.concat([
    encodeVarint((field << 3) | 2),
    encodeVarint(payload.length),
    payload,
  ])
}

function pbfVarint(field, value) {
  return Buffer.concat([encodeVarint((field << 3) | 0), encodeVarint(value)])
}

function pbfPacked(field, values) {
  return pbfLengthDelimited(
    field,
    Buffer.concat(values.map((value) => encodeVarint(value))),
  )
}

/** Encode one MVT point tile with string properties. */
function fixturePointTile(layerName, x, y, properties) {
  const keys = Object.keys(properties)
  const values = keys.map((key) => String(properties[key]))
  const tags = keys.flatMap((_, index) => [index, index])
  // MVT geometry coordinates are zigzag-encoded deltas from the cursor.
  const geometry = pbfPacked(4, [9, x * 2, y * 2])
  const feature = Buffer.concat([
    pbfVarint(1, 1),
    pbfPacked(2, tags),
    pbfVarint(3, 1),
    geometry,
  ])
  const layer = Buffer.concat([
    pbfVarint(15, 2),
    pbfLengthDelimited(1, Buffer.from(layerName)),
    pbfLengthDelimited(2, feature),
    ...keys.map((key) => pbfLengthDelimited(3, Buffer.from(key))),
    ...values.map((value) =>
      pbfLengthDelimited(4, pbfLengthDelimited(1, Buffer.from(value))),
    ),
    pbfVarint(5, 4096),
  ])
  return pbfLengthDelimited(3, layer)
}

/**
 * Valid one-feature Mapbox Vector Tile for the fixture `bts_clusters` layer:
 * a POINT at the tile centre with `{ count: 3 }`. MapLibre can render the
 * cluster circle and count label without external tile hosts.
 */
function fixtureBtsClusterTile() {
  const geometry = pbfPacked(4, [9, 4096, 4096])
  const feature = Buffer.concat([
    pbfVarint(1, 1),
    pbfPacked(2, [0, 0]),
    pbfVarint(3, 1),
    geometry,
  ])
  const layer = Buffer.concat([
    pbfVarint(15, 2),
    pbfLengthDelimited(1, Buffer.from('bts_clusters')),
    pbfLengthDelimited(2, feature),
    pbfLengthDelimited(3, Buffer.from('count')),
    pbfLengthDelimited(4, pbfVarint(4, 3)),
    pbfVarint(5, 4096),
  ])
  return pbfLengthDelimited(3, layer)
}

/**
 * One network-site point at Warsaw (52.2297, 21.0122) for the z11 tile
 * 1143/674. E2E navigates to that camera and clicks the canvas centre to
 * exercise the generic map popup and its context links without touching the
 * default country-level fixture view (z5 tiles remain empty).
 */
function fixtureNetworkSiteTile(z, x, y) {
  if (z !== 11 || x !== 1143 || y !== 674) {
    return Buffer.alloc(0)
  }

  return fixturePointTile('network_sites', 2196, 1464, {
    site_ref: 'FIX-WAW',
    site_category: 'BTS',
    network_type: 'LTE',
    status: 'ACTIVE',
    location_name: 'Warszawa',
  })
}

function fixtureMapStyle(theme) {
  return {
    version: 8,
    name: `RF Platform fixture (${theme})`,
    glyphs: `${origin}/__fixtures/glyphs/{fontstack}/{range}.pbf`,
    sources: {},
    layers: [
      {
        id: 'fixture-background',
        type: 'background',
        paint: {
          'background-color': theme === 'dark' ? '#141b1f' : '#e9eff2',
        },
      },
    ],
  }
}

const savedViewState = fixtures.savedMapViews.map((view) => ({ ...view }))
const favoriteState = fixtures.favorites.map((item) => ({ ...item }))
const notificationState = []
let preferencesState = { ...fixtures.notificationPreferences }

function resetNotificationFixtureState() {
  notificationState.splice(
    0,
    notificationState.length,
    ...fixtures.notifications.map((item) => ({ ...item })),
  )
  preferencesState = { ...fixtures.notificationPreferences }
}
resetNotificationFixtureState()
const flagState = fixtures.featureFlags.map((flag) => ({ ...flag }))

function resetFlagFixtureState() {
  flagState.splice(
    0,
    flagState.length,
    ...fixtures.featureFlags.map((flag) => ({ ...flag })),
  )
}
resetFlagFixtureState()

function flagEnabled(key) {
  return flagState.find((flag) => flag.key === key)?.enabled === true
}

function publicConfigPayload() {
  return {
    maintenance_mode: flagEnabled('maintenance_mode'),
    read_only_mode: flagEnabled('read_only_mode'),
    features: {
      experimental_map_layers: flagEnabled('experimental_map_layers'),
    },
    version: '0.1.0',
  }
}
const watchdogState = fixtures.watchdogs.map((watchdog) => ({ ...watchdog }))

function resetWatchdogFixtureState() {
  watchdogState.splice(
    0,
    watchdogState.length,
    ...fixtures.watchdogs.map((watchdog) => ({ ...watchdog })),
  )
}
const networkWatchlistInitial = () =>
  fixtures.networkWatchlist.map((item) => ({
    ...item,
    // The API scopes watchlist entries to the authenticated user; the seeded
    // fixture entries belong to the default admin fixture user.
    owner_id: fixtures.ADMIN_USER.id,
  }))
let networkWatchlistState = networkWatchlistInitial()
let networkWatchlistSequence = Math.max(
  0,
  ...networkWatchlistState.map((item) => Number(item.id) || 0),
)

function resetNetworkWatchlistFixtureState() {
  networkWatchlistState = networkWatchlistInitial()
  networkWatchlistSequence = Math.max(
    0,
    ...networkWatchlistState.map((item) => Number(item.id) || 0),
  )
}
const networkAdminRuleInitial = () =>
  fixtures.networkAdminRules.map((rule) => ({ ...rule }))
let networkAdminRuleState = networkAdminRuleInitial()
let networkAdminRuleSequence = Math.max(
  0,
  ...networkAdminRuleState.map((rule) => Number(rule.id) || 0),
)

function resetNetworkAdminFixtureState() {
  networkAdminRuleState = networkAdminRuleInitial()
  networkAdminRuleSequence = Math.max(
    0,
    ...networkAdminRuleState.map((rule) => Number(rule.id) || 0),
  )
}

function networkAdminActiveRules() {
  return networkAdminRuleState.filter((rule) => rule.active)
}

function networkAdminCurrentConflicts() {
  const active = networkAdminActiveRules()
  const dismissed = new Set(
    active
      .filter((rule) => rule.action === 'DISMISS_CONFLICT')
      .map((rule) => rule.conflict_key),
  )
  const hidden = new Set(
    active
      .filter(
        (rule) => rule.action === 'SUPPRESS' || rule.action === 'MERGE',
      )
      .map((rule) => `${rule.entity_type}:${rule.entity_id}`),
  )
  return fixtures.networkAdminConflicts
    .filter((candidate) => !dismissed.has(candidate.conflict_key))
    .map((candidate) => ({
      ...candidate,
      entities: candidate.entities.filter(
        (entity) => !hidden.has(`${entity.entity_type}:${entity.id}`),
      ),
    }))
    .filter((candidate) => candidate.entities.length > 1)
}

function networkAdminOverviewPayload() {
  const conflicts = networkAdminCurrentConflicts()
  const rules = networkAdminActiveRules()
  return {
    ...fixtures.networkAdminOverview,
    sources: fixtures.networkAdminOverview.sources.map((source) => ({ ...source })),
    import_runs_recent: fixtures.networkAdminImportRuns
      .slice(0, 3)
      .map((run) => ({ ...run })),
    conflicts_count: conflicts.length,
    rules_count: rules.length,
  }
}
let feedTokenState = null
let feedTokenSequence = 0
const pushSubscriptionState = []
const pushSubscriptionEndpoints = new Map()
const pushSubscriptionSummaries = new Map()
const FAVORITE_ENTITY_TYPES = [
  'STATION',
  'BTS_SITE',
  'REPEATER',
  'NETWORK_CITY',
  'NETWORK_ROUTE',
  'NETWORK_IXP',
  'NETWORK_ASN',
  'NETWORK_LANDING',
  'NETWORK_FACILITY',
]
const FAVORITE_ENTITY_TYPE_MESSAGE = `entity_type must be one of ${FAVORITE_ENTITY_TYPES.join(', ')}`
const NETWORK_FAVORITE_TYPES = new Set([
  'NETWORK_CITY',
  'NETWORK_ROUTE',
  'NETWORK_IXP',
  'NETWORK_ASN',
  'NETWORK_LANDING',
  'NETWORK_FACILITY',
])
const NETWORK_ADMIN_RULE_ACTIONS = [
  'SUPPRESS',
  'MERGE',
  'APPROXIMATE',
  'DISMISS_CONFLICT',
]
const NETWORK_ADMIN_ENTITY_TYPES = [
  'CITY',
  'FACILITY',
  'IXP',
  'OPERATOR',
  'ROUTE',
  'LANDING',
  'ASN',
  'CONFLICT',
]
const NETWORK_ADMIN_IMPORT_STATUSES = ['RUNNING', 'SUCCEEDED', 'FAILED']
const NETWORK_ADMIN_EXPORT_DATASETS = [
  'routes',
  'landings',
  'facilities',
  'ixps',
  'operators',
  'coverage',
]
const NETWORK_ADMIN_EXPORT_FORMATS = ['csv', 'geojson']
const ALLOWED_VIEW_KEYS = new Set([
  'as_of',
  'panel',
  'station',
  'live',
  'bts',
  'lat',
  'lon',
  'z',
  'layers',
  'panel_closed',
  'coverageMetric',
  'pathFrom',
  'pathTo',
  'pathMaxHops',
  'pathMinHops',
  'pathIndex',
])
const COVERAGE_METRICS = ['gigabit', 'ftth', '5g', 'fwa']
const COVERAGE_METRIC_MESSAGE =
  'coverageMetric must be one of gigabit, ftth, 5g, fwa'
const KNOWN_TILE_LAYERS = new Set([
  'stations',
  'links',
  'network_sites',
  'live_repeaters',
  'live_sondes',
  'live_aprs',
  'mesh_nodes',
  'web_sdrs',
  'external_sites',
  'broadband_sites',
  'airports',
  'navaids',
  'airspaces',
  'lorawan_gateways',
  'air_quality',
  'broadcast_sites',
  'broadcast_dvb_sites',
  'amateur_nodes',
  'maritime_zones',
  'maritime_ports',
  'maritime_features',
  'bathymetry',
  'seabed_habitats',
  'human_activities',
  'atlas_probes',
  'cell_sites',
  'bts_sites',
  'bts_clusters',
  'satellite_positions',
  'network_cities',
  'network_city_boundaries',
  'network_facilities',
  'network_ixps',
  'network_routes',
  'network_landing_points',
  'network_performance',
  'network_coverage',
  'network_asn_presence',
  'network_outage_events',
])
const CURRENT_ONLY_TILE_LAYERS = new Set([
  'live_repeaters',
  'live_sondes',
  'live_aprs',
  'mesh_nodes',
  'web_sdrs',
  'external_sites',
  'broadband_sites',
  'airports',
  'navaids',
  'airspaces',
  'lorawan_gateways',
  'air_quality',
  'broadcast_sites',
  'broadcast_dvb_sites',
  'amateur_nodes',
  'maritime_zones',
  'maritime_ports',
  'maritime_features',
  'bathymetry',
  'seabed_habitats',
  'human_activities',
  'atlas_probes',
  'cell_sites',
  'bts_sites',
  'bts_clusters',
  'satellite_positions',
  'network_cities',
  'network_city_boundaries',
  'network_facilities',
  'network_ixps',
  'network_routes',
  'network_landing_points',
  'network_performance',
  'network_coverage',
  'network_asn_presence',
  'network_outage_events',
])
const FAVORITE_BTS_KEY_RE = /^(uke:[0-9a-f]{16}|cell:[0-9]+)$/
const UUID_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i

function sortedMapViews() {
  return [...savedViewState].sort((left, right) => {
    const byName = left.name.toLowerCase().localeCompare(right.name.toLowerCase())
    return byName !== 0 ? byName : left.id.localeCompare(right.id)
  })
}

function validateViewName(raw) {
  if (typeof raw !== 'string') {
    return { error: 'name must be 1 to 80 characters', code: 'invalid_view_name' }
  }
  const trimmed = raw.trim()
  const length = [...trimmed].length
  if (length === 0 || length > 80) {
    return { error: 'name must be 1 to 80 characters', code: 'invalid_view_name' }
  }
  return { value: trimmed }
}

function validateViewQuery(raw) {
  if (typeof raw !== 'string') {
    return { error: 'query must be a string' }
  }
  if (raw.startsWith('?')) {
    return { error: "query must not start with a leading '?'" }
  }
  if ([...raw].length > 2000) {
    return { error: 'query must be at most 2000 characters' }
  }
  const seen = new Set()
  for (const [key, value] of new URLSearchParams(raw)) {
    if (!ALLOWED_VIEW_KEYS.has(key)) {
      return { error: 'query parameter is not allowed' }
    }
    if (seen.has(key)) {
      return { error: 'query parameters must not repeat' }
    }
    seen.add(key)
    if (key === 'coverageMetric') {
      const metric = value.trim()
      if (metric !== '' && !COVERAGE_METRICS.includes(metric)) {
        return { error: COVERAGE_METRIC_MESSAGE }
      }
    }
  }
  return { value: raw }
}

function validateFavoriteKey(entityType, raw) {
  if (typeof raw !== 'string' || raw.length === 0 || [...raw].length > 128) {
    return { error: 'entity_key is invalid for this entity_type' }
  }
  if (entityType === 'BTS_SITE') {
    return FAVORITE_BTS_KEY_RE.test(raw)
      ? { value: raw }
      : { error: 'entity_key is invalid for this entity_type' }
  }
  if (NETWORK_FAVORITE_TYPES.has(entityType)) {
    return /^[1-9]\d*$/.test(raw)
      ? { value: raw }
      : { error: 'entity_key is invalid for this entity_type' }
  }
  // Fixture entity ids are short stable strings rather than UUIDs; accept a
  // known fixture key as-is while still validating UUID shapes like the API.
  const known = resolveFavorite(entityType, raw)
  if (known) {
    return { value: raw }
  }
  if (UUID_RE.test(raw)) {
    return { value: raw.toLowerCase() }
  }
  return { error: 'entity_key is invalid for this entity_type' }
}

function resolveFavorite(entityType, entityKey) {
  if (entityType === 'STATION') {
    const station = fixtures.stations.find((item) => item.id === entityKey)
    if (!station) return null
    return {
      entity_type: entityType,
      entity_key: entityKey,
      label: station.station_name ?? station.callsign ?? station.id,
      subtitle: station.location_name ?? null,
      available: true,
    }
  }
  if (entityType === 'BTS_SITE') {
    const site = fixtures.btsSites.find((item) => item.site_key === entityKey)
    if (!site) return null
    return {
      entity_type: entityType,
      entity_key: entityKey,
      label: site.site_key,
      subtitle: site.operator_key ?? null,
      available: true,
    }
  }
  if (entityType === 'REPEATER') {
    const repeater = fixtures.liveRepeaters.find((item) => item.id === entityKey)
    if (!repeater) return null
    return {
      entity_type: entityType,
      entity_key: entityKey,
      label: repeater.callsign ?? repeater.name ?? repeater.id,
      subtitle: repeater.location_name ?? null,
      available: true,
    }
  }
  if (NETWORK_FAVORITE_TYPES.has(entityType)) {
    const id = Number(entityKey)
    if (!Number.isSafeInteger(id) || id <= 0) return null
    let label = null
    let subtitle = null
    if (entityType === 'NETWORK_CITY') {
      const city = fixtures.networkCities.find((item) => item.id === id)
      if (!city) return null
      label = city.name
      subtitle = city.country_code ?? null
    } else if (entityType === 'NETWORK_ROUTE') {
      const route = fixtures.networkRoutes.find((item) => item.id === id)
      if (!route) return null
      label = route.name
      subtitle = route.route_type ?? null
    } else if (entityType === 'NETWORK_IXP') {
      const ixp = fixtures.networkIxps.find((item) => item.id === id)
      if (!ixp) return null
      label = ixp.name
      subtitle = ixp.city_name ?? ixp.country_code ?? null
    } else if (entityType === 'NETWORK_ASN') {
      const asn = fixtures.networkAsns.find((item) => item.id === id)
      if (!asn) return null
      label = asn.name
      subtitle = `AS${asn.asn}`
    } else if (entityType === 'NETWORK_LANDING') {
      const landing = fixtures.networkLandingPoints.find(
        (item) => item.id === id,
      )
      if (!landing) return null
      label = landing.name
      subtitle =
        landing.city_name ??
        landing.country_code ??
        landing.external_country_name ??
        null
    } else if (entityType === 'NETWORK_FACILITY') {
      const facility = fixtures.networkFacilities.find(
        (item) => item.id === id,
      )
      if (!facility) return null
      label = facility.name
      subtitle = facility.city_name ?? facility.country_code ?? null
    }
    if (!label) return null
    return {
      entity_type: entityType,
      entity_key: entityKey,
      label,
      subtitle,
      available: true,
    }
  }
  return null
}

const WATCHDOG_EVENT_TYPES = [
  'STATION_NEW',
  'STATION_CHANGED',
  'STATION_EXPIRED',
  'CHANNEL_NEW',
  'CHANNEL_CHANGED',
  'CHANNEL_EXPIRED',
  'REPEATER_NEW',
  'REPEATER_CHANGED',
  'REPEATER_STATUS',
  'BTS_NEW',
  'BTS_CHANGED',
  'BTS_MATCH_CHANGED',
  'BTS_EXPIRED',
  'SATELLITE_PASS',
]

const WATCHDOG_BODY_KEYS = [
  'name',
  'channel_type',
  'target_endpoint',
  'center',
  'radius_meters',
  'teryt_code',
  'station_id',
  'bts_site_key',
  'satellite_norad_id',
  'satellite_min_elevation_deg',
  'satellite_notify_before_min',
  'freq_min_hz',
  'freq_max_hz',
  'event_types',
  'is_active',
  'quiet_hours_start_min',
  'quiet_hours_end_min',
  'quiet_hours_timezone',
  'digest_enabled',
  'digest_hour',
]

function hasWatchdogTarget(watchdog) {
  return (
    watchdog.center != null ||
    watchdog.teryt_code != null ||
    watchdog.freq_min_hz != null ||
    watchdog.freq_max_hz != null ||
    watchdog.station_id != null ||
    watchdog.bts_site_key != null ||
    watchdog.satellite_norad_id != null
  )
}

function mergeWatchdogBody(existing, body, isCreate) {
  const next = isCreate
    ? {
        id: randomUUID(),
        name: '',
        channel_type: 'DISCORD_WEBHOOK',
        target_endpoint: null,
        target_masked: false,
        center: null,
        radius_meters: null,
        teryt_code: null,
        station_id: null,
        station_name: null,
        bts_site_key: null,
        bts_operator_key: null,
        satellite_norad_id: null,
        satellite_name: null,
        satellite_min_elevation_deg: 10,
        satellite_notify_before_min: 15,
        freq_min_hz: null,
        freq_max_hz: null,
        event_types: [],
        is_active: true,
        quiet_hours_start_min: null,
        quiet_hours_end_min: null,
        quiet_hours_timezone: 'Europe/Warsaw',
        digest_enabled: false,
        digest_hour: 8,
        last_digest_at: null,
        last_fired_at: null,
        created_at: fixtures.FIXTURE_NOW,
        updated_at: fixtures.FIXTURE_NOW,
      }
    : { ...existing, updated_at: fixtures.FIXTURE_NOW }

  if (body && typeof body === 'object' && !Array.isArray(body)) {
    for (const key of WATCHDOG_BODY_KEYS) {
      if (Object.prototype.hasOwnProperty.call(body, key)) {
        next[key] = body[key]
      }
    }
  }

  if (typeof next.name === 'string') {
    next.name = next.name.trim()
  }
  const name = typeof next.name === 'string' ? next.name : ''
  if (!name || [...name].length > 100) {
    return {
      error: {
        status: 400,
        code: 'validation_error',
        message: 'name is required and must be at most 100 characters',
      },
    }
  }
  next.name = name

  if (typeof next.channel_type !== 'string') {
    return {
      error: {
        status: 400,
        code: 'validation_error',
        message: 'channel_type is required',
      },
    }
  }
  if (!['DISCORD_WEBHOOK', 'TELEGRAM', 'WEBPUSH'].includes(next.channel_type)) {
    return {
      error: {
        status: 422,
        code: 'validation_error',
        message:
          'channel_type must be DISCORD_WEBHOOK, TELEGRAM, or WEBPUSH',
      },
    }
  }
  if (next.channel_type === 'WEBPUSH') {
    // WebPush watchdogs have no endpoint; subscriptions are managed separately.
    next.target_endpoint = null
    next.target_masked = false
  }

  if (Object.prototype.hasOwnProperty.call(body ?? {}, 'station_id')) {
    const raw = next.station_id
    if (raw === null || (typeof raw === 'string' && raw.trim() === '')) {
      next.station_id = null
      next.station_name = null
    } else if (typeof raw === 'string') {
      const station = fixtures.stations.find((item) => item.id === raw.trim())
      if (!station) {
        return {
          error: {
            status: 400,
            code: 'station_not_found',
            message: 'station_id does not reference an existing station',
          },
        }
      }
      next.station_id = station.id
      next.station_name =
        station.station_name ?? station.callsign ?? station.id
    } else {
      return {
        error: {
          status: 422,
          code: 'validation_error',
          message: 'station_id must be a station id or null',
        },
      }
    }
  } else if (isCreate || !next.station_id) {
    next.station_name = null
  } else {
    const station = fixtures.stations.find((item) => item.id === next.station_id)
    if (station) {
      next.station_name =
        station.station_name ?? station.callsign ?? station.id
    }
  }

  if (Object.prototype.hasOwnProperty.call(body ?? {}, 'bts_site_key')) {
    const raw = next.bts_site_key
    if (raw === null || (typeof raw === 'string' && raw.trim() === '')) {
      next.bts_site_key = null
      next.bts_operator_key = null
    } else if (typeof raw === 'string') {
      const key = raw.trim()
      if (!BTS_SITE_KEY_RE.test(key)) {
        return {
          error: {
            status: 422,
            code: 'invalid_bts_site_key',
            message:
              'bts_site_key must match uke:<16 lowercase hex> or cell:<digits>',
          },
        }
      }
      const site = fixtures.btsSites.find((item) => item.site_key === key)
      if (!site) {
        return {
          error: {
            status: 400,
            code: 'bts_site_not_found',
            message: 'bts_site_key does not reference an existing BTS site',
          },
        }
      }
      next.bts_site_key = site.site_key
      next.bts_operator_key = site.operator_key
    } else {
      return {
        error: {
          status: 422,
          code: 'invalid_bts_site_key',
          message:
            'bts_site_key must match uke:<16 lowercase hex> or cell:<digits>',
        },
      }
    }
  } else if (isCreate || !next.bts_site_key) {
    next.bts_operator_key = null
  } else {
    const site = fixtures.btsSites.find(
      (item) => item.site_key === next.bts_site_key,
    )
    if (site) {
      next.bts_operator_key = site.operator_key
    }
  }

  const satelliteSupplied = Object.prototype.hasOwnProperty.call(
    body ?? {},
    'satellite_norad_id',
  )
  if (
    satelliteSupplied &&
    (body.satellite_norad_id === null || body.satellite_norad_id === '')
  ) {
    next.satellite_norad_id = null
    next.satellite_name = null
    next.satellite_min_elevation_deg = 10
    next.satellite_notify_before_min = 15
  }

  if (next.satellite_norad_id !== null && next.satellite_norad_id !== undefined) {
    if (
      !Number.isInteger(next.satellite_norad_id) ||
      next.satellite_norad_id <= 0
    ) {
      return {
        error: {
          status: 400,
          code: 'bad_request',
          message: 'satellite_norad_id must be a positive integer',
        },
      }
    }
    const satellite = fixtures.satellites.find(
      (item) => item.norad_cat_id === next.satellite_norad_id,
    )
    if (satelliteSupplied && !satellite) {
      return {
        error: {
          status: 400,
          code: 'satellite_not_found',
          message: 'satellite_norad_id does not reference an existing satellite',
        },
      }
    }
    // PATCH revalidates only target fields supplied in the payload; an
    // unchanged satellite target that later disappeared must not block
    // unrelated edits (parity with the backend target checks).
    next.satellite_name = satellite?.name ?? null
    if (next.center == null) {
      return {
        error: {
          status: 400,
          code: 'bad_request',
          message: 'satellite target requires center (observer coordinates)',
        },
      }
    }
    if (
      next.station_id != null ||
      next.bts_site_key != null ||
      next.teryt_code != null ||
      next.freq_min_hz != null ||
      next.freq_max_hz != null
    ) {
      return {
        error: {
          status: 422,
          code: 'satellite_target_conflict',
          message:
            'satellite target cannot be combined with station, BTS, TERYT, or frequency targets',
        },
      }
    }
  } else {
    next.satellite_norad_id = null
    next.satellite_name = null
  }

  if (
    !Number.isInteger(next.satellite_min_elevation_deg) ||
    next.satellite_min_elevation_deg < 0 ||
    next.satellite_min_elevation_deg > 90
  ) {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message: 'satellite_min_elevation_deg must be between 0 and 90',
      },
    }
  }
  if (
    !Number.isInteger(next.satellite_notify_before_min) ||
    next.satellite_notify_before_min < 0 ||
    next.satellite_notify_before_min > 180
  ) {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message: 'satellite_notify_before_min must be between 0 and 180',
      },
    }
  }

  if (
    typeof next.quiet_hours_timezone !== 'string' ||
    next.quiet_hours_timezone.trim() !== 'Europe/Warsaw'
  ) {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message: 'quiet_hours_timezone must be Europe/Warsaw',
      },
    }
  }
  next.quiet_hours_timezone = 'Europe/Warsaw'

  const hasQuietStart =
    next.quiet_hours_start_min !== null &&
    next.quiet_hours_start_min !== undefined
  const hasQuietEnd =
    next.quiet_hours_end_min !== null && next.quiet_hours_end_min !== undefined
  if (hasQuietStart !== hasQuietEnd) {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message:
          'quiet_hours_start_min and quiet_hours_end_min must both be set or both null',
      },
    }
  }
  if (hasQuietStart && hasQuietEnd) {
    const start = next.quiet_hours_start_min
    const end = next.quiet_hours_end_min
    if (
      !Number.isInteger(start) ||
      !Number.isInteger(end) ||
      start < 0 ||
      start > 1439 ||
      end < 0 ||
      end > 1439
    ) {
      return {
        error: {
          status: 400,
          code: 'bad_request',
          message:
            'quiet_hours_start_min and quiet_hours_end_min must be between 0 and 1439',
        },
      }
    }
    if (start === end) {
      return {
        error: {
          status: 400,
          code: 'bad_request',
          message: 'quiet_hours_start_min must differ from quiet_hours_end_min',
        },
      }
    }
  } else {
    next.quiet_hours_start_min = null
    next.quiet_hours_end_min = null
  }

  if (typeof next.digest_enabled !== 'boolean') {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message: 'digest_enabled must be a boolean',
      },
    }
  }
  if (
    !Number.isInteger(next.digest_hour) ||
    next.digest_hour < 0 ||
    next.digest_hour > 23
  ) {
    return {
      error: {
        status: 400,
        code: 'bad_request',
        message: 'digest_hour must be between 0 and 23',
      },
    }
  }

  if (!hasWatchdogTarget(next)) {
    return {
      error: {
        status: 400,
        code: 'validation_error',
        message:
          'at least one of center, teryt_code, freq_min_hz, station_id, bts_site_key, or satellite_norad_id is required',
      },
    }
  }

  if (!Array.isArray(next.event_types)) {
    return {
      error: {
        status: 400,
        code: 'validation_error',
        message: 'event_types must not be empty',
      },
    }
  }
  const eventTypes = []
  for (const raw of next.event_types) {
    if (typeof raw !== 'string') {
      return {
        error: {
          status: 400,
          code: 'validation_error',
          message: 'event_types must contain strings',
        },
      }
    }
    const eventType = raw.trim().toUpperCase()
    if (!WATCHDOG_EVENT_TYPES.includes(eventType)) {
      return {
        error: {
          status: 400,
          code: 'bad_request',
          message: `unknown event type: ${eventType}`,
        },
      }
    }
    if (!eventTypes.includes(eventType)) {
      eventTypes.push(eventType)
    }
  }
  if (next.satellite_norad_id != null) {
    if (eventTypes.some((eventType) => eventType !== 'SATELLITE_PASS')) {
      return {
        error: {
          status: 422,
          code: 'satellite_target_conflict',
          message: 'satellite target allows only SATELLITE_PASS event type',
        },
      }
    }
    if (!eventTypes.includes('SATELLITE_PASS')) {
      eventTypes.push('SATELLITE_PASS')
    }
  } else if (eventTypes.length === 0) {
    return {
      error: {
        status: 400,
        code: 'validation_error',
        message: 'event_types must not be empty',
      },
    }
  }
  next.event_types = eventTypes

  return { value: next }
}

function escapeIcsText(value) {
  return String(value)
    .replaceAll('\\', '\\\\')
    .replaceAll(';', '\\;')
    .replaceAll(',', '\\,')
    .replaceAll(/\r\n|\r|\n/g, '\\n')
}

function foldIcsLine(line) {
  const lines = []
  let current = ''
  let octets = 0
  for (const char of line) {
    const width = Buffer.byteLength(char, 'utf8')
    if (octets + width > 75) {
      lines.push(current)
      current = ' '
      octets = 1
    }
    current += char
    octets += width
  }
  lines.push(current)
  return lines
}

function formatIcsUtc(date) {
  return date
    .toISOString()
    .replace(/[-:]/g, '')
    .replace(/\.\d{3}Z$/, 'Z')
}

function renderFixturePassesIcs(detail, passes, generatedAt) {
  const lines = [
    'BEGIN:VCALENDAR',
    'VERSION:2.0',
    'PRODID:-//RF Platform//Satellite Passes//PL',
    'CALSCALE:GREGORIAN',
    `X-WR-CALNAME:${escapeIcsText(
      `Rf Platform — przeloty ${detail.name}`,
    )}`,
  ]
  const dtstamp = formatIcsUtc(generatedAt)
  for (const pass of passes) {
    const aos = new Date(pass.aos_at)
    const los = new Date(pass.los_at)
    lines.push(
      'BEGIN:VEVENT',
      `UID:rf-pass-${detail.norad_cat_id}-${Math.floor(aos.getTime() / 1000)}@rf-platform`,
      `DTSTAMP:${dtstamp}`,
      `DTSTART:${formatIcsUtc(aos)}`,
      `DTEND:${formatIcsUtc(los)}`,
      `SUMMARY:${escapeIcsText(`Przelot ${detail.name}`)}`,
      `DESCRIPTION:${escapeIcsText(
        `Maks. elewacja ${Number(pass.max_elevation_deg).toFixed(1)}°, azymut AOS ${Number(pass.aos_azimuth_deg).toFixed(1)}°, LOS ${Number(pass.los_azimuth_deg).toFixed(1)}°`,
      )}`,
      'CATEGORIES:SATELLITE',
      'END:VEVENT',
    )
  }
  lines.push('END:VCALENDAR')
  return `${lines.flatMap(foldIcsLine).join('\r\n')}\r\n`
}

function parseFixtureAsnValue(raw) {
  if (typeof raw !== 'string' || !/^\d+$/.test(raw.trim())) {
    return null
  }
  const parsed = Number(raw.trim())
  return Number.isSafeInteger(parsed) &&
    parsed >= 1 &&
    parsed <= 4_294_967_295
    ? parsed
    : null
}

const FIXTURE_ISO_DATE_RE = /^(\d{4})-(\d{2})-(\d{2})$/
const FIXTURE_RFC3339_RE =
  /^\d{4}-\d{2}-\d{2}[Tt]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:[Zz]|[+-]\d{2}:\d{2})$/
const FIXTURE_DAY_MS = 86_400_000

function parseFixtureIsoDate(raw, endOfDay = false) {
  const match = FIXTURE_ISO_DATE_RE.exec(raw)
  if (!match) {
    return null
  }
  const year = Number(match[1])
  const month = Number(match[2])
  const day = Number(match[3])
  const start = Date.UTC(year, month - 1, day)
  const date = new Date(start)
  if (
    date.getUTCFullYear() !== year ||
    date.getUTCMonth() !== month - 1 ||
    date.getUTCDate() !== day
  ) {
    return null
  }
  return endOfDay ? start + FIXTURE_DAY_MS - 1 : start
}

function parseFixtureTimestamp(raw, endOfDay = false) {
  if (FIXTURE_ISO_DATE_RE.test(raw)) {
    return parseFixtureIsoDate(raw, endOfDay)
  }
  if (!FIXTURE_RFC3339_RE.test(raw)) {
    return null
  }
  const parsed = Date.parse(raw)
  return Number.isNaN(parsed) ? null : parsed
}

function parseFixtureDateRange(url) {
  const rawFrom = normalizedParam(url, 'from')
  const rawTo = normalizedParam(url, 'to')
  // Deterministic fixture clock: mirrors the API's `to=now` / `from=to-30d`
  // defaults without depending on the wall clock.
  const defaultTo = Date.parse(fixtures.FIXTURE_NOW)
  let to = defaultTo
  if (rawTo !== null) {
    const parsedTo = parseFixtureTimestamp(rawTo, true)
    if (parsedTo === null) {
      return { error: 'to must be an ISO-8601 date or RFC3339 timestamp' }
    }
    to = parsedTo
  }
  let from = to - 30 * FIXTURE_DAY_MS
  if (rawFrom !== null) {
    const parsedFrom = parseFixtureTimestamp(rawFrom, false)
    if (parsedFrom === null) {
      return {
        error: 'from must be an ISO-8601 date or RFC3339 timestamp',
      }
    }
    from = parsedFrom
  }
  if (from > to) {
    return { error: 'from must be on or before to' }
  }
  if (to - from > 366 * FIXTURE_DAY_MS) {
    return { error: 'date range must not exceed 366 days' }
  }
  return { from, to }
}

function parseFixtureIntegerParam(raw, { min, max, label }) {
  if (!/^[+-]?\d+$/.test(raw)) {
    return { error: `${label} must be between ${min} and ${max}` }
  }
  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed) || parsed < min || parsed > max) {
    return { error: `${label} must be between ${min} and ${max}` }
  }
  return { value: parsed }
}

function validateFixturePagination(url) {
  const rawLimit = normalizedParam(url, 'limit')
  const rawOffset = normalizedParam(url, 'offset')
  let limit = 50
  let offset = 0
  if (rawLimit !== null) {
    const parsed = parseFixtureIntegerParam(rawLimit, {
      min: 1,
      max: 200,
      label: 'limit',
    })
    if (parsed.error) {
      return parsed
    }
    limit = parsed.value
  }
  if (rawOffset !== null) {
    if (!/^\+?\d+$/.test(rawOffset)) {
      return { error: 'offset must be a non-negative integer' }
    }
    offset = Number(rawOffset)
    if (!Number.isSafeInteger(offset) || offset < 0) {
      return { error: 'offset must be a non-negative integer' }
    }
  }
  return { limit, offset }
}

const COVERAGE_SOURCE_KEYS = [
  'ANACOM_COVERAGE',
  'ARCEP_COVERAGE',
  'OFCOM_CONNECTED_NATIONS',
  'RTR_BROADBAND_ATLAS',
]
const COVERAGE_SOURCE_VALUES =
  'ARCEP_COVERAGE, OFCOM_CONNECTED_NATIONS, RTR_BROADBAND_ATLAS, ANACOM_COVERAGE'
const COVERAGE_TECHNOLOGY_VALUES = [
  'FIXED',
  'FTTH',
  'FTTC',
  'DSL',
  'HFC',
  'FWA',
  '4G',
  '5G',
  '5G_SA',
  'VHCN',
  'GIGABIT',
]
const COVERAGE_METRIC_VALUES = [
  'COVERAGE_PCT',
  'PREMISES_COVERED',
  'PREMISES_TOTAL',
  'TAKEUP_PCT',
  'MAX_DOWNLOAD_MBPS',
  'MEDIAN_DOWNLOAD_MBPS',
]
const COVERAGE_LEVEL_VALUES = ['COUNTRY', 'NUTS', 'LAU', 'MUNICIPALITY']
const COVERAGE_GEOGRAPHY_VALUES = ['PREMISES', 'OUTDOOR', 'INDOOR']
// Test-only fixture hook: simulate an allowlisted coverage pack whose catalog
// source is temporarily gated inactive (no production behavior unless set).
const DISABLED_COVERAGE_SOURCE =
  (process.env.FIXTURE_DISABLED_COVERAGE_SOURCE ?? '').trim() || null
const COVERAGE_COUNTRY_NAMES = {
  AT: 'Austria',
  FR: 'Francja',
  GB: 'Wielka Brytania',
  IT: 'Włochy',
  PL: 'Polska',
  PT: 'Portugalia',
}

function compareFixtureText(left, right) {
  if (left === right) return 0
  return left < right ? -1 : 1
}

function parseCoverageEnum(raw, allowed, message) {
  if (raw === null) {
    return { value: null, error: null }
  }
  const canonical = raw.toUpperCase()
  if (!allowed.includes(canonical)) {
    return { value: null, error: message }
  }
  return { value: canonical, error: null }
}

function parseCoverageCountry(url) {
  const raw = normalizedParam(url, 'country')
  if (raw === null) {
    return { value: null, error: null }
  }
  const country = raw.toUpperCase()
  if (!/^[A-Z]{2}$/.test(country)) {
    return {
      value: null,
      error: 'country must be a two-letter country code',
    }
  }
  return { value: country, error: null }
}

function parseCoveragePeriod(url) {
  const raw = normalizedParam(url, 'period_date')
  if (raw === null) {
    return { value: null, error: null }
  }
  if (
    !FIXTURE_ISO_DATE_RE.test(raw) ||
    parseFixtureIsoDate(raw, false) === null
  ) {
    return {
      value: null,
      error: 'period_date must be an ISO-8601 date (YYYY-MM-DD)',
    }
  }
  return { value: raw, error: null }
}

function fixtureCoverageActiveSources() {
  return new Set(
    fixtures.networkSources
      .filter(
        (source) =>
          source.enabled &&
          source.license_status === 'approved' &&
          source.key !== DISABLED_COVERAGE_SOURCE,
      )
      .map((source) => source.key),
  )
}

function fixtureCoveragePacks() {
  const active = fixtureCoverageActiveSources()
  return fixtures.networkCoveragePacks
    .filter((pack) => active.has(pack.source_key))
    .map((pack) => ({ ...pack }))
}

function fixtureCoverageGatedUnits() {
  const active = fixtureCoverageActiveSources()
  return fixtures.networkCoverageUnits
    .filter(
      (unit) =>
        COVERAGE_SOURCE_KEYS.includes(unit.source_key) &&
        active.has(unit.source_key),
    )
    .map((unit, index) => ({ unit, index }))
}

const COVERAGE_GEOGRAPHY_RANK = {
  PREMISES: 0,
  OUTDOOR: 1,
  INDOOR: 2,
}

function fixtureCoverageRankedLatest(entries) {
  const best = new Map()
  for (const entry of entries) {
    const { unit, index } = entry
    const key = `${unit.unit_id}|${unit.technology}|${unit.metric}`
    const current = best.get(key)
    if (!current) {
      best.set(key, entry)
      continue
    }
    const periodCompare = compareFixtureText(
      unit.period_date,
      current.unit.period_date,
    )
    const geographyCompare =
      (COVERAGE_GEOGRAPHY_RANK[unit.geography_type] ?? 3) -
      (COVERAGE_GEOGRAPHY_RANK[current.unit.geography_type] ?? 3)
    const wins =
      periodCompare > 0 ||
      (periodCompare === 0 &&
        (geographyCompare < 0 ||
          (geographyCompare === 0 && index > current.index)))
    if (wins) {
      best.set(key, entry)
    }
  }
  return [...best.values()]
}

function fixtureCoverageFilteredEntries(filters) {
  const filtered = fixtureCoverageGatedUnits().filter(({ unit }) => {
    if (filters.country && unit.country_code !== filters.country) return false
    if (filters.technology && unit.technology !== filters.technology) return false
    if (filters.metric && unit.metric !== filters.metric) return false
    if (filters.level && unit.level !== filters.level) return false
    if (filters.geographyType && unit.geography_type !== filters.geographyType)
      return false
    if (filters.source && unit.source_key !== filters.source) return false
    if (filters.periodDate && unit.period_date !== filters.periodDate)
      return false
    return true
  })
  if (filters.periodDate) {
    return filtered
  }
  return fixtureCoverageRankedLatest(filtered)
}

function compareFixtureCoverageUnits(left, right) {
  if (left.value !== right.value) return right.value - left.value
  return (
    compareFixtureText(left.unit_name, right.unit_name) ||
    compareFixtureText(left.unit_code, right.unit_code) ||
    left.unit_id - right.unit_id ||
    compareFixtureText(right.period_date, left.period_date) ||
    compareFixtureText(left.technology, right.technology) ||
    compareFixtureText(left.metric, right.metric) ||
    compareFixtureText(left.geography_type, right.geography_type) ||
    compareFixtureText(left.source_key, right.source_key)
  )
}

function fixtureCoverageMedian(values) {
  const sorted = [...values].sort((left, right) => left - right)
  const middle = Math.floor(sorted.length / 2)
  if (sorted.length % 2 === 1) {
    return sorted[middle]
  }
  return (sorted[middle - 1] + sorted[middle]) / 2
}

function fixtureCoverageTechStats(rows) {
  const groups = new Map()
  for (const row of rows) {
    const key = `${row.technology}|${row.metric}|${row.unit}|${row.source_key}`
    let group = groups.get(key)
    if (!group) {
      group = {
        technology: row.technology,
        metric: row.metric,
        unit: row.unit,
        source_key: row.source_key,
        values: [],
        unitIds: new Set(),
        periodMax: row.period_date,
      }
      groups.set(key, group)
    }
    group.values.push(row.value)
    group.unitIds.add(row.unit_id)
    if (row.period_date > group.periodMax) {
      group.periodMax = row.period_date
    }
  }
  return [...groups.values()]
    .map((group) => ({
      technology: group.technology,
      metric: group.metric,
      unit: group.unit,
      units: group.unitIds.size,
      min_value: Math.min(...group.values),
      median_value: fixtureCoverageMedian(group.values),
      max_value: Math.max(...group.values),
      period_max: group.periodMax,
      source_key: group.source_key,
    }))
    .sort(
      (left, right) =>
        compareFixtureText(left.technology, right.technology) ||
        compareFixtureText(left.metric, right.metric) ||
        compareFixtureText(left.unit, right.unit) ||
        compareFixtureText(left.source_key, right.source_key),
    )
}

function fixtureCoverageAnalytics(country, technology) {
  const packs = fixtureCoveragePacks()
  const available = packs.length > 0
  const rows = fixtureCoverageFilteredEntries({
    country,
    technology,
  }).map(({ unit }) => unit)

  const countryCodes = [...new Set(rows.map((row) => row.country_code))].sort(
    compareFixtureText,
  )
  const byCountry = countryCodes.map((countryCode) => {
    const countryRows = rows.filter(
      (row) => row.country_code === countryCode,
    )
    return {
      country_code: countryCode,
      country_name_pl:
        COVERAGE_COUNTRY_NAMES[countryCode] ?? countryCode,
      units: new Set(countryRows.map((row) => row.unit_id)).size,
      latest_period: countryRows.reduce(
        (latest, row) => (row.period_date > latest ? row.period_date : latest),
        '',
      ),
      technology_breakdown: fixtureCoverageTechStats(countryRows),
    }
  })

  const bySource = COVERAGE_SOURCE_KEYS.map((sourceKey) => {
    const sourceRows = rows.filter((row) => row.source_key === sourceKey)
    return {
      source_key: sourceKey,
      units: new Set(sourceRows.map((row) => row.unit_id)).size,
      stats: sourceRows.length,
      latest_period:
        sourceRows.length > 0
          ? sourceRows.reduce(
              (latest, row) =>
                row.period_date > latest ? row.period_date : latest,
              '',
            )
          : null,
      data_available: sourceRows.length > 0,
    }
  })

  return {
    generated_at: fixtures.FIXTURE_NOW,
    gated: !available,
    available,
    country_code: country,
    packs,
    by_country: byCountry,
    by_technology: fixtureCoverageTechStats(rows),
    by_source: bySource,
  }
}

function fixtureIxpSamplesForRange(samples, range) {
  return samples.filter((sample) => {
    const start = Date.UTC(
      ...sample.period_start.split('-').map((part, index) => {
        const value = Number(part)
        return index === 1 ? value - 1 : value
      }),
    )
    const end =
      Date.UTC(
        ...sample.period_end.split('-').map((part, index) => {
          const value = Number(part)
          return index === 1 ? value - 1 : value
        }),
      ) +
      FIXTURE_DAY_MS -
      1
    if (range.from !== null && end < range.from) return false
    if (range.to !== null && start > range.to) return false
    return true
  })
}

const HISTORY_AS_OF_MESSAGE =
  'as_of is not supported for history data; use from and to'
const FIXTURE_HISTORY_NOTICE =
  'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.'
const FIXTURE_COVERAGE_MEDIAN_NOTICE =
  'Metryki pokrycia (coverage_*_pct) to mediana udziału jednostek LAU (COVERAGE_PCT, percent_median_units) bez ważenia liczbą lokali — brak danych nie oznacza braku pokrycia.'
const HISTORY_MAX_RANGE_DAYS = 730
const HISTORY_MAX_TREND_SERIES = 20
const HISTORY_MAX_TREND_POINTS = 730
const NETWORK_WATCHLIST_LIMIT = 50
const CHANGE_ENTITY_TYPE_VALUES = [
  'ROUTE',
  'LANDING',
  'FACILITY',
  'IXP',
  'MEMBER',
  'CITY',
  'OPERATOR',
  'COVERAGE_UNIT',
  'ASN',
]
const TREND_ENTITY_TYPE_VALUES = [
  'COUNTRY',
  'CITY',
  'IXP',
  'ROUTE',
  'SOURCE',
  'COVERAGE',
]
const TREND_METRIC_VALUES = [
  'declared_ixp_speed_mbps',
  'operational_ixp_speed_mbps',
  'declared_ixp_port_count',
  'routes_active',
  'landings_active',
  'landings_external',
  'coverage_gigabit_pct',
  'coverage_5g_pct',
  'coverage_ftth_pct',
  'country_bandwidth_mbps',
  'country_bandwidth_bps_per_user',
  'measured_median_download_mbps',
  'measured_median_latency_ms',
]
const WATCHLIST_ENTITY_TYPE_VALUES = [
  'CITY',
  'COUNTRY',
  'IXP',
  'ROUTE',
  'SOURCE',
  'ASN',
]
const WATCHLIST_CHANGE_FILTER_VALUES = [
  'ANY',
  'ROUTE_CHANGED',
  'CAPACITY_CHANGED',
  'COVERAGE_CHANGED',
  'OUTAGE',
  'FRESHNESS_STALE',
]

const GRAPH_AS_OF_MESSAGE = 'as_of is not supported for current data'
const GRAPH_GATED = process.env.FIXTURE_GRAPH_GATED === '1'
const GRAPH_COUNTRY_NAMES = { PL: 'Polska', DE: 'Niemcy' }

function parseGraphPositiveId(raw, label) {
  if (raw === null || !/^\d+$/.test(raw)) {
    return { error: `${label} must be a positive integer` }
  }
  const parsed = Number(raw)
  if (!Number.isSafeInteger(parsed) || parsed <= 0) {
    return { error: `${label} must be a positive integer` }
  }
  return { value: parsed }
}

function parseGraphAvoidList(url, name, kind, max) {
  if (!url.searchParams.has(name)) {
    return { values: [] }
  }
  const tokens = url.searchParams
    .getAll(name)
    .flatMap((value) => value.split(','))
    .map((value) => value.trim())
  if (tokens.length === 0 || tokens.some((token) => token === '')) {
    return { error: `${name} must not be empty` }
  }
  const values = []
  for (const token of tokens) {
    if (kind === 'country') {
      const canonical = token.toUpperCase()
      if (!/^[A-Z]{2}$/.test(canonical)) {
        return { error: `${name} must contain ISO2 country codes` }
      }
      if (!values.includes(canonical)) values.push(canonical)
    } else {
      const parsed = parseGraphPositiveId(token, name)
      if (parsed.error) {
        return { error: `${name} must contain positive integers` }
      }
      if (!values.includes(parsed.value)) values.push(parsed.value)
    }
  }
  if (values.length > max) {
    return { error: `${name} accepts at most ${max} entries` }
  }
  return { values }
}

function reverseGraphPathSegment(segment) {
  const geometry =
    segment.geometry &&
    segment.geometry.type === 'LineString' &&
    Array.isArray(segment.geometry.coordinates)
      ? {
          ...segment.geometry,
          coordinates: segment.geometry.coordinates.slice().reverse(),
        }
      : segment.geometry
  return {
    ...segment,
    from_city_id: segment.to_city_id,
    from_landing_id: segment.to_landing_id,
    from_name: segment.to_name,
    to_city_id: segment.from_city_id,
    to_landing_id: segment.from_landing_id,
    to_name: segment.from_name,
    from_country_code: segment.to_country_code,
    to_country_code: segment.from_country_code,
    geometry,
  }
}

function hasControlOrAt(value) {
  return value.includes('@') || /[\u0000-\u001f\u007f]/.test(value)
}

function requireFixtureAuth(request, response) {
  const user = authUserFromRequest(request)
  if (!user) {
    sendError(response, 401, 'unauthorized', 'authentication required')
    return null
  }
  return user
}

function hasValidFixtureCsrf(request) {
  const cookies = parseCookies(request.headers.cookie)
  const rawHeader = request.headers['x-csrf-token']
  const header = Array.isArray(rawHeader) ? rawHeader[0] : rawHeader
  return (
    typeof header === 'string' &&
    header.trim() !== '' &&
    cookies.rf_csrf === header
  )
}

function requireFixtureAdmin(request, response) {
  const user = authUserFromRequest(request)
  if (!user) {
    sendError(response, 401, 'unauthorized', 'authentication required')
    return null
  }
  if (user.role !== 'admin') {
    sendError(response, 403, 'forbidden', 'admin role required')
    return null
  }
  return user
}

function parseNetworkAdminSource(raw) {
  if (raw === null || raw === undefined) {
    return { value: null }
  }
  const trimmed = raw.trim()
  if (trimmed === '') {
    return { value: null }
  }
  const source = trimmed.toUpperCase()
  if (source.length > 64 || !/^[A-Z0-9_-]+$/.test(source)) {
    return {
      error: 'source must be at most 64 letters, digits, underscore, or hyphen',
    }
  }
  return { value: source }
}

function parseNetworkAdminCountry(raw) {
  if (raw === null || raw === undefined) {
    return { value: null }
  }
  const trimmed = raw.trim()
  if (trimmed === '') {
    return { value: null }
  }
  const country = trimmed.toUpperCase()
  if (!/^[A-Z]{2}$/.test(country)) {
    return { error: 'country must be a two-letter country code' }
  }
  return { value: country }
}

function asciiNetworkHeader(value) {
  let out = ''
  for (const byte of Buffer.from(String(value), 'utf8')) {
    if (byte >= 0x20 && byte <= 0x7e && byte !== 0x22 && byte !== 0x5c) {
      out += String.fromCharCode(byte)
    } else {
      out += `%${byte.toString(16).toUpperCase().padStart(2, '0')}`
    }
  }
  return out
}

function isNetworkAdminPositiveInt(value) {
  return (
    typeof value === 'number' && Number.isSafeInteger(value) && value > 0
  )
}

function networkAdminAbsent(value) {
  return value === undefined || value === null
}

function fixtureHistorySourceGated(sourceKey) {
  const source = fixtures.networkSources.find((item) => item.key === sourceKey)
  if (!source) {
    return false
  }
  if (!source.enabled || source.license_status !== 'approved') {
    return false
  }
  if (source.consent_required) {
    return Boolean(
      source.consent_reference &&
        String(source.consent_reference).trim() !== '' &&
        source.consent_date,
    )
  }
  return true
}

function parseHistoryRange(url) {
  const rawFrom = normalizedParam(url, 'from')
  const rawTo = normalizedParam(url, 'to')
  const defaultTo = Date.parse(fixtures.FIXTURE_NOW)
  let to = defaultTo
  if (rawTo !== null) {
    // Match the API history parser: date-only bounds are UTC midnight without
    // an end-of-day extension, so an exact 730-day span is accepted.
    const parsedTo = parseFixtureTimestamp(rawTo, false)
    if (parsedTo === null) {
      return { error: 'to must be an ISO-8601 date or RFC3339 timestamp' }
    }
    to = parsedTo
  }
  let from = to - 90 * FIXTURE_DAY_MS
  if (rawFrom !== null) {
    const parsedFrom = parseFixtureTimestamp(rawFrom, false)
    if (parsedFrom === null) {
      return { error: 'from must be an ISO-8601 date or RFC3339 timestamp' }
    }
    from = parsedFrom
  }
  if (from > to) {
    return { error: 'from must be on or before to' }
  }
  if (to - from > HISTORY_MAX_RANGE_DAYS * FIXTURE_DAY_MS) {
    return { error: 'date range must not exceed 730 days' }
  }
  return {
    fromDate: new Date(from).toISOString().slice(0, 10),
    toDate: new Date(to).toISOString().slice(0, 10),
  }
}

function parseHistoryEntityKey(url) {
  if (!url.searchParams.has('entity_key')) {
    return { value: null }
  }
  const trimmed = (url.searchParams.get('entity_key') ?? '').trim()
  if (trimmed === '') {
    return { value: null }
  }
  if (trimmed.length > 128 || hasControlOrAt(trimmed)) {
    return {
      error:
        'entity_key must be 1 to 128 characters without control characters or @',
    }
  }
  return { value: trimmed }
}

function parseHistoryEnum(url, name, allowed, uppercase) {
  const raw = normalizedParam(url, name)
  if (raw === null) {
    return { value: null }
  }
  const canonical = uppercase ? raw.toUpperCase() : raw.toLowerCase()
  if (!allowed.includes(canonical)) {
    return { error: `${name} must be one of ${allowed.join(', ')}` }
  }
  return { value: canonical }
}

function parseHistoryLimitOffset(url) {
  const rawLimit = normalizedParam(url, 'limit')
  let limit = 50
  if (rawLimit !== null) {
    const parsed = parseFixtureIntegerParam(rawLimit, {
      min: 1,
      max: 200,
      label: 'limit',
    })
    if (parsed.error) {
      return { error: parsed.error }
    }
    limit = parsed.value
  }
  const rawOffset = normalizedParam(url, 'offset')
  let offset = 0
  if (rawOffset !== null) {
    if (!/^\d+$/.test(rawOffset)) {
      return { error: 'offset must be a non-negative integer' }
    }
    const parsed = Number(rawOffset)
    if (!Number.isSafeInteger(parsed) || parsed < 0) {
      return { error: 'offset must be a non-negative integer' }
    }
    offset = parsed
  }
  return { limit, offset }
}

function mapNetworkChangeEvent(event) {
  return {
    id: event.id,
    entity_type: event.entity_type,
    entity_id: event.entity_id,
    entity_key: event.entity_key ?? null,
    source_key: event.source_key,
    change_kind: event.change_kind,
    changed_fields: [...(event.changed_fields ?? [])],
    before: event.before ?? {},
    after: event.after ?? {},
    snapshot_date: event.snapshot_date,
    created_at: event.created_at,
  }
}

function mapNetworkWatchlistItem(item) {
  return {
    id: item.id,
    watchdog_id: item.watchdog_id,
    entity_type: item.entity_type,
    entity_key: item.entity_key,
    change_filter: item.change_filter,
    active: item.active,
    created_at: item.created_at,
    updated_at: item.updated_at,
  }
}

async function handleApi(request, response, url) {
  const { pathname } = url
  const method = request.method ?? 'GET'
  const path = pathname.length > 1 ? pathname.replace(/\/+$/, '') : pathname

  // --- Public config ------------------------------------------------------
  if (path === '/api/v1/config' && method === 'GET') {
    sendJson(response, publicConfigPayload())
    return
  }

  // --- Auth ---------------------------------------------------------------
  if (path === '/api/v1/auth/me' && method === 'GET') {
    const user = authUserFromRequest(request)
    if (!user) {
      sendError(response, 401, 'unauthorized', 'authentication required')
      return
    }
    sendJson(response, { user })
    return
  }

  if (path === '/api/v1/auth/login' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'invalid_json', 'invalid JSON body')
      return
    }

    const username = typeof body.username === 'string' ? body.username.trim() : ''
    const password = typeof body.password === 'string' ? body.password : ''

    if (!username || !password || password === 'wrong') {
      sendError(response, 401, 'invalid_credentials', 'invalid credentials')
      return
    }

    const role = username.toLowerCase() === 'user' ? 'user' : 'admin'
    const user =
      role === 'user'
        ? { ...fixtures.REGULAR_USER, username }
        : { ...fixtures.ADMIN_USER, username }
    const headers = {
      'Set-Cookie': [
        `rf_fixture_auth=${role}; Path=/; SameSite=Lax`,
        'rf_csrf=fixture-csrf; Path=/; SameSite=Lax',
      ],
    }
    sendJson(response, { user: { username: user.username, role } }, 200, headers)
    return
  }

  if (path === '/api/v1/auth/logout' && method === 'POST') {
    sendNoContent(response, {
      'Set-Cookie': [
        'rf_fixture_auth=; Path=/; Max-Age=0; SameSite=Lax',
        'rf_csrf=; Path=/; Max-Age=0; SameSite=Lax',
      ],
    })
    return
  }

  if (path === '/api/v1/auth/change-password' && method === 'POST') {
    sendNoContent(response)
    return
  }

  // Fixture builds never open the real-time alert stream (VITE_FIXTURE_MODE),
  // but a stray EventSource gets 204 so it stops reconnecting instead of
  // falling through to the JSON default.
  if (path === '/api/v1/events/stream' && method === 'GET') {
    sendNoContent(response)
    return
  }

  // --- Map tiles & map data ----------------------------------------------
  if (path.startsWith('/api/v1/map/tiles/')) {
    const tileMatch =
      /^\/api\/v1\/map\/tiles\/([^/]+)\/(\d+)\/(\d+)\/(\d+)\.mvt$/.exec(path)
    const layer = tileMatch?.[1]
    if (!tileMatch || !layer || !KNOWN_TILE_LAYERS.has(layer)) {
      sendError(response, 400, 'bad_request', 'unknown tile layer')
      return
    }
    const tileQuery = (name) => {
      const rawValue = url.searchParams.get(name)
      return rawValue === null ? null : rawValue.trim()
    }
    if (CURRENT_ONLY_TILE_LAYERS.has(layer) && url.searchParams.has('as_of')) {
      sendError(
        response,
        400,
        'bad_request',
        'as_of is not supported for current data',
      )
      return
    }
    if (
      ['network_performance', 'network_coverage', 'network_asn_presence', 'network_outage_events'].includes(
        layer,
      )
    ) {
      const category = tileQuery('category')
      if (url.searchParams.has('category') && category) {
        sendError(
          response,
          400,
          'bad_request',
          `category is not supported for ${layer} tiles`,
        )
        return
      }
      const source = tileQuery('source')
      if (url.searchParams.has('source') && source) {
        sendError(
          response,
          400,
          'bad_request',
          `source is not supported for ${layer} tiles`,
        )
        return
      }
    }
    const metricRaw =
      url.searchParams.get('coverageMetric') ??
      url.searchParams.get('coverage_metric')
    if (metricRaw !== null) {
      const metric = metricRaw.trim()
      if (metric !== '' && !COVERAGE_METRICS.includes(metric)) {
        sendError(response, 400, 'bad_request', COVERAGE_METRIC_MESSAGE)
        return
      }
    }
    // `bts_clusters` carries one count point so the fixture cluster layer
    // exercises geometry/symbol rendering; `network_sites` serves one Warsaw
    // point at z11 for popup/context-link e2e; the four network_* layers and
    // the four Wave 7 enriched network_* layers and all other tiles are empty
    // 200 MVT responses.
    const body =
      layer === 'bts_clusters'
        ? fixtureBtsClusterTile()
        : layer === 'network_sites'
          ? fixtureNetworkSiteTile(
              Number(tileMatch[2]),
              Number(tileMatch[3]),
              Number(tileMatch[4]),
            )
          : Buffer.alloc(0)
    response.writeHead(200, {
      'Content-Type': 'application/vnd.mapbox-vector-tile',
      'Content-Length': body.length,
      'Cache-Control': 'no-store',
    })
    response.end(body)
    return
  }

  if (path === '/api/v1/stations' && method === 'GET') {
    const query = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const items = query
      ? fixtures.stations.filter((station) =>
          `${station.station_name ?? ''} ${station.callsign ?? ''}`
            .toLowerCase()
            .includes(query),
        )
      : fixtures.stations
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/stations/diff' && method === 'GET') {
    const from = (url.searchParams.get('from') ?? '').trim()
    const to = (url.searchParams.get('to') ?? '').trim()
    if (!from) {
      sendError(response, 400, 'bad_request', 'from is required')
      return
    }
    if (!to) {
      sendError(response, 400, 'bad_request', 'to is required')
      return
    }
    if (!isValidIsoDateValue(from)) {
      sendError(response, 400, 'bad_request', 'from must be a YYYY-MM-DD date')
      return
    }
    if (!isValidIsoDateValue(to)) {
      sendError(response, 400, 'bad_request', 'to must be a YYYY-MM-DD date')
      return
    }
    if (from > to) {
      sendError(response, 400, 'bad_request', 'from must be on or before to')
      return
    }

    const base =
      from === to
        ? {
            totals: { added: 0, removed: 0, changed: 0, unchanged: 0 },
            items: [],
          }
        : fixtures.stationDiff
    sendJson(response, {
      from,
      to,
      totals: base.totals,
      ...filterPage(base.items, url),
    })
    return
  }

  let match = /^\/api\/v1\/stations\/([^/]+)\/history$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, filterPage(fixtures.historyItems, url))
    return
  }

  match = /^\/api\/v1\/stations\/([^/]+)\/nearby$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, {
      ...fixtures.nearbyResponse,
      station_id: decodeURIComponent(match[1]),
    })
    return
  }

  match = /^\/api\/v1\/stations\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const detail = fixtures.stationDetails[decodeURIComponent(match[1])]
    if (!detail) {
      sendError(response, 404, 'not_found', 'station not found')
      return
    }
    sendJson(response, detail)
    return
  }

  if (path === '/api/v1/search' && method === 'GET') {
    const q = (url.searchParams.get('q') ?? '').trim()
    if (q.length < 2 || q.length > 100) {
      sendError(response, 400, 'bad_request', 'q must be between 2 and 100 characters')
      return
    }
    const rawLimit = url.searchParams.get('limit')
    const limit = rawLimit === null ? 5 : Number(rawLimit)
    if (!Number.isInteger(limit) || limit < 1 || limit > 10) {
      sendError(response, 400, 'bad_request', 'limit must be between 1 and 10')
      return
    }

    const needle = q.toLowerCase()
    const matches = (...values) =>
      values.some(
        (value) => typeof value === 'string' && value.toLowerCase().includes(needle),
      )
    const matchesStation = (station) => {
      const detail = fixtures.stationDetails[station.id]
      return matches(
        station.station_name,
        station.callsign,
        station.location_name,
        detail?.operator_name,
        detail?.permit_number,
      )
    }
    const matchesBroadcast = (site) =>
      matches(site.name, site.city, site.address, site.external_id, site.voivodeship)

    const stations = fixtures.stations.filter(matchesStation).slice(0, limit)
    const bts_sites = fixtures.btsSites
      .filter((site) => matches(site.site_key, site.operator_name, site.location_name))
      .slice(0, limit)
    const operators = fixtures.externalOperators
      .filter((operator) => matches(operator.name, operator.nip))
      .slice(0, limit)
    const equipment = fixtures.equipmentItems
      .filter((item) => matches(item.entity_name))
      .slice(0, limit)
    const broadcast_sites = [
      ...fixtures.dabSites
        .filter(matchesBroadcast)
        .slice(0, limit)
        .map((site) => ({ service: 'DAB', site })),
      ...fixtures.dvbSites
        .filter(matchesBroadcast)
        .slice(0, limit)
        .map((site) => ({ service: 'DVB', site })),
    ].slice(0, limit)
    const amateur_nodes = fixtures.amateurNodes
      .filter((node) =>
        matches(node.callsign, node.name, node.location_text, node.external_id),
      )
      .slice(0, limit)

    sendJson(response, {
      query: q,
      stations,
      bts_sites,
      operators,
      equipment,
      broadcast_sites,
      amateur_nodes,
    })
    return
  }

  if (path === '/api/v1/scan' && method === 'GET') {
    sendJson(response, filterPage([], url))
    return
  }

  if (path === '/api/v1/los' && method === 'GET') {
    sendJson(response, {
      station_id: 'station-1',
      channel_id: 1,
      distance_km: 12.4,
      bearing_deg: 45,
      eirp_dbm: 50,
      path_loss_db: 118,
      received_power_dbm: -68,
      audibility: 'AUDIBLE',
      curvature_drop_m: 12.1,
      fresnel_radius_m: 18.4,
      los_clear: true,
    })
    return
  }

  if (path === '/api/v1/export/manifest' && method === 'GET') {
    sendJson(response, fixtures.exportManifest)
    return
  }

  if (path === '/api/v1/export/dataset' && method === 'GET') {
    sendDatasetFile(response, url)
    return
  }

  if (path === '/api/v1/export/chirp' && method === 'GET') {
    const csv = 'Location,Name,Frequency,Duplex,Offset,Tone\n52.2297,SP5ABC,145.500000,-0.600000,0.600000,'
    response.writeHead(200, {
      'Content-Type': 'text/csv; charset=utf-8',
      'Content-Disposition': 'attachment; filename="rf-chirp-20261214.csv"',
      'Content-Length': Buffer.byteLength(csv),
    })
    response.end(csv)
    return
  }

  if (
    (path === '/api/v1/export/stations' ||
      path === '/api/v1/export/repeaters') &&
    method === 'GET'
  ) {
    sendExportFile(
      response,
      url,
      path === '/api/v1/export/stations' ? 'stations' : 'repeaters',
    )
    return
  }

  // --- Data sources / About ----------------------------------------------
  if (path === '/api/v1/data-sources' && method === 'GET') {
    sendJson(response, {
      generated_at: fixtures.FIXTURE_NOW,
      sources: fixtures.dataSources,
    })
    return
  }

  // --- Live ---------------------------------------------------------------
  if (path === '/api/v1/live/summary' && method === 'GET') {
    sendJson(response, fixtures.liveSummary)
    return
  }

  if (path === '/api/v1/live/repeaters' && method === 'GET') {
    sendJson(response, filterPage(fixtures.liveRepeaters, url))
    return
  }
  match = /^\/api\/v1\/live\/repeaters\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const id = decodeURIComponent(match[1])
    const detail = fixtures.liveRepeaterDetails[id] ?? fixtures.liveRepeaters[0]
    sendJson(response, detail)
    return
  }

  if (path === '/api/v1/live/sondes' && method === 'GET') {
    sendJson(response, filterPage(fixtures.liveSondes, url))
    return
  }
  match = /^\/api\/v1\/live\/sondes\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const serial = decodeURIComponent(match[1])
    sendJson(
      response,
      fixtures.liveSondeDetails[serial] ?? fixtures.liveSondeDetails['E2E-SONDE'],
    )
    return
  }

  if (path === '/api/v1/live/aprs' && method === 'GET') {
    sendJson(response, filterPage(fixtures.liveAprs, url))
    return
  }
  match = /^\/api\/v1\/live\/aprs\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const callsign = decodeURIComponent(match[1])
    sendJson(
      response,
      fixtures.liveAprsDetails[callsign] ?? fixtures.liveAprsDetails['SQ9IAB-13'],
    )
    return
  }

  if (path === '/api/v1/live/mesh-nodes' && method === 'GET') {
    sendJson(response, filterPage(fixtures.liveMeshNodes, url))
    return
  }
  match = /^\/api\/v1\/live\/mesh-nodes\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const id = decodeURIComponent(match[1])
    sendJson(
      response,
      fixtures.liveMeshNodeDetails[id] ?? fixtures.liveMeshNodeDetails['7'],
    )
    return
  }

  if (path === '/api/v1/live/web-sdrs' && method === 'GET') {
    sendJson(response, filterPage(fixtures.liveWebSdrs, url))
    return
  }

  // --- BTS ----------------------------------------------------------------
  if (path === '/api/v1/bts/events' && method === 'GET') {
    const eventTypeRaw = (url.searchParams.get('event_type') ?? '').trim()
    const eventType = eventTypeRaw
    const siteKey = (url.searchParams.get('site_key') ?? '').trim()
    if (eventType && !BTS_EVENT_TYPES.includes(eventType)) {
      sendError(
        response,
        400,
        'bad_request',
        `event_type must be one of ${BTS_EVENT_TYPES.join(', ')}`,
      )
      return
    }
    if (siteKey && !BTS_SITE_KEY_RE.test(siteKey)) {
      sendError(
        response,
        400,
        'bad_request',
        'site_key must match ^(uke:[0-9a-f]{16}|cell:[0-9]+)$',
      )
      return
    }

    const items = fixtures.btsEvents.filter((event) => {
      if (eventType && event.event_type !== eventType) return false
      if (siteKey && event.site_key !== siteKey) return false
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/bts' && method === 'GET') {
    const q = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const source = url.searchParams.get('source')
    const operator = url.searchParams.get('operator')
    const status = url.searchParams.get('status')
    let items = fixtures.btsSites.filter((site) => {
      if (q) {
        const haystack = `${site.site_key} ${site.operator_name ?? ''} ${site.location_name ?? ''}`.toLowerCase()
        if (!haystack.includes(q)) return false
      }
      if (source && source !== 'all') {
        if (source === 'uke' && !site.has_uke) return false
        if (source === 'opencellid' && !site.has_opencellid) return false
        if (source === 'matched' && site.match_state !== 'MATCHED') return false
        if (source === 'ambiguous' && site.match_state !== 'AMBIGUOUS') return false
      }
      if (operator && operator !== 'all' && site.operator_key !== operator) return false
      if (status && status !== 'all' && site.status !== status) return false
      return true
    })

    const limit = Number(url.searchParams.get('limit') ?? 50)
    const offset = Number(url.searchParams.get('offset') ?? 0)
    sendJson(response, {
      ...fixtures.page(items.slice(offset, offset + limit), items.length, limit, offset),
      refreshed_at: fixtures.FIXTURE_NOW,
      source_enabled: true,
    })
    return
  }
  match = /^\/api\/v1\/bts\/(.+)$/.exec(path)
  if (match && method === 'GET') {
    const siteKey = decodeURIComponent(match[1])
    const detail = fixtures.btsDetails[siteKey]
    if (!detail) {
      sendError(response, 404, 'not_found', 'BTS site not found')
      return
    }
    sendJson(response, detail)
    return
  }

  // --- Analytics & propagation -------------------------------------------
  if (path === '/api/v1/analytics/coverage/trends' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(
        response,
        400,
        'bad_request',
        'as_of is not supported for current data',
      )
      return
    }
    const monthsRaw = (url.searchParams.get('months') ?? '').trim()
    let months = 12
    if (monthsRaw) {
      if (!/^\d+$/.test(monthsRaw)) {
        sendError(
          response,
          400,
          'bad_request',
          'months must be an integer between 1 and 24',
        )
        return
      }
      months = Number(monthsRaw)
      if (!Number.isInteger(months) || months < 1 || months > 24) {
        sendError(
          response,
          400,
          'bad_request',
          'months must be between 1 and 24',
        )
        return
      }
    }
    sendJson(response, fixtures.coverageTrends(months))
    return
  }

  if (path === '/api/v1/analytics/coverage/regions' && method === 'GET') {
    const parsed = parseCoverageQuery(url)
    if (parsed.error) {
      sendError(response, 400, 'bad_request', parsed.error)
      return
    }
    const rawLevel = (url.searchParams.get('level') ?? '').trim()
    if (rawLevel && rawLevel !== '1' && rawLevel !== '2') {
      sendError(response, 400, 'bad_request', 'level must be 1 or 2')
      return
    }
    const level = rawLevel === '2' ? 2 : 1
    sendJson(response, fixtures.coverageRegionsFor(parsed.filters, level))
    return
  }

  if (path === '/api/v1/analytics/bts' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(
        response,
        400,
        'bad_request',
        'as_of is not supported for current data',
      )
      return
    }
    sendJson(response, fixtures.btsAnalytics)
    return
  }

  if (path === '/api/v1/analytics/coverage' && method === 'GET') {
    const parsed = parseCoverageQuery(url)
    if (parsed.error) {
      sendError(response, 400, 'bad_request', parsed.error)
      return
    }
    sendJson(response, fixtures.coverageResponseFor(parsed.filters))
    return
  }

  if (path === '/api/v1/propagation/summary' && method === 'GET') {
    sendJson(response, fixtures.propagationSummary)
    return
  }

  if (path === '/api/v1/propagation/observations' && method === 'GET') {
    const product = url.searchParams.get('product') ?? ''
    const hours = Number(url.searchParams.get('hours') ?? 24)
    sendJson(response, fixtures.propagationSeries(product, hours))
    return
  }

  if (path === '/api/v1/propagation/drap/grid' && method === 'GET') {
    sendJson(response, fixtures.propagationDrapGrid)
    return
  }

  // --- Notification center and preferences --------------------------------
  if (path === '/api/v1/notifications' && method === 'GET') {
    const status = (url.searchParams.get('status') ?? '').trim() || 'unread'
    if (!['unread', 'all', 'dismissed'].includes(status)) {
      sendError(
        response,
        400,
        'invalid_notification_status',
        'status must be one of unread, all, dismissed',
      )
      return
    }
    const filtered = notificationState
      .filter((item) => {
        if (status === 'unread') {
          return item.read_at === null && item.dismissed_at === null
        }
        if (status === 'dismissed') {
          return item.dismissed_at !== null
        }
        return item.dismissed_at === null
      })
      .sort(
        (left, right) =>
          right.created_at.localeCompare(left.created_at) ||
          right.id.localeCompare(left.id),
      )
    const rawLimit = Number(url.searchParams.get('limit') ?? 50)
    const rawOffset = Number(url.searchParams.get('offset') ?? 0)
    const limit = Number.isFinite(rawLimit)
      ? Math.min(200, Math.max(1, Math.trunc(rawLimit)))
      : 50
    const offset =
      Number.isFinite(rawOffset) && rawOffset > 0 ? Math.trunc(rawOffset) : 0
    sendJson(response, {
      items: filtered.slice(offset, offset + limit),
      total: filtered.length,
      limit,
      offset,
    })
    return
  }

  if (path === '/api/v1/notifications/unread-count' && method === 'GET') {
    sendJson(response, {
      unread: notificationState.filter(
        (item) => item.read_at === null && item.dismissed_at === null,
      ).length,
    })
    return
  }

  if (path === '/api/v1/notifications/read-all' && method === 'POST') {
    let updated = 0
    for (const item of notificationState) {
      if (item.read_at === null && item.dismissed_at === null) {
        item.read_at = fixtures.FIXTURE_NOW
        item.status = 'READ'
        updated += 1
      }
    }
    sendJson(response, { updated })
    return
  }

  match = /^\/api\/v1\/notifications\/([^/]+)\/(read|dismiss)$/.exec(path)
  if (match && method === 'POST') {
    const id = decodeURIComponent(match[1])
    const action = match[2]
    const target = notificationState.find((item) => item.id === id)
    if (!target) {
      sendError(response, 404, 'notification_not_found', 'notification not found')
      return
    }
    if (action === 'read') {
      if (target.read_at === null) target.read_at = fixtures.FIXTURE_NOW
      if (target.dismissed_at === null) target.status = 'READ'
    } else {
      if (target.dismissed_at === null) target.dismissed_at = fixtures.FIXTURE_NOW
      if (target.read_at === null) target.read_at = fixtures.FIXTURE_NOW
      target.status = 'DISMISSED'
    }
    sendJson(response, target)
    return
  }

  if (path === '/api/v1/me/preferences' && method === 'GET') {
    sendJson(response, preferencesState)
    return
  }

  if (path === '/api/v1/me/preferences' && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'invalid_json', 'invalid JSON body')
      return
    }
    if (typeof body !== 'object' || body === null || Array.isArray(body)) {
      sendError(response, 422, 'unprocessable', 'body must be an object')
      return
    }
    const allowedKeys = new Set([
      'toast_enabled',
      'sound_enabled',
      'default_map_query',
      'frequency_unit',
      'distance_unit',
    ])
    if (Object.keys(body).some((key) => !allowedKeys.has(key))) {
      sendError(response, 422, 'unprocessable', 'unknown preference field')
      return
    }
    const next = { ...preferencesState }
    if (Object.prototype.hasOwnProperty.call(body, 'toast_enabled')) {
      if (typeof body.toast_enabled !== 'boolean') {
        sendError(
          response,
          422,
          'invalid_toast_enabled',
          'toast_enabled must be a boolean',
        )
        return
      }
      next.toast_enabled = body.toast_enabled
    }
    if (Object.prototype.hasOwnProperty.call(body, 'sound_enabled')) {
      if (typeof body.sound_enabled !== 'boolean') {
        sendError(
          response,
          422,
          'invalid_sound_enabled',
          'sound_enabled must be a boolean',
        )
        return
      }
      next.sound_enabled = body.sound_enabled
    }
    if (Object.prototype.hasOwnProperty.call(body, 'default_map_query')) {
      const query = body.default_map_query
      if (query !== null && typeof query !== 'string') {
        sendError(
          response,
          422,
          'invalid_default_map_query',
          'default_map_query must be null or a non-empty map query string',
        )
        return
      }
      if (typeof query === 'string') {
        if (query.trim() === '') {
          sendError(
            response,
            422,
            'invalid_default_map_query',
            'default_map_query must be null or a non-empty map query string',
          )
          return
        }
        const validated = validateViewQuery(query)
        if (validated.error) {
          sendError(response, 422, 'invalid_default_map_query', validated.error)
          return
        }
      }
      next.default_map_query = query
    }
    if (Object.prototype.hasOwnProperty.call(body, 'frequency_unit')) {
      if (!['auto', 'mhz', 'ghz'].includes(body.frequency_unit)) {
        sendError(
          response,
          422,
          'invalid_frequency_unit',
          'frequency_unit must be one of auto, mhz, ghz',
        )
        return
      }
      next.frequency_unit = body.frequency_unit
    }
    if (Object.prototype.hasOwnProperty.call(body, 'distance_unit')) {
      if (!['km', 'mi'].includes(body.distance_unit)) {
        sendError(
          response,
          422,
          'invalid_distance_unit',
          'distance_unit must be one of km, mi',
        )
        return
      }
      next.distance_unit = body.distance_unit
    }
    next.updated_at = fixtures.FIXTURE_NOW
    preferencesState = next
    sendJson(response, preferencesState)
    return
  }

  // --- Personal saved map views & favorites -------------------------------
  if (path === '/api/v1/me/map-views' && method === 'GET') {
    sendJson(response, { items: sortedMapViews() })
    return
  }

  if (path === '/api/v1/me/map-views' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'invalid_json', 'invalid JSON body')
      return
    }
    const name = validateViewName(body.name)
    if (name.error) {
      sendError(response, 422, name.code, name.error)
      return
    }
    const query = validateViewQuery(body.query)
    if (query.error) {
      sendError(response, 422, 'invalid_view_query', query.error)
      return
    }
    if (savedViewState.length >= 50) {
      sendError(response, 409, 'map_view_limit_reached', 'map view limit reached')
      return
    }
    if (
      savedViewState.some(
        (view) => view.name.toLowerCase() === name.value.toLowerCase(),
      )
    ) {
      sendError(
        response,
        409,
        'map_view_name_taken',
        'a map view with this name already exists',
      )
      return
    }
    const created = {
      id: randomUUID(),
      name: name.value,
      query: query.value,
      created_at: fixtures.FIXTURE_NOW,
      updated_at: fixtures.FIXTURE_NOW,
    }
    savedViewState.push(created)
    sendJson(response, created, 201)
    return
  }

  match = /^\/api\/v1\/me\/map-views\/([^/]+)$/.exec(path)
  if (match && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'invalid_json', 'invalid JSON body')
      return
    }
    if (body.name === undefined && body.query === undefined) {
      sendError(
        response,
        422,
        'invalid_view_update',
        'at least one of name or query is required',
      )
      return
    }
    const id = decodeURIComponent(match[1])
    const target = savedViewState.find((view) => view.id === id)
    if (!target) {
      sendError(response, 404, 'map_view_not_found', 'map view not found')
      return
    }
    let nextName
    if (body.name !== undefined) {
      const name = validateViewName(body.name)
      if (name.error) {
        sendError(response, 422, name.code, name.error)
        return
      }
      if (
        savedViewState.some(
          (view) =>
            view.id !== id &&
            view.name.toLowerCase() === name.value.toLowerCase(),
        )
      ) {
        sendError(
          response,
          409,
          'map_view_name_taken',
          'a map view with this name already exists',
        )
        return
      }
      nextName = name.value
    }
    let nextQuery
    if (body.query !== undefined) {
      const query = validateViewQuery(body.query)
      if (query.error) {
        sendError(response, 422, 'invalid_view_query', query.error)
        return
      }
      nextQuery = query.value
    }
    if (nextName !== undefined) target.name = nextName
    if (nextQuery !== undefined) target.query = nextQuery
    target.updated_at = fixtures.FIXTURE_NOW
    sendJson(response, target)
    return
  }

  if (match && method === 'DELETE') {
    const id = decodeURIComponent(match[1])
    const index = savedViewState.findIndex((view) => view.id === id)
    if (index === -1) {
      sendError(response, 404, 'map_view_not_found', 'map view not found')
      return
    }
    savedViewState.splice(index, 1)
    sendNoContent(response)
    return
  }

  if (path === '/api/v1/me/favorites' && method === 'GET') {
    const rawType = (url.searchParams.get('entity_type') ?? '').trim()
    if (rawType && !FAVORITE_ENTITY_TYPES.includes(rawType)) {
      sendError(
        response,
        422,
        'invalid_entity_type',
        FAVORITE_ENTITY_TYPE_MESSAGE,
      )
      return
    }
    const items = rawType
      ? favoriteState.filter((item) => item.entity_type === rawType)
      : favoriteState
    sendJson(response, { items })
    return
  }

  match = /^\/api\/v1\/me\/favorites\/([^/]+)\/([^/]+)$/.exec(path)
  if (match && (method === 'PUT' || method === 'DELETE')) {
    const entityType = decodeURIComponent(match[1])
    if (!FAVORITE_ENTITY_TYPES.includes(entityType)) {
      sendError(
        response,
        422,
        'invalid_entity_type',
        FAVORITE_ENTITY_TYPE_MESSAGE,
      )
      return
    }
    const rawKey = decodeURIComponent(match[2])

    if (method === 'DELETE') {
      // Unavailable favorites stay removable even when the entity no longer
      // resolves; accept any stored key before applying new-write validation.
      const storedIndex = favoriteState.findIndex(
        (item) =>
          item.entity_type === entityType &&
          (item.entity_key === rawKey ||
            item.entity_key === rawKey.toLowerCase()),
      )
      if (storedIndex !== -1) {
        favoriteState.splice(storedIndex, 1)
        sendNoContent(response)
        return
      }
      const validatedKey = validateFavoriteKey(entityType, rawKey)
      if (validatedKey.error) {
        sendError(
          response,
          422,
          'invalid_favorite_entity_key',
          validatedKey.error,
        )
        return
      }
      sendNoContent(response)
      return
    }

    const validatedKey = validateFavoriteKey(entityType, rawKey)
    if (validatedKey.error) {
      sendError(
        response,
        422,
        'invalid_favorite_entity_key',
        validatedKey.error,
      )
      return
    }
    const entityKey = validatedKey.value

    const resolved = resolveFavorite(entityType, entityKey)
    if (!resolved) {
      sendError(
        response,
        404,
        'favorite_entity_not_found',
        'favorite entity not found',
      )
      return
    }
    const existing = favoriteState.find(
      (item) =>
        item.entity_type === entityType && item.entity_key === entityKey,
    )
    if (existing) {
      sendJson(response, existing, 200)
      return
    }
    if (favoriteState.length >= 200) {
      sendError(
        response,
        409,
        'favorite_limit_reached',
        'favorite limit reached',
      )
      return
    }
    const created = { ...resolved, created_at: fixtures.FIXTURE_NOW }
    favoriteState.unshift(created)
    sendJson(response, created, 201)
    return
  }

  // --- Push notifications -------------------------------------------------
  if (path === '/api/v1/push/config' && method === 'GET') {
    sendJson(response, { enabled: false, vapid_public_key: null })
    return
  }

  if (path === '/api/v1/push/subscriptions' && method === 'GET') {
    sendJson(response, { items: pushSubscriptionState })
    return
  }

  if (path === '/api/v1/push/subscriptions' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const endpoint =
      typeof body.endpoint === 'string' ? body.endpoint.trim() : ''
    const p256dh =
      typeof body.keys?.p256dh === 'string' ? body.keys.p256dh.trim() : ''
    const auth =
      typeof body.keys?.auth === 'string' ? body.keys.auth.trim() : ''
    if (!endpoint || !p256dh || !auth) {
      sendError(
        response,
        422,
        'invalid_push_subscription',
        'endpoint and keys are required',
      )
      return
    }
    const existingId = [...pushSubscriptionEndpoints.entries()].find(
      ([, stored]) => stored === endpoint,
    )?.[0]
    if (existingId) {
      const existing = pushSubscriptionSummaries.get(existingId)
      sendJson(response, existing, 201)
      return
    }
    if (pushSubscriptionState.length >= 10) {
      sendError(
        response,
        409,
        'push_subscription_limit_reached',
        'push subscription limit reached',
      )
      return
    }
    let endpointHost = ''
    try {
      endpointHost = new URL(endpoint).hostname
    } catch {
      endpointHost = ''
    }
    const summary = {
      id: `push-${randomUUID()}`,
      endpoint_host: endpointHost,
      created_at: fixtures.FIXTURE_NOW,
      last_success_at: null,
      last_failure_at: null,
      failure_count: 0,
    }
    pushSubscriptionEndpoints.set(summary.id, endpoint)
    pushSubscriptionSummaries.set(summary.id, summary)
    pushSubscriptionState.unshift(summary)
    sendJson(response, summary, 201)
    return
  }

  match = /^\/api\/v1\/push\/subscriptions\/([^/]+)$/.exec(path)
  if (match && method === 'DELETE') {
    const id = decodeURIComponent(match[1])
    const index = pushSubscriptionState.findIndex((item) => item.id === id)
    if (index === -1) {
      sendError(response, 404, 'not_found', 'push subscription not found')
      return
    }
    pushSubscriptionState.splice(index, 1)
    pushSubscriptionEndpoints.delete(id)
    pushSubscriptionSummaries.delete(id)
    sendNoContent(response)
    return
  }

  if (path === '/api/v1/push/unsubscribe' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    const endpoint =
      typeof body.endpoint === 'string' ? body.endpoint.trim() : ''
    if (endpoint) {
      for (const [id, stored] of [...pushSubscriptionEndpoints.entries()]) {
        if (stored === endpoint) {
          pushSubscriptionEndpoints.delete(id)
          pushSubscriptionSummaries.delete(id)
          const index = pushSubscriptionState.findIndex(
            (item) => item.id === id,
          )
          if (index !== -1) {
            pushSubscriptionState.splice(index, 1)
          }
        }
      }
    }
    sendNoContent(response)
    return
  }

  // --- Watchdogs ----------------------------------------------------------
  if (path === '/api/v1/watchdogs/feed-token' && method === 'GET') {
    sendJson(response, {
      enabled: feedTokenState !== null,
      created_at: feedTokenState?.created_at ?? null,
      last_used_at: feedTokenState?.last_used_at ?? null,
    })
    return
  }

  if (path === '/api/v1/watchdogs/feed-token' && method === 'POST') {
    feedTokenSequence += 1
    const token = `rfwf_${`e2e-feed-${feedTokenSequence}`.padEnd(43, 'x')}`
    feedTokenState = {
      token,
      created_at: fixtures.FIXTURE_NOW,
      last_used_at: null,
    }
    sendJson(
      response,
      {
        token,
        feed_path: `/api/v1/feeds/watchdogs/${token}.atom`,
        created_at: feedTokenState.created_at,
      },
      201,
    )
    return
  }

  if (path === '/api/v1/watchdogs/feed-token' && method === 'DELETE') {
    feedTokenState = null
    sendNoContent(response)
    return
  }

  if (path === '/api/v1/watchdogs/events' && method === 'GET') {
    sendJson(response, filterPage(fixtures.watchdogEvents, url))
    return
  }

  if (path === '/api/v1/watchdogs' && method === 'GET') {
    sendJson(response, filterPage(watchdogState, url))
    return
  }

  if (path === '/api/v1/watchdogs' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const merged = mergeWatchdogBody(null, body, true)
    if (merged.error) {
      sendError(
        response,
        merged.error.status,
        merged.error.code,
        merged.error.message,
      )
      return
    }
    watchdogState.unshift(merged.value)
    sendJson(response, merged.value, 201)
    return
  }

  match = /^\/api\/v1\/watchdogs\/([^/]+)\/events$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, filterPage(fixtures.watchdogEvents, url))
    return
  }

  match = /^\/api\/v1\/watchdogs\/([^/]+)\/test$/.exec(path)
  if (match && method === 'POST') {
    sendJson(response, { queued: true })
    return
  }

  match = /^\/api\/v1\/watchdogs\/([^/]+)$/.exec(path)
  if (match && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const id = decodeURIComponent(match[1])
    const index = watchdogState.findIndex((watchdog) => watchdog.id === id)
    if (index === -1) {
      sendError(response, 404, 'not_found', 'watchdog not found')
      return
    }
    const merged = mergeWatchdogBody(watchdogState[index], body, false)
    if (merged.error) {
      sendError(
        response,
        merged.error.status,
        merged.error.code,
        merged.error.message,
      )
      return
    }
    watchdogState[index] = merged.value
    sendJson(response, merged.value)
    return
  }
  if (match && method === 'DELETE') {
    const id = decodeURIComponent(match[1])
    const index = watchdogState.findIndex((watchdog) => watchdog.id === id)
    if (index === -1) {
      sendError(response, 404, 'not_found', 'watchdog not found')
      return
    }
    watchdogState.splice(index, 1)
    sendNoContent(response)
    return
  }

  // --- Open data ----------------------------------------------------------
  if (path === '/api/v1/external-operators' && method === 'GET') {
    sendJson(response, filterPage(fixtures.externalOperators, url))
    return
  }

  if (path === '/api/v1/equipment' && method === 'GET') {
    sendJson(response, filterPage(fixtures.equipmentItems, url))
    return
  }
  match = /^\/api\/v1\/equipment\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, fixtures.equipmentDetail)
    return
  }

  if (path === '/api/v1/numbering-plans' && method === 'GET') {
    sendJson(response, filterPage(fixtures.numberingPlans, url))
    return
  }

  match = /^\/api\/v1\/satellites\/(\d+)$/.exec(path)
  if (match && method === 'GET') {
    const detail = fixtures.satelliteDetails[Number(match[1])]
    if (!detail) {
      sendError(response, 404, 'not_found', 'satellite not found')
      return
    }
    sendJson(response, detail)
    return
  }

  match = /^\/api\/v1\/satellites\/(\d+)\/passes\.ics$/.exec(path)
  if (match && method === 'GET') {
    const noradId = Number(match[1])
    const detail = fixtures.satelliteDetails[noradId]
    if (!detail) {
      sendError(response, 404, 'not_found', 'satellite not found')
      return
    }
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for satellite passes')
      return
    }
    const rawLat = url.searchParams.get('lat')
    const rawLon = url.searchParams.get('lon')
    if (rawLat === null || rawLon === null) {
      sendError(response, 400, 'bad_request', 'lat and lon are required')
      return
    }
    const lat = Number(rawLat)
    const lon = Number(rawLon)
    if (!Number.isFinite(lat) || lat < -90 || lat > 90) {
      sendError(response, 400, 'bad_request', 'lat must be between -90 and 90')
      return
    }
    if (!Number.isFinite(lon) || lon < -180 || lon > 180) {
      sendError(response, 400, 'bad_request', 'lon must be between -180 and 180')
      return
    }
    const rawHours = url.searchParams.get('hours')
    const hours = rawHours === null ? 24 : Number(rawHours)
    if (!Number.isInteger(hours) || hours < 1 || hours > 72) {
      sendError(response, 400, 'bad_request', 'hours must be between 1 and 72')
      return
    }
    const rawMinElevation = url.searchParams.get('min_elevation_deg')
    const minElevation = rawMinElevation === null ? 10 : Number(rawMinElevation)
    if (!Number.isFinite(minElevation) || minElevation < 0 || minElevation > 90) {
      sendError(response, 400, 'bad_request', 'min_elevation_deg must be between 0 and 90')
      return
    }
    const rawLimit = url.searchParams.get('limit')
    const limit = rawLimit === null ? 20 : Number(rawLimit)
    if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
      sendError(response, 400, 'bad_request', 'limit must be between 1 and 50')
      return
    }
    if (!detail.tle_epoch) {
      sendError(response, 422, 'satellite_has_no_tle', 'satellite has no active TLE')
      return
    }
    const body = renderFixturePassesIcs(
      detail,
      fixtures.satellitePasses.slice(0, limit),
      new Date(fixtures.FIXTURE_NOW),
    )
    const filenameDate = fixtures.FIXTURE_DATE.replaceAll('-', '')
    response.writeHead(200, {
      'Content-Type': 'text/calendar; charset=utf-8',
      'Content-Disposition': `attachment; filename="rf-passes-${noradId}-${filenameDate}.ics"`,
      'Content-Length': Buffer.byteLength(body),
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
    })
    response.end(body)
    return
  }

  match = /^\/api\/v1\/satellites\/(\d+)\/passes$/.exec(path)
  if (match && method === 'GET') {
    const noradId = Number(match[1])
    const detail = fixtures.satelliteDetails[noradId]
    if (!detail) {
      sendError(response, 404, 'not_found', 'satellite not found')
      return
    }

    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for satellite passes')
      return
    }

    const rawLat = url.searchParams.get('lat')
    const rawLon = url.searchParams.get('lon')
    if (rawLat === null || rawLon === null) {
      sendError(response, 400, 'bad_request', 'lat and lon are required')
      return
    }
    const lat = Number(rawLat)
    const lon = Number(rawLon)
    if (!Number.isFinite(lat) || lat < -90 || lat > 90) {
      sendError(response, 400, 'bad_request', 'lat must be between -90 and 90')
      return
    }
    if (!Number.isFinite(lon) || lon < -180 || lon > 180) {
      sendError(response, 400, 'bad_request', 'lon must be between -180 and 180')
      return
    }

    const rawHours = url.searchParams.get('hours')
    const hours = rawHours === null ? 24 : Number(rawHours)
    if (!Number.isInteger(hours) || hours < 1 || hours > 72) {
      sendError(response, 400, 'bad_request', 'hours must be between 1 and 72')
      return
    }

    const rawMinElevation = url.searchParams.get('min_elevation_deg')
    const minElevation = rawMinElevation === null ? 10 : Number(rawMinElevation)
    if (!Number.isFinite(minElevation) || minElevation < 0 || minElevation > 90) {
      sendError(response, 400, 'bad_request', 'min_elevation_deg must be between 0 and 90')
      return
    }

    const rawLimit = url.searchParams.get('limit')
    const limit = rawLimit === null ? 20 : Number(rawLimit)
    if (!Number.isInteger(limit) || limit < 1 || limit > 50) {
      sendError(response, 400, 'bad_request', 'limit must be between 1 and 50')
      return
    }

    if (!detail.tle_epoch) {
      sendError(response, 422, 'satellite_has_no_tle', 'satellite has no active TLE')
      return
    }

    sendJson(response, {
      norad_cat_id: noradId,
      observer: { lat, lon },
      generated_at: fixtures.FIXTURE_NOW,
      hours,
      min_elevation_deg: minElevation,
      passes: fixtures.satellitePasses.slice(0, limit),
    })
    return
  }

  if (path === '/api/v1/satellites' && method === 'GET') {
    const q = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const items = q
      ? fixtures.satellites.filter((satellite) =>
          `${satellite.name} ${satellite.alt_names ?? ''} ${satellite.norad_cat_id}`
            .toLowerCase()
            .includes(q),
        )
      : fixtures.satellites
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/lorawan/gateways' && method === 'GET') {
    sendJson(response, filterPage(fixtures.lorawanGateways, url))
    return
  }

  if (path === '/api/v1/environment/air-quality/summary' && method === 'GET') {
    sendJson(response, fixtures.airQualitySummary)
    return
  }
  if (path === '/api/v1/environment/air-quality/stations' && method === 'GET') {
    sendJson(response, filterPage(fixtures.airQualityStations, url))
    return
  }
  match = /^\/api\/v1\/environment\/air-quality\/stations\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const station =
      fixtures.airQualityStations.find(
        (item) => item.id === decodeURIComponent(match[1]),
      ) ?? fixtures.airQualityStations[0]
    sendJson(response, { station, current: [] })
    return
  }

  if (path === '/api/v1/broadcast/dab/summary' && method === 'GET') {
    sendJson(response, fixtures.dabSummary)
    return
  }
  if (path === '/api/v1/broadcast/dab/networks' && method === 'GET') {
    sendJson(response, filterPage(fixtures.dabNetworks, url))
    return
  }
  if (path === '/api/v1/broadcast/dab/sites' && method === 'GET') {
    sendJson(response, filterPage(fixtures.dabSites, url))
    return
  }
  if (path === '/api/v1/broadcast/dvb/summary' && method === 'GET') {
    sendJson(response, fixtures.dvbSummary)
    return
  }
  if (path === '/api/v1/broadcast/dvb/networks' && method === 'GET') {
    sendJson(response, filterPage(fixtures.dvbNetworks, url))
    return
  }
  if (path === '/api/v1/broadcast/dvb/sites' && method === 'GET') {
    sendJson(response, filterPage(fixtures.dvbSites, url))
    return
  }
  match = /^\/api\/v1\/broadcast\/(dab|dvb)\/sites\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const sites = match[1] === 'dab' ? fixtures.dabSites : fixtures.dvbSites
    const site = sites[0]
    sendJson(response, { site, transmitters: [] })
    return
  }

  if (path === '/api/v1/amateur/networks' && method === 'GET') {
    sendJson(response, filterPage(fixtures.amateurNetworks, url))
    return
  }
  if (path === '/api/v1/amateur/talkgroups' && method === 'GET') {
    sendJson(response, filterPage(fixtures.amateurTalkgroups, url))
    return
  }
  if (path === '/api/v1/amateur/nodes' && method === 'GET') {
    sendJson(response, filterPage(fixtures.amateurNodes, url))
    return
  }
  match = /^\/api\/v1\/amateur\/nodes\/([^/]+)\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, fixtures.amateurNodes[0])
    return
  }
  if (path === '/api/v1/amateur/reflectors' && method === 'GET') {
    sendJson(response, filterPage(fixtures.amateurReflectors, url))
    return
  }

  if (path === '/api/v1/maritime/zones' && method === 'GET') {
    sendJson(response, filterPage(fixtures.maritimeZones, url))
    return
  }
  if (path === '/api/v1/maritime/ports' && method === 'GET') {
    sendJson(response, filterPage(fixtures.maritimePorts, url))
    return
  }
  if (path === '/api/v1/maritime/features' && method === 'GET') {
    sendJson(response, filterPage(fixtures.maritimeFeatures, url))
    return
  }
  if (path === '/api/v1/maritime/bathymetry' && method === 'GET') {
    sendJson(response, fixtures.maritimeBathymetry)
    return
  }
  if (path === '/api/v1/maritime/habitats' && method === 'GET') {
    sendJson(response, filterPage(fixtures.maritimeHabitats, url))
    return
  }
  if (path === '/api/v1/maritime/human-activities' && method === 'GET') {
    sendJson(response, filterPage(fixtures.maritimeFeatures, url))
    return
  }

  if (path === '/api/infra/v1/sources' && method === 'GET') {
    sendJson(response, fixtures.atlasSources)
    return
  }
  if (path === '/api/infra/v1/probes' && method === 'GET') {
    sendJson(response, filterPage(fixtures.atlasProbes, url))
    return
  }

  // --- Network cities and infrastructure (Wave 6) --------------------------
  if (path === '/api/infra/v1/network/sources' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    sendJson(response, {
      generated_at: fixtures.FIXTURE_NOW,
      sources: fixtures.networkSources,
    })
    return
  }

  if (path === '/api/infra/v1/network/cities' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = normalizedParam(url, 'country')?.toUpperCase()
    const q = normalizedParam(url, 'q')?.toLowerCase()
    const operator = normalizedParam(url, 'operator')?.toLowerCase()
    const trafficClass = normalizedParam(url, 'traffic_class')
    const minPopulationRaw = normalizedParam(url, 'min_population')
    const minPopulation =
      minPopulationRaw && /^\d+$/.test(minPopulationRaw)
        ? Number(minPopulationRaw)
        : null
    const items = fixtures.networkCities.filter((city) => {
      if (country && city.country_code !== country) return false
      if (
        q &&
        !`${city.name} ${city.city_key} ${city.country_code}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      const detail = fixtures.networkCityDetails[city.id]
      const operators = detail?.operators ?? []
      if (
        operator &&
        !operators.some((item) =>
          `${item.name} ${item.operator_type}`.toLowerCase().includes(operator),
        )
      ) {
        return false
      }
      if (
        trafficClass &&
        !operators.some((item) => item.info_traffic === trafficClass)
      ) {
        return false
      }
      if (
        minPopulation !== null &&
        (city.population ?? 0) < minPopulation
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  match = /^\/api\/infra\/v1\/network\/cities\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawId = decodeURIComponent(match[1])
    const detail = /^\d+$/.test(rawId)
      ? fixtures.networkCityDetails[Number(rawId)]
      : undefined
    if (!detail) {
      sendError(response, 404, 'not_found', 'city not found')
      return
    }
    sendJson(response, detail)
    return
  }

  if (path === '/api/infra/v1/network/facilities' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = normalizedParam(url, 'country')?.toUpperCase()
    const cityId = normalizedParam(url, 'city_id')
    const operator = normalizedParam(url, 'operator')?.toLowerCase()
    const type = normalizedParam(url, 'type')?.toUpperCase()
    const status = normalizedParam(url, 'status')?.toUpperCase()
    const source = normalizedParam(url, 'source')?.toUpperCase()
    const q = normalizedParam(url, 'q')?.toLowerCase()
    const items = fixtures.networkFacilities.filter((facility) => {
      if (country && facility.country_code !== country) return false
      if (cityId && String(facility.city_id ?? '') !== cityId) return false
      if (
        operator &&
        !(facility.operator_name ?? '').toLowerCase().includes(operator)
      ) {
        return false
      }
      if (type && facility.facility_type !== type) return false
      if (status && facility.status !== status) return false
      if (source && facility.source_key !== source) return false
      if (
        q &&
        !`${facility.name} ${facility.operator_name ?? ''} ${facility.city_name ?? ''} ${facility.country_code ?? ''}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  match = /^\/api\/infra\/v1\/network\/facilities\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(
        response,
        400,
        'bad_request',
        'as_of is not supported for current data',
      )
      return
    }
    const rawId = decodeURIComponent(match[1])
    if (!/^\d+$/.test(rawId)) {
      sendError(
        response,
        400,
        'bad_request',
        'facility id must be a positive integer',
      )
      return
    }
    const id = Number(rawId)
    if (!Number.isSafeInteger(id) || id <= 0) {
      sendError(
        response,
        400,
        'bad_request',
        'facility id must be a positive integer',
      )
      return
    }
    const detail = fixtures.networkFacilityDetails[id]
    if (!detail) {
      sendError(response, 404, 'not_found', 'facility not found')
      return
    }
    sendJson(response, detail)
    return
  }

  if (path === '/api/infra/v1/network/ixps' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = normalizedParam(url, 'country')?.toUpperCase()
    const cityId = normalizedParam(url, 'city_id')
    const operator = normalizedParam(url, 'operator')?.toLowerCase()
    const status = normalizedParam(url, 'status')?.toUpperCase()
    const source = normalizedParam(url, 'source')?.toUpperCase()
    const q = normalizedParam(url, 'q')?.toLowerCase()
    const items = fixtures.networkIxps.filter((ixp) => {
      if (country && ixp.country_code !== country) return false
      if (cityId && String(ixp.city_id ?? '') !== cityId) return false
      if (
        operator &&
        !(ixp.operator_name ?? '').toLowerCase().includes(operator)
      ) {
        return false
      }
      if (status && ixp.status !== status) return false
      if (source && ixp.source_key !== source) return false
      if (
        q &&
        !`${ixp.name} ${ixp.operator_name ?? ''} ${ixp.city_name ?? ''} ${ixp.country_code ?? ''}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/infra/v1/network/operators' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = normalizedParam(url, 'country')?.toUpperCase()
    const cityId = normalizedParam(url, 'city_id')
    const operatorType = normalizedParam(url, 'operator_type')?.toUpperCase()
    const trafficClass = normalizedParam(url, 'traffic_class')
    const scope = normalizedParam(url, 'scope')
    const q = normalizedParam(url, 'q')?.toLowerCase()
    const items = fixtures.networkOperators.filter((operator) => {
      if (country && operator.country_code !== country) return false
      if (cityId) {
        const detail = fixtures.networkCityDetails[Number(cityId)]
        if (!detail?.operators.some((item) => item.id === operator.id)) {
          return false
        }
      }
      if (operatorType && operator.operator_type !== operatorType) return false
      if (trafficClass && operator.info_traffic !== trafficClass) return false
      if (
        scope &&
        (operator.info_scope ?? '').toLowerCase() !== scope.toLowerCase()
      ) {
        return false
      }
      if (
        q &&
        !`${operator.name} ${operator.asn ?? ''} ${operator.country_code ?? ''}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/analytics/network' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(
        response,
        400,
        'bad_request',
        'country must be a two-letter country code',
      )
      return
    }
    if (!country) {
      sendJson(response, fixtures.networkAnalytics)
      return
    }
    const cities = fixtures.networkCities.filter(
      (city) => city.country_code === country,
    )
    const boundaries = cities.reduce(
      (sum, city) =>
        sum + (fixtures.networkCityDetails[city.id]?.boundaries?.length ?? 0),
      0,
    )
    const facilities = fixtures.networkFacilities.filter(
      (facility) => facility.country_code === country,
    )
    const ixps = fixtures.networkIxps.filter(
      (ixp) => ixp.country_code === country,
    )
    const operators = fixtures.networkOperators.filter(
      (operator) => operator.country_code === country,
    )
    const facilityOperators = facilities.reduce(
      (sum, facility) =>
        sum + (String(facility.operator_name ?? '').trim() ? 1 : 0),
      0,
    )
    const ixpMembers = ixps.reduce(
      (sum, ixp) => sum + (Number(ixp.net_count) || 0),
      0,
    )
    const declaredSpeed = ixps.reduce(
      (sum, ixp) => sum + (Number(ixp.declared_speed_mbps) || 0),
      0,
    )
    const operationalSpeed = ixps.reduce(
      (sum, ixp) => sum + (Number(ixp.operational_speed_mbps) || 0),
      0,
    )
    const declaredPortCount = ixps.reduce(
      (sum, ixp) => sum + (Number(ixp.declared_port_count) || 0),
      0,
    )
    const totals = {
      cities: cities.length,
      boundaries,
      facilities: facilities.length,
      ixps: ixps.length,
      operators: operators.length,
      facility_operators: facilityOperators,
      ixp_members: ixpMembers,
      declared_ixp_speed_mbps: declaredSpeed,
      operational_ixp_speed_mbps: operationalSpeed,
      declared_ixp_port_count: declaredPortCount,
    }
    const hasEntities =
      cities.length +
        boundaries +
        facilities.length +
        ixps.length +
        operators.length >
      0
    const countries = hasEntities
      ? [
          {
            country_code: country,
            country_name_pl:
              fixtures.networkAnalytics.by_country.find(
                (row) => row.country_code === country,
              )?.country_name_pl ?? country,
            cities: cities.length,
            boundaries,
            facilities: facilities.length,
            ixps: ixps.length,
            operators: operators.length,
            declared_ixp_speed_mbps: declaredSpeed,
          },
        ]
      : []
    const topCities = fixtures.networkAnalytics.top_cities.filter(
      (city) => city.country_code === country,
    )
    sendJson(response, {
      ...fixtures.networkAnalytics,
      totals,
      by_country: countries,
      top_cities: topCities,
    })
    return
  }

  // --- Network routes, landing points, connectivity and bandwidth (Wave 7)
  const routeLandingCountryCode = (landing) => landing.country_code ?? null
  const routeCountryCodes = (routeId) => {
    const detail = fixtures.networkRouteDetails[routeId]
    if (!detail) {
      return new Set()
    }
    const codes = new Set()
    for (const segment of detail.segments) {
      if (segment.from_country_code) codes.add(segment.from_country_code)
      if (segment.to_country_code) codes.add(segment.to_country_code)
    }
    for (const landing of detail.landings) {
      // Match the API route filter: external landings have NULL country_code
      // and are matched only by `external_country` on the landings endpoint.
      const landingCode = routeLandingCountryCode(landing)
      if (landingCode) codes.add(landingCode)
    }
    return codes
  }

  if (path === '/api/infra/v1/network/routes' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const routeType = normalizedParam(url, 'route_type')?.toUpperCase() ?? null
    if (
      routeType &&
      !['TERRESTRIAL_FIBER', 'SUBMARINE_CABLE'].includes(routeType)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'route_type must be one of TERRESTRIAL_FIBER, SUBMARINE_CABLE',
      )
      return
    }
    const status = normalizedParam(url, 'status')?.toUpperCase() ?? null
    if (
      status &&
      ![
        'ACTIVE',
        'PLANNED',
        'UNDER_CONSTRUCTION',
        'DECOMMISSIONED',
        'UNKNOWN',
      ].includes(status)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'status must be one of ACTIVE, PLANNED, UNDER_CONSTRUCTION, DECOMMISSIONED, UNKNOWN',
      )
      return
    }
    const owner = normalizedParam(url, 'owner')?.toLowerCase() ?? null
    const crossBorderRaw = normalizedParam(url, 'cross_border')
    let crossBorder = null
    if (crossBorderRaw !== null) {
      const normalized = crossBorderRaw.toLowerCase()
      if (normalized !== 'true' && normalized !== 'false') {
        sendError(response, 400, 'bad_request', 'cross_border must be one of true, false')
        return
      }
      crossBorder = normalized === 'true'
    }
    const yearRaw = normalizedParam(url, 'year')
    let year = null
    if (yearRaw !== null) {
      if (!/^\d+$/.test(yearRaw)) {
        sendError(response, 400, 'bad_request', 'year must be between 1950 and 2100')
        return
      }
      year = Number(yearRaw)
      if (year < 1950 || year > 2100) {
        sendError(response, 400, 'bad_request', 'year must be between 1950 and 2100')
        return
      }
    }
    const source = normalizedParam(url, 'source')?.toUpperCase() ?? null
    const q = normalizedParam(url, 'q')?.toLowerCase() ?? null
    const items = fixtures.networkRoutes.filter((route) => {
      if (country && !routeCountryCodes(route.id).has(country)) return false
      if (routeType && route.route_type !== routeType) return false
      if (status && route.status !== status) return false
      if (
        owner &&
        !route.owners.some((item) => item.toLowerCase().includes(owner))
      ) {
        return false
      }
      if (crossBorder !== null && route.cross_border !== crossBorder) {
        return false
      }
      if (year !== null && route.rfs_year !== year) return false
      if (source && route.source_key !== source) return false
      if (
        q &&
        !`${route.name} ${route.external_id} ${route.route_type} ${route.owners.join(' ')}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  match = /^\/api\/infra\/v1\/network\/routes\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawId = decodeURIComponent(match[1])
    const detail = /^\d+$/.test(rawId)
      ? fixtures.networkRouteDetails[Number(rawId)]
      : undefined
    if (!detail) {
      sendError(response, 404, 'not_found', 'route not found')
      return
    }
    sendJson(response, detail)
    return
  }

  if (path === '/api/infra/v1/network/landings' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const scope = (normalizedParam(url, 'scope') ?? 'EUROPE').toUpperCase()
    if (!['EUROPE', 'EXTERNAL', 'ALL'].includes(scope)) {
      sendError(response, 400, 'bad_request', 'scope must be one of EUROPE, EXTERNAL, ALL')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    const rawExternalCountry = normalizedParam(url, 'external_country')
    const externalCountry = rawExternalCountry
      ? rawExternalCountry.toUpperCase()
      : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    if (externalCountry && !/^[A-Z]{2}$/.test(externalCountry)) {
      sendError(
        response,
        400,
        'bad_request',
        'external_country must be a two-letter country code',
      )
      return
    }
    if (externalCountry && scope === 'EUROPE') {
      sendError(
        response,
        400,
        'bad_request',
        'external_country is only supported for scope EXTERNAL or ALL',
      )
      return
    }
    const cityIdRaw = normalizedParam(url, 'city_id')
    if (cityIdRaw && scope !== 'EUROPE') {
      sendError(response, 400, 'bad_request', 'city_id is only supported for scope EUROPE')
      return
    }
    if (cityIdRaw && (!/^\d+$/.test(cityIdRaw) || Number(cityIdRaw) <= 0)) {
      sendError(response, 400, 'bad_request', 'city_id must be positive')
      return
    }
    const status = normalizedParam(url, 'status')?.toUpperCase() ?? null
    if (
      status &&
      ![
        'ACTIVE',
        'PLANNED',
        'UNDER_CONSTRUCTION',
        'DECOMMISSIONED',
        'UNKNOWN',
      ].includes(status)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'status must be one of ACTIVE, PLANNED, UNDER_CONSTRUCTION, DECOMMISSIONED, UNKNOWN',
      )
      return
    }
    const source = normalizedParam(url, 'source')?.toUpperCase() ?? null
    const q = normalizedParam(url, 'q')?.toLowerCase() ?? null
    const items = fixtures.networkLandingPoints.filter((landing) => {
      if (scope !== 'ALL' && landing.scope !== scope) return false
      if (country && landing.country_code !== country) return false
      if (
        externalCountry &&
        landing.external_country_code !== externalCountry
      ) {
        return false
      }
      if (cityIdRaw && String(landing.city_id ?? '') !== cityIdRaw) {
        return false
      }
      if (status && landing.status !== status) return false
      if (source && landing.source_key !== source) return false
      if (
        q &&
        !`${landing.name} ${landing.city_name ?? ''} ${landing.country_code ?? ''} ${landing.external_country_code ?? ''} ${landing.external_country_name ?? ''}`
          .toLowerCase()
          .includes(q)
      ) {
        return false
      }
      return true
    })
    sendJson(response, filterPage(items, url))
    return
  }

  match = /^\/api\/infra\/v1\/network\/cities\/([^/]+)\/connectivity$/.exec(path)
  if (match && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawId = decodeURIComponent(match[1])
    const connectivity = /^\d+$/.test(rawId)
      ? fixtures.cityConnectivity[Number(rawId)]
      : undefined
    if (!connectivity) {
      sendError(response, 404, 'not_found', 'city not found')
      return
    }
    sendJson(response, connectivity)
    return
  }

  if (path === '/api/v1/analytics/network/backbone' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const routeType = normalizedParam(url, 'route_type')?.toUpperCase() ?? null
    if (
      routeType &&
      !['TERRESTRIAL_FIBER', 'SUBMARINE_CABLE'].includes(routeType)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'route_type must be one of TERRESTRIAL_FIBER, SUBMARINE_CABLE',
      )
      return
    }
    const status = normalizedParam(url, 'status')?.toUpperCase() ?? null
    if (
      status &&
      ![
        'ACTIVE',
        'PLANNED',
        'UNDER_CONSTRUCTION',
        'DECOMMISSIONED',
        'UNKNOWN',
      ].includes(status)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'status must be one of ACTIVE, PLANNED, UNDER_CONSTRUCTION, DECOMMISSIONED, UNKNOWN',
      )
      return
    }
    const base = fixtures.networkBackboneAnalytics
    if (!country && !routeType && !status) {
      sendJson(response, base)
      return
    }
    const filteredLandings = fixtures.networkLandingPoints.filter(
      (landing) =>
        landing.active !== false &&
        (!country || landing.country_code === country),
    )
    const matchedRoutes = fixtures.networkRoutes.filter((route) => {
      if (routeType && route.route_type !== routeType) return false
      if (status && route.status !== status) return false
      if (country && !routeCountryCodes(route.id).has(country)) return false
      return true
    })
    let segmentCount = 0
    let approximateSegments = 0
    for (const route of matchedRoutes) {
      const detail = fixtures.networkRouteDetails[route.id]
      for (const segment of detail?.segments ?? []) {
        if (segment.active === false) continue
        segmentCount += 1
        if (segment.is_approximate) approximateSegments += 1
      }
    }
    const lengths = matchedRoutes
      .map((route) => route.length_km)
      .filter((value) => value !== null)
    const statusCounts = new Map()
    const typeCounts = new Map()
    const ownerCounts = new Map()
    for (const route of matchedRoutes) {
      statusCounts.set(route.status, (statusCounts.get(route.status) ?? 0) + 1)
      const typeStats = typeCounts.get(route.route_type) ?? {
        routes: 0,
        length: 0,
        hasLength: false,
      }
      typeStats.routes += 1
      if (route.length_km !== null) {
        typeStats.length += route.length_km
        typeStats.hasLength = true
      }
      typeCounts.set(route.route_type, typeStats)
      for (const owner of new Set(route.owners ?? [])) {
        ownerCounts.set(owner, (ownerCounts.get(owner) ?? 0) + 1)
      }
    }
    const routeCodesById = new Map(
      matchedRoutes.map((route) => [route.id, routeCountryCodes(route.id)]),
    )
    const linkedCountries = new Set()
    for (const codes of routeCodesById.values()) {
      for (const code of codes) linkedCountries.add(code)
    }
    for (const landing of filteredLandings) {
      if (landing.country_code) linkedCountries.add(landing.country_code)
    }
    const countryNames = new Map(
      base.by_country.map((row) => [row.country_code, row.country_name_pl]),
    )
    const byCountry = [...linkedCountries]
      .filter((code) => !country || code === country)
      .map((code) => {
        const countryRoutes = matchedRoutes.filter((route) =>
          routeCodesById.get(route.id)?.has(code),
        )
        return {
          country_code: code,
          country_name_pl: countryNames.get(code) ?? code,
          routes: countryRoutes.length,
          submarine_cables: countryRoutes.filter(
            (route) => route.route_type === 'SUBMARINE_CABLE',
          ).length,
          cross_border_routes: countryRoutes.filter(
            (route) => route.cross_border,
          ).length,
          landings: filteredLandings.filter(
            (landing) => landing.country_code === code,
          ).length,
        }
      })
      .sort(
        (left, right) =>
          right.routes - left.routes ||
          right.landings - left.landings ||
          compareFixtureText(left.country_code, right.country_code),
      )
      .slice(0, 50)
    const routeSourceCounts = new Map()
    for (const route of matchedRoutes) {
      routeSourceCounts.set(
        route.source_key,
        (routeSourceCounts.get(route.source_key) ?? 0) + 1,
      )
    }
    const landingSourceCounts = new Map()
    for (const landing of filteredLandings) {
      landingSourceCounts.set(
        landing.source_key,
        (landingSourceCounts.get(landing.source_key) ?? 0) + 1,
      )
    }
    const bySource = base.by_source.map((row) => ({
      source_key: row.source_key,
      routes: routeSourceCounts.get(row.source_key) ?? 0,
      landings: landingSourceCounts.get(row.source_key) ?? 0,
      data_available: row.data_available,
    }))
    sendJson(response, {
      generated_at: base.generated_at,
      gated: false,
      totals: {
        routes: matchedRoutes.length,
        active_routes: matchedRoutes.filter((route) => route.status === 'ACTIVE')
          .length,
        cross_border_routes: matchedRoutes.filter((route) => route.cross_border)
          .length,
        submarine_cables: matchedRoutes.filter(
          (route) => route.route_type === 'SUBMARINE_CABLE',
        ).length,
        terrestrial_fiber: matchedRoutes.filter(
          (route) => route.route_type === 'TERRESTRIAL_FIBER',
        ).length,
        landing_points: filteredLandings.length,
        segments: segmentCount,
        approximate_segments: approximateSegments,
      },
      known_length_km:
        lengths.length > 0
          ? Number(lengths.reduce((sum, value) => sum + value, 0).toFixed(1))
          : null,
      by_country: byCountry,
      by_status: [...statusCounts.entries()]
        .map(([key, routes]) => ({ status: key, routes }))
        .sort((left, right) => compareFixtureText(left.status, right.status)),
      by_type: [...typeCounts.entries()]
        .map(([route_type, stats]) => ({
          route_type,
          routes: stats.routes,
          known_length_km: stats.hasLength
            ? Number(stats.length.toFixed(1))
            : null,
        }))
        .sort((left, right) =>
          compareFixtureText(left.route_type, right.route_type),
        ),
      top_owners: [...ownerCounts.entries()]
        .sort(
          (left, right) =>
            right[1] - left[1] ||
            compareFixtureText(left[0], right[0]),
        )
        .slice(0, 20)
        .map(([owner, routes]) => ({ owner, routes })),
      by_source: bySource,
      freshness: base.freshness,
    })
    return
  }

  if (path === '/api/v1/analytics/network/bandwidth' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const cityIdRaw = normalizedParam(url, 'city_id')
    let cityId = null
    if (cityIdRaw !== null) {
      if (!/^\d+$/.test(cityIdRaw) || Number(cityIdRaw) <= 0) {
        sendError(response, 400, 'bad_request', 'city_id must be positive')
        return
      }
      cityId = Number(cityIdRaw)
    }
    const source = normalizedParam(url, 'source')?.toUpperCase() ?? null
    const bandwidthSources = [
      'PEERINGDB',
      'WORLD_BANK_BANDWIDTH',
      'ITU_DATAHUB_BANDWIDTH',
      'MLAB_NDT',
      'OOKLA_OPEN',
    ]
    if (source && !bandwidthSources.includes(source)) {
      sendError(
        response,
        400,
        'bad_request',
        'source must be one of PEERINGDB, WORLD_BANK_BANDWIDTH, ITU_DATAHUB_BANDWIDTH, MLAB_NDT, OOKLA_OPEN',
      )
      return
    }
    const networkKind =
      normalizedParam(url, 'network_kind')?.toUpperCase() ?? null
    if (networkKind && !['FIXED', 'MOBILE', 'ALL'].includes(networkKind)) {
      sendError(
        response,
        400,
        'bad_request',
        'network_kind must be one of FIXED, MOBILE, ALL',
      )
      return
    }
    const yearRaw = normalizedParam(url, 'year')
    let year = null
    if (yearRaw !== null) {
      if (!/^\d+$/.test(yearRaw)) {
        sendError(response, 400, 'bad_request', 'year must be between 2000 and 2100')
        return
      }
      year = Number(yearRaw)
      if (year < 2000 || year > 2100) {
        sendError(response, 400, 'bad_request', 'year must be between 2000 and 2100')
        return
      }
    }
    const limitRaw = normalizedParam(url, 'limit')
    let limit = 50
    if (limitRaw !== null) {
      if (!/^\d+$/.test(limitRaw)) {
        sendError(response, 400, 'bad_request', 'limit must be a positive integer')
        return
      }
      limit = Math.min(200, Math.max(1, Number(limitRaw)))
    }

    const base = fixtures.networkBandwidthAnalytics
    const declaredAvailable = Boolean(
      base.declared_ixp_available &&
        (source === null || source === 'PEERINGDB'),
    )
    const countryAvailable = Boolean(
      base.country_bandwidth_available &&
        (source === null ||
          source === 'WORLD_BANK_BANDWIDTH' ||
          source === 'ITU_DATAHUB_BANDWIDTH'),
    )
    const measuredAvailable = Boolean(
      base.measured_available &&
        (source === null ||
          source === 'MLAB_NDT' ||
          source === 'OOKLA_OPEN'),
    )

    const sourceIxpRows = declaredAvailable
      ? base.declared_ixp.top_ixps.filter(
          (row) => !country || row.country_code === country,
        )
      : []
    const declaredIxp = declaredAvailable
      ? {
          total_declared_speed_mbps: sourceIxpRows.reduce(
            (sum, row) => sum + row.declared_speed_mbps,
            0,
          ),
          total_operational_speed_mbps: sourceIxpRows.reduce(
            (sum, row) => sum + row.operational_speed_mbps,
            0,
          ),
          total_declared_port_count: sourceIxpRows.reduce(
            (sum, row) => sum + row.declared_port_count,
            0,
          ),
          total_operational_port_count: sourceIxpRows.reduce(
            (sum, row) => sum + row.operational_port_count,
            0,
          ),
          ixp_count: sourceIxpRows.length,
          top_ixps: sourceIxpRows,
        }
      : {
          total_declared_speed_mbps: 0,
          total_operational_speed_mbps: 0,
          total_declared_port_count: 0,
          total_operational_port_count: 0,
          ixp_count: 0,
          top_ixps: [],
        }

    const countryBandwidth = countryAvailable
      ? base.country_bandwidth.filter(
          (row) =>
            (!country || row.country_code === country) &&
            (year === null || row.year === year) &&
            (!source || row.source_key === source),
        )
      : []
    const measured = measuredAvailable
      ? base.measured
          .filter(
            (row) =>
              (!country || row.country_code === country) &&
              (cityId === null || row.city_id === cityId) &&
              (!networkKind || row.network_kind === networkKind) &&
              (!source || row.source_key === source),
          )
          .slice(0, limit)
      : []
    const bySource = base.by_source.filter(
      (row) => !source || row.source_key === source,
    )
    const freshness = base.freshness.filter(
      (row) => !source || row.key === source,
    )

    sendJson(response, {
      ...base,
      declared_ixp_available: declaredAvailable,
      country_bandwidth_available: countryAvailable,
      measured_available: measuredAvailable,
      declared_ixp: declaredIxp,
      country_bandwidth: countryBandwidth,
      measured,
      by_source: bySource,
      freshness,
    })
    return
  }

  // --- Logical ASN routing (Wave 7 Task 14) -------------------------------
  const routingNotice = fixtures.networkRoutingAnalytics.logical_notice

  if (path === '/api/infra/v1/network/asns' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const rawQ = normalizedParam(url, 'q')
    if (rawQ && rawQ.length > 120) {
      sendError(response, 400, 'bad_request', 'q must be at most 120 characters')
      return
    }
    const q = rawQ ? rawQ.toLowerCase() : null
    const parseBool = (name) => {
      const raw = normalizedParam(url, name)
      if (raw === null) return { value: null, error: null }
      const normalized = raw.toLowerCase()
      if (normalized === 'true') return { value: true, error: null }
      if (normalized === 'false') return { value: false, error: null }
      return { value: null, error: `${name} must be one of true, false` }
    }
    const hasIxp = parseBool('has_ixp')
    if (hasIxp.error) {
      sendError(response, 400, 'bad_request', hasIxp.error)
      return
    }
    const hasPrefix = parseBool('has_prefix')
    if (hasPrefix.error) {
      sendError(response, 400, 'bad_request', hasPrefix.error)
      return
    }
    const relationshipRaw = normalizedParam(url, 'relationship')
    const relationship = relationshipRaw ? relationshipRaw.toUpperCase() : null
    const relationshipValues = ['UPSTREAM', 'DOWNSTREAM', 'PEER', 'UNKNOWN']
    if (relationship && !relationshipValues.includes(relationship)) {
      sendError(
        response,
        400,
        'bad_request',
        'relationship must be one of UPSTREAM, DOWNSTREAM, PEER, UNKNOWN',
      )
      return
    }
    const items = fixtures.networkAsns.filter((asn) => {
      if (country && asn.country_code !== country) return false
      if (
        q &&
        !`${asn.name} AS${asn.asn}`.toLowerCase().includes(q)
      ) {
        return false
      }
      if (
        hasIxp.value !== null &&
        (hasIxp.value ? asn.ixp_count <= 0 : asn.ixp_count !== 0)
      ) {
        return false
      }
      const prefixCount = asn.prefix_count_v4 + asn.prefix_count_v6
      if (
        hasPrefix.value !== null &&
        (hasPrefix.value ? prefixCount <= 0 : prefixCount !== 0)
      ) {
        return false
      }
      if (
        relationship &&
        !fixtures.networkPeering.some(
          (edge) =>
            edge.relationship === relationship &&
            (edge.from_asn === asn.asn || edge.to_asn === asn.asn),
        )
      ) {
        return false
      }
      return true
    })
    sendJson(response, {
      ...filterPage(items, url),
      logical_notice: routingNotice,
    })
    return
  }

  match = /^\/api\/infra\/v1\/network\/asns\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawAsn = decodeURIComponent(match[1])
    const asn = parseFixtureAsnValue(rawAsn)
    if (asn === null) {
      sendError(
        response,
        400,
        'bad_request',
        'asn must be between 1 and 4294967295',
      )
      return
    }
    const detail = fixtures.networkAsnDetails[asn]
    if (!detail) {
      sendError(response, 404, 'not_found', 'ASN not found')
      return
    }
    sendJson(response, detail)
    return
  }

  if (path === '/api/infra/v1/network/prefixes' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawPrefix = normalizedParam(url, 'prefix')
    const prefix = rawPrefix ? canonicalizeFixturePrefix(rawPrefix) : null
    if (rawPrefix && prefix === null) {
      sendError(
        response,
        400,
        'bad_request',
        'prefix must be a valid IPv4 or IPv6 CIDR prefix',
      )
      return
    }
    const rawOriginAsn = normalizedParam(url, 'origin_asn')
    const originAsn = rawOriginAsn ? parseFixtureAsnValue(rawOriginAsn) : null
    if (rawOriginAsn && originAsn === null) {
      sendError(
        response,
        400,
        'bad_request',
        'origin_asn must be between 1 and 4294967295',
      )
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const rawRpki = normalizedParam(url, 'rpki_status')
    const rpkiStatus = rawRpki ? rawRpki.toUpperCase() : null
    if (rpkiStatus && !['VALID', 'INVALID', 'UNKNOWN'].includes(rpkiStatus)) {
      sendError(
        response,
        400,
        'bad_request',
        'rpki_status must be one of VALID, INVALID, UNKNOWN',
      )
      return
    }
    const items = fixtures.networkPrefixes
      .filter((item) => {
        if (prefix && item.prefix !== prefix) return false
        if (originAsn !== null && item.origin_asn !== originAsn) return false
        if (country && item.country_code !== country) return false
        if (rpkiStatus && item.rpki_status !== rpkiStatus) return false
        return true
      })
      .slice()
      .sort((left, right) => {
        if (left.prefix !== right.prefix) {
          return left.prefix < right.prefix ? -1 : 1
        }
        return (left.origin_asn ?? 0) - (right.origin_asn ?? 0)
      })
    sendJson(response, {
      ...filterPage(items, url),
      logical_notice: routingNotice,
    })
    return
  }

  if (path === '/api/infra/v1/network/peering' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawAsn = normalizedParam(url, 'asn')
    const asn = rawAsn ? parseFixtureAsnValue(rawAsn) : null
    if (rawAsn && asn === null) {
      sendError(
        response,
        400,
        'bad_request',
        'asn must be between 1 and 4294967295',
      )
      return
    }
    const rawRelationship = normalizedParam(url, 'relationship')
    const relationship = rawRelationship
      ? rawRelationship.toUpperCase()
      : null
    if (
      relationship &&
      !['UPSTREAM', 'DOWNSTREAM', 'PEER', 'UNKNOWN'].includes(relationship)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'relationship must be one of UPSTREAM, DOWNSTREAM, PEER, UNKNOWN',
      )
      return
    }
    const items = fixtures.networkPeering
      .filter((edge) => {
        if (
          asn !== null &&
          edge.from_asn !== asn &&
          edge.to_asn !== asn
        ) {
          return false
        }
        if (relationship && edge.relationship !== relationship) return false
        return true
      })
      .slice()
      .sort(
        (left, right) =>
          right.collectors_count - left.collectors_count ||
          left.from_asn - right.from_asn ||
          left.to_asn - right.to_asn,
      )
    sendJson(response, {
      ...filterPage(items, url),
      logical_notice: routingNotice,
    })
    return
  }

  if (path === '/api/v1/analytics/network/routing' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const base = fixtures.networkRoutingAnalytics
    if (!country) {
      sendJson(response, base)
      return
    }
    const matchedAsns = fixtures.networkAsns.filter(
      (asn) => asn.country_code === country,
    )
    const matchedPrefixes = fixtures.networkPrefixes.filter(
      (prefix) => prefix.country_code === country,
    )
    const countryByAsn = new Map(
      fixtures.networkAsns.map((asn) => [asn.asn, asn.country_code]),
    )
    const pairKey = (edge) => `${edge.from_asn}->${edge.to_asn}`
    const edgesForCountry = (code) =>
      fixtures.networkPeering.filter(
        (edge) =>
          countryByAsn.get(edge.from_asn) === code ||
          countryByAsn.get(edge.to_asn) === code,
      )
    const matchedEdges = edgesForCountry(country)
    const matchedPairs = new Set(matchedEdges.map(pairKey))
    const matchedCountries = base.by_country.filter(
      (row) => row.country_code === country,
    )
    const byCountry = matchedCountries.map((row) => ({
      ...row,
      edges: new Set(edgesForCountry(row.country_code).map(pairKey)).size,
    }))
    const sum = (field) =>
      matchedCountries.reduce((total, row) => total + row[field], 0)
    const observations = sum('observations')
    const pairsByRelationship = new Map()
    for (const edge of matchedEdges) {
      if (!pairsByRelationship.has(edge.relationship)) {
        pairsByRelationship.set(edge.relationship, new Set())
      }
      pairsByRelationship.get(edge.relationship).add(pairKey(edge))
    }
    const byRelationship = [...pairsByRelationship.entries()]
      .sort(([left], [right]) => left.localeCompare(right))
      .map(([relationship, pairs]) => ({
        relationship,
        edges: pairs.size,
      }))
    const bySource = base.by_source.map((row) =>
      row.source_key === 'ROUTEVIEWS'
        ? {
            ...row,
            asns: matchedAsns.length,
            prefixes: matchedPrefixes.length,
            edges: matchedEdges.length,
            observations,
          }
        : {
            ...row,
            asns: 0,
            prefixes: 0,
            edges: 0,
            observations: 0,
          },
    )
    sendJson(response, {
      ...base,
      totals: {
        asns: sum('asns'),
        prefixes_v4: sum('prefixes_v4'),
        prefixes_v6: sum('prefixes_v6'),
        edges: matchedPairs.size,
        peering_edges: matchedEdges.length,
        observations,
        collectors: observations > 0 ? 2 : 0,
      },
      by_country: byCountry,
      by_relationship: byRelationship,
      by_source: bySource,
    })
    return
  }

  // --- Outages, quality/metrics and IXP traffic (Wave 7 Task 16) ----------
  if (path === '/api/infra/v1/network/outages' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const rawAsn = normalizedParam(url, 'asn')
    const asn = rawAsn ? parseFixtureAsnValue(rawAsn) : null
    if (rawAsn && asn === null) {
      sendError(response, 400, 'bad_request', 'asn must be between 1 and 4294967295')
      return
    }
    const rawScope = normalizedParam(url, 'scope')
    const scope = rawScope ? rawScope.toUpperCase() : null
    if (scope && !['COUNTRY', 'ASN'].includes(scope)) {
      sendError(response, 400, 'bad_request', 'scope must be one of COUNTRY, ASN')
      return
    }
    const range = parseFixtureDateRange(url)
    if (range.error) {
      sendError(response, 400, 'bad_request', range.error)
      return
    }
    const pagination = validateFixturePagination(url)
    if (pagination.error) {
      sendError(response, 400, 'bad_request', pagination.error)
      return
    }
    const items = fixtures.networkOutages
      .filter((outage) => {
        if (country && outage.country_code !== country) return false
        if (asn !== null && outage.asn !== asn) return false
        if (scope && outage.scope !== scope) return false
        const detected = Date.parse(outage.detected_at)
        if (range.from !== null && detected < range.from) return false
        if (range.to !== null && detected > range.to) return false
        return true
      })
      .slice()
      .sort(
        (left, right) =>
          Date.parse(right.detected_at) - Date.parse(left.detected_at) ||
          right.id - left.id,
      )
    sendJson(
      response,
      fixtures.page(
        items.slice(
          pagination.offset,
          pagination.offset + pagination.limit,
        ),
        items.length,
        pagination.limit,
        pagination.offset,
      ),
    )
    return
  }

  if (path === '/api/v1/analytics/network/outages' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawCountry = normalizedParam(url, 'country')
    const country = rawCountry ? rawCountry.toUpperCase() : null
    if (country && !/^[A-Z]{2}$/.test(country)) {
      sendError(response, 400, 'bad_request', 'country must be a two-letter country code')
      return
    }
    const range = parseFixtureDateRange(url)
    if (range.error) {
      sendError(response, 400, 'bad_request', range.error)
      return
    }
    const base = fixtures.networkOutageAnalytics
    const outages = base.outages
      .filter((outage) => {
        if (country && outage.country_code !== country) return false
        const detected = Date.parse(outage.detected_at)
        if (range.from !== null && detected < range.from) return false
        if (range.to !== null && detected > range.to) return false
        return true
      })
      .slice()
      .sort(
        (left, right) =>
          Date.parse(right.detected_at) - Date.parse(left.detected_at) ||
          right.id - left.id,
      )
      .slice(0, 50)
    const byMetric = base.by_metric.filter((metric) => {
      if (country && country !== 'PL') return false
      const periodEnd = Date.parse(metric.latest_period_end)
      if (range.from !== null && periodEnd < range.from) return false
      if (range.to !== null && periodEnd > range.to) return false
      return true
    })
    const metricPoints = byMetric.reduce((sum, row) => sum + row.points, 0)
    const ixpSamples =
      country && country !== 'PL'
        ? []
        : fixtureIxpSamplesForRange(base.ixp_samples, range).slice(0, 50)
    const byCountry = base.by_country
      .filter((row) => !country || row.country_code === country)
      .map((row) => {
        const matched = outages.filter(
          (outage) => outage.country_code === row.country_code,
        )
        const asns = new Set(
          matched
            .map((outage) => outage.asn)
            .filter((value) => value !== null),
        ).size
        return {
          ...row,
          outages: matched.length,
          asns,
          metric_points: row.country_code === 'PL' ? metricPoints : 0,
        }
      })
    const totals = {
      outages: outages.length,
      countries: new Set(
        outages
          .map((outage) => outage.country_code)
          .filter((value) => value !== null),
      ).size,
      asns: new Set(
        outages.map((outage) => outage.asn).filter((value) => value !== null),
      ).size,
      metric_points: metricPoints,
    }
    const bySource = base.by_source.map((row) => ({
      ...row,
      outages: outages.filter((outage) => outage.source_key === row.source_key)
        .length,
      metrics: byMetric.filter(
        (metric) =>
          (metric.metric === 'ANOMALY_INDEX' ? 'OONI' : 'CLOUDFLARE_RADAR') ===
          row.source_key,
      ).length,
      ixp_samples: ixpSamples.filter(
        (sample) => sample.source_key === row.source_key,
      ).length,
    }))
    sendJson(response, {
      ...base,
      totals,
      by_country: byCountry,
      by_metric: byMetric,
      outages,
      ixp_samples: ixpSamples,
      by_source: bySource,
    })
    return
  }

  if (path === '/api/v1/analytics/network/ixp-traffic' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const rawIxpId = normalizedParam(url, 'ixp_id')
    let ixpId = null
    if (rawIxpId !== null) {
      if (!/^\+?\d+$/.test(rawIxpId)) {
        sendError(response, 400, 'bad_request', 'ixp_id must be positive')
        return
      }
      ixpId = Number(rawIxpId)
      if (!Number.isSafeInteger(ixpId) || ixpId <= 0) {
        sendError(response, 400, 'bad_request', 'ixp_id must be positive')
        return
      }
    }
    const range = parseFixtureDateRange(url)
    if (range.error) {
      sendError(response, 400, 'bad_request', range.error)
      return
    }
    const rawLimit = normalizedParam(url, 'limit')
    let limit = 50
    if (rawLimit !== null) {
      const parsed = parseFixtureIntegerParam(rawLimit, {
        min: 1,
        max: 200,
        label: 'limit',
      })
      if (parsed.error) {
        sendError(response, 400, 'bad_request', parsed.error)
        return
      }
      limit = parsed.value
    }
    const base = fixtures.networkIxpTraffic
    const samples = fixtureIxpSamplesForRange(base.samples, range)
      .filter((sample) => ixpId === null || sample.ixp_id === ixpId)
      .slice(0, limit)
    sendJson(response, { ...base, samples })
    return
  }

  // --- Country coverage packs and analytics (Wave 7 Task 18) ---------------
  if (path === '/api/infra/v1/network/coverage/packs' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    sendJson(response, fixtureCoveragePacks())
    return
  }

  if (path === '/api/infra/v1/network/coverage' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = parseCoverageCountry(url)
    if (country.error) {
      sendError(response, 400, 'bad_request', country.error)
      return
    }
    const technology = parseCoverageEnum(
      normalizedParam(url, 'technology'),
      COVERAGE_TECHNOLOGY_VALUES,
      `technology must be one of ${COVERAGE_TECHNOLOGY_VALUES.join(', ')}`,
    )
    if (technology.error) {
      sendError(response, 400, 'bad_request', technology.error)
      return
    }
    const metric = parseCoverageEnum(
      normalizedParam(url, 'metric'),
      COVERAGE_METRIC_VALUES,
      `metric must be one of ${COVERAGE_METRIC_VALUES.join(', ')}`,
    )
    if (metric.error) {
      sendError(response, 400, 'bad_request', metric.error)
      return
    }
    const level = parseCoverageEnum(
      normalizedParam(url, 'level'),
      COVERAGE_LEVEL_VALUES,
      `level must be one of ${COVERAGE_LEVEL_VALUES.join(', ')}`,
    )
    if (level.error) {
      sendError(response, 400, 'bad_request', level.error)
      return
    }
    const geographyType = parseCoverageEnum(
      normalizedParam(url, 'geography_type'),
      COVERAGE_GEOGRAPHY_VALUES,
      `geography_type must be one of ${COVERAGE_GEOGRAPHY_VALUES.join(', ')}`,
    )
    if (geographyType.error) {
      sendError(response, 400, 'bad_request', geographyType.error)
      return
    }
    const source = parseCoverageEnum(
      normalizedParam(url, 'source'),
      COVERAGE_SOURCE_KEYS,
      `source must be one of ${COVERAGE_SOURCE_VALUES}`,
    )
    if (source.error) {
      sendError(response, 400, 'bad_request', source.error)
      return
    }
    const period = parseCoveragePeriod(url)
    if (period.error) {
      sendError(response, 400, 'bad_request', period.error)
      return
    }
    const pagination = validateFixturePagination(url)
    if (pagination.error) {
      sendError(response, 400, 'bad_request', pagination.error)
      return
    }
    const items = fixtureCoverageFilteredEntries({
      country: country.value,
      technology: technology.value,
      metric: metric.value,
      level: level.value,
      geographyType: geographyType.value,
      source: source.value,
      periodDate: period.value,
    })
      .map(({ unit }) => unit)
      .sort(compareFixtureCoverageUnits)
    sendJson(
      response,
      fixtures.page(
        items.slice(
          pagination.offset,
          pagination.offset + pagination.limit,
        ),
        items.length,
        pagination.limit,
        pagination.offset,
      ),
    )
    return
  }

  if (path === '/api/v1/analytics/network/coverage' && method === 'GET') {
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', 'as_of is not supported for current data')
      return
    }
    const country = parseCoverageCountry(url)
    if (country.error) {
      sendError(response, 400, 'bad_request', country.error)
      return
    }
    const technology = parseCoverageEnum(
      normalizedParam(url, 'technology'),
      COVERAGE_TECHNOLOGY_VALUES,
      `technology must be one of ${COVERAGE_TECHNOLOGY_VALUES.join(', ')}`,
    )
    if (technology.error) {
      sendError(response, 400, 'bad_request', technology.error)
      return
    }
    sendJson(
      response,
      fixtureCoverageAnalytics(country.value, technology.value),
    )
    return
  }

  // --- Network graph paths and resilience simulation (Wave 7 Task 21) -------
  if (path === '/api/infra/v1/network/graph/paths' && method === 'GET') {
    if (!requireFixtureAuth(request, response)) {
      return
    }
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', GRAPH_AS_OF_MESSAGE)
      return
    }
    const repeatedPathParam = repeatedParamName(url, [
      'from_city_id',
      'to_city_id',
      'max_hops',
      'limit',
      'offset',
    ])
    if (repeatedPathParam) {
      sendError(
        response,
        400,
        'bad_request',
        `${repeatedPathParam} must not be repeated`,
      )
      return
    }
    const rawFrom = normalizedParam(url, 'from_city_id')
    const rawTo = normalizedParam(url, 'to_city_id')
    const from = parseGraphPositiveId(rawFrom, 'from_city_id')
    if (from.error) {
      sendError(response, 400, 'bad_request', from.error)
      return
    }
    const to = parseGraphPositiveId(rawTo, 'to_city_id')
    if (to.error) {
      sendError(response, 400, 'bad_request', to.error)
      return
    }
    if (from.value === to.value) {
      sendError(
        response,
        400,
        'bad_request',
        'from_city_id and to_city_id must be different',
      )
      return
    }
    let maxHops = 4
    const rawMaxHops = normalizedParam(url, 'max_hops')
    if (rawMaxHops !== null) {
      const parsed = parseFixtureIntegerParam(rawMaxHops, {
        min: 1,
        max: 6,
        label: 'max_hops',
      })
      if (parsed.error) {
        sendError(response, 400, 'bad_request', parsed.error)
        return
      }
      maxHops = parsed.value
    }
    let limit = 10
    const rawLimit = normalizedParam(url, 'limit')
    if (rawLimit !== null) {
      const parsed = parseFixtureIntegerParam(rawLimit, {
        min: 1,
        max: 10,
        label: 'limit',
      })
      if (parsed.error) {
        sendError(response, 400, 'bad_request', parsed.error)
        return
      }
      limit = parsed.value
    }
    let offset = 0
    const rawOffset = normalizedParam(url, 'offset')
    if (rawOffset !== null) {
      if (!/^\+?\d+$/.test(rawOffset)) {
        sendError(
          response,
          400,
          'bad_request',
          'offset must be a non-negative integer',
        )
        return
      }
      offset = Number(rawOffset)
      if (!Number.isSafeInteger(offset) || offset < 0) {
        sendError(
          response,
          400,
          'bad_request',
          'offset must be a non-negative integer',
        )
        return
      }
    }
    const avoidCountries = parseGraphAvoidList(
      url,
      'avoid_country',
      'country',
      20,
    )
    const avoidRoutes = parseGraphAvoidList(
      url,
      'avoid_route_id',
      'id',
      20,
    )
    const avoidLandings = parseGraphAvoidList(
      url,
      'avoid_landing_id',
      'id',
      20,
    )
    for (const parsed of [avoidCountries, avoidRoutes, avoidLandings]) {
      if (parsed.error) {
        sendError(response, 400, 'bad_request', parsed.error)
        return
      }
    }
    const base = fixtures.networkGraphPaths
    if (GRAPH_GATED) {
      // Gating precedes city-existence validation: all gated path queries
      // return an empty 200 after query parameter validation.
      sendJson(response, {
        generated_at: fixtures.FIXTURE_NOW,
        gated: true,
        from_city_id: from.value,
        to_city_id: to.value,
        max_hops: maxHops,
        logical_notice: base.logical_notice,
        paths: [],
      })
      return
    }
    const fromCity = fixtures.networkCities.find((city) => city.id === from.value)
    const toCity = fixtures.networkCities.find((city) => city.id === to.value)
    if (!fromCity || !toCity) {
      sendError(response, 400, 'bad_request', 'city not found')
      return
    }
    const reverse = from.value === 2 && to.value === 1
    const sourcePaths = reverse
      ? base.paths.map((pathEntry) => ({
          ...pathEntry,
          segments: pathEntry.segments
            .slice()
            .reverse()
            .map(reverseGraphPathSegment),
        }))
      : base.paths
    const countrySet = new Set(avoidCountries.values)
    const routeSet = new Set(avoidRoutes.values)
    const landingSet = new Set(avoidLandings.values)
    const filtered = sourcePaths
      .filter((pathEntry) => pathEntry.hops <= maxHops)
      .filter((pathEntry) =>
        !pathEntry.segments.some((segment) => {
          if (routeSet.has(segment.route_id)) return true
          if (
            (segment.from_landing_id !== null &&
              landingSet.has(segment.from_landing_id)) ||
            (segment.to_landing_id !== null &&
              landingSet.has(segment.to_landing_id))
          ) {
            return true
          }
          const codes = [
            segment.from_country_code,
            segment.to_country_code,
          ].filter(Boolean)
          return codes.some((code) => countrySet.has(String(code).toUpperCase()))
        }),
      )
    const paths = filtered.slice(offset, offset + limit)
    sendJson(response, {
      generated_at: fixtures.FIXTURE_NOW,
      gated: false,
      from_city_id: from.value,
      to_city_id: to.value,
      max_hops: maxHops,
      logical_notice: base.logical_notice,
      paths,
    })
    return
  }

  if (path === '/api/infra/v1/network/graph/resilience' && method === 'GET') {
    if (!requireFixtureAuth(request, response)) {
      return
    }
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', GRAPH_AS_OF_MESSAGE)
      return
    }
    const failKeys = [
      'fail_city_id',
      'fail_landing_id',
      'fail_route_id',
      'fail_country',
    ]
    const present = failKeys.filter((key) => url.searchParams.has(key))
    if (present.length !== 1) {
      sendError(
        response,
        400,
        'bad_request',
        'exactly one of fail_city_id, fail_landing_id, fail_route_id, fail_country is required',
      )
      return
    }
    const repeatedFailKey = repeatedParamName(url, failKeys)
    if (repeatedFailKey) {
      sendError(
        response,
        400,
        'bad_request',
        `${repeatedFailKey} must not be repeated`,
      )
      return
    }
    const key = present[0]
    let kind
    let scenarioKey
    let idCode
    let name
    const identity = fixtures.networkResilience.city['1'].logical_notice
    if (key === 'fail_country') {
      const raw = (url.searchParams.get(key) ?? '').trim().toUpperCase()
      if (!/^[A-Z]{2}$/.test(raw)) {
        sendError(
          response,
          400,
          'bad_request',
          'fail_country must be a two-letter country code',
        )
        return
      }
      if (!Object.prototype.hasOwnProperty.call(GRAPH_COUNTRY_NAMES, raw)) {
        sendError(response, 404, 'not_found', 'country not found')
        return
      }
      kind = 'COUNTRY'
      scenarioKey = 'country'
      idCode = raw
      name = GRAPH_COUNTRY_NAMES[raw]
    } else {
      const parsed = parseGraphPositiveId(
        normalizedParam(url, key),
        key,
      )
      if (parsed.error) {
        sendError(response, 400, 'bad_request', parsed.error)
        return
      }
      const id = parsed.value
      if (key === 'fail_city_id') {
        const entity = fixtures.networkCities.find((city) => city.id === id)
        if (!entity) {
          sendError(response, 404, 'not_found', 'city not found')
          return
        }
        kind = 'CITY'
        scenarioKey = 'city'
        idCode = String(id)
        name = entity.name
      } else if (key === 'fail_route_id') {
        const entity = fixtures.networkRoutes.find((route) => route.id === id)
        if (!entity) {
          sendError(response, 404, 'not_found', 'route not found')
          return
        }
        kind = 'ROUTE'
        scenarioKey = 'route'
        idCode = String(id)
        name = entity.name
      } else {
        const entity = fixtures.networkLandingPoints.find(
          (landing) => landing.id === id,
        )
        if (!entity) {
          sendError(response, 404, 'not_found', 'landing not found')
          return
        }
        kind = 'LANDING'
        scenarioKey = 'landing'
        idCode = String(id)
        name = entity.name
      }
    }
    const removed = { kind, id_code: idCode, name }
    if (GRAPH_GATED) {
      sendJson(response, {
        ...fixtures.networkResilienceGated,
        generated_at: fixtures.FIXTURE_NOW,
        removed,
      })
      return
    }
    const template = fixtures.networkResilience[scenarioKey]?.[idCode]
    if (template) {
      sendJson(response, {
        ...template,
        generated_at: fixtures.FIXTURE_NOW,
        removed,
      })
      return
    }
    sendJson(response, {
      generated_at: fixtures.FIXTURE_NOW,
      gated: false,
      removed,
      before: { routes: 3, landings: 3, connected_pairs: 1 },
      after: {
        routes: 3,
        landings: 3,
        affected_routes: 0,
        affected_landings: 0,
      },
      affected_routes: [],
      isolated_cities: [],
      logical_notice: identity,
    })
    return
  }

  // --- Network history, trends and watchlist --------------------------------
  if (path === '/api/infra/v1/network/changes' && method === 'GET') {
    if (!requireFixtureAuth(request, response)) {
      return
    }
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', HISTORY_AS_OF_MESSAGE)
      return
    }
    const entityType = parseHistoryEnum(
      url,
      'entity_type',
      CHANGE_ENTITY_TYPE_VALUES,
      true,
    )
    if (entityType.error) {
      sendError(response, 400, 'bad_request', entityType.error)
      return
    }
    const entityKey = parseHistoryEntityKey(url)
    if (entityKey.error) {
      sendError(response, 400, 'bad_request', entityKey.error)
      return
    }
    const range = parseHistoryRange(url)
    if (range.error) {
      sendError(response, 400, 'bad_request', range.error)
      return
    }
    const page = parseHistoryLimitOffset(url)
    if (page.error) {
      sendError(response, 400, 'bad_request', page.error)
      return
    }
    const items = fixtures.networkChanges
      .filter(
        (event) =>
          fixtureHistorySourceGated(event.source_key) &&
          event.snapshot_date >= range.fromDate &&
          event.snapshot_date <= range.toDate &&
          (entityType.value === null ||
            event.entity_type === entityType.value) &&
          (entityKey.value === null || event.entity_key === entityKey.value),
      )
      .sort((left, right) => {
        const byDate = right.snapshot_date.localeCompare(left.snapshot_date)
        if (byDate !== 0) return byDate
        const byCreated = right.created_at.localeCompare(left.created_at)
        if (byCreated !== 0) return byCreated
        return right.id - left.id
      })
      .map(mapNetworkChangeEvent)
    sendJson(response, {
      items: items.slice(page.offset, page.offset + page.limit),
      total: items.length,
      limit: page.limit,
      offset: page.offset,
    })
    return
  }

  if (path === '/api/v1/analytics/network/trends' && method === 'GET') {
    if (!requireFixtureAuth(request, response)) {
      return
    }
    if (url.searchParams.has('as_of')) {
      sendError(response, 400, 'bad_request', HISTORY_AS_OF_MESSAGE)
      return
    }
    const metric = parseHistoryEnum(
      url,
      'metric',
      TREND_METRIC_VALUES,
      false,
    )
    if (metric.error) {
      sendError(response, 400, 'bad_request', metric.error)
      return
    }
    const entityType = parseHistoryEnum(
      url,
      'entity_type',
      TREND_ENTITY_TYPE_VALUES,
      true,
    )
    if (entityType.error) {
      sendError(response, 400, 'bad_request', entityType.error)
      return
    }
    const entityKey = parseHistoryEntityKey(url)
    if (entityKey.error) {
      sendError(response, 400, 'bad_request', entityKey.error)
      return
    }
    const range = parseHistoryRange(url)
    if (range.error) {
      sendError(response, 400, 'bad_request', range.error)
      return
    }
    const compare = (left, right) => (left < right ? -1 : left > right ? 1 : 0)
    const series = fixtures.networkTrends
      .filter(
        (entry) =>
          fixtureHistorySourceGated(entry.source_key) &&
          (metric.value === null || entry.metric === metric.value) &&
          (entityType.value === null ||
            entry.entity_type === entityType.value) &&
          (entityKey.value === null || entry.entity_key === entityKey.value),
      )
      .map((entry) => ({
        metric: entry.metric,
        entity_type: entry.entity_type,
        entity_key: entry.entity_key,
        unit: entry.unit,
        points: entry.points
          .filter(
            (point) =>
              Number.isFinite(point.value) &&
              point.period_date >= range.fromDate &&
              point.period_date <= range.toDate,
          )
          .slice()
          .sort((left, right) =>
            left.period_date.localeCompare(right.period_date),
          )
          .slice(-HISTORY_MAX_TREND_POINTS),
      }))
      .filter((entry) => entry.points.length > 0)
      .sort(
        (left, right) =>
          compare(left.metric, right.metric) ||
          compare(left.entity_type, right.entity_type) ||
          compare(left.entity_key, right.entity_key) ||
          compare(left.unit, right.unit),
      )
      .slice(0, HISTORY_MAX_TREND_SERIES)
    const anyActiveTrendSource = fixtures.networkTrends.some(
      (entry) =>
        fixtureHistorySourceGated(entry.source_key) &&
        entry.points.length > 0,
    )
    const notices = [FIXTURE_HISTORY_NOTICE]
    if (
      series.some(
        (entry) =>
          entry.unit === 'percent_median_units' &&
          entry.metric.startsWith('coverage_'),
      )
    ) {
      notices.push(FIXTURE_COVERAGE_MEDIAN_NOTICE)
    }
    sendJson(response, {
      generated_at: fixtures.FIXTURE_NOW,
      from: range.fromDate,
      to: range.toDate,
      metrics: series,
      available: series.length > 0,
      gated: !anyActiveTrendSource,
      notices,
    })
    return
  }

  if (
    path === '/api/infra/v1/network/watchlist' &&
    (method === 'GET' || method === 'POST')
  ) {
    const watchlistUser = requireFixtureAuth(request, response)
    if (!watchlistUser) {
      return
    }
    if (method === 'GET') {
      const items = networkWatchlistState
        .filter((item) => item.active && item.owner_id === watchlistUser.id)
        .sort(
          (left, right) =>
            left.created_at.localeCompare(right.created_at) ||
            left.id - right.id,
        )
        .map(mapNetworkWatchlistItem)
      sendJson(response, items)
      return
    }

    if (!hasValidFixtureCsrf(request)) {
      sendError(response, 403, 'forbidden', 'CSRF token missing or invalid')
      return
    }
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    if (!body || typeof body !== 'object' || Array.isArray(body)) {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const rawWatchdogId =
      typeof body.watchdog_id === 'string' ? body.watchdog_id.trim() : ''
    if (!rawWatchdogId) {
      sendError(response, 400, 'bad_request', 'watchdog_id is required')
      return
    }
    if (
      !/^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(
        rawWatchdogId,
      )
    ) {
      sendError(response, 400, 'bad_request', 'watchdog_id must be a valid UUID')
      return
    }
    const watchdogId = rawWatchdogId.toLowerCase()
    const rawEntityType =
      typeof body.entity_type === 'string'
        ? body.entity_type.trim()
        : ''
    const entityType = rawEntityType.toUpperCase()
    if (
      rawEntityType === '' ||
      !WATCHLIST_ENTITY_TYPE_VALUES.includes(entityType)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        `entity_type must be one of ${WATCHLIST_ENTITY_TYPE_VALUES.join(', ')}`,
      )
      return
    }
    if (typeof body.entity_key !== 'string') {
      sendError(response, 400, 'bad_request', 'entity_key is required')
      return
    }
    const entityKey = body.entity_key.trim()
    if (
      entityKey.length < 1 ||
      entityKey.length > 128 ||
      hasControlOrAt(entityKey)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        'entity_key must be 1 to 128 characters without control characters or @',
      )
      return
    }
    const rawChangeFilter =
      typeof body.change_filter === 'string'
        ? body.change_filter.trim()
        : ''
    const changeFilter = rawChangeFilter.toUpperCase()
    if (
      rawChangeFilter === '' ||
      !WATCHLIST_CHANGE_FILTER_VALUES.includes(changeFilter)
    ) {
      sendError(
        response,
        400,
        'bad_request',
        `change_filter must be one of ${WATCHLIST_CHANGE_FILTER_VALUES.join(', ')}`,
      )
      return
    }
    const watchdog = watchdogState.find((item) => item.id === watchdogId)
    if (!watchdog) {
      sendError(response, 404, 'not_found', 'watchdog not found')
      return
    }
    const userItems = networkWatchlistState.filter(
      (item) => item.owner_id === watchlistUser.id,
    )
    const activeItems = userItems.filter((item) => item.active)
    const duplicate = activeItems.find(
      (item) =>
        item.watchdog_id === watchdogId &&
        item.entity_type === entityType &&
        item.entity_key === entityKey &&
        item.change_filter === changeFilter,
    )
    if (duplicate) {
      sendError(response, 409, 'conflict', 'watchlist entry already exists')
      return
    }
    if (activeItems.length >= NETWORK_WATCHLIST_LIMIT) {
      sendError(
        response,
        409,
        'conflict',
        `watchlist limit of ${NETWORK_WATCHLIST_LIMIT} active entries reached`,
      )
      return
    }
    const inactive = userItems.find(
      (item) =>
        !item.active &&
        item.watchdog_id === watchdogId &&
        item.entity_type === entityType &&
        item.entity_key === entityKey &&
        item.change_filter === changeFilter,
    )
    let saved
    if (inactive) {
      inactive.active = true
      inactive.updated_at = fixtures.FIXTURE_NOW
      saved = inactive
    } else {
      networkWatchlistSequence += 1
      saved = {
        id: networkWatchlistSequence,
        owner_id: watchlistUser.id,
        watchdog_id: watchdogId,
        entity_type: entityType,
        entity_key: entityKey,
        change_filter: changeFilter,
        active: true,
        created_at: fixtures.FIXTURE_NOW,
        updated_at: fixtures.FIXTURE_NOW,
      }
      networkWatchlistState.push(saved)
    }
    sendJson(response, mapNetworkWatchlistItem(saved), 201)
    return
  }

  const networkWatchlistDeleteMatch =
    /^\/api\/infra\/v1\/network\/watchlist\/([^/]+)$/.exec(path)
  if (networkWatchlistDeleteMatch && method === 'DELETE') {
    const watchlistUser = requireFixtureAuth(request, response)
    if (!watchlistUser) {
      return
    }
    if (!hasValidFixtureCsrf(request)) {
      sendError(response, 403, 'forbidden', 'CSRF token missing or invalid')
      return
    }
    const rawId = decodeURIComponent(networkWatchlistDeleteMatch[1])
    if (!/^\d+$/.test(rawId)) {
      sendError(response, 400, 'bad_request', 'watchlist id must be positive')
      return
    }
    const id = Number(rawId)
    if (!Number.isSafeInteger(id) || id <= 0) {
      sendError(response, 400, 'bad_request', 'watchlist id must be positive')
      return
    }
    const item = networkWatchlistState.find(
      (entry) =>
        entry.id === id &&
        entry.active &&
        entry.owner_id === watchlistUser.id,
    )
    if (!item) {
      sendError(response, 404, 'not_found', 'watchlist entry not found')
      return
    }
    item.active = false
    item.updated_at = fixtures.FIXTURE_NOW
    sendNoContent(response)
    return
  }

  // --- Admin network (Wave 7 Task 24) ------------------------------------
  const networkAdminRoute = /^\/api\/(?:v1\/)?admin\/network(\/.*)?$/.exec(path)
  if (networkAdminRoute) {
    const adminUser = requireFixtureAdmin(request, response)
    if (!adminUser) {
      return
    }
    const subpath = networkAdminRoute[1] ?? ''

    if (subpath === '/overview' && method === 'GET') {
      sendJson(response, networkAdminOverviewPayload())
      return
    }

    if (subpath === '/import-runs' && method === 'GET') {
      const source = parseNetworkAdminSource(normalizedParam(url, 'source'))
      if (source.error) {
        sendError(response, 400, 'bad_request', source.error)
        return
      }
      const rawStatus = normalizedParam(url, 'status')
      const status = rawStatus === null ? null : rawStatus.toUpperCase()
      if (status !== null && !NETWORK_ADMIN_IMPORT_STATUSES.includes(status)) {
        sendError(
          response,
          400,
          'bad_request',
          `status must be one of ${NETWORK_ADMIN_IMPORT_STATUSES.join(', ')}`,
        )
        return
      }
      const rawLimit = normalizedParam(url, 'limit')
      let limit = 50
      if (rawLimit !== null) {
        if (!/^[+-]?\d+$/.test(rawLimit)) {
          sendError(
            response,
            400,
            'bad_request',
            'limit must be between 1 and 200',
          )
          return
        }
        limit = Number(rawLimit)
        if (!Number.isSafeInteger(limit) || limit < 1 || limit > 200) {
          sendError(
            response,
            400,
            'bad_request',
            'limit must be between 1 and 200',
          )
          return
        }
      }
      const rawOffset = normalizedParam(url, 'offset')
      let offset = 0
      if (rawOffset !== null) {
        if (!/^[+-]?\d+$/.test(rawOffset)) {
          sendError(
            response,
            400,
            'bad_request',
            'offset must be a non-negative integer',
          )
          return
        }
        offset = Number(rawOffset)
        if (!Number.isSafeInteger(offset) || offset < 0) {
          sendError(
            response,
            400,
            'bad_request',
            'offset must be a non-negative integer',
          )
          return
        }
      }
      const items = fixtures.networkAdminImportRuns
        .filter(
          (run) =>
            (source.value === null || run.source_key === source.value) &&
            (status === null || run.status === status),
        )
        .map((run) => ({ ...run }))
      sendJson(response, {
        items: items.slice(offset, offset + limit),
        total: items.length,
        limit,
        offset,
      })
      return
    }

    if (subpath === '/conflicts' && method === 'GET') {
      sendJson(response, networkAdminCurrentConflicts())
      return
    }

    if (subpath === '/rules' && method === 'GET') {
      const rules = networkAdminActiveRules()
        .slice()
        .sort(
          (left, right) =>
            right.created_at.localeCompare(left.created_at) ||
            right.id - left.id,
        )
        .map((rule) => ({ ...rule }))
      sendJson(response, rules)
      return
    }

    if (subpath === '/curation' && method === 'POST') {
      if (!hasValidFixtureCsrf(request)) {
        sendError(response, 403, 'forbidden', 'CSRF token missing or invalid')
        return
      }
      let body
      try {
        body = await readJsonBody(request)
      } catch {
        sendError(response, 400, 'bad_request', 'invalid JSON body')
        return
      }
      if (!body || typeof body !== 'object' || Array.isArray(body)) {
        sendError(response, 400, 'bad_request', 'invalid JSON body')
        return
      }
      const action =
        typeof body.action === 'string' ? body.action.trim().toUpperCase() : ''
      if (!NETWORK_ADMIN_RULE_ACTIONS.includes(action)) {
        sendError(
          response,
          400,
          'bad_request',
          `action must be one of ${NETWORK_ADMIN_RULE_ACTIONS.join(', ')}`,
        )
        return
      }
      const entityType =
        typeof body.entity_type === 'string'
          ? body.entity_type.trim().toUpperCase()
          : ''
      if (!NETWORK_ADMIN_ENTITY_TYPES.includes(entityType)) {
        sendError(
          response,
          400,
          'bad_request',
          `entity_type must be one of ${NETWORK_ADMIN_ENTITY_TYPES.join(', ')}`,
        )
        return
      }
      const reason =
        typeof body.reason === 'string' ? body.reason.trim() : ''
      const reasonLength = Array.from(reason).length
      if (reasonLength === 0 || reasonLength > 500) {
        sendError(
          response,
          400,
          'bad_request',
          'reason must be 1 to 500 characters',
        )
        return
      }
      let entityId = null
      let targetId = null
      let conflictKey =
        typeof body.conflict_key === 'string' ? body.conflict_key.trim() : null
      if (conflictKey === '') {
        sendError(response, 400, 'bad_request', 'conflict_key must not be blank')
        return
      }
      if (conflictKey !== null && Array.from(conflictKey).length > 256) {
        sendError(response, 400, 'bad_request', 'conflict_key is too long')
        return
      }
      if (action === 'SUPPRESS' || action === 'APPROXIMATE') {
        if (entityType === 'CONFLICT') {
          sendError(
            response,
            400,
            'bad_request',
            'entity_type CONFLICT is only valid for DISMISS_CONFLICT',
          )
          return
        }
        if (!isNetworkAdminPositiveInt(body.entity_id)) {
          sendError(
            response,
            400,
            'bad_request',
            'entity_id must be a positive integer',
          )
          return
        }
        if (!networkAdminAbsent(body.target_id)) {
          sendError(
            response,
            400,
            'bad_request',
            'target_id is only valid for MERGE',
          )
          return
        }
        if (!networkAdminAbsent(body.conflict_key)) {
          sendError(
            response,
            400,
            'bad_request',
            'conflict_key is only valid for DISMISS_CONFLICT',
          )
          return
        }
        entityId = body.entity_id
        conflictKey = null
      } else if (action === 'MERGE') {
        if (entityType === 'CONFLICT') {
          sendError(
            response,
            400,
            'bad_request',
            'entity_type CONFLICT is only valid for DISMISS_CONFLICT',
          )
          return
        }
        if (!isNetworkAdminPositiveInt(body.entity_id)) {
          sendError(
            response,
            400,
            'bad_request',
            'entity_id must be a positive integer',
          )
          return
        }
        if (!isNetworkAdminPositiveInt(body.target_id)) {
          sendError(
            response,
            400,
            'bad_request',
            'target_id must be a positive integer for MERGE',
          )
          return
        }
        if (body.entity_id === body.target_id) {
          sendError(
            response,
            400,
            'bad_request',
            'MERGE entity_id and target_id must differ',
          )
          return
        }
        if (!networkAdminAbsent(body.conflict_key)) {
          sendError(
            response,
            400,
            'bad_request',
            'conflict_key is only valid for DISMISS_CONFLICT',
          )
          return
        }
        entityId = body.entity_id
        targetId = body.target_id
        conflictKey = null
      } else if (action === 'DISMISS_CONFLICT') {
        if (conflictKey === null) {
          sendError(
            response,
            400,
            'bad_request',
            'conflict_key is required for DISMISS_CONFLICT',
          )
          return
        }
        if (
          !networkAdminAbsent(body.entity_id) ||
          !networkAdminAbsent(body.target_id)
        ) {
          sendError(
            response,
            400,
            'bad_request',
            'entity_id and target_id must be omitted for DISMISS_CONFLICT',
          )
          return
        }
      }

      const duplicate = networkAdminActiveRules().some(
        (rule) =>
          rule.action === action &&
          rule.entity_type === entityType &&
          (rule.entity_id ?? null) === (entityId ?? null) &&
          (rule.target_id ?? null) === (targetId ?? null) &&
          (rule.conflict_key ?? null) === (conflictKey ?? null),
      )
      if (duplicate) {
        sendError(
          response,
          409,
          'conflict',
          'an active curation rule already exists',
        )
        return
      }
      if (action === 'MERGE') {
        const mergeConflict = networkAdminActiveRules().some(
          (rule) =>
            rule.action === 'MERGE' &&
            rule.entity_type === entityType &&
            (rule.entity_id === entityId ||
              rule.entity_id === targetId ||
              rule.target_id === entityId),
        )
        if (mergeConflict) {
          sendError(
            response,
            409,
            'conflict',
            'an active curation rule already exists',
          )
          return
        }
      }
      networkAdminRuleSequence += 1
      const created = {
        id: networkAdminRuleSequence,
        action,
        entity_type: entityType,
        entity_id: entityId,
        target_id: targetId,
        conflict_key: conflictKey,
        reason,
        actor_user_id: adminUser.id,
        active: true,
        created_at: fixtures.FIXTURE_NOW,
        updated_at: fixtures.FIXTURE_NOW,
      }
      networkAdminRuleState.unshift(created)
      sendJson(response, { ...created }, 201)
      return
    }

    const curationDeleteMatch = /^\/curation\/([^/]+)$/.exec(subpath)
    if (curationDeleteMatch && method === 'DELETE') {
      if (!hasValidFixtureCsrf(request)) {
        sendError(response, 403, 'forbidden', 'CSRF token missing or invalid')
        return
      }
      const rawId = decodeURIComponent(curationDeleteMatch[1])
      if (!/^[1-9]\d*$/.test(rawId)) {
        sendError(response, 400, 'bad_request', 'curation id must be positive')
        return
      }
      const id = Number(rawId)
      const rule = networkAdminRuleState.find(
        (item) => item.id === id && item.active,
      )
      if (!rule) {
        sendError(response, 404, 'not_found', 'curation rule not found')
        return
      }
      rule.active = false
      rule.updated_at = fixtures.FIXTURE_NOW
      sendJson(response, { ...rule })
      return
    }

    if (subpath === '/export' && method === 'GET') {
      const rawDataset = (url.searchParams.get('dataset') ?? '').trim()
      if (!NETWORK_ADMIN_EXPORT_DATASETS.includes(rawDataset)) {
        sendError(
          response,
          400,
          'bad_request',
          `dataset must be one of ${NETWORK_ADMIN_EXPORT_DATASETS.join(', ')}`,
        )
        return
      }
      const rawFormat = (url.searchParams.get('format') ?? '').trim()
      if (!NETWORK_ADMIN_EXPORT_FORMATS.includes(rawFormat)) {
        sendError(
          response,
          400,
          'bad_request',
          `format must be one of ${NETWORK_ADMIN_EXPORT_FORMATS.join(', ')}`,
        )
        return
      }
      const source = parseNetworkAdminSource(normalizedParam(url, 'source'))
      if (source.error) {
        sendError(response, 400, 'bad_request', source.error)
        return
      }
      const country = parseNetworkAdminCountry(
        normalizedParam(url, 'country'),
      )
      if (country.error) {
        sendError(response, 400, 'bad_request', country.error)
        return
      }
      if (rawDataset === 'coverage' && rawFormat === 'csv') {
        sendError(
          response,
          400,
          'export_too_large',
          'export exceeds 100000 rows',
        )
        return
      }
      const body = fixtures.networkAdminExportBody(
        rawDataset,
        rawFormat,
        country.value,
        source.value,
      )
      const extension = rawFormat === 'csv' ? 'csv' : 'geojson'
      const filenameDate = fixtures.FIXTURE_DATE.replaceAll('-', '')
      const filename = `rf-network-${rawDataset}-${filenameDate}.${extension}`
      const meta = fixtures.networkAdminExportMeta
      const sources = fixtures
        .networkAdminExportSourceKeysFor(source.value)
        .join(',')
      response.writeHead(200, {
        'Content-Type':
          rawFormat === 'csv'
            ? 'text/csv; charset=utf-8'
            : 'application/geo+json',
        'Content-Disposition': `attachment; filename="${filename}"`,
        'Content-Length': Buffer.byteLength(body),
        'Cache-Control': 'no-store',
        'X-Content-Type-Options': 'nosniff',
        'X-RF-Network-License': asciiNetworkHeader(meta.license),
        'X-RF-Network-Attribution': asciiNetworkHeader(meta.attribution),
        'X-RF-Network-Sources': asciiNetworkHeader(sources),
        'X-RF-Network-Terms-Url': asciiNetworkHeader(meta.terms_url),
      })
      response.end(body)
      return
    }
  }

  // --- Admin --------------------------------------------------------------
  if (path === '/api/v1/admin/flags' && method === 'GET') {
    const flags = [...flagState].sort((left, right) =>
      left.key.localeCompare(right.key),
    )
    sendJson(response, { flags })
    return
  }

  const flagPatchMatch = /^\/api\/v1\/admin\/flags\/([^/]+)$/.exec(path)
  if (flagPatchMatch && method === 'PATCH') {
    const key = decodeURIComponent(flagPatchMatch[1])
    const flag = flagState.find((item) => item.key === key)
    if (!flag) {
      sendError(response, 404, 'feature_flag_not_found', 'unknown feature flag')
      return
    }
    let body
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const keys = body && typeof body === 'object' ? Object.keys(body) : []
    if (
      !body ||
      typeof body !== 'object' ||
      typeof body.enabled !== 'boolean' ||
      keys.some((entry) => entry !== 'enabled')
    ) {
      sendError(
        response,
        422,
        'unprocessable',
        'enabled must be a boolean and the only field',
      )
      return
    }
    flag.enabled = body.enabled
    flag.updated_by_username = fixtures.ADMIN_USER.username
    flag.updated_at = fixtures.FLAG_UPDATE_TIME
    sendJson(response, flag)
    return
  }

  if (path === '/api/v1/admin/slo' && method === 'GET') {
    sendJson(response, fixtures.adminSlo)
    return
  }

  if (path === '/api/v1/admin/request-log' && method === 'GET') {
    const parsed = parseRequestLogFilters(url)
    if (parsed.error) {
      sendError(response, 400, 'bad_request', parsed.error)
      return
    }
    // axum's Query<RequestLogQuery> rejects malformed or empty u32 pagination
    // values with 400 before the handler; the fixture uses the API envelope.
    const page = parsePageQuery(url)
    if (page.error) {
      sendError(response, 400, 'bad_request', page.error)
      return
    }
    const items = filteredRequestLogEntries(parsed.filters)
    sendJson(response, {
      items: items.slice(page.offset, page.offset + page.limit),
      total: items.length,
      limit: page.limit,
      offset: page.offset,
    })
    return
  }

  if (path === '/api/v1/admin/request-log/export' && method === 'GET') {
    const parsed = parseRequestLogFilters(url)
    if (parsed.error) {
      sendError(response, 400, 'bad_request', parsed.error)
      return
    }
    const format = (url.searchParams.get('format') ?? '').trim()
    if (format !== 'csv' && format !== 'json') {
      sendError(response, 400, 'bad_request', 'format must be csv or json')
      return
    }
    const rawLimit = (url.searchParams.get('limit') ?? '').trim()
    let limit = 10000
    if (rawLimit) {
      // Match Rust i64::from_str: optional sign and leading zeroes are valid.
      if (!/^[+-]?\d+$/.test(rawLimit)) {
        sendError(
          response,
          400,
          'bad_request',
          'limit must be between 1 and 50000',
        )
        return
      }
      limit = Number(rawLimit)
      if (!Number.isSafeInteger(limit) || limit < 1 || limit > 50000) {
        sendError(
          response,
          400,
          'bad_request',
          'limit must be between 1 and 50000',
        )
        return
      }
    }
    const all = filteredRequestLogEntries(parsed.filters)
    const truncated = all.length > limit
    const items = all.slice(0, limit)
    const filenameDate = fixtures.FIXTURE_DATE.replaceAll('-', '')
    const filename = `rf-request-log-${filenameDate}.${format}`
    let body
    if (format === 'json') {
      body = JSON.stringify({
        generated_at: fixtures.FIXTURE_NOW,
        filters: {
          username: parsed.filters.username,
          method: parsed.filters.method,
          route: parsed.filters.route,
          status: parsed.filters.status,
          from: toRequestLogIso(parsed.filters.from),
          to: toRequestLogIso(parsed.filters.to),
        },
        row_count: items.length,
        limit,
        truncated,
        items,
      })
    } else {
      const header =
        'id,created_at,username,method,route,query,query_keys,status,duration_ms,response_bytes,source_ip,user_agent'
      const rows = items.map((entry) =>
        [
          String(entry.id),
          entry.created_at,
          entry.username ?? '',
          entry.method,
          entry.route,
          entry.query ?? '',
          entry.query_keys.join('|'),
          String(entry.status),
          String(entry.duration_ms),
          entry.response_bytes === null ? '' : String(entry.response_bytes),
          entry.source_ip ?? '',
          entry.user_agent ?? '',
        ]
          .map(requestLogCsvField)
          .join(','),
      )
      body = `${header}\n${rows.map((row) => `${row}\n`).join('')}`
    }
    response.writeHead(200, {
      'Content-Type':
        format === 'json'
          ? 'application/json'
          : 'text/csv; charset=utf-8',
      'Content-Disposition': `attachment; filename="${filename}"`,
      'Content-Length': Buffer.byteLength(body),
      'Cache-Control': 'no-store',
      'X-Content-Type-Options': 'nosniff',
      'X-Export-Truncated': truncated ? 'true' : 'false',
    })
    response.end(body)
    return
  }

  if (path === '/api/v1/admin/audit' && method === 'GET') {
    const from = parseRfc3339Timestamp(
      url.searchParams.get('from') ?? '',
      'from',
    )
    if (from.error) {
      sendError(response, 400, 'bad_request', from.error)
      return
    }
    const to = parseRfc3339Timestamp(
      url.searchParams.get('to') ?? '',
      'to',
    )
    if (to.error) {
      sendError(response, 400, 'bad_request', to.error)
      return
    }
    if (from.value !== null && to.value !== null && from.value > to.value) {
      sendError(response, 400, 'bad_request', 'from must be on or before to')
      return
    }

    const action = (url.searchParams.get('action') ?? '').trim()
    const actor = (url.searchParams.get('actor') ?? '').trim()
    const items = [...fixtures.adminAuditEntries]
      .filter((entry) => {
        if (action && entry.action !== action) return false
        if (actor && entry.actor_username !== actor) return false
        const createdAt = Date.parse(entry.created_at)
        if (from.value !== null && createdAt < from.value) return false
        if (to.value !== null && createdAt > to.value) return false
        return true
      })
      .sort((left, right) => {
        const byTime = Date.parse(right.created_at) - Date.parse(left.created_at)
        return byTime !== 0 ? byTime : right.id - left.id
      })

    const page = parsePageQuery(url)
    if (page.error) {
      sendError(response, 400, 'bad_request', page.error)
      return
    }
    sendJson(response, {
      items: items.slice(page.offset, page.offset + page.limit),
      total: items.length,
      limit: page.limit,
      offset: page.offset,
    })
    return
  }

  if (path === '/api/v1/admin/users' && method === 'GET') {
    const q = (url.searchParams.get('q') ?? '').trim().toLowerCase()
    const items = q
      ? fixtures.adminUsers.filter((user) => user.username.toLowerCase().includes(q))
      : fixtures.adminUsers
    sendJson(response, { users: items, total: items.length })
    return
  }
  if (path === '/api/v1/admin/users' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(
      response,
      {
        user: {
          id: 'fixture-new-user',
          username: String(body.username ?? 'nowy'),
          role: body.role === 'admin' ? 'admin' : 'user',
          is_active: true,
          last_login_at: null,
          created_at: fixtures.FIXTURE_NOW,
        },
      },
      201,
    )
    return
  }
  match = /^\/api\/v1\/admin\/users\/([^/]+)$/.exec(path)
  if (match && (method === 'PATCH' || method === 'DELETE')) {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    if (method === 'DELETE') {
      sendNoContent(response)
      return
    }
    sendJson(response, {
      user: {
        ...fixtures.adminUsers[0],
        id: decodeURIComponent(match[1]),
        ...body,
      },
    })
    return
  }

  if (path === '/api/v1/admin/data-status' && method === 'GET') {
    sendJson(response, fixtures.dataStatus)
    return
  }

  if (path === '/api/v1/admin/ingest-runs' && method === 'GET') {
    const status = url.searchParams.get('status')
    const items = status
      ? fixtures.ingestRuns.filter((run) => run.status === status)
      : fixtures.ingestRuns
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/admin/sources' && method === 'GET') {
    sendJson(response, { sources: fixtures.adminSources })
    return
  }
  match = /^\/api\/v1\/admin\/sources\/([^/]+)$/.exec(path)
  if (match && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    const key = decodeURIComponent(match[1])
    const source =
      fixtures.adminSources.find((item) => item.key === key) ?? fixtures.adminSources[0]
    sendJson(response, { ...source, ...body })
    return
  }

  if (path === '/api/v1/admin/workers' && method === 'GET') {
    sendJson(response, { workers: fixtures.adminWorkers })
    return
  }
  match = /^\/api\/v1\/admin\/workers\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    const workerName = decodeURIComponent(match[1])
    const worker =
      fixtures.adminWorkers.find((item) => item.worker === workerName) ??
      fixtures.adminWorkers[0]
    sendJson(response, {
      worker,
      runs: [
        {
          id: 1,
          worker: worker.worker,
          started_at: worker.last_started_at,
          finished_at: worker.last_finished_at,
          status: worker.status,
          items_seen: worker.items_seen,
          items_changed: worker.items_changed,
          error: worker.last_error,
        },
      ],
    })
    return
  }
  if (match && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    const workerName = decodeURIComponent(match[1])
    const worker =
      fixtures.adminWorkers.find((item) => item.worker === workerName) ??
      fixtures.adminWorkers[0]
    sendJson(response, { ...worker, ...body })
    return
  }

  if (path === '/api/v1/admin/manual-imports' && method === 'GET') {
    const imports = fixtures.manualImports
    sendJson(response, { imports, total: imports.length })
    return
  }
  match = /^\/api\/v1\/admin\/manual-imports\/([^/]+)\/upload$/.exec(path)
  if (match && method === 'POST') {
    sendJson(response, fixtures.manualImports[0], 201)
    return
  }
  match = /^\/api\/v1\/admin\/manual-imports\/([^/]+)\/retry$/.exec(path)
  if (match && method === 'POST') {
    sendJson(response, { ...fixtures.manualImports[0], id: Number(match[1]) || 1 })
    return
  }
  match = /^\/api\/v1\/admin\/manual-imports\/([^/]+)\/download$/.exec(path)
  if (match && method === 'GET') {
    response.writeHead(200, {
      'Content-Type': 'text/csv',
      'Content-Disposition': 'attachment; filename="import.csv"',
    })
    response.end('a,b\n1,2\n')
    return
  }
  match = /^\/api\/v1\/admin\/manual-imports\/([^/]+)$/.exec(path)
  if (match && method === 'DELETE') {
    sendNoContent(response)
    return
  }

  if (path === '/api/v1/admin/web-sdrs' && method === 'GET') {
    sendJson(response, { receivers: fixtures.adminWebSdrs })
    return
  }
  if (path === '/api/v1/admin/web-sdrs' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(response, { ...fixtures.adminWebSdrs[0], ...body, id: 'sdr-created' }, 201)
    return
  }
  match = /^\/api\/v1\/admin\/web-sdrs\/([^/]+)$/.exec(path)
  if (match && method === 'GET') {
    sendJson(response, { ...fixtures.adminWebSdrs[0], id: decodeURIComponent(match[1]) })
    return
  }
  if (match && method === 'PATCH') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(response, {
      ...fixtures.adminWebSdrs[0],
      ...body,
      id: decodeURIComponent(match[1]),
    })
    return
  }
  if (match && method === 'DELETE') {
    sendNoContent(response)
    return
  }

  if (path === '/api/v1/admin/alert-events' && method === 'GET') {
    const status = url.searchParams.get('status')
    const items = status
      ? fixtures.adminAlertEvents.filter((alert) => alert.status === status)
      : fixtures.adminAlertEvents
    sendJson(response, filterPage(items, url))
    return
  }

  if (path === '/api/v1/admin/bts/overview' && method === 'GET') {
    sendJson(response, fixtures.btsOverview)
    return
  }
  if (path === '/api/v1/admin/bts/quality' && method === 'GET') {
    sendJson(response, fixtures.btsQuality)
    return
  }
  if (path === '/api/v1/admin/bts/operator-aliases' && method === 'GET') {
    sendJson(response, { aliases: fixtures.operatorAliases })
    return
  }
  if (path === '/api/v1/admin/bts/operator-aliases' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(
      response,
      {
        ...fixtures.operatorAliases[0],
        ...body,
        source_key: 'ADMIN',
        created_by: 'fixture-admin',
        created_at: fixtures.FIXTURE_NOW,
        updated_at: fixtures.FIXTURE_NOW,
      },
      201,
    )
    return
  }
  match = /^\/api\/v1\/admin\/bts\/operator-aliases\/(\d+)\/(\d+)$/.exec(path)
  if (match && (method === 'PATCH' || method === 'DELETE')) {
    if (method === 'DELETE') {
      sendNoContent(response)
      return
    }
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(response, {
      ...fixtures.operatorAliases[0],
      ...body,
      mcc: Number(match[1]),
      mnc: Number(match[2]),
    })
    return
  }
  if (path === '/api/v1/admin/bts/ambiguous' && method === 'GET') {
    sendJson(response, { cells: fixtures.btsAmbiguousCells })
    return
  }
  if (path === '/api/v1/admin/bts/overrides' && method === 'GET') {
    sendJson(response, { overrides: fixtures.btsOverrides })
    return
  }
  if (path === '/api/v1/admin/bts/overrides' && method === 'POST') {
    let body = {}
    try {
      body = await readJsonBody(request)
    } catch {
      body = {}
    }
    sendJson(
      response,
      {
        ...fixtures.btsOverrides[0],
        ...body,
        id: 2,
        created_by: 'fixture-admin',
        created_by_username: 'anna',
        created_at: fixtures.FIXTURE_NOW,
      },
      201,
    )
    return
  }
  match = /^\/api\/v1\/admin\/bts\/overrides\/([^/]+)$/.exec(path)
  if (match && method === 'DELETE') {
    sendNoContent(response)
    return
  }

  // Sensible default for any other API call so SPA screens never hit a 500.
  if (DEBUG) {
    console.warn(`[fixture] fallback API response for ${method} ${path}`)
  }

  if (method === 'GET') {
    sendJson(response, { items: [], total: 0, limit: 50, offset: 0 })
  } else {
    sendJson(response, {})
  }
}

// Mirror production nginx's gzip behaviour so Lighthouse measures the same
// transfer sizes as the deployed SPA instead of uncompressed development
// chunks. Compression is negotiated only when the client advertises gzip.
const GZIP_MIN_BYTES = 1024
const GZIP_EXTENSIONS = new Set([
  '.css',
  '.html',
  '.js',
  '.json',
  '.map',
  '.mjs',
  '.svg',
  '.txt',
  '.webmanifest',
  '.xml',
])

function acceptsGzip(request) {
  const header = request?.headers?.['accept-encoding']
  if (typeof header !== 'string' || header.trim() === '') {
    return false
  }
  return header.split(',').some((entry) => {
    const [coding, ...params] = entry
      .trim()
      .toLowerCase()
      .split(';')
      .map((part) => part.trim())
    if (coding !== 'gzip' && coding !== '*') {
      return false
    }
    const quality = params.find((part) => part.startsWith('q='))
    return quality === undefined || Number(quality.slice(2)) > 0
  })
}

function sendStaticBody(response, request, headers, body, filePath) {
  const compressible =
    GZIP_EXTENSIONS.has(extname(filePath).toLowerCase()) &&
    body.length >= GZIP_MIN_BYTES
  if (compressible && acceptsGzip(request)) {
    const compressed = gzipSync(body, { level: 6 })
    response.writeHead(200, {
      ...headers,
      'Content-Encoding': 'gzip',
      'Content-Length': compressed.length,
      Vary: 'Accept-Encoding',
    })
    response.end(request.method === 'HEAD' ? undefined : compressed)
    return
  }
  response.writeHead(200, {
    ...headers,
    'Content-Length': body.length,
    ...(compressible ? { Vary: 'Accept-Encoding' } : {}),
  })
  response.end(request.method === 'HEAD' ? undefined : body)
}

function serveStatic(response, pathname, request) {
  if (!existsSync(DIST_DIR)) {
    sendError(
      response,
      500,
      'fixture_dist_missing',
      `frontend/dist is missing; run "npm run build" before starting the fixture server`,
    )
    return
  }

  let relativePath = pathname === '/' ? '/index.html' : pathname
  try {
    relativePath = decodeURIComponent(relativePath)
  } catch {
    // Keep the raw path; the normalized lookup below will fail safely.
  }

  const normalized = normalize(relativePath).replace(/^([/\\])+/, '')
  const candidate = join(DIST_DIR, normalized)
  const isAssetRequest = extname(normalized) !== ''
  let filePath = candidate

  if (
    !candidate.startsWith(DIST_DIR) ||
    !existsSync(candidate) ||
    !statSync(candidate).isFile()
  ) {
    if (isAssetRequest) {
      if (pathname.startsWith('/assets/')) {
        response.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' })
        response.end('Not found')
        return
      }
      // favicon or other root file missing: 404 rather than HTML fallback.
      response.writeHead(404, { 'Content-Type': 'text/plain; charset=utf-8' })
      response.end('Not found')
      return
    }

    filePath = join(DIST_DIR, 'index.html')
    if (!existsSync(filePath)) {
      sendError(response, 500, 'fixture_index_missing', 'frontend/dist/index.html is missing')
      return
    }
  }

  // Inject runtime map style overrides into the SPA shell.
  if (filePath.endsWith('index.html')) {
    const html = readFileSync(filePath, 'utf8')
    const runtimeConfig = `<script>window.__RF_MAP_STYLE_LIGHT_URL__=${JSON.stringify(
      `${origin}/__fixtures/map-style-light.json`,
    )};window.__RF_MAP_STYLE_DARK_URL__=${JSON.stringify(
      `${origin}/__fixtures/map-style-dark.json`,
    )};</script>`
    const body = Buffer.from(
      html.includes('</head>')
        ? html.replace('</head>', `${runtimeConfig}</head>`)
        : `${runtimeConfig}${html}`,
      'utf8',
    )
    sendStaticBody(
      response,
      request,
      {
        'Content-Type': 'text/html; charset=utf-8',
        'Cache-Control': 'no-store',
      },
      body,
      filePath,
    )
    return
  }

  const ext = extname(filePath).toLowerCase()
  const headers = {
    'Content-Type': MIME_TYPES[ext] ?? 'application/octet-stream',
    'Cache-Control': ext === '.html' ? 'no-store' : 'public, max-age=0',
  }

  sendStaticBody(response, request, headers, readFileSync(filePath), filePath)
}

const server = createServer(async (request, response) => {
  const url = new URL(request.url ?? '/', origin)
  const { pathname } = url

  if (
    pathname === '/__fixtures/map-style-light.json' ||
    pathname === '/__fixtures/map-style-dark.json'
  ) {
    sendJson(
      response,
      fixtureMapStyle(pathname.includes('dark') ? 'dark' : 'light'),
      200,
      { 'Access-Control-Allow-Origin': '*' },
    )
    return
  }

  if (pathname === '/__fixtures/glyphs/' || pathname.startsWith('/__fixtures/glyphs/')) {
    response.writeHead(200, {
      'Content-Type': 'application/x-protobuf',
      'Content-Length': 0,
      'Cache-Control': 'public, max-age=3600',
    })
    response.end()
    return
  }

  if (pathname === '/health') {
    sendJson(response, { status: 'ok', fixture: true })
    return
  }

  if (pathname === '/__fixtures/notifications/reset' && request.method === 'POST') {
    resetNotificationFixtureState()
    sendNoContent(response)
    return
  }

  if (pathname === '/__fixtures/watchdogs/reset' && request.method === 'POST') {
    resetWatchdogFixtureState()
    sendNoContent(response)
    return
  }

  if (
    pathname === '/__fixtures/network-admin/reset' &&
    request.method === 'POST'
  ) {
    resetNetworkAdminFixtureState()
    sendNoContent(response)
    return
  }

  if (
    pathname === '/__fixtures/network-watchlist/reset' &&
    request.method === 'POST'
  ) {
    resetNetworkWatchlistFixtureState()
    sendNoContent(response)
    return
  }

  if (pathname === '/__fixtures/watchdogs/seed' && request.method === 'POST') {
    let body = null
    try {
      body = await readJsonBody(request)
    } catch {
      sendError(response, 400, 'bad_request', 'invalid JSON body')
      return
    }
    const items = Array.isArray(body) ? body : body?.items
    if (!Array.isArray(items)) {
      sendError(response, 400, 'bad_request', 'items must be an array')
      return
    }
    watchdogState.splice(
      0,
      watchdogState.length,
      ...items.map((item) => ({ ...(item ?? {}) })),
    )
    sendNoContent(response)
    return
  }

  if (pathname === '/__fixtures/flags/reset' && request.method === 'POST') {
    resetFlagFixtureState()
    sendNoContent(response)
    return
  }

  if (pathname.startsWith('/api/')) {
    void handleApi(request, response, url).catch((error) => {
      if (error instanceof FixtureBadRequestError) {
        if (!response.headersSent) {
          sendError(response, 400, 'bad_request', error.message)
        } else {
          response.end()
        }
        return
      }
      console.error('[fixture] API handler error', error)
      if (!response.headersSent) {
        sendError(response, 500, 'fixture_error', 'fixture server error')
      } else {
        response.end()
      }
    })
    return
  }

  serveStatic(response, pathname, request)
})

server.listen(options.port, options.host, () => {
  console.log(`Fixture server ready at ${origin}`)
})
