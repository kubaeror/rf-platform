/**
 * Polish labels, descriptions, and validation helpers for the dataset export
 * manifest. Resource labels and enum values come from the API; this module
 * adds human-readable Polish copy around the technical keys.
 */
import { isKnownLabel, labelOf, type LabelGroup } from '@/lib/labels'
import type { ExportParam, ExportResource } from '@/types/api'

export type DatasetFormat = 'json' | 'csv' | 'geojson' | 'kml' | 'gpx'

export const DATASET_FORMATS: readonly DatasetFormat[] = [
  'json',
  'csv',
  'geojson',
  'kml',
  'gpx',
]

export const DATASET_FORMAT_LABELS: Record<DatasetFormat, string> = {
  json: 'JSON',
  csv: 'CSV',
  geojson: 'GeoJSON',
  kml: 'KML',
  gpx: 'GPX',
}

export const DATASET_FORMAT_ACCEPT: Record<DatasetFormat, string> = {
  json: 'application/json',
  csv: 'text/csv',
  geojson: 'application/geo+json',
  kml: 'application/vnd.google-earth.kml+xml',
  gpx: 'application/gpx+xml',
}

export function isDatasetFormat(value: string): value is DatasetFormat {
  return (DATASET_FORMATS as readonly string[]).includes(value)
}

export function formatLabel(format: string): string {
  return isDatasetFormat(format)
    ? DATASET_FORMAT_LABELS[format]
    : format.toUpperCase()
}

const RESOURCE_DESCRIPTIONS: Record<string, string> = {
  stations:
    'Bezpieczne pola rejestru stacji UKE: tożsamość, typ, status, lokalizacja i jakość danych, opcjonalnie migawka historyczna z datą as_of.',
  'live-repeaters':
    'Bieżące przemienniki BrandMeister i FM Poland z częstotliwościami, trybem, statusem i lokalizacją.',
  'live-sondes':
    'Bieżące sondy meteorologiczne z pozycją, wysokością i ostatnim czasem obserwacji.',
  'live-aprs':
    'Bieżąca pozycja stacji APRS z pominięciem komentarzy, pogody, telemetrii i surowych ramek.',
  'live-mesh':
    'Widoczne węzły Meshtastic i MeshCore z bezpiecznymi metadanymi radiowymi; źródła niezatwierdzone są pomijane.',
  'web-sdrs':
    'Aktywne odbiorniki WebSDR z pasmami, statusem, licznikiem użytkowników i publicznym adresem.',
  'open-data/operators':
    'Rejestr przedsiębiorców telekomunikacyjnych UKE z NIP, formą prawną, regionem i statusem wpisu.',
  'open-data/equipment':
    'Rejestr urządzeń radiowych używanych bez pozwolenia wraz z decyzjami i datami wpisu.',
  'open-data/numbering':
    'Tablice Zagospodarowania Numeracji UKE z wartościami numerów w postaci źródłowej.',
  'open-data/dab':
    'Lokalizacje stacji radiofonii cyfrowej DAB+ z sieciami, blokami i licencją UKE.',
  'open-data/dvb':
    'Lokalizacje stacji telewizji cyfrowej DVB-T/T2 z sieciami i blokami; eksperyment 5G jest ukryty.',
  'open-data/air-quality':
    'Stacje monitoringu jakości powietrza GIOŚ z bieżącym indeksem AQI i metadanymi lokalizacji.',
  'open-data/amateur':
    'Węzły sieci amatorskich PZK i AllStarLink z częstotliwościami, trybami i statusem; opt-outy są respektowane.',
  'open-data/maritime':
    'Bezpieczne cechy przestrzenne SIPAM (wraki, strefy, trasy) bez tekstów CC BY-NC-SA i surowych atrybutów.',
  'open-data/atlas':
    'Sondy RIPE Atlas z statusem, ASN, prefiksami i przybliżoną lokalizacją.',
  satellites:
    'Katalog satelitów CelesTrak/SatNOGS z nazwą, statusem, kategoriami i metadanymi TLE.',
  'analytics/coverage':
    'Płaskie wiersze agregatów pokrycia UKE z kolumną section (totals, by_source, by_band, by_region, by_operator, quality, freshness).',
}

export function resourceDescription(resource: ExportResource): string {
  return (
    RESOURCE_DESCRIPTIONS[resource.key] ??
    `Bezpieczne pola zasobu ${resource.label}.`
  )
}

const PARAM_LABELS: Record<string, string> = {
  bbox: 'Obszar (bbox)',
  q: 'Szukaj',
  kind: 'Rodzaj stacji',
  status: 'Status',
  source_type: 'Typ źródła',
  source: 'Źródło',
  freq_min_hz: 'Częstotliwość od (Hz)',
  freq_max_hz: 'Częstotliwość do (Hz)',
  freq_hz: 'Częstotliwość (Hz)',
  as_of: 'Data migawki (as_of)',
  limit: 'Limit wierszy',
  packet_type: 'Typ pakietu',
  since: 'Ostatnie godziny',
  role: 'Rola węzła',
  sdr_type: 'Typ odbiornika',
  category: 'Kategoria',
  norad_id: 'NORAD ID',
  direction: 'Kierunek',
  mode: 'Tryb',
  has_transponders: 'Ma transpondery',
  nip: 'NIP',
  provider: 'Dostawca',
  zone: 'Strefa',
  voivodeship: 'Województwo',
  network: 'Sieć',
  aqi: 'AQI (0–5)',
  country: 'Kraj',
  type: 'Typ',
  band: 'Pasmo',
  region: 'Region',
  operator: 'Operator',
}

const PARAM_DESCRIPTIONS: Record<string, string> = {
  bbox: 'Format min_lon,min_lat,max_lon,max_lat w WGS84.',
  q: 'Tekst wyszukiwania; puste pole oznacza brak filtra.',
  as_of: 'Data YYYY-MM-DD (nie wcześniej niż 2026-01-01) dla migawki historycznej.',
  limit: 'Liczba wierszy od 1 do 5000.',
  freq_min_hz: 'Minimalna częstotliwość nadawania w hercach.',
  freq_max_hz: 'Maksymalna częstotliwość nadawania w hercach.',
  freq_hz: 'Dokładna częstotliwość w hercach (nie łączyć z zakresem).',
  since: 'Zakres 1–48 godzin dla bieżących danych APRS.',
  aqi: 'Indeks jakości powietrza jako liczba całkowita 0–5.',
  region: 'Dwuznakowy kod TERYT województwa lub none (Nieprzypisane).',
  country: 'Kod kraju (domyślnie PL); all oznacza cały katalog.',
}

export function paramLabel(resourceKey: string, param: ExportParam): string {
  if (resourceKey === 'open-data/atlas' && param.name === 'status') {
    return 'Status sondy'
  }
  if (resourceKey === 'open-data/maritime' && param.name === 'status') {
    return 'Status prawny'
  }
  return PARAM_LABELS[param.name] ?? param.name
}

export function paramDescription(
  resourceKey: string,
  param: ExportParam,
): string | undefined {
  if (resourceKey === 'live-mesh' && param.name === 'status') {
    return 'Alias filtra roli węzła (zgodny z listą live).'
  }
  return PARAM_DESCRIPTIONS[param.name]
}

const VALUE_LABELS: Record<string, string> = {
  active: 'Aktywny',
  removed: 'Wycofany',
  connected: 'Połączona',
  disconnected: 'Rozłączona',
  abandoned: 'Porzucona',
  never_connected: 'Nigdy nie połączona',
  written_off: 'Umorzona',
  all: 'Wszystkie',
  any: 'Dowolny',
  uplink: 'Uplink',
  downlink: 'Downlink',
  true: 'Tak',
  false: 'Nie',
  IN_ORBIT: 'Na orbicie',
  FUTURE: 'Przyszły',
  RE_ENTERED: 'Spłonął',
  LAUNCH_FAILED: 'Nieudany start',
  UNKNOWN: 'Nieznany',
  MESHTASTIC: 'Meshtastic',
  MESHCORE: 'MeshCore',
  POSITION: 'Pozycja',
  WEATHER: 'Pogoda',
  TELEMETRY: 'Telemetria',
  STATUS: 'Status',
  OBJECT: 'Obiekt',
  ITEM: 'Element',
  OTHER: 'Inny',
  none: 'Nieprzypisane',
  wreck: 'Wrak',
  restricted_zone: 'Strefa ograniczona',
  traffic_route: 'Trasa ruchu',
  cable_pipeline: 'Kabel / rurociąg',
  safety_zone: 'Strefa bezpieczeństwa',
  wind_farm: 'Farma wiatrowa',
  investment_permit: 'Pozwolenie inwestycyjne',
  on_air: 'Na antenie',
  off_air: 'Wyłączony',
  testing: 'Testowy',
  building: 'W budowie',
  planned: 'Planowany',
}

const REGION_LABELS: Record<string, string> = {
  '02': 'dolnośląskie',
  '04': 'kujawsko-pomorskie',
  '06': 'lubelskie',
  '08': 'lubuskie',
  '10': 'łódzkie',
  '12': 'małopolskie',
  '14': 'mazowieckie',
  '16': 'opolskie',
  '18': 'podkarpackie',
  '20': 'podlaskie',
  '22': 'pomorskie',
  '24': 'śląskie',
  '26': 'świętokrzyskie',
  '28': 'warmińsko-mazurskie',
  '30': 'wielkopolskie',
  '32': 'zachodniopomorskie',
}

interface EnumLabelDomain {
  group: LabelGroup
  normalize?: (value: string) => string
}

/**
 * Label domains for resource-specific enum params whose values do not map
 * directly through the shared value-label table. Values missing from the
 * domain (for example `all` or `UNKNOWN`) still fall back to VALUE_LABELS.
 */
const ENUM_LABEL_DOMAINS: Record<string, EnumLabelDomain> = {
  'live-aprs:packet_type': { group: 'aprsPacketType' },
  'live-mesh:source': { group: 'meshSource' },
  'live-mesh:role': { group: 'meshRole' },
  'live-mesh:status': { group: 'meshRole' },
  'open-data/operators:status': { group: 'operatorStatus' },
  'open-data/numbering:category': { group: 'numberingCategory' },
  'open-data/maritime:type': {
    group: 'maritimeFeatureType',
    normalize: (value) => value.toUpperCase(),
  },
  'open-data/atlas:status': { group: 'atlasStatus' },
  'satellites:status': { group: 'satelliteStatus' },
}

export function paramValueLabel(
  resourceKey: string,
  param: ExportParam,
  value: string,
): string {
  if (resourceKey === 'analytics/coverage' && param.name === 'region') {
    return REGION_LABELS[value] ?? VALUE_LABELS[value] ?? value
  }

  const domain = ENUM_LABEL_DOMAINS[`${resourceKey}:${param.name}`]
  if (domain) {
    const candidate = domain.normalize ? domain.normalize(value) : value
    if (isKnownLabel(domain.group, candidate)) {
      return labelOf(domain.group, candidate)
    }
  }

  return VALUE_LABELS[value] ?? value
}

export const BBOX_FORMAT_ERROR =
  'Podaj bbox w formacie min_lon,min_lat,max_lon,max_lat.'
export const BBOX_RANGE_ERROR =
  'Współrzędne bbox muszą mieścić się w zakresie szerokości i długości geograficznej.'
export const BBOX_ORDER_ERROR =
  'Wartości minimalne bbox nie mogą przekraczać maksymalnych.'
export const NUMBER_ERROR = 'Podaj liczbę całkowitą.'
export const AQI_RANGE_ERROR = 'AQI musi być liczbą całkowitą od 0 do 5.'
export const SINCE_RANGE_ERROR =
  'Pole since musi być liczbą całkowitą od 1 do 48.'
export const DATE_ERROR = 'Podaj datę w formacie RRRR-MM-DD.'
export const DATE_MIN_ERROR = 'Data as_of nie może być wcześniejsza niż 2026-01-01.'

const ISO_DATE_RE = /^\d{4}-\d{2}-\d{2}$/

export function isValidIsoDate(value: string): boolean {
  if (!ISO_DATE_RE.test(value)) {
    return false
  }
  const [year, month, day] = value.split('-').map(Number)
  const date = new Date(Date.UTC(year!, month! - 1, day!))
  return (
    date.getUTCFullYear() === year &&
    date.getUTCMonth() === month! - 1 &&
    date.getUTCDate() === day
  )
}

/** Validate a bbox string; returns a Polish message or null. */
export function validateBbox(value: string): string | null {
  const parts = value.split(',')
  if (parts.length !== 4) {
    return BBOX_FORMAT_ERROR
  }
  const numbers: number[] = []
  for (const part of parts) {
    const trimmed = part.trim()
    if (!trimmed || !/^[-+]?(?:\d+\.?\d*|\.\d+)$/.test(trimmed)) {
      return BBOX_FORMAT_ERROR
    }
    const parsed = Number(trimmed)
    if (!Number.isFinite(parsed)) {
      return BBOX_FORMAT_ERROR
    }
    numbers.push(parsed)
  }
  const [minLon, minLat, maxLon, maxLat] = numbers as [
    number,
    number,
    number,
    number,
  ]
  if (
    minLon < -180 ||
    minLon > 180 ||
    maxLon < -180 ||
    maxLon > 180 ||
    minLat < -90 ||
    minLat > 90 ||
    maxLat < -90 ||
    maxLat > 90
  ) {
    return BBOX_RANGE_ERROR
  }
  if (minLon > maxLon || minLat > maxLat) {
    return BBOX_ORDER_ERROR
  }
  return null
}

/** Validate one manifest-driven parameter value; empty optional is valid. */
export function validateParamValue(
  param: ExportParam,
  rawValue: string,
): string | null {
  const value = rawValue.trim()
  if (!value) {
    return param.required ? 'To pole jest wymagane.' : null
  }
  switch (param.kind) {
    case 'string':
      return null
    case 'number': {
      if (!/^-?\d+$/.test(value)) {
        return NUMBER_ERROR
      }
      const parsed = Number(value)
      if (param.name === 'aqi' && (parsed < 0 || parsed > 5)) {
        return AQI_RANGE_ERROR
      }
      if (param.name === 'since' && (parsed < 1 || parsed > 48)) {
        return SINCE_RANGE_ERROR
      }
      return null
    }
    case 'date':
      if (!isValidIsoDate(value)) {
        return DATE_ERROR
      }
      return value < '2026-01-01' ? DATE_MIN_ERROR : null
    case 'enum':
      if (!param.values.includes(value)) {
        return 'Wybierz wartość z listy.'
      }
      return null
    case 'bbox':
      return validateBbox(value)
  }
}
