import { EMPTY_VALUE } from './format'
import {
  ALERT_EVENT_STATUS_LABELS,
  WATCHDOG_CHANNEL_LABELS,
  WATCHDOG_EVENT_LABELS,
} from './watchdogLabels'

/**
 * Shared Polish labels for API enum values.
 *
 * `labelOf(group, value)` returns the Polish translation for a known value,
 * `EMPTY_VALUE` for missing/blank input, and `UNKNOWN_LABEL` for an unknown
 * code. Callers that need to keep the original code for support/debugging must
 * render it separately as secondary text (never in place of the primary label).
 */
export const UNKNOWN_LABEL = 'Nieznana wartość'

const stationStatusLabels = {
  ACTIVE: 'Aktywna',
  EXPIRED: 'Wygasła',
  CONFIRMED_DEAD: 'Potwierdzona likwidacja',
} as const

const stationKindLabels = {
  FB: 'Stacja bazowa',
  FS: 'Stacja stacjonarna',
  ML: 'Stacja mobilna lądowa',
  MO: 'Stacja mobilna',
  FC: 'Stacja centralna',
  MS: 'Stacja morska',
  FW: 'Stacja stacjonarna bezprzewodowa',
  LINK: 'Łącze radiowe',
  SITE: 'Lokalizacja',
  AIRPORT: 'Stacja lotnicza',
  REPEATER: 'Przemiennik',
  BROADCAST: 'Stacja radiofoniczna lub telewizyjna',
  AIR_QUALITY: 'Stacja jakości powietrza',
  BASE: 'Stacja bazowa',
  MOBILE: 'Stacja mobilna',
} as const

const sourceTypeLabels = {
  RRL: 'Rejestr RRL (UKE)',
  RADIOLINK: 'Łącza radiolinkowe (UKE)',
  PWP: 'Pozwolenia PWP (UKE)',
  BROADCAST_RADIO: 'Radiofonia (UKE)',
  BROADCAST_TV: 'Telewizja (UKE)',
  AMATEUR: 'Służba amatorska (UKE)',
  AIRPORT: 'Stacje lotnicze (UKE)',
  GSM: 'Stacje GSM (UKE)',
  PKP: 'Stacje kolejowe (PKP)',
  REGISTRY: 'Rejestr UKE',
  COMMUNITY: 'Dane społecznościowe',
  MANUAL: 'Import ręczny',
} as const

const dataQualityLabels = {
  HIGH: 'Wysoka',
  MEDIUM: 'Średnia',
  LOW: 'Niska',
  UNKNOWN: 'Nieznana',
} as const

const locationPrecisionLabels = {
  EXACT: 'Dokładna',
  PACKED_DMS: 'DMS (spakowane)',
  CITY: 'Centroid miejscowości',
  UNKNOWN: 'Nieznana',
} as const

const modulationLabels = {
  AM: 'AM',
  FM: 'FM',
  SSB: 'SSB',
  CW: 'CW',
  PM: 'PM',
  PULSE: 'Impulsowa',
  OFDM: 'OFDM',
  DIGITAL: 'Cyfrowa',
  UNKNOWN: 'Nieznana',
} as const

const modulationSourceLabels = {
  SOURCE: 'Źródło danych',
  ITU: 'ITU',
  INFERRED: 'Wnioskowana',
  NONE: 'Brak',
} as const

const polarizationLabels = {
  H: 'Pozioma (H)',
  V: 'Pionowa (V)',
  M: 'Mieszana (M)',
  R: 'Prawoskrętna (R)',
  L: 'Lewoskrętna (L)',
} as const

const channelRoleLabels = {
  TX: 'Nadawcza',
  RX: 'Odbiorcza',
  LINK: 'Łącze',
  BROADCAST: 'Rozgłoszeniowa',
} as const

const audibilityLabels = {
  AUDIBLE: 'W zasięgu',
  MARGINAL: 'Na granicy zasięgu',
  OUT_OF_RANGE: 'Poza zasięgiem',
} as const

const liveStatusLabels = {
  ONLINE: 'Online',
  OFFLINE: 'Offline',
  UNKNOWN: 'Nieznany',
  ACTIVE: 'Aktywna',
  LANDED: 'Wylądowana',
} as const

const liveKindLabels = {
  repeater: 'Przemiennik',
  sonde: 'Sonda',
  aprs: 'APRS',
  mesh: 'Mesh',
  websdr: 'WebSDR',
  REPEATER: 'Przemiennik',
  SONDE: 'Sonda',
  APRS: 'APRS',
  MESH: 'Mesh',
  WEBSDR: 'WebSDR',
} as const

const liveSourceLabels = {
  BRANDMEISTER: 'BrandMeister',
  FM_POLAND: 'FM Poland',
  LOCAL_LIST: 'Lista lokalna',
  APRS_IS: 'APRS-IS',
  SONDEHUB: 'SondeHub',
  MESHTASTIC: 'Meshtastic',
  MESHCORE: 'MeshCore',
  KIWISDR: 'KiwiSDR',
  MANUAL: 'Ręczne',
} as const

const repeaterKindLabels = {
  REPEATER: 'Przemiennik',
  HOTSPOT: 'Hotspot',
  NODE: 'Węzeł',
  VOIP: 'VoIP',
  UNKNOWN: 'Nieznany',
} as const

const webSdrTypeLabels = {
  WEBSDR: 'WebSDR',
  KIWISDR: 'KiwiSDR',
  OPENWEBRX: 'OpenWebRX',
  PHANTOM: 'PhantomSDR',
  OTHER: 'Inny',
} as const

const aprsPacketTypeLabels = {
  POSITION: 'Pozycja',
  WEATHER: 'Pogoda',
  TELEMETRY: 'Telemetria',
  STATUS: 'Status',
  OBJECT: 'Obiekt',
  ITEM: 'Element',
  OTHER: 'Inny',
} as const

const meshSourceLabels = {
  MESHTASTIC: 'Meshtastic',
  MESHCORE: 'MeshCore',
} as const

const meshRoleLabels = {
  CLIENT: 'Klient',
  CLIENT_BASE: 'Klient bazowy',
  CLIENT_MUTE: 'Klient wyciszony',
  CLIENT_HIDDEN: 'Klient ukryty',
  ROUTER: 'Router',
  ROUTER_CLIENT: 'Router z klientem',
  ROUTER_LATE: 'Router opóźniony',
  REPEATER: 'Przemiennik',
  REPEATER_LATE: 'Przemiennik opóźniony',
  ROOM_SERVER: 'Serwer pokoju',
  TRACKER: 'Tracker',
  SENSOR: 'Sensor',
  TAK: 'TAK',
  LOST_AND_FOUND: 'Zagubiony i znaleziony',
} as const

const dataFreshnessLabels = {
  LIVE: 'Na żywo',
  HOURLY: 'Godzinowa',
  DAILY: 'Dzienna',
  WEEKLY: 'Tygodniowa',
  MONTHLY: 'Miesięczna',
  QUARTERLY: 'Kwartalna',
  YEARLY: 'Roczna',
  ARCHIVAL: 'Archiwalna',
  MANUAL: 'Ręczna',
  UNKNOWN: 'Nieznana',
  STALE: 'Nieaktualna',
  OK: 'Aktualna',
  FRESH: 'Aktualna',
} as const

const freshnessSourceLabels = {
  UKE: 'Dane UKE',
  RRL: 'Rejestr RRL (UKE)',
  RADIOLINK: 'Łącza radiolinkowe (UKE)',
  PWP: 'Pozwolenia PWP (UKE)',
  BROADCAST_RADIO: 'Radiofonia (UKE)',
  BROADCAST_TV: 'Telewizja (UKE)',
  AMATEUR: 'Służba amatorska (UKE)',
  AIRPORT: 'Stacje lotnicze (UKE)',
  GSM: 'Stacje GSM (UKE)',
  PKP: 'Stacje kolejowe (PKP)',
  REGISTRY: 'Rejestr UKE',
  OPENCELLID: 'OpenCelliD',
  OSM: 'OpenStreetMap',
  OURAIRPORTS: 'OurAirports',
  OPENAIP: 'OpenAIP',
  CELESTRAK: 'CelesTrak',
  SATNOGS: 'SatNOGS',
  APRS_IS: 'APRS-IS',
  MESHTASTIC: 'Meshtastic',
  MESHCORE: 'MeshCore',
  LORAWAN: 'LoRaWAN (Packet Broker)',
  NOAA_SWPC: 'NOAA SWPC',
  GIOS: 'GIOŚ EKOINFONET',
  UKE_HOTSPOTS: 'Hotspoty JST (UKE)',
  UKE_TELECOM_OPERATORS:
    'Rejestr przedsiębiorców telekomunikacyjnych (UKE)',
  UKE_UNLICENSED_EQUIPMENT: 'Rejestr urządzeń bez pozwolenia (UKE)',
  UKE_SIIB_BROADBAND: 'SIIS 2020 szerokopasmowe (UKE)',
  UKE_NUMBERING: 'Tablice numeracji (UKE)',
  UKE_DAB: 'DAB+ (UKE)',
  UKE_DVB: 'DVB-T/T2 (UKE)',
  REPEATERBOOK: 'RepeaterBook',
  KRRIT: 'KRRiT',
  RADIOID: 'RadioID.net',
  PZK: 'PZK / przemienniki.net',
  BRANDMEISTER: 'BrandMeister',
  BRANDMEISTER_TALKGROUPS: 'BrandMeister — talkgrupy',
  FM_POLAND: 'FM Poland',
  SONDEHUB: 'SondeHub',
  WEBSDR: 'WebSDR',
  ALLSTAR: 'AllStarLink',
  M17: 'M17',
  DVREF: 'DVRef',
  SIPAM: 'SIPAM',
  EMODNET_BATHY: 'EMODnet Batymetria',
  EMODNET_HABITATS: 'EMODnet Siedliska',
  EMODNET_HA: 'EMODnet Aktywność człowieka',
  EFIS: 'EFIS',
  FIS: 'FIS',
  GFW: 'Global Fishing Watch',
  RIPE_ATLAS: 'RIPE Atlas',
  PEERINGDB: 'PeeringDB',
  BTS_MATCH: 'Dopasowanie BTS',
  BTS: 'Katalog BTS',
  DAB: 'DAB+',
  SLR: 'SLR',
  FETCH: 'Pobieranie danych',
  MANUAL: 'Import ręczny',
  SOURCE: 'Źródło danych',
} as const

const categoryLabels = {
  UKE_PL: 'Rejestry UKE',
  UKE_OPEN_DATA: 'Otwarte dane UKE',
  EXTERNAL_STATIC: 'Dane zewnętrzne',
  LIVE_RF: 'Dane na żywo (RF)',
  MESH_LORA: 'Mesh i LoRaWAN',
  DMR_NETWORKS: 'Sieci DMR',
  ENVIRONMENT: 'Środowisko',
  GEOSPATIAL: 'Geoprzestrzenne',
  DERIVED: 'Dane pochodne',
  BROADCAST: 'Radiofonia i telewizja',
  AMATEUR: 'Służba amatorska',
  MARITIME: 'Dane morskie',
  SPECTRUM: 'Widmo',
  CELLULAR: 'Sieci komórkowe',
  NETWORK_INFRA: 'Infrastruktura sieciowa',
  UNCATEGORIZED: 'Bez kategorii',
} as const

const sourceAuthModeLabels = {
  FREE_NO_KEY: 'Bez klucza',
  FREE_KEY: 'Darmowy klucz',
  FREE_ACCOUNT: 'Darmowe konto',
  FREE_APPROVAL: 'Wymaga zgody',
  RECIPROCITY: 'Wzajemność',
  RESTRICTED: 'Ograniczone',
  NO_API: 'Brak API',
  PAID: 'Płatne',
} as const

const licenseStatusLabels = {
  pending: 'Oczekująca',
  approved: 'Zatwierdzona',
  rejected: 'Odrzucona',
  PENDING: 'Oczekująca',
  APPROVED: 'Zatwierdzona',
  REJECTED: 'Odrzucona',
} as const

const acquisitionModeLabels = {
  AUTO_BULK: 'Automatyczny zbiorczy',
  AUTO_KEY: 'Automatyczny klucz',
  SEMI_MANUAL: 'Półręczny',
  MANUAL_ONLY: 'Tylko ręczny',
  DROP: 'Wyłączony',
} as const

const ingestStatusLabels = {
  RUNNING: 'W toku',
  SUCCEEDED: 'Zakończony',
  FAILED: 'Nieudany',
} as const

const ingestPhaseLabels = {
  DOWNLOAD: 'Pobieranie',
  PARSE: 'Parsowanie',
  WRITE: 'Zapis',
  DONE: 'Zakończono',
} as const

const workerStatusLabels = {
  RUNNING: 'W toku',
  OK: 'Działa',
  SKIPPED: 'Pominięty',
  DEGRADED: 'Ograniczony',
  FAILED: 'Nieudany',
  UNKNOWN: 'Nieznany',
} as const

const workerKindLabels = {
  BATCH_INGEST: 'Import wsadowy',
  FETCH_SYNC: 'Synchronizacja pobierania',
  LIVE_STREAM: 'Strumień na żywo',
  LIVE_POLL: 'Odpytywanie na żywo',
  DERIVED: 'Pochodny',
  EXPORT: 'Eksport',
  UNKNOWN: 'Nieznany',
} as const

const workerDataCategoryLabels = {
  STATIONS: 'Stacje',
  NETWORK_SITES: 'Lokalizacje sieci',
  REGISTRY: 'Rejestr',
  EXTERNAL_SITES: 'Obiekty zewnętrzne',
  CALLSIGNS: 'Znaki wywoławcze',
  LIVE_NODES: 'Węzły na żywo',
  LIVE_AIRCRAFT: 'Statki powietrzne (na żywo)',
  LIVE_VESSELS: 'Statki (na żywo)',
  HF_SPOTS: 'Meldunki HF',
  WEATHER: 'Pogoda',
  GEOSPATIAL: 'Dane geoprzestrzenne',
  BROADCAST: 'Radiofonia i telewizja',
  SATELLITES: 'Satelity',
  ANALYTICS: 'Analityka',
  OPERATORS: 'Operatorzy',
  EQUIPMENT: 'Urządzenia',
  BROADBAND: 'Szerokopasmowe',
  NUMBERING: 'Numeracja',
  AMATEUR: 'Służba amatorska',
  MARITIME: 'Dane morskie',
  SPECTRUM: 'Widmo',
  CELL_SITES: 'Stacje bazowe',
  NETWORK_CITIES: 'Miasta sieciowe',
  NETWORK_FACILITIES: 'Obiekty infrastruktury sieciowej',
  NETWORK_ROUTES: 'Trasy sieciowe',
  SUBMARINE_CABLES: 'Kable podmorskie',
  UNCATEGORIZED: 'Bez kategorii',
} as const

const workerFetchModeLabels = {
  HTTP_JSON: 'HTTP (JSON)',
  HTTP_CSV: 'HTTP (CSV)',
  HTTP_XLSX: 'HTTP (XLSX)',
  HTTP_ZIP: 'HTTP (ZIP)',
  HTTP_POST: 'HTTP (POST)',
  HTTP_PAGE: 'HTTP (strona)',
  FILE: 'Plik',
  S3: 'S3',
  MQTT: 'MQTT',
  WEBSOCKET: 'WebSocket',
  TCP: 'TCP',
  SCRAPE: 'Scraping',
  DATABASE: 'Baza danych',
  COMPUTE: 'Obliczenia',
  MANUAL: 'Ręczny',
  UNKNOWN: 'Nieznany',
} as const

const workerDeploymentKindLabels = {
  scheduled_task: 'Zadanie cykliczne',
  service: 'Usługa',
  UNKNOWN: 'Nieznany',
} as const

const workerHealthModeLabels = {
  interval: 'Interwał',
  stream: 'Strumień',
  UNKNOWN: 'Nieznany',
} as const

const manualImportStatusLabels = {
  UPLOADED: 'W kolejce',
  PARSING: 'Przetwarzanie',
  SUCCEEDED: 'Sukces',
  FAILED: 'Nieudany',
} as const

const userRoleLabels = {
  admin: 'Administrator',
  user: 'Użytkownik',
} as const

const btsStatusLabels = {
  ACTIVE: 'Aktywna',
  EXPIRED: 'Wygasła',
  CONFIRMED_DEAD: 'Potwierdzona likwidacja',
  OBSERVED: 'Obserwowana',
  UNKNOWN: 'Nieznana',
} as const

const btsMatchLabels = {
  MATCHED: 'Połączone',
  UKE_ONLY: 'Tylko pozwolenie (UKE)',
  OPENCELLID_ONLY: 'Tylko obserwacja (OpenCelliD)',
  AMBIGUOUS: 'Wymaga weryfikacji',
} as const

const btsNetworkTypeLabels = {
  GSM: 'GSM',
  'GSM-R': 'GSM-R',
  UMTS: 'UMTS',
  LTE: 'LTE',
  NR: '5G NR',
  CDMA: 'CDMA',
  IOT: 'IoT',
  UNKNOWN: 'Nieznana',
} as const

const btsLocationPrecisionLabels = {
  UKE_PERMIT: 'Współrzędne z pozwolenia UKE',
  ESTIMATED: 'Szacowana OpenCelliD',
  UNKNOWN: 'Nieznana',
} as const

const btsOperatorLabels = {
  plus: 'Plus',
  't-mobile': 'T-Mobile',
  orange: 'Orange',
  play: 'Play',
  unknown: 'Nieznany',
} as const

const amateurStatusLabels = {
  on_air: 'Na powietrzu',
  off_air: 'Wyłączony',
  unknown: 'Nieznany',
  testing: 'Testy',
  building: 'W budowie',
  planned: 'Planowany',
} as const

const atlasStatusLabels = {
  connected: 'Połączony',
  disconnected: 'Rozłączony',
  abandoned: 'Porzucony',
  never_connected: 'Nigdy niepołączony',
  'never connected': 'Nigdy niepołączony',
  written_off: 'Wycofany',
  'written off': 'Wycofany',
  other: 'Inny',
} as const

const satelliteStatusLabels = {
  IN_ORBIT: 'Na orbicie',
  FUTURE: 'Przyszły',
  RE_ENTERED: 'Wrócił do atmosfery',
  LAUNCH_FAILED: 'Nieudany start',
  UNKNOWN: 'Nieznany',
} as const

const satelliteCategoryLabels = {
  active: 'Aktywny',
  amateur: 'Amatorski',
  weather: 'Pogodowy',
  stations: 'Stacje naziemne',
} as const

const operatorStatusLabels = {
  active: 'Aktywny',
  removed: 'Usunięty',
} as const

const equipmentStatusLabels = {
  aktualny: 'Aktualny',
} as const

const numberingCategoryLabels = {
  PSTN: 'Telefonia stacjonarna',
  PLMN: 'Telefonia komórkowa',
  MNC: 'Kody sieci komórkowej',
  NDSI: 'Usługi transmisji danych',
  AUS: 'Usługi dostępu',
  HESC: 'Usługi hurtowe',
  NDIN: 'Usługi transmisji danych (NDIN)',
  NDS: 'Usługi danych',
  ISPC: 'Dostęp do internetu',
  NSPC: 'Usługi specjalne',
  VOIP: 'Telefonia internetowa',
  NRNP: 'Numery niegeograficzne',
  M2M: 'Komunikacja maszynowa',
  ORVC: 'Usługi głosowe',
} as const

const numberingServiceLabels = {
  S1: 'Usługa telefoniczna',
  S2: 'Usługa transmisji danych',
  S3: 'Usługa dostępu do internetu',
  S4: 'Usługa VoIP',
} as const

const numberingZoneLabels = {
  '1': 'Strefa 1',
  '2': 'Strefa 2',
  '3': 'Strefa 3',
  '4': 'Strefa 4',
  '5': 'Strefa 5',
  '6': 'Strefa 6',
  '7': 'Strefa 7',
  '8': 'Strefa 8',
  '9': 'Strefa 9',
} as const

const openDataSourceLabels = {
  UKE_TELECOM_OPERATORS:
    'UKE — rejestr przedsiębiorców telekomunikacyjnych',
  UKE_UNLICENSED_EQUIPMENT: 'UKE — rejestr urządzeń niezlicencjonowanych',
  UKE_NUMBERING: 'UKE — tablice zagospodarowania numeracji',
} as const

const lorawanPlacementLabels = {
  OUTDOOR: 'Zewnętrzna',
  INDOOR: 'Wewnętrzna',
} as const

const lorawanFrequencyPlanSourceLabels = {
  inferred_pl: 'Wnioskowany z bbox PL',
  unknown: 'Nieznany',
} as const

const dabScopeLabels = {
  national: 'Krajowa',
  regional: 'Regionalna',
  local: 'Lokalna',
  experimental: 'Eksperymentalna',
  unknown: 'Inna',
} as const

const dvbScopeLabels = {
  national: 'Krajowa',
  local: 'Lokalna',
  experimental: 'Eksperymentalna',
  cross_border: 'Przygraniczna',
  unknown: 'Inna',
} as const

const maritimeFeatureTypeLabels = {
  EEZ: 'Wyłączna strefa ekonomiczna',
  TERRITORIAL_SEA: 'Morze terytorialne',
  CONTIGUOUS_ZONE: 'Strefa przyległa',
  BASELINE: 'Linia podstawowa',
  COASTLINE: 'Linia brzegowa',
  PORT: 'Port',
  ROADSTEAD: 'Reda',
  MARINA: 'Marina',
  WRECK: 'Wrak',
  RESTRICTED_ZONE: 'Strefa ograniczeń',
  TRAFFIC_ROUTE: 'Szlak żeglugowy',
  CABLE_PIPELINE: 'Kabel/rurociąg',
  SAFETY_ZONE: 'Strefa bezpieczeństwa',
  WIND_FARM: 'Morska farma wiatrowa',
  INVESTMENT_PERMIT: 'Pozwolenie inwestycyjne',
  WIND_FARM_POINT: 'Farma wiatrowa (punkt)',
  WIND_FARM_AREA: 'Farma wiatrowa (obszar)',
  PIPELINE: 'Rurociąg',
  PORT_POINT: 'Port (punkt)',
} as const

const maritimeStatusLabels = {
  operational: 'Eksploatowana',
  construction: 'W budowie',
  planned: 'Planowana',
  approved: 'Zatwierdzona',
  active: 'Aktywna',
  decommissioned: 'Wyłączona',
  'in use': 'Eksploatowana',
  obowiązujący: 'Obowiązujący',
  obowiązująca: 'Obowiązująca',
  obowiązujące: 'Obowiązujące',
  planowany: 'Planowany',
  planowana: 'Planowana',
  planowane: 'Planowane',
  uchylony: 'Uchylony',
  uchylona: 'Uchylona',
  wykreślony: 'Wykreślony',
  wykreślona: 'Wykreślona',
} as const

const maritimeSubstrateLabels = {
  'coarse substrate': 'Grube osady',
  'mixed sediment': 'Osady mieszane',
  'fine sediment': 'Drobne osady',
  'hard substrate': 'Twarde dno',
  'soft substrate': 'Miękkie dno',
  mud: 'Muły',
  sand: 'Piaski',
  gravel: 'Żwir',
  rock: 'Skała',
} as const

const maritimeBiozoneLabels = {
  infralittoral: 'Infralitoral',
  circalittoral: 'Cyrkalitoral',
  'offshore circalittoral': 'Cyrkalitoral głęboki',
  supralittoral: 'Supralitoral',
  mediolittoral: 'Mediolitoral',
  bathyal: 'Batial',
  abyssal: 'Abysal',
} as const

const maritimeSourceLabels = {
  sipam: 'SIPAM',
  emodnet_bathy: 'EMODnet Batymetria',
  emodnet_habitats: 'EMODnet Siedliska',
  emodnet_ha: 'EMODnet Aktywność człowieka',
  emodnet: 'EMODnet',
} as const

const habitatEnergyClassLabels = {
  'very high': 'Bardzo wysoka',
  high: 'Wysoka',
  moderate: 'Umiarkowana',
  low: 'Niska',
  'very low': 'Bardzo niska',
} as const

const habitatSalinityLabels = {
  freshwater: 'Słodkie',
  oligohaline: 'Olihoaliczne',
  mesohaline: 'Mezohaliczne',
  polyhaline: 'Polihaliczne',
  euhaline: 'Euhaliczne',
  marine: 'Morskie',
  brackish: 'Słonawe',
  hypersaline: 'Hiperhaliczne',
} as const

const habitatOxygenLabels = {
  'well oxygenated': 'Dobrze natleniona',
  'moderately oxygenated': 'Umiarkowanie natleniona',
  'poorly oxygenated': 'Słabo natleniona',
  oxic: 'Tlenowa',
  hypoxic: 'Hipoksyczna',
  anoxic: 'Beztlenowa',
} as const

const eventTypeLabels = {
  ...WATCHDOG_EVENT_LABELS,
} as const

const networkFacilityTypeLabels = {
  DATACENTER: 'Centrum danych',
  COLOCATION: 'Kolokacja',
  IXP_FACILITY: 'Obiekt IXP',
  OTHER: 'Inny obiekt',
} as const

const networkStatusLabels = {
  ACTIVE: 'Aktywne',
  PLANNED: 'Planowane',
  DECOMMISSIONED: 'Wycofane',
  UNKNOWN: 'Nieznane',
} as const

const networkBoundaryTypeLabels = {
  ADMIN: 'Granica administracyjna',
  URBAN_AREA: 'Obszar miejski',
  METRO: 'Obszar metropolitalny',
  MUNICIPALITY: 'Gmina',
} as const

const networkOperatorTypeLabels = {
  NETWORK: 'Sieć',
  ISP: 'Dostawca internetu',
  IXP: 'IXP',
  FACILITY_OPERATOR: 'Operator obiektu',
  CARRIER: 'Operator transmisji',
  OTHER: 'Inny',
} as const

const networkLocationPrecisionLabels = {
  EXACT_PUBLIC: 'Dokładna publiczna',
  CITY: 'Miasto',
  UNKNOWN: 'Nieznana',
} as const

const atlasTagLabels = {
  anchor: 'Kotwica',
  'system:anchor': 'Kotwica systemowa',
  ipv4: 'IPv4',
  ipv6: 'IPv6',
  'system:ipv4': 'IPv4',
  'system:ipv6': 'IPv6',
  builtin: 'Wbudowana',
  system: 'Systemowa',
} as const

export const LABEL_GROUPS = {
  stationStatus: stationStatusLabels,
  stationKind: stationKindLabels,
  sourceType: sourceTypeLabels,
  dataQuality: dataQualityLabels,
  locationPrecision: locationPrecisionLabels,
  modulation: modulationLabels,
  modulationSource: modulationSourceLabels,
  polarization: polarizationLabels,
  channelRole: channelRoleLabels,
  channelStatus: stationStatusLabels,
  audibility: audibilityLabels,
  liveStatus: liveStatusLabels,
  liveKind: liveKindLabels,
  liveSource: liveSourceLabels,
  repeaterKind: repeaterKindLabels,
  webSdrType: webSdrTypeLabels,
  aprsPacketType: aprsPacketTypeLabels,
  meshSource: meshSourceLabels,
  meshRole: meshRoleLabels,
  dataFreshness: dataFreshnessLabels,
  freshnessSource: freshnessSourceLabels,
  sourceCategory: categoryLabels,
  workerCategory: categoryLabels,
  sourceAuthMode: sourceAuthModeLabels,
  licenseStatus: licenseStatusLabels,
  acquisitionMode: acquisitionModeLabels,
  ingestStatus: ingestStatusLabels,
  ingestPhase: ingestPhaseLabels,
  workerStatus: workerStatusLabels,
  workerKind: workerKindLabels,
  workerDataCategory: workerDataCategoryLabels,
  workerFetchMode: workerFetchModeLabels,
  workerDeploymentKind: workerDeploymentKindLabels,
  workerHealthMode: workerHealthModeLabels,
  alertEventStatus: ALERT_EVENT_STATUS_LABELS,
  watchdogChannel: WATCHDOG_CHANNEL_LABELS,
  watchdogEvent: WATCHDOG_EVENT_LABELS,
  eventType: eventTypeLabels,
  manualImportStatus: manualImportStatusLabels,
  userRole: userRoleLabels,
  btsStatus: btsStatusLabels,
  btsMatch: btsMatchLabels,
  btsNetworkType: btsNetworkTypeLabels,
  btsLocationPrecision: btsLocationPrecisionLabels,
  btsOperator: btsOperatorLabels,
  amateurStatus: amateurStatusLabels,
  atlasStatus: atlasStatusLabels,
  lorawanPlacement: lorawanPlacementLabels,
  lorawanFrequencyPlanSource: lorawanFrequencyPlanSourceLabels,
  dabScope: dabScopeLabels,
  dvbScope: dvbScopeLabels,
  maritimeFeatureType: maritimeFeatureTypeLabels,
  maritimeStatus: maritimeStatusLabels,
  maritimeSubstrate: maritimeSubstrateLabels,
  maritimeBiozone: maritimeBiozoneLabels,
  maritimeSource: maritimeSourceLabels,
  habitatEnergyClass: habitatEnergyClassLabels,
  habitatSalinity: habitatSalinityLabels,
  habitatOxygen: habitatOxygenLabels,
  atlasTag: atlasTagLabels,
  satelliteStatus: satelliteStatusLabels,
  satelliteCategory: satelliteCategoryLabels,
  operatorStatus: operatorStatusLabels,
  equipmentStatus: equipmentStatusLabels,
  numberingCategory: numberingCategoryLabels,
  numberingService: numberingServiceLabels,
  numberingZone: numberingZoneLabels,
  openDataSource: openDataSourceLabels,
  networkFacilityType: networkFacilityTypeLabels,
  networkStatus: networkStatusLabels,
  networkBoundaryType: networkBoundaryTypeLabels,
  networkOperatorType: networkOperatorTypeLabels,
  networkLocationPrecision: networkLocationPrecisionLabels,
} as const satisfies Record<string, Readonly<Record<string, string>>>

export type LabelGroup = keyof typeof LABEL_GROUPS

function labelMap(group: LabelGroup): Readonly<Record<string, string>> {
  return LABEL_GROUPS[group]
}

function normalizedValue(
  value: string | null | undefined,
): string | null {
  if (value === null || value === undefined) {
    return null
  }

  const trimmed = value.trim()

  return trimmed === '' ? null : trimmed
}

/** Whether a group has a Polish label for the given non-empty value. */
export function isKnownLabel(
  group: LabelGroup,
  value: string | null | undefined,
): boolean {
  const normalized = normalizedValue(value)
  if (normalized === null) {
    return false
  }

  return Object.prototype.hasOwnProperty.call(
    labelMap(group),
    normalized,
  )
}

/**
 * Polish label for a known enum value. Missing values become `EMPTY_VALUE`;
 * unknown values become `UNKNOWN_LABEL` so a raw code is never shown as a
 * primary label. Render the raw value separately as secondary text if needed.
 */
export function labelOf(
  group: LabelGroup,
  value: string | null | undefined,
): string {
  const normalized = normalizedValue(value)
  if (normalized === null) {
    return EMPTY_VALUE
  }

  const map = labelMap(group)
  if (Object.prototype.hasOwnProperty.call(map, normalized)) {
    return map[normalized] as string
  }

  return UNKNOWN_LABEL
}
