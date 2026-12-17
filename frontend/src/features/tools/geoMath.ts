import { circlePolygon, haversineMeters, initialBearingDeg } from '@/lib/geo'

export { circlePolygon, haversineMeters, initialBearingDeg }

const LOCATOR_LETTERS = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ'
const DMS_INPUT_PATTERN =
  /^\s*(\d{1,3})\s*°\s*(\d{1,2})\s*['′]\s*(\d{1,2}(?:[.,]\d+)?)\s*(?:["″])?\s*([NS])\s*[,;]?\s*(\d{1,3})\s*°\s*(\d{1,2})\s*['′]\s*(\d{1,2}(?:[.,]\d+)?)\s*(?:["″])?\s*([EW])\s*$/i
const DECIMAL_PAIR_PATTERN =
  /^\s*([+-]?(?:\d+(?:[.,]\d+)?|\.\d+))\s*(?:[,;\s]\s*)([+-]?(?:\d+(?:[.,]\d+)?|\.\d+))\s*$/

function parseDecimalNumber(raw: string): number {
  return Number(raw.replace(',', '.'))
}

function isValidLatitude(value: number): boolean {
  return Number.isFinite(value) && value >= -90 && value <= 90
}

function isValidLongitude(value: number): boolean {
  return Number.isFinite(value) && value >= -180 && value <= 180
}

function dmsPartToDegrees(
  degreesRaw: string,
  minutesRaw: string,
  secondsRaw: string,
  hemisphere: string,
): number | null {
  const degrees = Number(degreesRaw)
  const minutes = Number(minutesRaw)
  const seconds = parseDecimalNumber(secondsRaw)

  if (
    !Number.isFinite(degrees) ||
    !Number.isFinite(minutes) ||
    !Number.isFinite(seconds) ||
    degrees < 0 ||
    minutes < 0 ||
    minutes >= 60 ||
    seconds < 0 ||
    seconds >= 60
  ) {
    return null
  }

  const value = degrees + minutes / 60 + seconds / 3600
  return hemisphere.toUpperCase() === 'S' || hemisphere.toUpperCase() === 'W'
    ? -value
    : value
}

/** Convert a decimal WGS84 coordinate pair into a Maidenhead locator. */
export function latLonToMaidenhead(
  lat: number,
  lon: number,
  precision: 4 | 6 | 8 = 6,
): string {
  if (!isValidLatitude(lat)) {
    throw new RangeError('Szerokość geograficzna musi być między -90 a 90.')
  }
  if (!isValidLongitude(lon)) {
    throw new RangeError('Długość geograficzna musi być między -180 a 180.')
  }
  if (precision !== 4 && precision !== 6 && precision !== 8) {
    throw new RangeError('Precyzja lokatora musi wynosić 4, 6 lub 8 znaków.')
  }

  // Keep the poles/antimeridian inside the last valid cell instead of
  // indexing past the 18 letter fields.
  const safeLat = lat >= 90 ? 89.999999999 : lat
  const safeLon = lon >= 180 ? 179.999999999 : lon
  let lonValue = safeLon + 180
  let latValue = safeLat + 90

  const fieldLon = Math.floor(lonValue / 20)
  const fieldLat = Math.floor(latValue / 10)
  lonValue -= fieldLon * 20
  latValue -= fieldLat * 10

  const squareLon = Math.floor(lonValue / 2)
  const squareLat = Math.floor(latValue / 1)
  lonValue -= squareLon * 2
  latValue -= squareLat

  let locator =
    LOCATOR_LETTERS[fieldLon]! +
    LOCATOR_LETTERS[fieldLat]! +
    `${squareLon}${squareLat}`

  if (precision >= 6) {
    const subsquareCellLon = 2 / 24
    const subsquareCellLat = 1 / 24
    const subsquareLon = Math.min(23, Math.floor(lonValue / subsquareCellLon))
    const subsquareLat = Math.min(23, Math.floor(latValue / subsquareCellLat))
    locator +=
      LOCATOR_LETTERS[subsquareLon]!.toLowerCase() +
      LOCATOR_LETTERS[subsquareLat]!.toLowerCase()
    lonValue -= subsquareLon * subsquareCellLon
    latValue -= subsquareLat * subsquareCellLat
  }

  if (precision >= 8) {
    const extendedCellLon = 2 / 240
    const extendedCellLat = 1 / 240
    const extendedLon = Math.min(9, Math.floor(lonValue / extendedCellLon))
    const extendedLat = Math.min(9, Math.floor(latValue / extendedCellLat))
    locator += `${extendedLon}${extendedLat}`
  }

  return locator
}

/** Convert a Maidenhead locator to the centre of its square. */
export function maidenheadToLatLon(
  locator: string,
): { lat: number; lon: number } | null {
  const value = locator.trim()
  if (value.length < 2 || value.length > 8 || value.length % 2 !== 0) {
    return null
  }

  let lat = -90
  let lon = -180
  let latCell = 10
  let lonCell = 20

  for (let index = 0; index < value.length; index += 2) {
    const pairIndex = index / 2
    const first = value[index]!
    const second = value[index + 1]!

    if (pairIndex === 0 || pairIndex === 2) {
      if (!/[A-Za-z]/.test(first) || !/[A-Za-z]/.test(second)) {
        return null
      }
      const maxIndex = pairIndex === 0 ? 17 : 23
      const lonIndex = first.toUpperCase().charCodeAt(0) - 65
      const latIndex = second.toUpperCase().charCodeAt(0) - 65
      if (
        lonIndex < 0 ||
        lonIndex > maxIndex ||
        latIndex < 0 ||
        latIndex > maxIndex
      ) {
        return null
      }

      if (pairIndex === 0) {
        lonCell = 20
        latCell = 10
      } else {
        lonCell = 2 / 24
        latCell = 1 / 24
      }

      lon += lonIndex * lonCell
      lat += latIndex * latCell
    } else {
      if (!/\d/.test(first) || !/\d/.test(second)) {
        return null
      }
      if (pairIndex === 1) {
        lonCell = 2
        latCell = 1
      } else {
        lonCell = 2 / 240
        latCell = 1 / 240
      }

      lon += Number(first) * lonCell
      lat += Number(second) * latCell
    }
  }

  return { lat: lat + latCell / 2, lon: lon + lonCell / 2 }
}

/**
 * Parse a coordinate pair written as decimal degrees (`52.2297, 21.0122`,
 * comma or dot decimals, comma/semicolon/space separated) or DMS
 * (`52°13'46.9"N 21°00'44.0"E`). Returns `null` for malformed/out-of-range input.
 */
export function parseCoordinate(
  input: string,
): { lat: number; lon: number } | null {
  const trimmed = input.trim()
  if (!trimmed) {
    return null
  }

  const dms = DMS_INPUT_PATTERN.exec(trimmed)
  if (dms) {
    const lat = dmsPartToDegrees(dms[1]!, dms[2]!, dms[3]!, dms[4]!)
    const lon = dmsPartToDegrees(dms[5]!, dms[6]!, dms[7]!, dms[8]!)
    if (
      lat === null ||
      lon === null ||
      !isValidLatitude(lat) ||
      !isValidLongitude(lon)
    ) {
      return null
    }

    return { lat, lon }
  }

  const decimal = DECIMAL_PAIR_PATTERN.exec(trimmed)
  if (!decimal) {
    return null
  }

  const lat = parseDecimalNumber(decimal[1]!)
  const lon = parseDecimalNumber(decimal[2]!)
  if (!isValidLatitude(lat) || !isValidLongitude(lon)) {
    return null
  }

  return { lat, lon }
}

/** Format a decimal coordinate as DMS with a hemisphere letter. */
export function formatDms(value: number, axis: 'lat' | 'lon'): string {
  if (!Number.isFinite(value)) {
    return ''
  }

  const hemisphere =
    axis === 'lat' ? (value < 0 ? 'S' : 'N') : value < 0 ? 'W' : 'E'
  const totalTenths = Math.round(Math.abs(value) * 36_000)
  const degrees = Math.floor(totalTenths / 36_000)
  const remainderAfterDegrees = totalTenths % 36_000
  const minutes = Math.floor(remainderAfterDegrees / 600)
  const seconds = ((remainderAfterDegrees % 600) / 10)
    .toFixed(1)
    .padStart(4, '0')

  return `${degrees}°${String(minutes).padStart(2, '0')}'${seconds}"${hemisphere}`
}
