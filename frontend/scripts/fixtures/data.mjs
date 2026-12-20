/**
 * Deterministic fixture data for the RF Platform frontend quality gates
 * (Playwright app tests, axe scans, visual baselines, Lighthouse CI).
 *
 * Every timestamp is fixed so snapshots and audit output stay stable. The
 * payloads mirror the real API contracts in `src/types/api.ts`.
 */

export const FIXTURE_NOW = '2026-12-14T12:00:00Z'
export const FIXTURE_DATE = '2026-12-14'

export const ADMIN_USER = {
  id: 'fixture-admin',
  username: 'anna',
  role: 'admin',
}

export const REGULAR_USER = {
  id: 'fixture-user',
  username: 'marek',
  role: 'user',
}

export function page(items, total = items.length, limit = 50, offset = 0) {
  return { items, total, limit, offset }
}

const UKE_LICENSE = {
  source: 'UKE',
  license: 'CC BY 4.0',
  attribution: 'Urząd Komunikacji Elektronicznej',
}
const OPENCELLID_LICENSE = {
  source: 'OPENCELLID',
  license: 'CC BY-SA 4.0',
  attribution: 'OpenCelliD contributors',
}

// ---------------------------------------------------------------------------
// Auth, stations, live map data
// ---------------------------------------------------------------------------

export const stations = [
  {
    id: 'station-1',
    station_name: 'Warszawa RRL',
    callsign: 'SP5ABC',
    station_kind: 'FB',
    network_type: 'RRL',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    location_precision: 'EXACT',
    valid_to: null,
    data_quality: 'HIGH',
  },
  {
    id: 'station-2',
    station_name: 'Kraków RRL',
    callsign: 'SQ9XYZ',
    station_kind: 'FB',
    network_type: 'RRL',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 50.0647, lon: 19.945 },
    location_name: 'Kraków',
    location_precision: 'EXACT',
    valid_to: null,
    data_quality: 'HIGH',
  },
]

export const stationDetails = {
  'station-1': {
    ...stations[0],
    permit_number: 'PRM-2026-001',
    permit_status: 'ACTIVE',
    operator_name: 'Radio Operator Sp. z o.o.',
    teryt_code: '146501',
    coverage_radius_km: 25,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: '2026-01-01',
    last_seen_snapshot: FIXTURE_DATE,
    channels: [
      {
        channel_key: 'ch-1',
        freq_tx_hz: 145500000,
        freq_rx_hz: 145000000,
        bandwidth_hz: 12500,
        emission_code: '16K0F3E',
        modulation: 'FM',
        is_digital: false,
        erp_dbw: 20,
        erp_watts: 100,
        eirp_dbm: 50,
        antenna_height_agl: 30,
        azimuth_deg: 0,
        elevation_deg: null,
        antenna_gain_db: 6,
        polarization: 'V',
        channel_role: 'TX',
        status: 'ACTIVE',
        valid_from: '2026-01-01',
        valid_to: null,
      },
    ],
    sources: [
      {
        source_type: 'RRL',
        source_record_id: 'station-1',
        source_dataset: 'RRL',
        source_file: null,
        source_url: 'https://example.test/rrl',
        source_license: 'CC BY 4.0',
        retrieved_at: FIXTURE_NOW,
      },
    ],
  },
  'station-2': {
    ...stations[1],
    permit_number: 'PRM-2026-002',
    permit_status: 'ACTIVE',
    operator_name: 'Radio Operator Sp. z o.o.',
    teryt_code: '126101',
    coverage_radius_km: 20,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: '2026-01-01',
    last_seen_snapshot: FIXTURE_DATE,
    channels: [],
    sources: [],
  },
}

export const historyItems = [
  {
    id: 1,
    snapshot_date: FIXTURE_DATE,
    action: 'UPDATED',
    diff: { status: ['ACTIVE', 'ACTIVE'] },
    created_at: FIXTURE_NOW,
  },
]

export const nearbyResponse = {
  station_id: 'station-1',
  radius_m: 5000,
  station_location: { lat: 52.2297, lon: 21.0122 },
  groups: [
    {
      kind: 'CELL_SITES',
      source: 'OPENCELLID',
      license: 'CC BY-SA 4.0',
      attribution: 'OpenCelliD contributors',
      count: 1,
      truncated: false,
      items: [
        {
          id: 'cell-nearby-1',
          name: 'Orange LTE — Warszawa',
          distance_m: 350,
          source_url: 'https://opencellid.org',
          license: 'CC BY-SA 4.0',
          attribution: 'OpenCelliD contributors',
          precision: 'estimated',
          range_m: 500,
          samples: 42,
        },
      ],
    },
  ],
}

export const liveRepeaters = [
  {
    id: 'repeater-1',
    source_type: 'BRANDMEISTER',
    source_id: '260101',
    callsign: 'SP5E2E',
    name: 'Warszawa',
    repeater_kind: 'REPEATER',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    freq_tx_hz: 439375000,
    freq_rx_hz: 431775000,
    color_code: 1,
    ctcss_tenths_hz: null,
    mode: 'DMR',
    status: 'ONLINE',
    last_seen_at: FIXTURE_NOW,
    updated_at: FIXTURE_NOW,
  },
]

export const liveRepeaterDetails = {
  'repeater-1': {
    ...liveRepeaters[0],
    description: 'Przemiennik DMR Warszawa',
    website: null,
    first_seen_at: '2026-01-01T00:00:00Z',
    last_changed_at: FIXTURE_NOW,
  },
}

export const liveSondes = [
  {
    serial: 'E2E-SONDE',
    sonde_type: 'RS41',
    manufacturer: 'Vaisala',
    frequency_hz: 403000000,
    status: 'ACTIVE',
    latest_position: { lat: 52.1, lon: 20.9 },
    latest_alt_m: 12345,
    latest_vel_v_mps: 4.2,
    latest_vel_h_mps: 8.1,
    latest_heading_deg: 270,
    last_seen_at: FIXTURE_NOW,
  },
]

export const liveSondeDetails = {
  'E2E-SONDE': {
    ...liveSondes[0],
    positions: [
      {
        observed_at: FIXTURE_NOW,
        location: { lat: 52.1, lon: 20.9 },
        alt_m: 12345,
        vel_v_mps: 4.2,
        vel_h_mps: 8.1,
        heading_deg: 270,
        temperature_c: -45.2,
        humidity_pct: 12,
        pressure_hpa: 180,
        snr_db: 8.5,
      },
    ],
  },
}

export const liveAprs = [
  {
    callsign: 'SQ9IAB-13',
    base_callsign: 'SQ9IAB',
    ssid: '13',
    packet_type: 'WEATHER',
    position: { lat: 49.9815, lon: 20.072167 },
    altitude_m: null,
    speed_kmh: null,
    course_deg: null,
    symbol: { table: '/', code: '_' },
    comment: 'Stacja pogodowa',
    weather: {
      wind_dir_deg: 0,
      wind_speed_kmh: 0,
      wind_gust_kmh: 0,
      temp_c: 0.56,
      rain_1h_mm: 0,
      rain_24h_mm: 0,
      humidity_pct: 85,
      pressure_hpa: 1051.1,
    },
    telemetry: null,
    last_seen_at: FIXTURE_NOW,
    confidence: 'HIGH',
    attribution: 'APRS-IS / T2POLAND',
  },
]

export const liveAprsDetails = {
  'SQ9IAB-13': {
    ...liveAprs[0],
    observed_at: FIXTURE_NOW,
    first_seen_at: '2026-12-01T00:00:00Z',
    packet_count: 42,
    license: 'AMATEUR_RADIO_PUBLIC',
    telemetry: null,
  },
}

export const liveMeshNodes = [
  {
    id: 7,
    source: 'MESHTASTIC',
    node_id: '!010b5c24',
    node_id_native: '17521700',
    long_name: 'Warszawa Mesh',
    short_name: 'WAW',
    role: 'ROUTER',
    hardware: 'HELTEC_V3',
    firmware: '2.7.26',
    region: 'PL',
    modem_preset: 'LONG_FAST',
    radio_params: null,
    lat: 52.2297,
    lon: 21.0122,
    altitude_m: 120,
    precision_bits: 13,
    battery_pct: 80,
    voltage_v: 4.1,
    snr: 7.5,
    rssi: -95,
    hops: 1,
    last_seen_at: FIXTURE_NOW,
    first_seen_at: '2026-12-01T00:00:00Z',
    confidence: 0.8,
    license: 'Public MQTT; no explicit data licence',
    attribution: 'Meshtastic MQTT via MeshMap.net',
  },
]

export const liveMeshNodeDetails = {
  7: {
    ...liveMeshNodes[0],
    last_position_at: FIXTURE_NOW,
    source_updated_at: FIXTURE_NOW,
    updated_at: FIXTURE_NOW,
  },
}

export const liveWebSdrs = [
  {
    id: 'web-sdr-1',
    name: 'WebSDR Warszawa',
    url: 'https://websdr.example.com',
    location: { lat: 52.2, lon: 21.0 },
    location_name: 'Warszawa',
    bands: '80m,40m',
    bands_hz: [[3500000, 4000000]],
    sdr_type: 'WEBSDR',
    status: 'ONLINE',
    users: 3,
    users_max: 20,
    ext_api: 0,
    last_checked_at: FIXTURE_NOW,
    last_online_at: FIXTURE_NOW,
    attribution: 'WebSDR / operator',
    stale: false,
  },
]

export const liveSummary = {
  repeaters: liveRepeaters.length,
  sondes: liveSondes.length,
  web_sdrs: liveWebSdrs.length,
  mesh_nodes: {
    total: liveMeshNodes.length,
    meshtastic: liveMeshNodes.filter((node) => node.source === 'MESHTASTIC').length,
    meshcore: liveMeshNodes.filter((node) => node.source === 'MESHCORE').length,
  },
  last_repeater_update: FIXTURE_NOW,
  last_sonde_update: FIXTURE_NOW,
  last_web_sdr_check: FIXTURE_NOW,
}

export const adminWebSdrs = [
  {
    id: 'sdr-1',
    name: 'Warszawa WebSDR',
    url: 'https://sdr.example.test/',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    bands: '80m,40m',
    bands_hz: [[3500000, 4000000]],
    sdr_type: 'WEBSDR',
    status: 'ONLINE',
    users: 5,
    users_max: 20,
    ext_api: 0,
    source: 'MANUAL',
    attribution: 'WebSDR / operator',
    last_imported_at: null,
    health_fail_count: 0,
    last_error: null,
    notes: 'Operator SP5ABC',
    is_active: true,
    last_checked_at: FIXTURE_NOW,
    last_online_at: FIXTURE_NOW,
  },
]

// ---------------------------------------------------------------------------
// BTS
// ---------------------------------------------------------------------------

export const btsSites = [
  {
    site_key: 'uke:1111111111111111',
    operator_key: 'orange',
    operator_name: 'Orange',
    match_state: 'MATCHED',
    confidence: 99,
    network_types: ['LTE', 'NR'],
    has_uke: true,
    has_opencellid: true,
    cell_count: 1,
    permit_count: 2,
    status: 'ACTIVE',
    location: { lat: 52.2, lon: 21.0 },
    location_precision: 'UKE_PERMIT',
    location_name: 'Warszawa',
    last_seen_at: FIXTURE_NOW,
    licenses: [UKE_LICENSE, OPENCELLID_LICENSE],
  },
  {
    site_key: 'uke:2222222222222222',
    operator_key: 'plus',
    operator_name: 'Plus',
    match_state: 'UKE_ONLY',
    confidence: 0,
    network_types: ['LTE'],
    has_uke: true,
    has_opencellid: false,
    cell_count: 0,
    permit_count: 1,
    status: 'ACTIVE',
    location: { lat: 50.0647, lon: 19.945 },
    location_precision: 'UKE_PERMIT',
    location_name: 'Kraków',
    last_seen_at: FIXTURE_NOW,
    licenses: [UKE_LICENSE],
  },
  {
    site_key: 'cell:42',
    operator_key: 'play',
    operator_name: 'Play',
    match_state: 'OPENCELLID_ONLY',
    confidence: 0,
    network_types: ['LTE'],
    has_uke: false,
    has_opencellid: true,
    cell_count: 1,
    permit_count: 0,
    status: 'OBSERVED',
    location: { lat: 51.1079, lon: 17.0385 },
    location_precision: 'ESTIMATED',
    location_name: 'Wrocław',
    last_seen_at: FIXTURE_NOW,
    licenses: [OPENCELLID_LICENSE],
  },
]

export const btsDetails = {
  'uke:1111111111111111': {
    site: btsSites[0],
    uke: [
      {
        network_site_id: '11111111-1111-4111-8111-111111111111',
        permit_number: 'PERMIT-ORANGE-LTE',
        site_ref: 'WAW-01',
        operator_name: 'Orange',
        network_type: 'LTE',
        band_min_hz: 1710000000,
        band_max_hz: 1880000000,
        center_hz: 1795000000,
        status: 'ACTIVE',
        valid_from: '2025-01-01',
        valid_to: '2027-12-31',
        location: { lat: 52.2, lon: 21.0 },
        location_name: 'Warszawa',
        teryt_code: '146501',
        source_type: 'GSM',
        source_dataset: 'LTE1800.xlsx',
        source_url: 'https://example.test/lte1800.xlsx',
        source_license: 'CC BY 4.0',
        retrieved_at: FIXTURE_NOW,
      },
    ],
    opencellid: [
      {
        cell_site_id: 42,
        external_id: 'BTS-LTE-ORANGE-3',
        radio: 'LTE',
        mcc: 260,
        mnc: 3,
        lac: 100,
        cid: 4103,
        pci_psc: 103,
        range_m: 500,
        samples: 50,
        first_seen_at: FIXTURE_NOW,
        updated_at: FIXTURE_NOW,
        fetched_at: FIXTURE_NOW,
        precision: 'estimated',
        location: { lat: 52.2003, lon: 21.0004 },
        license: 'CC BY-SA 4.0',
        attribution: 'OpenCelliD contributors',
      },
    ],
    cell_count: 1,
    cells_truncated: false,
  },
  'uke:2222222222222222': {
    site: btsSites[1],
    uke: [],
    opencellid: [],
    cell_count: 0,
    cells_truncated: false,
  },
  'cell:42': {
    site: btsSites[2],
    uke: [],
    opencellid: [],
    cell_count: 1,
    cells_truncated: false,
  },
}

// ---------------------------------------------------------------------------
// Changes: station diff and BTS site events
// ---------------------------------------------------------------------------

export const stationDiff = {
  totals: { added: 1, removed: 1, changed: 1, unchanged: 8 },
  items: [
    {
      station_id: 'station-1',
      station_name: 'Warszawa RRL',
      change_kind: 'CHANGED',
      changed_fields: ['status', 'location'],
      from_status: 'ACTIVE',
      to_status: 'EXPIRED',
      from_location: { lat: 52.2297, lon: 21.0122 },
      to_location: { lat: 52.2397, lon: 21.0222 },
      teryt_code: '146501',
      operator_id: 1,
      source_type: 'RRL',
    },
    {
      station_id: 'station-2',
      station_name: 'Kraków RRL',
      change_kind: 'ADDED',
      changed_fields: [],
      from_status: null,
      to_status: 'ACTIVE',
      from_location: null,
      to_location: { lat: 50.0647, lon: 19.945 },
      teryt_code: '126101',
      operator_id: 2,
      source_type: 'RRL',
    },
    {
      station_id: 'station-3',
      station_name: 'Gdańsk RRL',
      change_kind: 'REMOVED',
      changed_fields: [],
      from_status: 'ACTIVE',
      to_status: 'EXPIRED',
      from_location: { lat: 54.352, lon: 18.6466 },
      to_location: { lat: 54.352, lon: 18.6466 },
      teryt_code: '226101',
      operator_id: 3,
      source_type: 'GSM',
    },
  ],
}

export const btsEvents = [
  {
    id: 5,
    event_type: 'BTS_MATCH_CHANGED',
    site_key: 'cell:42',
    operator_key: 'play',
    match_state: 'MATCHED',
    confidence: 92,
    match_method: 'operator_alias',
    location: { lat: 51.1079, lon: 17.0385 },
    created_at: '2026-12-14T11:30:00Z',
  },
  {
    id: 4,
    event_type: 'BTS_EXPIRED',
    site_key: 'cell:7',
    operator_key: 't-mobile',
    match_state: 'OPENCELLID_ONLY',
    confidence: 0,
    match_method: null,
    location: null,
    created_at: '2026-12-14T10:45:00Z',
  },
  {
    id: 3,
    event_type: 'BTS_CHANGED',
    site_key: 'uke:fedcba9876543210',
    operator_key: 'plus',
    match_state: 'AMBIGUOUS',
    confidence: 40,
    match_method: null,
    location: { lat: 52.4, lon: 21.2 },
    created_at: '2026-12-14T09:15:00Z',
  },
  {
    id: 2,
    event_type: 'BTS_CHANGED',
    site_key: 'cell:42',
    operator_key: 'play',
    match_state: 'MATCHED',
    confidence: 87,
    match_method: 'distance',
    location: { lat: 51.1079, lon: 17.0385 },
    created_at: '2026-12-13T18:00:00Z',
  },
  {
    id: 1,
    event_type: 'BTS_NEW',
    site_key: 'uke:1111111111111111',
    operator_key: 'orange',
    match_state: 'UKE_ONLY',
    confidence: 100,
    match_method: 'uke_only',
    location: { lat: 52.2, lon: 21.0 },
    created_at: '2026-12-13T12:00:00Z',
  },
]

// ---------------------------------------------------------------------------
// Open data
// ---------------------------------------------------------------------------

export const externalOperators = [
  {
    id: '11111111-1111-4111-8111-111111111111',
    source: 'UKE_TELECOM_OPERATORS',
    external_id: 'OP-1',
    name: 'Orange Polska',
    nip: '5261040828',
    legal_form: 'spółka akcyjna',
    region: 'mazowieckie',
    status: 'active',
    services: ['PSTN', 'VOIP'],
    networks: ['PSTN'],
    website: 'https://example.test/orange',
    entry_date: '2020-01-01',
    removal_date: null,
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
    fetched_at: FIXTURE_NOW,
  },
  {
    id: '11111111-1111-4111-8111-111111111112',
    source: 'UKE_TELECOM_OPERATORS',
    external_id: 'OP-2',
    name: 'Telekomunikacja Demo',
    nip: '5250000001',
    legal_form: 'spółka z o.o.',
    region: 'śląskie',
    status: 'active',
    services: ['PSTN'],
    networks: ['PSTN'],
    website: null,
    entry_date: '2021-06-15',
    removal_date: null,
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
    fetched_at: FIXTURE_NOW,
  },
  {
    id: '11111111-1111-4111-8111-111111111113',
    source: 'UKE_TELECOM_OPERATORS',
    external_id: 'OP-3',
    name: 'Operator Archiwalny',
    nip: null,
    legal_form: 'spółka akcyjna',
    region: 'pomorskie',
    status: 'removed',
    services: [],
    networks: [],
    website: null,
    entry_date: '2010-01-01',
    removal_date: '2024-12-31',
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'MEDIUM',
    fetched_at: FIXTURE_NOW,
  },
]

export const equipmentItems = [
  {
    id: '22222222-2222-4222-8222-222222222222',
    source: 'UKE_UNLICENSED_EQUIPMENT',
    external_id: 'EQ-1',
    entity_name: 'ACME Radio',
    entity_address: 'ul. Testowa 1, Poznań',
    legal_form: 'spółka z o.o.',
    status: 'aktualny',
    decision_text: null,
    application_no: 'APP-1',
    entry_date: '2024-05-01',
    planned_use_start_date: null,
    station_count: 2,
    license: 'CC BY 4.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
    fetched_at: FIXTURE_NOW,
  },
  {
    id: '22222222-2222-4222-8222-222222222223',
    source: 'UKE_UNLICENSED_EQUIPMENT',
    external_id: 'EQ-2',
    entity_name: 'Radio Warsztat',
    entity_address: 'ul. Kolejowa 8, Gdańsk',
    legal_form: 'spółka cywilna',
    status: 'aktualny',
    decision_text: null,
    application_no: 'APP-2',
    entry_date: '2025-02-10',
    planned_use_start_date: null,
    station_count: 1,
    license: 'CC BY 4.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
    fetched_at: FIXTURE_NOW,
  },
]

export const equipmentDetail = {
  equipment: equipmentItems[0],
  stations: [
    {
      id: 1,
      station_id: 'S-1',
      station_name: 'Station One',
      city: 'Poznań',
      street: 'Testowa',
      house_no: '1',
      system_type: 'DMR',
      cell_type: null,
      erp: 12.5,
      latitude: 52.4064,
      longitude: 16.9252,
      frequency_specs: [],
      equipment: {},
    },
  ],
}

export const numberingPlans = [
  {
    id: 1,
    source: 'UKE_NUMBERING',
    external_id: 'NP-1',
    category: 'PSTN',
    number_raw: '12(5,7)',
    number_prefix: '12',
    number_pattern: '12xxxxx',
    number_kind: null,
    provider_id: 'P-1',
    provider_name: 'Orange Polska',
    zone_ab: '2',
    zone_name: 'Strefa 2',
    zone_symbol: 'Z2',
    numbering_area: null,
    number_type: null,
    service_code: 'S1',
    service_description: 'Telefonia stacjonarna',
    service_entity: null,
    network: null,
    location: null,
    date_added: null,
    date_deleted: null,
    modified_at: null,
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
  },
  {
    id: 2,
    source: 'UKE_NUMBERING',
    external_id: 'NP-2',
    category: 'PLMN',
    number_raw: '45',
    number_prefix: '45',
    number_pattern: '45xxxxxxx',
    number_kind: null,
    provider_id: 'P-2',
    provider_name: 'Plus',
    zone_ab: '4',
    zone_name: 'Strefa 4',
    zone_symbol: 'Z4',
    numbering_area: null,
    number_type: null,
    service_code: 'S2',
    service_description: 'Telefonia komórkowa',
    service_entity: null,
    network: null,
    location: null,
    date_added: null,
    date_deleted: null,
    modified_at: null,
    license: 'CC0 1.0',
    attribution: 'Urząd Komunikacji Elektronicznej',
    confidence: 'HIGH',
  },
]

export const satellites = [
  {
    id: '33333333-3333-4333-8333-333333333333',
    norad_cat_id: 25544,
    name: 'ISS',
    alt_names: 'ZARYA, RS0ISS',
    status: 'IN_ORBIT',
    categories: ['active', 'amateur', 'stations'],
    tle_epoch: '2026-12-13T14:29:06Z',
    tle_age_hours: 12.5,
    active_transponder_count: 2,
    has_transponders: true,
  },
  {
    id: '33333333-3333-4333-8333-333333333334',
    norad_cat_id: 43017,
    name: 'NOAA 20',
    alt_names: 'JPSS-1',
    status: 'IN_ORBIT',
    categories: ['active', 'weather'],
    tle_epoch: '2026-12-13T10:00:00Z',
    tle_age_hours: 16,
    active_transponder_count: 1,
    has_transponders: true,
  },
]

export const satelliteDetails = {
  25544: {
    ...satellites[0],
    launched: '1998-11-20',
    decayed: null,
    operator: 'NASA',
    countries: 'US,RU',
    website: 'https://www.nasa.gov/station/',
    tle_license: 'USSF GP public data',
    tle_attribution: 'CelesTrak / Dr. T.S. Kelso',
    metadata_license: 'CC BY-SA 4.0',
    metadata_attribution: 'SatNOGS DB contributors / Libre Space Foundation',
    transponders: [
      {
        id: '77777777-7777-4777-8777-777777777771',
        description: 'Mode V/A Lin SSB',
        transmitter_type: 'Transponder',
        mode: 'FM',
        mode_id: 1,
        uplink_low_hz: 145990000,
        uplink_high_hz: null,
        downlink_low_hz: 437800000,
        downlink_high_hz: null,
        baud: null,
        invert: false,
        status: 'active',
        service: null,
        frequency_violation: false,
        unconfirmed: false,
        license: 'CC BY-SA 4.0',
        attribution: 'SatNOGS DB contributors / Libre Space Foundation',
        citation: null,
        updated_at: FIXTURE_NOW,
      },
      {
        id: '77777777-7777-4777-8777-777777777772',
        description: 'APRS digipeater',
        transmitter_type: 'Transceiver',
        mode: 'AFSK',
        mode_id: 2,
        uplink_low_hz: 145825000,
        uplink_high_hz: null,
        downlink_low_hz: 145825000,
        downlink_high_hz: null,
        baud: 1200,
        invert: false,
        status: 'active',
        service: null,
        frequency_violation: false,
        unconfirmed: true,
        license: 'CC BY-SA 4.0',
        attribution: 'SatNOGS DB contributors / Libre Space Foundation',
        citation: null,
        updated_at: FIXTURE_NOW,
      },
    ],
  },
  7530: {
    id: 'sat-no-tle',
    norad_cat_id: 7530,
    name: 'OSCAR 7',
    alt_names: null,
    status: 'RE_ENTERED',
    categories: [],
    launched: '1974-11-15',
    decayed: '2026-01-01',
    operator: null,
    countries: null,
    website: null,
    tle_epoch: null,
    tle_age_hours: null,
    tle_license: null,
    tle_attribution: null,
    metadata_license: null,
    metadata_attribution: null,
    transponders: [],
  },
  43017: {
    ...satellites[1],
    launched: '2017-11-18',
    decayed: null,
    operator: 'NOAA / NASA',
    countries: 'US',
    website: 'https://www.noaa.gov/jpss',
    tle_license: 'USSF GP public data',
    tle_attribution: 'CelesTrak / Dr. T.S. Kelso',
    metadata_license: 'CC BY-SA 4.0',
    metadata_attribution: 'SatNOGS DB contributors / Libre Space Foundation',
    transponders: [
      {
        id: '77777777-7777-4777-8777-777777777773',
        description: 'HRPT downlink',
        transmitter_type: 'Transmitter',
        mode: 'HRPT',
        mode_id: 3,
        uplink_low_hz: null,
        uplink_high_hz: null,
        downlink_low_hz: 1698000000,
        downlink_high_hz: null,
        baud: null,
        invert: false,
        status: 'active',
        service: null,
        frequency_violation: false,
        unconfirmed: false,
        license: 'CC BY-SA 4.0',
        attribution: 'SatNOGS DB contributors / Libre Space Foundation',
        citation: null,
        updated_at: FIXTURE_NOW,
      },
    ],
  },
}

export const satellitePasses = [
  {
    aos_at: '2026-12-14T12:12:00Z',
    los_at: '2026-12-14T12:20:32Z',
    max_elevation_at: '2026-12-14T12:16:15Z',
    max_elevation_deg: 62.4,
    aos_azimuth_deg: 215.1,
    los_azimuth_deg: 41.8,
    max_azimuth_deg: 284.7,
    duration_secs: 512,
  },
  {
    aos_at: '2026-12-14T14:02:00Z',
    los_at: '2026-12-14T14:10:00Z',
    max_elevation_at: '2026-12-14T14:06:00Z',
    max_elevation_deg: 34.7,
    aos_azimuth_deg: 274.2,
    los_azimuth_deg: 96.1,
    max_azimuth_deg: 180,
    duration_secs: 480,
  },
]

export const lorawanGateways = [
  {
    id: 1,
    source: 'PACKET_BROKER',
    external_id: 'gw-1',
    net_id: '000013',
    tenant_id: 'ttn',
    gateway_id: 'gw-warszawa',
    eui: 'AA555A0000000001',
    cluster_id: 'eu1',
    lat: 52.2297,
    lon: 21.0122,
    altitude_m: 110,
    altitude_known: true,
    accuracy_m: 10,
    online: true,
    antenna_placement: 'INDOOR',
    antenna_count: 1,
    fine_timestamps: true,
    frequency_plan: 'EU_863_870',
    frequency_plan_source: 'TTN',
    source_updated_at: FIXTURE_NOW,
    first_seen_at: '2026-01-01T00:00:00Z',
    last_synced_at: FIXTURE_NOW,
    license: 'CC BY 4.0',
    attribution: 'The Things Network',
    confidence: 'HIGH',
    registration_count: 1,
    registration_ids: ['reg-1'],
  },
]

export const airQualitySummary = {
  source_key: 'GIOS',
  generated_at: FIXTURE_NOW,
  station_count: 288,
  station_with_aqi_count: 280,
  worst_aqi: 3,
  worst_category: 'Dostateczny',
  mean_aqi: 1.42,
  as_of: FIXTURE_NOW,
  stale: false,
  source: null,
}

export const airQualityStations = [
  {
    id: '44444444-4444-4444-8444-444444444444',
    source_key: 'GIOS',
    external_id: '52',
    name: 'Warszawa Krucza',
    city: 'Warszawa',
    voivodeship: 'mazowieckie',
    lat: 52.2297,
    lon: 21.0067,
    location_precision: 'EXACT',
    license: 'CC BY 4.0',
    attribution: 'Źródło danych: GIOŚ - EKOINFONET',
    aqi: 3,
    category: 'Dostateczny',
    observed_at: FIXTURE_NOW,
    stale: false,
  },
  {
    id: '44444444-4444-4444-8444-444444444445',
    source_key: 'GIOS',
    external_id: '81',
    name: 'Kraków Aleja Krasińskiego',
    city: 'Kraków',
    voivodeship: 'małopolskie',
    lat: 50.0578,
    lon: 19.9265,
    location_precision: 'EXACT',
    license: 'CC BY 4.0',
    attribution: 'Źródło danych: GIOŚ - EKOINFONET',
    aqi: 2,
    category: 'Umiarkowany',
    observed_at: FIXTURE_NOW,
    stale: false,
  },
]

const broadcastSource = (key) => ({
  key,
  name: key === 'UKE_DAB' ? 'UKE DAB+' : 'UKE DVB-T',
  license: 'CC BY 4.0',
  attribution: 'Urząd Komunikacji Elektronicznej',
  terms_url: null,
  data_freshness: 'DAILY',
  enabled: true,
  license_status: 'approved',
  refresh_interval_secs: 86400,
  stale_after_secs: 172800,
  last_success_at: FIXTURE_NOW,
  last_attempt_at: FIXTURE_NOW,
  last_error: null,
  stale: false,
})

export const dabSummary = {
  source_key: 'UKE_DAB',
  service: 'dab',
  generated_at: FIXTURE_NOW,
  network_count: 3,
  multiplex_count: 5,
  site_count: 99,
  transmitter_count: 104,
  as_of: FIXTURE_NOW,
  stale: false,
  source: broadcastSource('UKE_DAB'),
}

export const dvbSummary = {
  source_key: 'UKE_DVB',
  service: 'dvb',
  generated_at: FIXTURE_NOW,
  network_count: 13,
  multiplex_count: 93,
  site_count: 629,
  transmitter_count: 647,
  as_of: FIXTURE_NOW,
  stale: false,
  source: broadcastSource('UKE_DVB'),
}

const broadcastNetwork = (id, key, label, standard) => ({
  id,
  key,
  label,
  standard,
  scope: 'national',
  operator: 'EmiTel',
  is_experimental: false,
  multiplex_count: 1,
  site_count: 42,
  transmitter_count: 44,
  first_seen: '2026-01-01T00:00:00Z',
  last_seen: FIXTURE_NOW,
})

export const dabNetworks = [
  broadcastNetwork(1, 'MUXR3', 'MUX R3', 'DAB+'),
  broadcastNetwork(2, 'MUXR1', 'MUX R1', 'DAB+'),
]
export const dvbNetworks = [
  broadcastNetwork(11, 'MUX3', 'MUX 3', 'DVB-T2'),
  broadcastNetwork(12, 'MUX1', 'MUX 1', 'DVB-T2'),
]

const broadcastSite = (sourceKey, externalId, networks, blocks) => ({
  id: sourceKey === 'UKE_DAB' ? 42 : 84,
  source_key: sourceKey,
  external_id: externalId,
  name: 'RTCN Warszawa',
  city: 'Warszawa',
  address: 'ul. Testowa 1',
  voivodeship: 'MAZOWIECKIE',
  site_type: 'RTCN',
  height_amsl_m: 300,
  lat: 52.2,
  lon: 21.0,
  transmitter_count: 2,
  networks,
  blocks,
  license: 'CC BY 4.0',
  attribution: 'Urząd Komunikacji Elektronicznej',
})

export const dabSites = [
  broadcastSite('UKE_DAB', 'DAB-42', ['MUXR3'], ['11A']),
  broadcastSite('UKE_DAB', 'DAB-43', ['MUXR1'], ['5B']),
]
export const dvbSites = [
  broadcastSite('UKE_DVB', 'TV-84', ['MUX3'], ['33']),
  broadcastSite('UKE_DVB', 'TV-85', ['MUX1'], ['29']),
]

export const amateurNetworks = [
  {
    network_id: 'BRANDMEISTER',
    name: 'BrandMeister',
    mode: 'DMR',
    operator: 'BrandMeister',
    homepage: null,
    source_key: 'BRANDMEISTER_TALKGROUPS',
    license: null,
    attribution: 'BrandMeister',
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'WEEKLY',
    last_success_at: FIXTURE_NOW,
    stale: false,
    node_count: 0,
    talkgroup_count: 1851,
    reflector_count: 0,
  },
  {
    network_id: 'PZK',
    name: 'PZK repeater map',
    mode: 'MULTI',
    operator: 'PZK',
    homepage: null,
    source_key: 'PZK',
    license: 'PZK database rights',
    attribution: 'Dane: przemienniki.net / PZK',
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'DAILY',
    last_success_at: FIXTURE_NOW,
    stale: false,
    node_count: 647,
    talkgroup_count: 0,
    reflector_count: 0,
  },
]

export const amateurTalkgroups = [
  {
    id: 1,
    network_id: 'BRANDMEISTER',
    network_name: 'BrandMeister',
    tgid: 260,
    name: 'Poland',
    description: null,
    country_code: null,
    language: 'pl',
    timeslot: null,
    bridge: null,
    external_id: '260',
    source_key: 'BRANDMEISTER_TALKGROUPS',
    license: null,
    attribution: 'BrandMeister',
    fetched_at: FIXTURE_NOW,
  },
]

export const amateurNodes = [
  {
    id: 1,
    network_id: 'PZK',
    network_name: 'PZK repeater map',
    external_id: '1906',
    callsign: 'SR5PZK',
    name: 'Warszawa Ursynów',
    modes: ['DMR', 'FM'],
    freq_hz: 439400000,
    offset_hz: -7600000,
    color_code: 1,
    ran: null,
    nac: null,
    lat: 52.2,
    lon: 21.0,
    location_text: 'Warszawa Ursynów',
    country_code: 'PL',
    status: 'on_air',
    last_seen_at: FIXTURE_NOW,
    source_key: 'PZK',
    license: 'PZK database rights',
    attribution: 'Dane: przemienniki.net / PZK',
    confidence: 'HIGH',
    fetched_at: FIXTURE_NOW,
  },
]

export const amateurReflectors = [
  {
    id: 1,
    network_id: 'M17',
    network_name: 'M17 Project',
    external_id: 'M17-PL1',
    designator: 'M17-PL1',
    name: 'Warszawa',
    modules: ['A', 'B'],
    host: 'm17.example.test',
    port: 17000,
    country_code: 'PL',
    sponsor: 'SP5ABC',
    last_verified_at: FIXTURE_NOW,
    source_key: 'M17',
    license: 'CC BY 4.0',
    attribution: 'M17 Project',
    fetched_at: FIXTURE_NOW,
  },
]

const maritimeFeature = (overrides = {}) => ({
  id: '99999999-9999-4999-8999-999999999999',
  source: 'SIPAM',
  dataset: 'a_view_port',
  external_id: 'port-1',
  name: 'Port Gdańsk',
  name_short: 'GDA',
  feature_type: 'PORT',
  status: 'obowiązujący',
  country: 'PL',
  valid_from: null,
  valid_to: null,
  license: 'CC BY 3.0 PL',
  attribution: 'SIPAM / Urząd Morski',
  source_url: 'https://sipam.gov.pl/',
  confidence: 'HIGH',
  fetched_at: FIXTURE_NOW,
  properties: { area_official: '500' },
  geometry: null,
  bbox: null,
  ...overrides,
})

export const maritimeZones = [
  maritimeFeature({
    dataset: 'a_view_eez',
    external_id: 'eez-1',
    name: 'Polska strefa ekonomiczna',
    name_short: 'EEZ',
    feature_type: 'EEZ',
    properties: { area_official: '32000' },
  }),
]
export const maritimePorts = [maritimeFeature()]
export const maritimeFeatures = [
  maritimeFeature({
    dataset: 'a_view_wreck',
    external_id: 'wreck-1',
    name: 'Wrak testowy',
    feature_type: 'WRECK',
    properties: { min_wreck_depth: '42.5' },
  }),
]
export const maritimeBathymetry = {
  ...page([
    {
      id: 1,
      source: 'EMODNET_BATHY',
      dataset: 'DTM_2024',
      external_id: 'contours:1',
      elevation_m: -50,
      license: 'CC BY 4.0',
      attribution: 'EMODnet Bathymetry',
      source_url: 'https://emodnet.ec.europa.eu/en/bathymetry',
      fetched_at: FIXTURE_NOW,
      geometry: { type: 'LineString', coordinates: [[18, 54], [19, 55]] },
      bbox: [18, 54, 19, 55],
    },
  ]),
  source: 'EMODNET_BATHY',
  not_for_navigation: true,
  notice: 'Dane batymetryczne nie są przeznaczone do nawigacji.',
}
export const maritimeHabitats = [
  {
    id: 1,
    source: 'EMODNET_HABITATS',
    dataset: 'EUSeaMap_2025',
    external_id: 'EUSeaMap_2025:1',
    eunis2019_code: 'MB33',
    eunis2019_description: 'Baltic infralittoral coarse sediment',
    eunis_level2: 'MB3: Infralittoral coarse sediment',
    substrate: 'Coarse substrate',
    biozone: 'Infralittoral',
    energy_class: 'Moderate',
    salinity: 'Brackish',
    oxygen: 'Well oxygenated',
    msfd_bbht: null,
    license: 'CC BY 4.0',
    attribution: 'EMODnet Seabed Habitats',
    source_url: 'https://emodnet.ec.europa.eu/en/seabed-habitats',
    confidence: 'MEDIUM',
    fetched_at: FIXTURE_NOW,
    geometry: {
      type: 'MultiPolygon',
      coordinates: [[[[18, 54], [19, 54], [19, 55], [18, 54]]]],
    },
    bbox: [18, 54, 19, 55],
  },
]

export const atlasSources = {
  sources: [
    {
      key: 'RIPE_ATLAS',
      name: 'RIPE Atlas probes',
      license: 'RIPE Atlas Service Terms v3.5',
      attribution: 'RIPE Atlas / RIPE NCC',
      terms_url:
        'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/',
      enabled: true,
      license_status: 'approved',
      consent_required: false,
      data_freshness: 'DAILY',
      last_success_at: FIXTURE_NOW,
      last_attempt_at: FIXTURE_NOW,
      stale: false,
      record_count: 831,
      data_available: true,
    },
    {
      key: 'PEERINGDB',
      name: 'PeeringDB infrastructure (pending permission)',
      license: 'PeeringDB AUP',
      attribution: 'PeeringDB',
      terms_url: 'https://www.peeringdb.com/aup',
      enabled: false,
      license_status: 'pending',
      consent_required: false,
      data_freshness: 'DAILY',
      last_success_at: null,
      last_attempt_at: null,
      stale: true,
      record_count: 0,
      data_available: false,
    },
  ],
}

export const dataSources = [
  {
    key: 'RRL',
    name: 'RRL registry',
    category: 'UKE_PL',
    license: 'CC BY 4.0',
    attribution: 'Źródło danych: Urząd Komunikacji Elektronicznej (UKE)',
    terms_url: 'https://dane.gov.pl/pl/dataset/1070',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'DAILY',
    last_success_at: '2026-12-14T06:00:00Z',
  },
  {
    key: 'OPENCELLID',
    name: 'OpenCelliD cell sites',
    category: 'CELLULAR',
    license: 'CC BY-SA 4.0',
    attribution:
      'Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.',
    terms_url: 'https://opencellid.org',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'DAILY',
    last_success_at: FIXTURE_NOW,
  },
  {
    key: 'PEERINGDB',
    name: 'PeeringDB infrastructure (pending permission)',
    category: 'NETWORK_INFRA',
    license: 'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
    attribution: 'PeeringDB',
    terms_url: 'https://www.peeringdb.com/aup',
    enabled: false,
    license_status: 'pending',
    consent_required: true,
    data_freshness: 'DAILY',
    last_success_at: null,
  },
  {
    key: 'EMODNET_BATHY',
    name: 'EMODnet Bathymetry (DTM 2024 contours)',
    category: 'MARITIME',
    license: 'CC BY 4.0',
    attribution:
      'EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.',
    terms_url: null,
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'QUARTERLY',
    last_success_at: '2026-10-01T04:00:00Z',
  },
  {
    key: 'DVREF',
    name: 'DVRef YSF reflectors',
    category: 'AMATEUR',
    license: 'CC BY 4.0',
    attribution: 'Reflector data provided by DVRef',
    terms_url: 'javascript:alert(1)',
    enabled: false,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'MANUAL',
    last_success_at: null,
  },
]

export const atlasProbes = [
  {
    id: 1001,
    status: 'Connected',
    status_id: 1,
    country_code: 'PL',
    asn: 12345,
    asn_v4: 12345,
    asn_v6: null,
    is_anchor: false,
    is_public: true,
    tags: ['system-ipv4-works'],
    prefix_v4: '192.0.2.0/24',
    prefix_v6: null,
    first_connected: '2024-01-01T00:00:00Z',
    last_connected: FIXTURE_NOW,
    total_uptime: 86400,
    lat: 52.2,
    lon: 21.0,
    precision: 'approximate',
    source: 'RIPE_ATLAS',
    license: 'RIPE Atlas Service Terms v3.5',
    attribution: 'RIPE Atlas / RIPE NCC',
    external_url: 'https://atlas.ripe.net/probes/1001/',
    geometry: { type: 'Point', coordinates: [21.0, 52.2] },
    bbox: [20.9, 52.1, 21.1, 52.3],
  },
]

// ---------------------------------------------------------------------------
// Analytics, propagation, watchdogs
// ---------------------------------------------------------------------------

const COVERAGE_BANDS = ['HF', 'VHF', 'UHF', 'SHF', 'EHF']
const COVERAGE_REGIONS = [
  ['02', 'dolnośląskie'],
  ['04', 'kujawsko-pomorskie'],
  ['06', 'lubelskie'],
  ['08', 'lubuskie'],
  ['10', 'łódzkie'],
  ['12', 'małopolskie'],
  ['14', 'mazowieckie'],
  ['16', 'opolskie'],
  ['18', 'podkarpackie'],
  ['20', 'podlaskie'],
  ['22', 'pomorskie'],
  ['24', 'śląskie'],
  ['26', 'świętokrzyskie'],
  ['28', 'warmińsko-mazurskie'],
  ['30', 'wielkopolskie'],
  ['32', 'zachodniopomorskie'],
]
const COVERAGE_REGION_CODES = new Set(
  COVERAGE_REGIONS.map(([code]) => code),
)
const COVERAGE_FRESHNESS = [
  {
    source: 'OPENCELLID',
    data_freshness: 'DAILY',
    last_success_at: FIXTURE_NOW,
    stale: false,
  },
  {
    source: 'OSM',
    data_freshness: 'WEEKLY',
    last_success_at: '2026-11-01T09:00:00Z',
    stale: true,
  },
]
// Synthetic active UKE station rows whose unfiltered aggregates equal the
// documented analytics fixture totals (12 stations, 9 geolocated, 20 channels).
const COVERAGE_STATIONS = [
  { id: 'cov-01', source: 'RRL', operator: 'Operator A', region: '02', county: '0201', geolocated: true, quality: 'HIGH', channels: ['HF', 'HF', 'UHF'] },
  { id: 'cov-02', source: 'RRL', operator: 'Operator A', region: '02', county: '0201', geolocated: true, quality: 'HIGH', channels: ['HF'] },
  { id: 'cov-03', source: 'RRL', operator: 'Operator A', region: '02', county: '0221', geolocated: false, quality: 'UNKNOWN', channels: ['VHF', 'VHF'] },
  { id: 'cov-04', source: 'RRL', operator: 'Operator A', region: '02', county: '0221', geolocated: true, quality: 'HIGH', channels: ['VHF'] },
  { id: 'cov-05', source: 'RRL', operator: 'Operator A', region: '14', county: '1401', geolocated: false, quality: 'HIGH', channels: ['VHF'] },
  { id: 'cov-06', source: 'RRL', operator: 'Operator A', region: '14', county: '1401', geolocated: true, quality: 'MEDIUM', channels: ['VHF', 'VHF'] },
  { id: 'cov-07', source: 'RRL', operator: 'Operator A', region: '14', county: '1465', geolocated: true, quality: 'HIGH', channels: ['UHF', 'SHF'] },
  { id: 'cov-08', source: 'RRL', operator: 'Operator A', region: '14', county: '1465', geolocated: true, quality: 'HIGH', channels: ['UHF', 'SHF'] },
  { id: 'cov-09', source: 'SIIS', operator: 'Operator B', region: '14', county: '1401', geolocated: true, quality: 'HIGH', channels: ['VHF'] },
  { id: 'cov-10', source: 'SIIS', operator: 'Operator B', region: '14', county: '1465', geolocated: true, quality: 'HIGH', channels: ['VHF', 'UHF'] },
  { id: 'cov-11', source: 'SIIS', operator: 'Operator B', region: '14', county: '1465', geolocated: true, quality: 'UNKNOWN', channels: ['SHF', 'VHF'] },
  { id: 'cov-12', source: 'SIIS', operator: null, region: null, county: null, geolocated: false, quality: 'HIGH', channels: ['UHF'] },
]

const COVERAGE_BOUNDARIES = [
  {
    code: '02',
    name: 'dolnośląskie',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [14.8, 50.8],
            [17.8, 50.8],
            [17.8, 51.8],
            [14.8, 51.8],
            [14.8, 50.8],
          ],
        ],
      ],
    },
  },
  {
    code: '14',
    name: 'mazowieckie',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [19.5, 51.2],
            [22.8, 51.2],
            [22.8, 53.2],
            [19.5, 53.2],
            [19.5, 51.2],
          ],
          [
            [20.8, 52.0],
            [21.2, 52.0],
            [21.2, 52.4],
            [20.8, 52.4],
            [20.8, 52.0],
          ],
        ],
      ],
    },
  },
]

const COVERAGE_COUNTY_BOUNDARIES = [
  {
    code: '0201',
    name: 'wrocławski',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [16.7, 50.9],
            [17.35, 50.9],
            [17.35, 51.4],
            [16.7, 51.4],
            [16.7, 50.9],
          ],
        ],
      ],
    },
  },
  {
    code: '0221',
    name: 'legnicki',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [15.5, 51.0],
            [16.2, 51.0],
            [16.2, 51.5],
            [15.5, 51.5],
            [15.5, 51.0],
          ],
        ],
      ],
    },
  },
  {
    code: '1401',
    name: 'warszawski',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [20.5, 51.8],
            [20.95, 51.8],
            [20.95, 52.35],
            [20.5, 52.35],
            [20.5, 51.8],
          ],
        ],
      ],
    },
  },
  {
    code: '1465',
    name: 'Warszawa',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [20.95, 52.1],
            [21.3, 52.1],
            [21.3, 52.4],
            [20.95, 52.4],
            [20.95, 52.1],
          ],
        ],
      ],
    },
  },
]

function filteredCoverageStations(filters = {}) {
  const band = filters.band || undefined
  const source = filters.source || undefined
  const region = filters.region || undefined
  const operator =
    filters.operator === 'none' ? 'Nieprzypisane' : (filters.operator || undefined)

  return COVERAGE_STATIONS.filter((station) => {
    if (source && station.source !== source) {
      return false
    }
    if (region) {
      if (region === 'none') {
        if (station.region && COVERAGE_REGION_CODES.has(station.region)) {
          return false
        }
      } else if (region.length === 4) {
        if (station.county !== region) {
          return false
        }
      } else if (station.region !== region) {
        return false
      }
    }
    if (operator && (station.operator ?? 'Nieprzypisane') !== operator) {
      return false
    }
    if (band && !station.channels.includes(band)) {
      return false
    }
    return true
  }).map((station) => ({
    ...station,
    channels: band
      ? station.channels.filter((channelBand) => channelBand === band)
      : station.channels,
  }))
}

/** Filtered voivodeship (level 1) or county (level 2) choropleth features. */
export function coverageRegionsFor(filters = {}, level = 1) {
  const stations = filteredCoverageStations(filters)
  const boundaries =
    level === 2 ? COVERAGE_COUNTY_BOUNDARIES : COVERAGE_BOUNDARIES
  const key = level === 2 ? 'county' : 'region'

  return {
    generated_at: FIXTURE_NOW,
    level: level === 2 ? 2 : 1,
    features: boundaries.map((boundary) => {
      const rows = stations.filter((station) => station[key] === boundary.code)
      return {
        teryt_code: boundary.code,
        name: boundary.name,
        stations: rows.length,
        geolocated: rows.filter((station) => station.geolocated).length,
        channels: rows.reduce(
          (total, station) => total + station.channels.length,
          0,
        ),
        geometry: boundary.geometry,
      }
    }),
  }
}

export function coverageResponseFor(filters = {}) {
  const stations = filteredCoverageStations(filters)

  const channels = stations.flatMap((station) =>
    station.channels.map((channelBand) => ({
      band: channelBand,
      stationId: station.id,
    })),
  )
  const stationChannels = (rows) =>
    rows.reduce((total, station) => total + station.channels.length, 0)

  const bySource = [...new Set(stations.map((station) => station.source))]
    .sort()
    .map((name) => {
      const rows = stations.filter((station) => station.source === name)
      return {
        source: name,
        stations: rows.length,
        geolocated: rows.filter((station) => station.geolocated).length,
        channels: stationChannels(rows),
      }
    })

  const byBand = COVERAGE_BANDS.map((name) => {
    const rows = channels.filter((channel) => channel.band === name)
    return {
      band: name,
      stations: new Set(rows.map((channel) => channel.stationId)).size,
      channels: rows.length,
    }
  })

  const operatorMap = new Map()
  for (const station of stations) {
    const name = station.operator ?? 'Nieprzypisane'
    const entry = operatorMap.get(name) ?? { stations: 0, channels: 0 }
    entry.stations += 1
    entry.channels += station.channels.length
    operatorMap.set(name, entry)
  }
  const byOperator = [...operatorMap.entries()]
    .map(([name, entry]) => ({
      operator: name,
      stations: entry.stations,
      channels: entry.channels,
    }))
    .sort((first, second) => {
      if (first.stations !== second.stations) {
        return second.stations - first.stations
      }
      return first.operator < second.operator
        ? -1
        : first.operator > second.operator
          ? 1
          : 0
    })
    .slice(0, 20)

  const byRegion = COVERAGE_REGIONS.map(([code, name]) => {
    const rows = stations.filter((station) => station.region === code)
    return {
      teryt_code: code,
      name,
      stations: rows.length,
      geolocated: rows.filter((station) => station.geolocated).length,
    }
  })
  const unassigned = stations.filter(
    (station) =>
      !station.region || !COVERAGE_REGION_CODES.has(station.region),
  )
  byRegion.push({
    teryt_code: null,
    name: 'Nieprzypisane',
    stations: unassigned.length,
    geolocated: unassigned.filter((station) => station.geolocated).length,
  })

  return {
    generated_at: FIXTURE_NOW,
    totals: {
      stations: stations.length,
      geolocated: stations.filter((station) => station.geolocated).length,
      channels: channels.length,
      operators: new Set(
        stations.map((station) => station.operator ?? 'Nieprzypisane'),
      ).size,
      sources: new Set(stations.map((station) => station.source)).size,
    },
    by_source: bySource,
    by_band: byBand,
    by_operator: byOperator,
    by_region: byRegion,
    quality: {
      missing_location: stations.filter((station) => !station.geolocated)
        .length,
      missing_operator: stations.filter((station) => station.operator === null)
        .length,
      unknown_quality: stations.filter(
        (station) => station.quality === 'UNKNOWN',
      ).length,
      stale_sources: COVERAGE_FRESHNESS.filter((row) => row.stale).length,
    },
    freshness: COVERAGE_FRESHNESS.map((row) => ({ ...row })),
  }
}

export const coverageResponse = coverageResponseFor()

/** Derived BTS analytics snapshot for `/api/v1/analytics/bts`. */
export const btsAnalytics = {
  generated_at: FIXTURE_NOW,
  gated: false,
  totals: {
    sites: 3,
    matched: 1,
    uke_only: 1,
    opencellid_only: 1,
    ambiguous: 0,
    uke_permits: 3,
    opencellid_cells: 2,
  },
  by_operator: [
    { operator_key: 'orange', operator_name: 'Orange', sites: 1, matched: 1 },
    { operator_key: 'play', operator_name: 'Play', sites: 1, matched: 0 },
    { operator_key: 'plus', operator_name: 'Plus', sites: 1, matched: 0 },
  ],
  by_match_state: [
    { match_state: 'MATCHED', sites: 1 },
    { match_state: 'OPENCELLID_ONLY', sites: 1 },
    { match_state: 'UKE_ONLY', sites: 1 },
  ],
  by_member_source: [
    { source_key: 'OPENCELLID', members: 2 },
    { source_key: 'UKE', members: 3 },
  ],
  by_location_precision: [
    { location_precision: 'ESTIMATED', sites: 1 },
    { location_precision: 'UKE_PERMIT', sites: 2 },
  ],
  freshness: {
    source: 'BTS_MATCH',
    data_freshness: 'HOURLY',
    last_success_at: FIXTURE_NOW,
    stale: false,
  },
}

const TREND_STATIONS = [
  3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 11, 12, 12, 12,
  12, 12,
]
const TREND_GEOLOCATED = [
  2, 2, 3, 3, 4, 4, 4, 5, 5, 5, 6, 6, 7, 7, 7, 8, 8, 8, 8, 9, 9, 9, 9, 9,
]
const TREND_CHANNELS = [
  4, 5, 6, 6, 8, 8, 9, 10, 11, 11, 13, 13, 15, 15, 16, 17, 18, 18, 18, 20, 20,
  20, 20, 20,
]

/** Deterministic monthly coverage points for `/analytics/coverage/trends`. */
export function coverageTrends(months = 12) {
  const points = Array.from({ length: 24 }, (_, index) => {
    const monthIndex = 2025 * 12 + index
    const year = Math.floor(monthIndex / 12)
    const month = String((monthIndex % 12) + 1).padStart(2, '0')
    return {
      month: `${year}-${month}`,
      snapshot_date: `${year}-${month}-14`,
      stations: TREND_STATIONS[index],
      geolocated: TREND_GEOLOCATED[index],
      channels: TREND_CHANNELS[index],
    }
  }).slice(-months)

  return { generated_at: FIXTURE_NOW, points }
}

export const propagationSummary = {
  source_key: 'NOAA_SWPC',
  generated_at: FIXTURE_NOW,
  geomagnetic: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    kp_estimated: 5.33,
    kp_estimated_at: FIXTURE_NOW,
    kp_3h: 4.67,
    kp_3h_valid_at: '2026-12-14T06:00:00Z',
  },
  scales: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    valid_on: FIXTURE_DATE,
    lead_day: 0,
    r_scale: 0,
    r_text: 'none',
    s_scale: 0,
    s_text: 'none',
    g_scale: 0,
    g_text: 'none',
  },
  solar_wind: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    speed_kms: 558,
    density_pcm3: 6.4,
    bt_nt: 10,
    bz_nt: -5.2,
  },
  xray: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    class: 'B7.6',
    flux_wm2: 6e-7,
  },
  proton: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    ge10mev_pfu: 0.228,
  },
  drap: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    poland_haf_max_mhz: 12.5,
    poland_haf_mean_mhz: 7.5,
  },
  f107: {
    source_key: 'NOAA_SWPC',
    as_of: '2026-12-13T20:00:00Z',
    stale: false,
    sfu: 127,
  },
  alerts: {
    source_key: 'NOAA_SWPC',
    as_of: FIXTURE_NOW,
    stale: false,
    alerts: [
      {
        id: 1,
        product_id: 'ALTTP2',
        issue_datetime: '2026-12-14T08:45:00Z',
        message_code: 'ALT',
        serial_number: '123',
        message: 'Spokojne warunki HF',
        fetched_at: '2026-12-14T08:46:00Z',
      },
    ],
  },
}

const seriesValues = {
  kp_3h: [2.3, 3.1, 4.0, 4.67],
  solar_wind_speed: [430, 470, 520, 558],
  solar_wind_density: [4.1, 5.0, 5.8, 6.4],
  imf_bt: [8, 9, 11, 10],
  imf_bz_gsm: [2, -1, -4, -5.2],
  xray_flux: [2e-7, 4e-7, 6e-7],
  proton_flux: [0.1, 0.15, 0.228],
  f107: [120, 124, 127],
  solar_cycle_ssn_smoothed: [80, 90, 100],
}
const seriesComponents = {
  xray_flux: '0.1-0.8nm',
  proton_flux: '>=10 MeV',
  f107: '2800MHz',
  solar_cycle_ssn_smoothed: 'monthly',
}

export function propagationSeries(product, hours = 24) {
  const values = seriesValues[product] ?? []
  const component = seriesComponents[product] ?? ''
  const start = Date.parse('2026-12-14T05:00:00Z')
  const items = values.map((value, index) => ({
    id: index + 1,
    product,
    component,
    valid_at: new Date(start + index * 3600 * 1000).toISOString(),
    value,
    unit: 'unitless',
    quality: 'observed',
    issued_at: null,
    fetched_at: FIXTURE_NOW,
  }))
  return {
    source_key: 'NOAA_SWPC',
    generated_at: FIXTURE_NOW,
    product,
    component: component || null,
    hours,
    limit: 5000,
    returned: items.length,
    truncated: false,
    as_of: items.at(-1)?.valid_at ?? null,
    stale: false,
    items,
  }
}

export const propagationDrapGrid = {
  type: 'FeatureCollection',
  source_key: 'NOAA_SWPC',
  generated_at: FIXTURE_NOW,
  as_of: FIXTURE_NOW,
  stale: false,
  bbox: [14.1, 49.0, 24.2, 54.9],
  step: 2,
  count: 0,
  features: [],
}

export const watchdogs = [
  {
    id: 'watchdog-1',
    name: 'Watchdog Warszawa',
    channel_type: 'DISCORD_WEBHOOK',
    target_endpoint:
      'https://discord.com/api/webhooks/123456789012345678/token',
    target_masked: true,
    center: { lat: 52.2297, lon: 21.0122 },
    radius_meters: 50000,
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
    event_types: ['STATION_NEW', 'CHANNEL_CHANGED'],
    is_active: true,
    quiet_hours_start_min: null,
    quiet_hours_end_min: null,
    quiet_hours_timezone: 'Europe/Warsaw',
    digest_enabled: false,
    digest_hour: 8,
    last_digest_at: null,
    last_fired_at: '2026-12-14T10:00:00Z',
    created_at: '2026-10-01T10:00:00Z',
    updated_at: '2026-10-01T10:00:00Z',
  },
  {
    id: 'watchdog-2',
    name: 'Watchdog Kraków',
    channel_type: 'TELEGRAM',
    target_endpoint: null,
    target_masked: false,
    center: { lat: 50.0647, lon: 19.945 },
    radius_meters: 25000,
    teryt_code: '126101',
    station_id: null,
    station_name: null,
    bts_site_key: null,
    bts_operator_key: null,
    satellite_norad_id: null,
    satellite_name: null,
    satellite_min_elevation_deg: 10,
    satellite_notify_before_min: 15,
    freq_min_hz: 430000000,
    freq_max_hz: 440000000,
    event_types: ['REPEATER_NEW', 'REPEATER_STATUS'],
    is_active: false,
    quiet_hours_start_min: null,
    quiet_hours_end_min: null,
    quiet_hours_timezone: 'Europe/Warsaw',
    digest_enabled: false,
    digest_hour: 8,
    last_digest_at: null,
    last_fired_at: null,
    created_at: '2026-11-01T10:00:00Z',
    updated_at: '2026-11-01T10:00:00Z',
  },
]

export const watchdogEvents = [
  {
    id: 'event-1',
    watchdog_id: 'watchdog-1',
    user_id: 'fixture-admin',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja SP5ABC',
    body: 'Stacja SP5ABC została dodana.',
    status: 'SENT',
    attempts: 1,
    sent_at: '2026-12-14T11:00:00Z',
    error: null,
    created_at: '2026-12-14T10:59:00Z',
  },
  {
    id: 'event-2',
    watchdog_id: 'watchdog-1',
    user_id: 'fixture-admin',
    event_type: 'CHANNEL_CHANGED',
    entity_type: 'CHANNEL',
    entity_id: 'channel-1',
    title: 'Zmiana kanału 145,500 MHz',
    body: 'Parametry kanału zostały zmienione.',
    status: 'PENDING',
    attempts: 0,
    sent_at: null,
    error: null,
    created_at: '2026-12-14T11:30:00Z',
  },
]

// ---------------------------------------------------------------------------
// Admin
// ---------------------------------------------------------------------------

export const adminUsers = [
  {
    id: 'fixture-admin',
    username: 'anna',
    role: 'admin',
    is_active: true,
    last_login_at: FIXTURE_NOW,
    created_at: '2026-01-15T08:00:00Z',
  },
  {
    id: 'fixture-user',
    username: 'marek',
    role: 'user',
    is_active: true,
    last_login_at: '2026-12-10T10:30:00Z',
    created_at: '2026-03-20T09:00:00Z',
  },
  {
    id: 'fixture-disabled',
    username: 'ola',
    role: 'user',
    is_active: false,
    last_login_at: null,
    created_at: '2026-05-01T09:00:00Z',
  },
]

const workerBase = {
  worker: 'brandmeister',
  source_key: 'BRANDMEISTER',
  source_name: 'BrandMeister',
  category: 'LIVE_RF',
  data_category: 'LIVE_NODES',
  worker_kind: 'LIVE_POLL',
  fetch_mode: 'HTTP_JSON',
  deployment_kind: 'interval',
  health_mode: 'interval',
  endpoint: 'https://api.example.test/v2/device?***',
  schedule: 'every 90s',
  priority: 10,
  enabled: true,
  needs_network: true,
  needs_secrets: false,
  secret_env_prefix: null,
  retention_days: 7,
  status: 'OK',
  expected_interval_secs: 60,
  last_started_at: '2026-12-14T11:59:00Z',
  last_finished_at: '2026-12-14T11:59:30Z',
  last_success_at: '2026-12-14T11:59:30Z',
  last_error: null,
  items_seen: 120,
  items_changed: 4,
  age_seconds: 30,
  healthy: true,
  has_run: true,
  has_catalog: true,
}

export const adminWorkers = [
  workerBase,
  {
    ...workerBase,
    worker: 'bts-matcher',
    source_key: 'BTS_MATCH',
    source_name: 'BTS matcher',
    category: 'DERIVED',
    data_category: 'BTS',
    worker_kind: 'DERIVE',
    fetch_mode: 'SQL',
    schedule: 'every 15m',
    expected_interval_secs: 900,
    last_success_at: '2026-12-14T11:45:00Z',
    status: 'RAN',
    items_seen: 240,
    items_changed: 12,
    age_seconds: 900,
  },
  {
    ...workerBase,
    worker: 'sondehub',
    source_key: 'SONDEHUB',
    source_name: 'SondeHub',
    category: 'LIVE_RF',
    data_category: 'LIVE_AIRCRAFT',
    worker_kind: 'LIVE_STREAM',
    fetch_mode: 'WEBSOCKET',
    status: 'FAILED',
    healthy: false,
    age_seconds: 600,
    items_seen: 7,
    items_changed: 0,
    last_error: 'connection refused',
  },
]

export const adminSources = [
  {
    key: 'RRL',
    name: 'RRL registry',
    category: 'UKE_PL',
    license: 'CC BY 4.0',
    attribution: 'UKE',
    enabled: true,
    auth_mode: 'FREE_NO_KEY',
    key_free: true,
    api_key_env: null,
    terms_url: 'https://example.test/terms',
    license_status: 'approved',
    privacy_review: null,
    data_freshness: 'DAILY',
    refresh_interval_secs: 86400,
    daily_budget: 10,
    bulk_source_url: null,
    stale_after_secs: 172800,
    confidence: 'HIGH',
    acquisition_mode: 'AUTO_BULK',
    manual_file_types: null,
    manual_max_bytes: null,
    updated_at: FIXTURE_NOW,
    last_success_at: '2026-12-14T06:00:00Z',
    last_attempt_at: '2026-12-14T06:00:00Z',
    last_error: null,
    stale: false,
    last_snapshot_key: 'source/RRL/2026-12-14/abc.zip',
    budget_used_today: 3,
    budget_daily_limit: 10,
    budget_next_allowed_at: '2026-12-14T07:00:00Z',
  },
  {
    key: 'REPEATERBOOK',
    name: 'RepeaterBook',
    category: 'EXTERNAL_STATIC',
    license: 'RepeaterBook terms',
    attribution: 'RepeaterBook',
    enabled: false,
    auth_mode: 'FREE_APPROVAL',
    key_free: true,
    api_key_env: null,
    terms_url: 'https://www.repeaterbook.com/',
    license_status: 'pending',
    privacy_review: null,
    data_freshness: 'MANUAL',
    refresh_interval_secs: null,
    daily_budget: null,
    bulk_source_url: null,
    stale_after_secs: null,
    confidence: 'UNKNOWN',
    acquisition_mode: 'SEMI_MANUAL',
    manual_file_types: ['csv', 'json', 'zip'],
    manual_max_bytes: 67108864,
    updated_at: FIXTURE_NOW,
    last_success_at: null,
    last_attempt_at: null,
    last_error: null,
    stale: false,
    last_snapshot_key: null,
    budget_used_today: 0,
    budget_daily_limit: null,
    budget_next_allowed_at: null,
  },
  {
    key: 'KRRIT',
    name: 'KRRiT broadcast licences',
    category: 'UKE_OPEN_DATA',
    license: 'CC BY 4.0',
    attribution: 'KRRiT',
    enabled: true,
    auth_mode: 'FREE_NO_KEY',
    key_free: true,
    api_key_env: null,
    terms_url: null,
    license_status: 'approved',
    privacy_review: null,
    data_freshness: 'WEEKLY',
    refresh_interval_secs: 604800,
    daily_budget: null,
    bulk_source_url: null,
    stale_after_secs: 1209600,
    confidence: 'HIGH',
    acquisition_mode: 'MANUAL_ONLY',
    manual_file_types: ['pdf', 'zip'],
    manual_max_bytes: 67108864,
    updated_at: FIXTURE_NOW,
    last_success_at: '2026-12-10T06:00:00Z',
    last_attempt_at: '2026-12-10T06:00:00Z',
    last_error: null,
    stale: false,
    last_snapshot_key: null,
    budget_used_today: 0,
    budget_daily_limit: null,
    budget_next_allowed_at: null,
  },
]

export const manualImports = [
  {
    id: 1,
    source_key: 'REPEATERBOOK',
    filename: 'repeaters.csv',
    content_sha256:
      'abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789',
    bytes: 2048,
    content_type: 'text/csv',
    uploaded_by: 'fixture-admin',
    uploaded_by_username: 'anna',
    uploaded_at: FIXTURE_NOW,
    status: 'SUCCEEDED',
    error: null,
    processed_at: '2026-12-14T12:01:00Z',
    license_confirmed: true,
  },
  {
    id: 2,
    source_key: 'KRRIT',
    filename: 'krrit-2026.pdf',
    content_sha256:
      '1234567890abcdef1234567890abcdef1234567890abcdef1234567890abcdef',
    bytes: 1048576,
    content_type: 'application/pdf',
    uploaded_by: 'fixture-admin',
    uploaded_by_username: 'anna',
    uploaded_at: '2026-12-13T09:00:00Z',
    status: 'FAILED',
    error: 'Nie udało się odczytać pliku',
    processed_at: '2026-12-13T09:01:00Z',
    license_confirmed: true,
  },
]

export const ingestRuns = [
  {
    id: 101,
    source_type: 'RRL',
    dataset_id: 'rrl-2026-12-14',
    snapshot_date: FIXTURE_DATE,
    status: 'RUNNING',
    phase: 'WRITE',
    rows_read: 1000,
    rows_skipped: 0,
    rows_deduplicated: 0,
    rows_total: 1000,
    rows_processed: 250,
    rows_inserted: 20,
    rows_updated: 5,
    rows_expired: 1,
    error: null,
    started_at: '2026-12-14T11:50:00Z',
    finished_at: null,
    last_progress_at: '2026-12-14T11:55:00Z',
  },
  {
    id: 100,
    source_type: 'RRL',
    dataset_id: 'rrl-2026-12-13',
    snapshot_date: '2026-12-13',
    status: 'SUCCEEDED',
    phase: 'DONE',
    rows_read: 1000,
    rows_skipped: 2,
    rows_deduplicated: 3,
    rows_total: 1000,
    rows_processed: 1000,
    rows_inserted: 20,
    rows_updated: 4,
    rows_expired: 1,
    error: null,
    started_at: '2026-12-13T11:50:00Z',
    finished_at: '2026-12-13T11:55:00Z',
    last_progress_at: '2026-12-13T11:55:00Z',
  },
]

const dataStatusRunRef = {
  id: 100,
  status: 'SUCCEEDED',
  phase: 'DONE',
  snapshot_date: '2026-12-13',
  started_at: '2026-12-13T10:00:00Z',
  finished_at: '2026-12-13T10:05:00Z',
  rows_read: 100,
  rows_skipped: 3,
  rows_deduplicated: 4,
  rows_inserted: 10,
  rows_updated: 5,
  rows_expired: 2,
  error: null,
  age_seconds: 3600,
}

const dataStatusSource = (overrides = {}) => ({
  source_type: 'RRL',
  expected: true,
  last_success: dataStatusRunRef,
  last_attempt: dataStatusRunRef,
  stale: false,
  ...overrides,
})

export const dataStatus = {
  generated_at: FIXTURE_NOW,
  database: {
    postgres_version: '16.4',
    postgis_version: '3.4.2',
    schema_version: 42,
    size_bytes: 1073741824,
  },
  counts: {
    stations: 100,
    stations_active: 90,
    stations_expired: 8,
    stations_confirmed_dead: 2,
    channels: 300,
    network_sites: 12,
    bts_sites: 10,
    opencellid_cells: 240,
    bts_canonical_sites: 7,
    bts_matched_sites: 5,
    bts_ambiguous_sites: 2,
    registry_entries: 5,
    reference_channels: 40,
    live_repeaters: 7,
    live_sondes: 3,
    web_sdrs: 4,
  },
  source_counts: [{ source_type: 'RRL', stations: 100, channels: 300 }],
  quality: {
    stations_missing_location: 6,
    stations_unknown_precision: 4,
    stations_without_channels: 2,
    sources_failing: 1,
    failed_runs_7d: 1,
  },
  active_runs: [
    {
      id: 99,
      source_type: 'SENTINEL_DATA_STATUS',
      phase: 'WRITE',
      rows_total: 10,
      rows_processed: 5,
      rows_inserted: 1,
      rows_updated: 1,
      rows_expired: 0,
      started_at: '2026-12-14T11:00:00Z',
      last_progress_at: '2026-12-14T11:59:00Z',
      elapsed_seconds: 3600,
      progress_pct: 50,
      stalled: false,
    },
  ],
  sources: [
    dataStatusSource(),
    dataStatusSource({
      source_type: 'PWP',
      last_success: null,
      last_attempt: null,
      stale: true,
    }),
  ],
  workers: adminWorkers,
}

export const adminSlo = {
  generated_at: FIXTURE_NOW,
  sources: {
    total: 4,
    fresh: 2,
    stale: 1,
    untried: 1,
    fresh_percent: 50,
    rows: [
      {
        source_key: 'RRL',
        name: 'Rejestr RRL (UKE)',
        last_success_at: '2026-12-14T06:00:00Z',
        age_seconds: 21600,
        stale_after_secs: 172800,
        state: 'FRESH',
      },
      {
        source_key: 'KRRIT',
        name: 'KRRiT — rejestr koncesji',
        last_success_at: '2026-12-10T06:00:00Z',
        age_seconds: 367200,
        stale_after_secs: 1209600,
        state: 'FRESH',
      },
      {
        source_key: 'PWP',
        name: 'Pozwolenia PWP (UKE)',
        last_success_at: '2026-11-10T12:00:00Z',
        age_seconds: 2937600,
        stale_after_secs: 2592000,
        state: 'STALE',
      },
      {
        source_key: 'UKE_NUMBERING',
        name: 'Plan numeracji UKE',
        last_success_at: null,
        age_seconds: null,
        stale_after_secs: 2592000,
        state: 'UNTRIED',
      },
    ],
  },
  workers: {
    total: 5,
    healthy: 2,
    unhealthy: 1,
    unknown: 2,
    healthy_percent: 40,
    rows: [
      {
        worker: 'brandmeister',
        last_success_at: '2026-12-14T11:59:30Z',
        expected_interval_secs: 60,
        age_seconds: 30,
        healthy: true,
        state: 'HEALTHY',
      },
      {
        worker: 'bts-matcher',
        last_success_at: '2026-12-14T11:45:00Z',
        expected_interval_secs: 900,
        age_seconds: 900,
        healthy: true,
        state: 'HEALTHY',
      },
      {
        worker: 'sondehub',
        last_success_at: '2026-12-14T11:50:00Z',
        expected_interval_secs: 120,
        age_seconds: 600,
        healthy: false,
        state: 'UNHEALTHY',
      },
      {
        worker: 'repeaterbook',
        last_success_at: null,
        expected_interval_secs: 0,
        age_seconds: null,
        healthy: null,
        state: 'NEVER_RUN',
      },
      {
        worker: 'legacy-worker',
        last_success_at: '2026-12-14T11:59:30Z',
        expected_interval_secs: 0,
        age_seconds: 30,
        healthy: null,
        state: 'UNKNOWN',
      },
    ],
  },
  ingest: {
    window_hours: 24,
    total_runs: 5,
    succeeded: 3,
    failed: 1,
    running: 1,
    success_percent: 75,
    recent_failures: [
      {
        id: 99,
        source_type: 'RRL',
        snapshot_date: '2026-12-13',
        finished_at: '2026-12-13T11:55:00Z',
        error: 'download failed',
      },
    ],
  },
  backups: {
    rpo_hours: 24,
    stale_after_secs: 93600,
    postgis: {
      kind: 'POSTGIS',
      status: 'SUCCESS',
      started_at: '2026-12-14T10:55:00Z',
      finished_at: '2026-12-14T11:00:00Z',
      age_seconds: 3600,
      size_bytes: 1073741824,
      stale: false,
      error: null,
    },
    seaweedfs: {
      kind: 'SEAWEEDFS',
      status: 'SUCCESS',
      started_at: '2026-12-13T04:30:00Z',
      finished_at: '2026-12-13T05:00:00Z',
      age_seconds: 111600,
      size_bytes: 524288000,
      stale: true,
      error: null,
    },
    recent_runs: [
      {
        id: 103,
        kind: 'POSTGIS',
        status: 'FAILED',
        started_at: '2026-12-14T11:30:00Z',
        finished_at: '2026-12-14T11:31:00Z',
        size_bytes: null,
        error: 'upload failed',
      },
      {
        id: 102,
        kind: 'POSTGIS',
        status: 'SUCCESS',
        started_at: '2026-12-14T10:55:00Z',
        finished_at: '2026-12-14T11:00:00Z',
        size_bytes: 1073741824,
        error: null,
      },
      {
        id: 101,
        kind: 'SEAWEEDFS',
        status: 'SUCCESS',
        started_at: '2026-12-13T04:30:00Z',
        finished_at: '2026-12-13T05:00:00Z',
        size_bytes: 524288000,
        error: null,
      },
    ],
  },
}

export const adminAlertEvents = [
  {
    id: 'alert-1',
    watchdog_id: 'watchdog-1',
    user_id: 'fixture-admin',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja SP5ABC',
    body: 'Stacja SP5ABC została dodana.',
    status: 'PENDING',
    attempts: 0,
    sent_at: null,
    error: null,
    created_at: '2026-12-14T12:00:00Z',
  },
  {
    id: 'alert-2',
    watchdog_id: 'watchdog-1',
    user_id: 'fixture-admin',
    event_type: 'REPEATER_STATUS',
    entity_type: 'REPEATER',
    entity_id: 'repeater-1',
    title: 'Przemiennik SP5E2E online',
    body: 'Przemiennik zmienił status na ONLINE.',
    status: 'SENT',
    attempts: 1,
    sent_at: '2026-12-14T11:00:00Z',
    error: null,
    created_at: '2026-12-14T10:59:00Z',
  },
]

export const adminAuditEntries = [
  {
    id: 6,
    actor_user_id: 'fixture-admin',
    actor_username: 'anna',
    action: 'POST /api/v1/admin/users',
    target_type: 'users',
    target_id: null,
    outcome: 'SUCCESS',
    detail: { method: 'POST', path: '/api/v1/admin/users' },
    source_ip: '203.0.113.10',
    created_at: '2026-12-14T11:45:00Z',
  },
  {
    id: 5,
    actor_user_id: 'fixture-admin',
    actor_username: 'anna',
    action: 'PATCH /api/v1/admin/users/:id',
    target_type: 'users',
    target_id: '550e8400-e29b-41d4-a716-446655440000',
    outcome: 'SUCCESS',
    detail: {
      method: 'PATCH',
      path: '/api/v1/admin/users/550e8400-e29b-41d4-a716-446655440000',
    },
    source_ip: '203.0.113.10',
    created_at: '2026-12-14T09:15:00Z',
  },
  {
    id: 4,
    actor_user_id: 'fixture-user',
    actor_username: 'marek',
    action: 'DELETE /api/v1/admin/web-sdrs/:id',
    target_type: 'web-sdrs',
    target_id: '7',
    outcome: 'DENIED',
    detail: { method: 'DELETE', path: '/api/v1/admin/web-sdrs/7' },
    source_ip: '198.51.100.24',
    created_at: '2026-12-13T16:30:00Z',
  },
  {
    id: 3,
    actor_user_id: 'fixture-admin',
    actor_username: 'anna',
    action: 'PATCH /api/v1/admin/sources/:id',
    target_type: 'sources',
    target_id: null,
    outcome: 'ERROR',
    detail: { method: 'PATCH', path: '/api/v1/admin/sources/RRL' },
    source_ip: '203.0.113.10',
    created_at: '2026-12-13T10:05:00Z',
  },
  {
    id: 2,
    actor_user_id: 'fixture-admin',
    actor_username: 'anna',
    action: 'POST /api/v1/admin/bts/overrides',
    target_type: 'bts',
    target_id: null,
    outcome: 'SUCCESS',
    detail: { method: 'POST', path: '/api/v1/admin/bts/overrides' },
    source_ip: '203.0.113.10',
    created_at: '2026-12-12T14:20:00Z',
  },
  {
    id: 1,
    actor_user_id: null,
    actor_username: 'anna',
    action: 'DELETE /api/v1/admin/manual-imports/:id',
    target_type: 'manual-imports',
    target_id: '12',
    outcome: 'SUCCESS',
    detail: { method: 'DELETE', path: '/api/v1/admin/manual-imports/12' },
    source_ip: null,
    created_at: '2026-12-11T08:00:00Z',
  },
]

export const adminRequestLogEntries = [
  {
    id: 7,
    created_at: '2026-12-14T11:50:00Z',
    user_id: 'fixture-admin',
    username: 'anna',
    method: 'GET',
    route: '/api/v1/missing',
    query: null,
    query_keys: [],
    status: 404,
    duration_ms: 2,
    response_bytes: 95,
    source_ip: '203.0.113.10',
    user_agent: 'fixture-agent/2.0',
  },
  {
    id: 6,
    created_at: '2026-12-14T11:45:00Z',
    user_id: 'fixture-admin',
    username: 'anna',
    method: 'POST',
    route: '/api/v1/admin/users',
    query: null,
    query_keys: [],
    status: 201,
    duration_ms: 42,
    response_bytes: 512,
    source_ip: '203.0.113.10',
    user_agent: 'Mozilla/5.0 (X11; Linux x86_64) fixture/1.0',
  },
  {
    id: 5,
    created_at: '2026-12-14T09:15:00Z',
    user_id: 'fixture-admin',
    username: 'anna',
    method: 'GET',
    route: '/api/v1/auth/me',
    query: 'token=[redacted]&q=Warszawa',
    query_keys: ['q', 'token'],
    status: 200,
    duration_ms: 8,
    response_bytes: 321,
    source_ip: '203.0.113.10',
    user_agent: 'fixture-agent/2.0',
  },
  {
    id: 4,
    created_at: '2026-12-13T16:30:00Z',
    user_id: 'fixture-user',
    username: 'marek',
    method: 'DELETE',
    route: '/api/v1/admin/web-sdrs/7',
    query: null,
    query_keys: [],
    status: 403,
    duration_ms: 3,
    response_bytes: 87,
    source_ip: '198.51.100.24',
    user_agent: 'fixture-agent/2.0',
  },
  {
    id: 3,
    created_at: '2026-12-13T10:05:00Z',
    user_id: 'fixture-admin',
    username: 'anna',
    method: 'GET',
    route: '/api/v1/search',
    query: 'q=Warszawa, "Centrum"',
    query_keys: ['q'],
    status: 500,
    duration_ms: 1200,
    response_bytes: null,
    source_ip: '203.0.113.10',
    user_agent: 'agent/1.0 (comma, "quote")',
  },
  {
    id: 2,
    created_at: '2026-12-12T14:20:00Z',
    user_id: null,
    username: null,
    method: 'POST',
    route: '/api/v1/auth/login',
    query: null,
    query_keys: [],
    status: 401,
    duration_ms: 4,
    response_bytes: 61,
    source_ip: null,
    user_agent: null,
  },
  {
    id: 1,
    created_at: '2026-12-11T08:00:00Z',
    user_id: 'fixture-admin',
    username: 'anna',
    method: 'GET',
    route: '/api/v1/feeds/watchdogs/[redacted].atom',
    query: 'token=[redacted]',
    query_keys: ['token'],
    status: 304,
    duration_ms: 5,
    response_bytes: null,
    source_ip: '2001:db8::1',
    user_agent: 'feed-reader/1.0',
  },
]

export const btsOverview = {
  source: { key: 'BTS_MATCH', enabled: true, license_status: 'approved' },
  opencellid_source: {
    key: 'OPENCELLID',
    enabled: true,
    license_status: 'approved',
  },
  worker: {
    worker: 'bts-matcher',
    status: 'FAILED',
    enabled: true,
    has_run: true,
    last_started_at: '2026-12-14T10:00:00Z',
    last_finished_at: '2026-12-14T10:05:00Z',
    last_success_at: '2026-12-13T10:05:00Z',
    last_error: 'matcher boom',
  },
  counts: {
    bts_canonical_sites: 3,
    bts_matched_sites: 1,
    bts_ambiguous_sites: 1,
    opencellid_cells: 2,
  },
  active_overrides: 1,
  active_operator_aliases: 1,
  last_matcher_success_at: '2026-12-13T10:04:00Z',
  last_matcher_failure_at: '2026-12-14T10:05:00Z',
}

export const btsQuality = {
  generated_at: FIXTURE_NOW,
  source: { key: 'BTS_MATCH', enabled: true, license_status: 'approved' },
  opencellid_source: {
    key: 'OPENCELLID',
    enabled: true,
    license_status: 'approved',
  },
  totals: {
    canonical_sites: 10,
    matched_sites: 6,
    ambiguous_sites: 2,
    uke_only_sites: 1,
    opencellid_only_sites: 1,
    opencellid_cells_active: 12,
  },
  ratios: {
    matched_pct: 60,
    ambiguous_pct: 20,
    unmatched_pct: 20,
    uke_only_pct: 10,
    opencellid_only_pct: 10,
  },
  confidence: {
    under_20: 0,
    from_20_to_39: 1,
    from_40_to_59: 0,
    from_60_to_79: 2,
    from_80_to_100: 3,
  },
  location_delta: {
    under_100_m: 3,
    from_100_to_499_m: 2,
    from_500_to_999_m: 1,
    at_least_1000_m: 0,
    unknown: 0,
  },
  freshness: {
    bts_refreshed_at: '2026-12-14T11:30:00Z',
    bts_stale: false,
    bts_stale_after_secs: 7200,
    opencellid_last_success_at: '2026-12-14T02:00:00Z',
    opencellid_stale: true,
    opencellid_stale_cells: 4,
  },
  recent_runs: [
    {
      status: 'OK',
      started_at: '2026-12-14T11:00:00Z',
      finished_at: '2026-12-14T11:00:04Z',
      duration_ms: 4000,
      items_seen: 120,
      items_changed: 98,
      error: null,
    },
    {
      status: 'RUNNING',
      started_at: '2026-12-14T10:00:00Z',
      finished_at: null,
      duration_ms: null,
      items_seen: 0,
      items_changed: 0,
      error: null,
    },
  ],
}

export const operatorAliases = [
  {
    mcc: 260,
    mnc: 9,
    operator_key: 'orange',
    operator_name: 'Orange Polska',
    source_key: 'ADMIN',
    is_active: true,
    created_by: 'fixture-admin',
    created_at: '2026-12-01T10:00:00Z',
    updated_at: '2026-12-01T10:00:00Z',
  },
  {
    mcc: 260,
    mnc: 6,
    operator_key: 'play',
    operator_name: 'Play',
    source_key: 'ADMIN',
    is_active: false,
    created_by: 'fixture-admin',
    created_at: '2026-11-01T10:00:00Z',
    updated_at: '2026-11-01T10:00:00Z',
  },
]

export const btsOverrides = [
  {
    id: 1,
    cell_site_id: 42,
    action: 'MATCH',
    target_site_key: 'uke:1111111111111111',
    reason: 'Weryfikacja ręczna',
    created_by: 'fixture-admin',
    created_by_username: 'anna',
    is_active: true,
    revoked_at: null,
    revoked_by: null,
    revoked_by_username: null,
    created_at: FIXTURE_NOW,
  },
]

export const btsAmbiguousCells = [
  {
    cell_site_id: 43,
    mcc: 260,
    mnc: 6,
    lac: 100,
    cid: 200,
    radio: 'LTE',
    range_m: 500,
    samples: 24,
    location: { lat: 52.25, lon: 21.05 },
    active_override: null,
    candidates: [
      {
        site_key: 'uke:3333333333333333',
        operator_key: 'play',
        distance_m: 25,
        network_types: ['LTE'],
        permit_number: 'PERMIT-A',
        site_ref: 'SITE-A',
      },
    ],
  },
]

// ---------------------------------------------------------------------------
// Universal dataset export fixture
// ---------------------------------------------------------------------------

const EXPORT_POINT_FORMATS = ['json', 'csv', 'geojson', 'kml', 'gpx']
const EXPORT_TABULAR_FORMATS = ['json', 'csv']

function exportParam(name, kind = 'string', values = []) {
  return { name, kind, required: false, values }
}

const EXPORT_PARAMS = {
  limit: exportParam('limit', 'number'),
  bbox: exportParam('bbox', 'bbox'),
  q: exportParam('q'),
}

export const exportManifest = {
  generated_at: FIXTURE_NOW,
  resources: [
    {
      key: 'stations',
      label: 'Stacje UKE',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'CC BY 4.0',
      attribution:
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('kind'),
        exportParam('status'),
        exportParam('source_type'),
        exportParam('freq_min_hz', 'number'),
        exportParam('freq_max_hz', 'number'),
        exportParam('as_of', 'date'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'live-repeaters',
      label: 'Przemienniki (live)',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'BrandMeister / FM Poland public data',
      attribution:
        'Dane: BrandMeister (https://brandmeister.network/); FM Poland (https://fm-poland.pl/)',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('source_type'),
        exportParam('status'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'live-sondes',
      label: 'Sondy meteo (live)',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'SondeHub public data',
      attribution: 'Dane: SondeHub (https://sondehub.org/)',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('status'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'live-aprs',
      label: 'APRS (live)',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'Amateur radio / APRS-IS',
      attribution: 'APRS-IS / T2POLAND',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('packet_type', 'enum', [
          'POSITION',
          'WEATHER',
          'TELEMETRY',
          'STATUS',
          'OBJECT',
          'ITEM',
          'OTHER',
        ]),
        exportParam('since', 'number'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'live-mesh',
      label: 'Węzły mesh (live)',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'Public MQTT metadata (MeshMap.net / MeshCore Map)',
      attribution:
        'Meshtastic MQTT via MeshMap.net (https://meshmap.net/); MeshCore Map (https://map.meshcore.io/)',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('source', 'enum', ['MESHTASTIC', 'MESHCORE']),
        exportParam('role', 'enum', [
          'CLIENT',
          'CLIENT_BASE',
          'CLIENT_MUTE',
          'CLIENT_HIDDEN',
          'ROUTER',
          'ROUTER_CLIENT',
          'ROUTER_LATE',
          'REPEATER',
          'ROOM_SERVER',
          'TRACKER',
          'SENSOR',
          'TAK',
          'REPEATER_LATE',
          'LOST_AND_FOUND',
          'UNKNOWN',
        ]),
        exportParam('status', 'enum', [
          'CLIENT',
          'CLIENT_BASE',
          'CLIENT_MUTE',
          'CLIENT_HIDDEN',
          'ROUTER',
          'ROUTER_CLIENT',
          'ROUTER_LATE',
          'REPEATER',
          'ROOM_SERVER',
          'TRACKER',
          'SENSOR',
          'TAK',
          'REPEATER_LATE',
          'LOST_AND_FOUND',
          'UNKNOWN',
        ]),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'web-sdrs',
      label: 'Odbiorniki WebSDR',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'Receiver metadata; directory reuse requires permission',
      attribution: 'WebSDR.org / PA3FWM / KiwiSDR / receiver operator',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.bbox,
        exportParam('status'),
        exportParam('sdr_type'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/operators',
      label: 'Operatorzy telekomunikacyjni',
      formats: EXPORT_TABULAR_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: 'CC0 1.0',
      attribution: 'Urząd Komunikacji Elektronicznej',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('source'),
        exportParam('status', 'enum', ['active', 'removed']),
        EXPORT_PARAMS.q,
        exportParam('nip'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/equipment',
      label: 'Rejestr urządzeń radiowych',
      formats: EXPORT_TABULAR_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: 'CC BY 4.0',
      attribution: 'Urząd Komunikacji Elektronicznej',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('source'),
        exportParam('status'),
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/numbering',
      label: 'Plany numeracji UKE',
      formats: EXPORT_TABULAR_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: 'CC0 1.0',
      attribution: 'Urząd Komunikacji Elektronicznej',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('category', 'enum', ['PSTN', 'PLMN', 'MNC']),
        exportParam('provider'),
        exportParam('zone'),
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/dab',
      label: 'Radiofonia DAB+',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'CC BY 4.0',
      attribution:
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.bbox,
        exportParam('voivodeship'),
        exportParam('network'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/dvb',
      label: 'Telewizja DVB-T',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'CC BY 4.0',
      attribution:
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.bbox,
        exportParam('voivodeship'),
        exportParam('network'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/air-quality',
      label: 'Jakość powietrza GIOŚ',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'CC BY 4.0',
      attribution: 'Źródło danych: GIOŚ - EKOINFONET',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.bbox,
        exportParam('aqi', 'number'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/amateur',
      label: 'Sieci amatorskie',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'Zależna od sieci (PZK / AllStarLink / BrandMeister / M17)',
      attribution:
        'Dane: przemienniki.net / PZK; AllStarLink (CC BY-SA 4.0); BrandMeister; M17 Project / DVRef',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('network'),
        exportParam('mode'),
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        exportParam('status'),
        exportParam('country'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/maritime',
      label: 'Dane morskie (SIPAM)',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'CC BY 3.0 PL',
      attribution:
        'Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('type', 'enum', [
          'wreck',
          'restricted_zone',
          'traffic_route',
          'cable_pipeline',
          'safety_zone',
          'wind_farm',
          'investment_permit',
        ]),
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.bbox,
        exportParam('status'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'open-data/atlas',
      label: 'Sondy RIPE Atlas',
      formats: EXPORT_POINT_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: true,
      license: 'RIPE Atlas Service Terms v3.5',
      attribution: 'RIPE Atlas, RIPE NCC',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('status', 'enum', [
          'connected',
          'disconnected',
          'abandoned',
          'never_connected',
          'written_off',
          'all',
        ]),
        exportParam('country'),
        EXPORT_PARAMS.bbox,
        EXPORT_PARAMS.q,
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'satellites',
      label: 'Katalog satelitów',
      formats: EXPORT_TABULAR_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: 'CelesTrak GP usage policy / SatNOGS DB CC BY-SA 4.0',
      attribution:
        'CelesTrak / Dr. T.S. Kelso; SatNOGS DB contributors / Libre Space Foundation',
      available: true,
      unavailable_reason: null,
      params: [
        EXPORT_PARAMS.q,
        exportParam('category'),
        exportParam('status', 'enum', [
          'IN_ORBIT',
          'FUTURE',
          'RE_ENTERED',
          'LAUNCH_FAILED',
          'UNKNOWN',
        ]),
        exportParam('norad_id', 'number'),
        exportParam('freq_hz', 'number'),
        exportParam('freq_min_hz', 'number'),
        exportParam('freq_max_hz', 'number'),
        exportParam('direction', 'enum', ['any', 'uplink', 'downlink']),
        exportParam('mode'),
        exportParam('has_transponders', 'enum', ['true', 'false']),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'analytics/coverage',
      label: 'Pokrycie (analityka)',
      formats: EXPORT_TABULAR_FORMATS,
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: 'CC BY 4.0',
      attribution:
        'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
      available: true,
      unavailable_reason: null,
      params: [
        exportParam('band', 'enum', ['HF', 'VHF', 'UHF', 'SHF', 'EHF']),
        exportParam('region', 'enum', [
          '02',
          '04',
          '06',
          '08',
          '10',
          '12',
          '14',
          '16',
          '18',
          '20',
          '22',
          '24',
          '26',
          '28',
          '30',
          '32',
          'none',
        ]),
        exportParam('operator'),
        exportParam('source'),
        EXPORT_PARAMS.limit,
      ],
    },
    {
      key: 'bts',
      label: 'Stacje bazowe BTS',
      formats: [],
      max_rows: 5000,
      default_rows: 1000,
      geometry: false,
      license: null,
      attribution: null,
      available: false,
      unavailable_reason:
        'Eksport plikowy BTS jest wstrzymany do czasu prawnej decyzji BTS-D08 (licencja CC BY-SA 4.0 i zasada izolacji surowych źródeł).',
      params: [],
    },
  ],
}

// ---------------------------------------------------------------------------
// Wave 3 personal saved map views and favorites
// ---------------------------------------------------------------------------

export const savedMapViews = [
  {
    id: 'view-krakow',
    name: 'Kraków — stacje',
    query: 'station=station-2&layers=stations&panel=stations',
    created_at: FIXTURE_NOW,
    updated_at: FIXTURE_NOW,
  },
  {
    id: 'view-bts',
    name: 'BTS — warstwa',
    query: 'layers=bts',
    created_at: '2026-12-13T12:00:00Z',
    updated_at: '2026-12-13T12:00:00Z',
  },
]

export const favorites = [
  {
    entity_type: 'STATION',
    entity_key: 'station-1',
    label: 'Warszawa RRL',
    subtitle: 'Warszawa',
    available: true,
    created_at: FIXTURE_NOW,
  },
  {
    entity_type: 'BTS_SITE',
    entity_key: 'uke:1111111111111111',
    label: 'uke:1111111111111111',
    subtitle: 'orange',
    available: true,
    created_at: '2026-12-14T11:30:00Z',
  },
  {
    entity_type: 'REPEATER',
    entity_key: 'repeater-1',
    label: 'SP5E2E',
    subtitle: 'Warszawa',
    available: true,
    created_at: '2026-12-14T11:00:00Z',
  },
  {
    entity_type: 'STATION',
    entity_key: 'station-stale',
    label: null,
    subtitle: null,
    available: false,
    created_at: '2026-12-12T12:00:00Z',
  },
]

// ---------------------------------------------------------------------------
// Wave 5 notification center and user preferences
// ---------------------------------------------------------------------------

export const notificationPreferences = {
  toast_enabled: true,
  sound_enabled: false,
  default_map_query: null,
  frequency_unit: 'auto',
  distance_unit: 'km',
  updated_at: FIXTURE_NOW,
}

export const FLAG_UPDATE_TIME = '2026-12-14T12:30:00Z'

export const featureFlags = [
  {
    key: 'experimental_map_layers',
    enabled: false,
    description:
      'Pokazuj eksperymentalne warstwy mapy (BTS klastry/heatmapa, siatka Maidenhead, offline pack).',
    updated_by_username: null,
    updated_at: FIXTURE_NOW,
  },
  {
    key: 'maintenance_mode',
    enabled: false,
    description:
      'Tryb konserwacji: zwykli użytkownicy widzą komunikat, API zwraca 503 (admini mają dostęp).',
    updated_by_username: null,
    updated_at: FIXTURE_NOW,
  },
  {
    key: 'read_only_mode',
    enabled: false,
    description:
      'Tryb tylko do odczytu: mutacje zwykłych użytkowników zwracają 503 (admini mogą zapisywać).',
    updated_by_username: null,
    updated_at: FIXTURE_NOW,
  },
]

export const notifications = [
  {
    id: 'notification-station-new',
    watchdog_id: 'watchdog-1',
    watchdog_name: 'Watchdog Warszawa',
    event_type: 'STATION_NEW',
    entity_type: 'STATION',
    entity_id: 'station-1',
    title: 'Nowa stacja: Warszawa RRL',
    body: 'Wykryto nową stację Warszawa RRL w obszarze watchdoga.',
    status: 'UNREAD',
    read_at: null,
    dismissed_at: null,
    created_at: '2026-12-14T11:45:00Z',
  },
  {
    id: 'notification-bts-new',
    watchdog_id: 'watchdog-1',
    watchdog_name: 'Watchdog Warszawa',
    event_type: 'BTS_NEW',
    entity_type: 'BTS_SITE',
    entity_id: 'uke:1111111111111111',
    title: 'Nowy BTS: Orange',
    body: 'Matcher wykrył nową stację bazową Orange w obszarze watchdoga.',
    status: 'UNREAD',
    read_at: null,
    dismissed_at: null,
    created_at: '2026-12-14T11:30:00Z',
  },
  {
    id: 'notification-station-changed',
    watchdog_id: 'watchdog-2',
    watchdog_name: 'Watchdog Kraków',
    event_type: 'STATION_CHANGED',
    entity_type: 'STATION',
    entity_id: 'station-2',
    title: 'Zmiana stacji: Kraków RRL',
    body: 'Parametry stacji Kraków RRL zmieniły się od ostatniego skanu.',
    status: 'UNREAD',
    read_at: null,
    dismissed_at: null,
    created_at: '2026-12-14T11:15:00Z',
  },
  {
    id: 'notification-repeater-status',
    watchdog_id: 'watchdog-2',
    watchdog_name: 'Watchdog Kraków',
    event_type: 'REPEATER_STATUS',
    entity_type: 'REPEATER',
    entity_id: 'repeater-1',
    title: 'Zmiana statusu przemiennika SP5E2E',
    body: 'Przemiennik SP5E2E zmienił status na ONLINE.',
    status: 'READ',
    read_at: '2026-12-14T10:30:00Z',
    dismissed_at: null,
    created_at: '2026-12-14T10:00:00Z',
  },
  {
    id: 'notification-satellite-pass',
    watchdog_id: 'watchdog-1',
    watchdog_name: 'Watchdog Warszawa',
    event_type: 'SATELLITE_PASS',
    entity_type: 'SATELLITE',
    entity_id: '25544',
    title: 'Przelot satelity ISS',
    body: 'Satelita ISS przeleci nad Twoją lokalizacją.',
    status: 'DISMISSED',
    read_at: '2026-12-13T09:00:00Z',
    dismissed_at: '2026-12-13T09:05:00Z',
    created_at: '2026-12-13T08:00:00Z',
  },
]

// ---------------------------------------------------------------------------
// Wave 6 network cities, facilities, IXPs and sources
// ---------------------------------------------------------------------------

export const networkSources = [
  {
    key: 'GEONAMES',
    name: 'GeoNames',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution: '© GeoNames (https://www.geonames.org/)',
    terms_url: 'https://www.geonames.org/',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 1200,
    data_available: true,
  },
  {
    key: 'GHSL_UCDB',
    name: 'GHSL UCDB',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution:
      '© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)',
    terms_url: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'YEARLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 400,
    data_available: true,
  },
  {
    key: 'OSM',
    name: 'OpenStreetMap',
    category: 'NETWORK_INFRA',
    license: 'ODbL',
    attribution: '© OpenStreetMap contributors',
    terms_url: 'https://www.openstreetmap.org/copyright',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 800,
    data_available: true,
  },
  {
    key: 'PEERINGDB',
    name: 'PeeringDB',
    category: 'NETWORK_INFRA',
    license:
      'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
    attribution: 'PeeringDB',
    terms_url: 'https://www.peeringdb.com/aup',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'DAILY',
    last_success_at: '2026-12-14T03:00:00Z',
    stale: false,
    record_count: 50,
    data_available: true,
  },
  {
    key: 'EUROSTAT_GISCO',
    name: 'Eurostat GISCO',
    category: 'NETWORK_INFRA',
    license:
      'Eurostat/GISCO non-commercial use (© EuroGeographics for the administrative boundaries)',
    attribution:
      '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
    terms_url:
      'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'YEARLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 200,
    data_available: true,
  },
  {
    key: 'WIKIDATA',
    name: 'Wikidata',
    category: 'NETWORK_INFRA',
    license: 'CC0 1.0',
    attribution: 'Wikidata (https://www.wikidata.org/)',
    terms_url: 'https://www.wikidata.org/wiki/Wikidata:Licensing',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'MONTHLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 30,
    data_available: true,
  },
  {
    key: 'FUTURE_SOURCE',
    name: 'Future research source',
    category: 'NETWORK_INFRA',
    license: 'Research licence pending',
    attribution: 'Future source',
    terms_url: 'https://example.test/future-terms',
    enabled: false,
    license_status: 'pending',
    consent_required: true,
    data_freshness: 'MANUAL',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'EMODNET_HA',
    name: 'EMODnet Human Activities',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution:
      'EMODnet Human Activities (CC BY 4.0). This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer.',
    terms_url:
      'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 320,
    data_available: true,
  },
  {
    key: 'WORLD_BANK_BANDWIDTH',
    name: 'World Bank Open Data (ITU)',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution:
      'International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0)',
    terms_url:
      'https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'YEARLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 80,
    data_available: true,
  },
  {
    key: 'MLAB_NDT',
    name: 'M-Lab NDT',
    category: 'NETWORK_INFRA',
    license: 'CC0 1.0',
    attribution: 'The M-Lab NDT Dataset',
    terms_url: 'https://www.measurementlab.net/data/ndt/',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 50,
    data_available: true,
  },
  {
    key: 'OOKLA_OPEN',
    name: 'Speedtest by Ookla',
    category: 'NETWORK_INFRA',
    license: 'CC BY-NC-SA 4.0',
    attribution:
      'Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (CC BY-NC-SA 4.0)',
    terms_url: 'https://github.com/teamookla/ookla-open-data',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'QUARTERLY',
    last_success_at: '2026-12-01T03:00:00Z',
    stale: false,
    record_count: 30,
    data_available: true,
  },
  {
    key: 'OPEN_FIBRE_DATA',
    name: 'Open Fibre Data Standard',
    category: 'NETWORK_INFRA',
    license: 'Per-dataset licence — verify before enabling',
    attribution: 'Open Fibre Data Standard publishers',
    terms_url: 'https://standard.ofds.info/en/latest/',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'ROUTEVIEWS',
    name: 'RouteViews BGP observations',
    category: 'NETWORK_INFRA',
    license: 'CC BY 4.0',
    attribution: 'RouteViews (University of Oregon)',
    terms_url: 'https://www.routeviews.org/routeviews/',
    enabled: true,
    license_status: 'approved',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: FIXTURE_NOW,
    stale: false,
    record_count: 9,
    data_available: true,
  },
  {
    key: 'RIPE_RIS',
    name: 'RIPE NCC Routing Information Service (RIS)',
    category: 'NETWORK_INFRA',
    license:
      'RIPE NCC RIS / RIPE Data Repository Terms and Conditions (research/network operation, non-commercial; no redistribution)',
    attribution: 'RIPE NCC RIS',
    terms_url:
      'https://www.ripe.net/about-us/legal/ripe-data-repository-terms-and-conditions',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'WEEKLY',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'RIPESTAT',
    name: 'RIPE NCC RIPEstat',
    category: 'NETWORK_INFRA',
    license:
      'RIPE NCC RIPEstat Service Terms and Conditions (research/analysis; no re-packaging/compiling/redistribution)',
    attribution: 'RIPE NCC RIPEstat',
    terms_url:
      'https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'DAILY',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'RPKI_RIPE',
    name: 'RIPE NCC RPKI repository',
    category: 'NETWORK_INFRA',
    license:
      'RIPE NCC Certification Repository T&C (validation/scientific research only, no redistribution)',
    attribution: 'RIPE NCC RPKI',
    terms_url:
      'https://www.ripe.net/manage-ips-and-asns/resource-management/rpki/legal/ripe-ncc-certification-repository-terms-and-conditions/',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'BGP_TOOLS',
    name: 'bgp.tools',
    category: 'NETWORK_INFRA',
    license: 'Free API/bulk under ToS; no formal open license',
    attribution: 'bgp.tools',
    terms_url: 'https://bgp.tools/kb/api',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'TOPOLOGY_ZOO',
    name: 'Internet Topology Zoo',
    category: 'NETWORK_INFRA',
    license: 'Per-dataset license to verify (historical topology archive)',
    attribution: 'Internet Topology Zoo',
    terms_url: 'http://www.topology-zoo.org/',
    enabled: false,
    license_status: 'pending',
    consent_required: false,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'CAIDA_AS_RANK',
    name: 'CAIDA ASRank',
    category: 'NETWORK_INFRA',
    license:
      'CAIDA Acceptable Use Agreement (non-profit research/education; no redistribution)',
    attribution: 'CAIDA ASRank (University of California San Diego)',
    terms_url: 'https://www.caida.org/about/legal/aua/',
    enabled: false,
    license_status: 'pending',
    consent_required: true,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
  {
    key: 'CAIDA_ITDK',
    name: 'CAIDA ITDK',
    category: 'NETWORK_INFRA',
    license: 'CAIDA AUA; newer ITDK restricted/access request',
    attribution: 'CAIDA ITDK (University of California San Diego)',
    terms_url: 'https://catalog.caida.org/dataset/ark_itdk',
    enabled: false,
    license_status: 'pending',
    consent_required: true,
    data_freshness: 'UNKNOWN',
    last_success_at: null,
    stale: true,
    record_count: 0,
    data_available: false,
  },
]

export const networkCities = [
  {
    id: 1,
    city_key: 'pl:testowo-1',
    name: 'Testowo',
    country_code: 'PL',
    lat: 52.2297,
    lon: 21.0122,
    population: 123456,
    population_year: 2024,
    timezone: 'Europe/Warsaw',
    facility_count: 1,
    ixp_count: 1,
    operator_count: 1,
    boundary_count: 1,
    declared_ixp_speed_mbps: 140000,
    declared_ixp_port_count: 2,
    sources: ['GEONAMES', 'OSM', 'PEERINGDB'],
    active: true,
  },
  {
    id: 2,
    city_key: 'de:testburg-2',
    name: 'Testburg',
    country_code: 'DE',
    lat: 52.52,
    lon: 13.405,
    population: 654321,
    population_year: 2024,
    timezone: 'Europe/Berlin',
    facility_count: 0,
    ixp_count: 0,
    operator_count: 0,
    boundary_count: 1,
    declared_ixp_speed_mbps: 0,
    declared_ixp_port_count: 0,
    sources: ['GEONAMES', 'GHSL_UCDB'],
    active: true,
  },
]

export const networkFacilities = [
  {
    id: 100,
    name: 'Test Data Center A',
    operator_name: 'Test Operator',
    city_id: 1,
    city_name: 'Testowo',
    country_code: 'PL',
    facility_type: 'DATACENTER',
    status: 'ACTIVE',
    location_precision: 'EXACT_PUBLIC',
    lat: 52.23,
    lon: 21.01,
    net_count: 30,
    ix_count: 2,
    carrier_count: 5,
    declared_ixp_speed_mbps: 140000,
    operational_ixp_speed_mbps: 100000,
    declared_ixp_port_count: 2,
    source_key: 'PEERINGDB',
    fetched_at: FIXTURE_NOW,
  },
]

export const networkIxps = [
  {
    id: 200,
    name: 'TEST-IX-A',
    operator_name: 'Test IX Operator',
    city_id: 1,
    city_name: 'Testowo',
    country_code: 'PL',
    status: 'ACTIVE',
    location_precision: 'CITY',
    lat: 52.2297,
    lon: 21.0122,
    net_count: 120,
    fac_count: 4,
    declared_speed_mbps: 140000,
    operational_speed_mbps: 100000,
    declared_port_count: 2,
    operational_port_count: 1,
    rs_peer_port_count: 1,
    source_key: 'PEERINGDB',
    fetched_at: FIXTURE_NOW,
  },
]

export const networkOperators = [
  {
    id: 300,
    name: 'AS64500 Test Network',
    asn: 64500,
    operator_type: 'NETWORK',
    country_code: 'PL',
    info_traffic: '1-5Gbps',
    info_scope: 'Europe',
    info_types: ['NSP'],
    info_prefixes4: 100,
    info_prefixes6: 20,
    facility_count: 3,
    ixp_count: 1,
    declared_ixp_speed_mbps: 140000,
    source_key: 'PEERINGDB',
  },
]

export const networkCityDetails = {
  1: {
    city: networkCities[0],
    boundaries: [
      {
        id: 10,
        name: 'Testowo — granica administracyjna',
        boundary_type: 'ADMIN',
        country_code: 'PL',
        admin_code: '146501',
        nuts_code: 'PL911',
        lau_code: null,
        teryt_code: '146501',
        population: 123456,
        area_km2: 100.5,
        source_key: 'EUROSTAT_GISCO',
      },
    ],
    facilities: networkFacilities,
    ixps: networkIxps,
    operators: networkOperators,
    sources: networkCities[0].sources,
  },
  2: {
    city: networkCities[1],
    boundaries: [
      {
        id: 20,
        name: 'Testburg — granica administracyjna',
        boundary_type: 'ADMIN',
        country_code: 'DE',
        admin_code: '11000',
        nuts_code: 'DE300',
        lau_code: null,
        teryt_code: null,
        population: 654321,
        area_km2: 891.7,
        source_key: 'EUROSTAT_GISCO',
      },
    ],
    facilities: [],
    ixps: [],
    operators: [],
    sources: networkCities[1].sources,
  },
}

export const networkAnalytics = {
  generated_at: FIXTURE_NOW,
  gated: false,
  totals: {
    cities: 2,
    boundaries: 2,
    facilities: 1,
    ixps: 1,
    operators: 1,
    facility_operators: 1,
    ixp_members: 120,
    declared_ixp_speed_mbps: 140000,
    operational_ixp_speed_mbps: 100000,
    declared_ixp_port_count: 2,
  },
  traffic_classes: [
    { info_traffic: '1-5Gbps', networks: 12 },
    { info_traffic: '100+Tbps', networks: 1 },
  ],
  by_country: [
    {
      country_code: 'PL',
      country_name_pl: 'Polska',
      cities: 1,
      boundaries: 1,
      facilities: 1,
      ixps: 1,
      operators: 1,
      declared_ixp_speed_mbps: 140000,
    },
    {
      country_code: 'DE',
      country_name_pl: 'Niemcy',
      cities: 1,
      boundaries: 1,
      facilities: 0,
      ixps: 0,
      operators: 0,
      declared_ixp_speed_mbps: 0,
    },
  ],
  top_cities: networkCities,
  by_source: [
    { source_key: 'GEONAMES', record_count: 1200, data_available: true, stale: false },
    { source_key: 'GHSL_UCDB', record_count: 400, data_available: true, stale: false },
    { source_key: 'OSM', record_count: 800, data_available: true, stale: false },
    { source_key: 'PEERINGDB', record_count: 50, data_available: true, stale: false },
    {
      source_key: 'EUROSTAT_GISCO',
      record_count: 200,
      data_available: true,
      stale: false,
    },
    { source_key: 'WIKIDATA', record_count: 30, data_available: true, stale: false },
  ],
  freshness: networkSources,
}

// ---------------------------------------------------------------------------
// Wave 7 network routes, landing points, connectivity and bandwidth
// ---------------------------------------------------------------------------

function networkSourceByKey(key) {
  const source = networkSources.find((item) => item.key === key)
  if (!source) {
    throw new Error(`missing fixture network source: ${key}`)
  }
  return source
}

export const networkLandingPoints = [
  {
    id: 41,
    name: 'Test Landing A',
    scope: 'EUROPE',
    city_id: 1,
    city_name: 'Testowo',
    country_code: 'PL',
    external_country_code: null,
    external_country_name: null,
    location_precision: 'EXACT_PUBLIC',
    status: 'ACTIVE',
    lat: 54.35,
    lon: 18.65,
    source_key: 'OSM',
  },
  {
    id: 42,
    name: 'Test Landing B',
    scope: 'EUROPE',
    city_id: 2,
    city_name: 'Testburg',
    country_code: 'DE',
    external_country_code: null,
    external_country_name: null,
    location_precision: 'CITY',
    status: 'ACTIVE',
    lat: 54.0,
    lon: 10.0,
    source_key: 'EMODNET_HA',
  },
  {
    id: 43,
    name: 'Test External Landing',
    scope: 'EXTERNAL',
    city_id: null,
    city_name: null,
    country_code: null,
    external_country_code: 'US',
    external_country_name: 'United States',
    location_precision: 'APPROXIMATE',
    status: 'PLANNED',
    lat: 40.7,
    lon: -74.0,
    source_key: 'WIKIDATA',
  },
]

export const networkRoutes = [
  {
    id: 31,
    source_key: 'OSM',
    external_id: 'osm:relation/31',
    name: 'TEST-CABLE-1',
    route_type: 'SUBMARINE_CABLE',
    status: 'ACTIVE',
    cross_border: true,
    owners: ['Test Operator A', 'TEST-AS64500'],
    length_km: 123.4,
    capacity_gbps: 1.2,
    fiber_pairs: 48,
    rfs_year: 2022,
    confidence: 'MEDIUM',
    has_approximate_segments: false,
    segment_count: 2,
    landing_count: 2,
    active: true,
  },
  {
    id: 32,
    source_key: 'EMODNET_HA',
    external_id: 'emodnet:route/32',
    name: 'TEST-EMODNET-1',
    route_type: 'SUBMARINE_CABLE',
    status: 'UNDER_CONSTRUCTION',
    cross_border: true,
    owners: ['Test Operator C'],
    length_km: null,
    capacity_gbps: null,
    fiber_pairs: null,
    rfs_year: 2024,
    confidence: 'LOW',
    has_approximate_segments: true,
    segment_count: 1,
    landing_count: 3,
    active: true,
  },
  {
    id: 33,
    source_key: 'OSM',
    external_id: 'osm:way/33',
    name: 'Test Fiber A–B',
    route_type: 'TERRESTRIAL_FIBER',
    status: 'PLANNED',
    cross_border: false,
    owners: ['Test Operator A', 'Test Operator B'],
    length_km: 456.7,
    capacity_gbps: 10,
    fiber_pairs: 96,
    rfs_year: 2025,
    confidence: 'HIGH',
    has_approximate_segments: false,
    segment_count: 1,
    landing_count: 1,
    active: true,
  },
]

const routeAttributions = {
  OSM: {
    source_key: 'OSM',
    license: 'ODbL',
    attribution: '© OpenStreetMap contributors',
    terms_url: 'https://www.openstreetmap.org/copyright',
  },
  EMODNET_HA: {
    source_key: 'EMODNET_HA',
    license: 'CC BY 4.0',
    attribution:
      'EMODnet Human Activities (CC BY 4.0). This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer.',
    terms_url:
      'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
  },
}

export const networkRouteDetails = {
  31: {
    route: networkRoutes[0],
    segments: [
      {
        id: 501,
        external_id: 'osm:way/501:0',
        from_city_id: 1,
        from_city_name: 'Testowo',
        to_city_id: 2,
        to_city_name: 'Testburg',
        from_landing_id: null,
        from_landing_name: null,
        to_landing_id: null,
        to_landing_name: null,
        from_country_code: 'PL',
        to_country_code: 'DE',
        geometry_kind: 'SOURCE_GEOMETRY',
        is_approximate: false,
        confidence: 'HIGH',
        geometry: {
          type: 'LineString',
          coordinates: [
            [21.0122, 52.2297],
            [13.405, 52.52],
          ],
        },
      },
      {
        id: 502,
        external_id: 'osm:way/502:0',
        from_city_id: null,
        from_city_name: null,
        to_city_id: null,
        to_city_name: null,
        from_landing_id: 41,
        from_landing_name: 'Test Landing A',
        to_landing_id: 42,
        to_landing_name: 'Test Landing B',
        from_country_code: 'PL',
        to_country_code: 'DE',
        geometry_kind: 'SOURCE_GEOMETRY',
        is_approximate: false,
        confidence: 'MEDIUM',
        geometry: {
          type: 'LineString',
          coordinates: [
            [18.65, 54.35],
            [10.0, 54.0],
          ],
        },
      },
    ],
    landings: [networkLandingPoints[0], networkLandingPoints[1]],
    attribution: routeAttributions.OSM,
  },
  32: {
    route: networkRoutes[1],
    segments: [
      {
        id: 503,
        external_id: 'emodnet:route/32:0',
        from_city_id: 1,
        from_city_name: 'Testowo',
        to_city_id: null,
        to_city_name: null,
        from_landing_id: null,
        from_landing_name: null,
        to_landing_id: 42,
        to_landing_name: 'Test Landing B',
        from_country_code: 'PL',
        to_country_code: 'DE',
        geometry_kind: 'STRAIGHT_APPROX',
        is_approximate: true,
        confidence: 'LOW',
        geometry: {
          type: 'LineString',
          coordinates: [
            [21.0122, 52.2297],
            [10.0, 54.0],
          ],
        },
      },
    ],
    landings: [
      networkLandingPoints[0],
      networkLandingPoints[1],
      networkLandingPoints[2],
    ],
    attribution: routeAttributions.EMODNET_HA,
  },
  33: {
    route: networkRoutes[2],
    segments: [
      {
        id: 504,
        external_id: 'osm:way/504:0',
        from_city_id: 1,
        from_city_name: 'Testowo',
        to_city_id: null,
        to_city_name: null,
        from_landing_id: null,
        from_landing_name: null,
        to_landing_id: 41,
        to_landing_name: 'Test Landing A',
        from_country_code: 'PL',
        to_country_code: 'PL',
        geometry_kind: 'SOURCE_GEOMETRY',
        is_approximate: false,
        confidence: 'HIGH',
        geometry: {
          type: 'LineString',
          coordinates: [
            [21.0122, 52.2297],
            [18.65, 54.35],
          ],
        },
      },
    ],
    landings: [networkLandingPoints[0]],
    attribution: routeAttributions.OSM,
  },
}

export const networkBackboneAnalytics = {
  generated_at: FIXTURE_NOW,
  gated: false,
  totals: {
    routes: 3,
    active_routes: 1,
    cross_border_routes: 2,
    submarine_cables: 2,
    terrestrial_fiber: 1,
    landing_points: 3,
    segments: 4,
    approximate_segments: 1,
  },
  known_length_km: 580.1,
  by_country: [
    {
      country_code: 'PL',
      country_name_pl: 'Polska',
      routes: 3,
      submarine_cables: 2,
      cross_border_routes: 2,
      landings: 1,
    },
    {
      country_code: 'DE',
      country_name_pl: 'Niemcy',
      routes: 2,
      submarine_cables: 2,
      cross_border_routes: 2,
      landings: 1,
    },
  ],
  by_status: [
    { status: 'ACTIVE', routes: 1 },
    { status: 'UNDER_CONSTRUCTION', routes: 1 },
    { status: 'PLANNED', routes: 1 },
  ],
  by_type: [
    {
      route_type: 'SUBMARINE_CABLE',
      routes: 2,
      known_length_km: 123.4,
    },
    {
      route_type: 'TERRESTRIAL_FIBER',
      routes: 1,
      known_length_km: 456.7,
    },
  ],
  top_owners: [
    { owner: 'Test Operator A', routes: 2 },
    { owner: 'Test Operator B', routes: 1 },
    { owner: 'Test Operator C', routes: 1 },
    { owner: 'TEST-AS64500', routes: 1 },
  ],
  by_source: [
    { source_key: 'OSM', routes: 2, landings: 1, data_available: true },
    {
      source_key: 'EMODNET_HA',
      routes: 1,
      landings: 1,
      data_available: true,
    },
    {
      source_key: 'WIKIDATA',
      routes: 0,
      landings: 1,
      data_available: true,
    },
    {
      source_key: 'OPEN_FIBRE_DATA',
      routes: 0,
      landings: 0,
      data_available: false,
    },
  ],
  freshness: [
    networkSourceByKey('OSM'),
    networkSourceByKey('EMODNET_HA'),
    networkSourceByKey('WIKIDATA'),
    networkSourceByKey('OPEN_FIBRE_DATA'),
  ],
}

export const cityConnectivity = {
  1: {
    city_id: 1,
    routes: [
      {
        segment_id: 501,
        route_id: 31,
        route_name: 'TEST-CABLE-1',
        route_type: 'SUBMARINE_CABLE',
        status: 'ACTIVE',
        cross_border: true,
        is_approximate: false,
        geometry_kind: 'SOURCE_GEOMETRY',
        confidence: 'HIGH',
        other_city_id: 2,
        other_city_name: 'Testburg',
        other_country_code: 'DE',
        other_landing_id: null,
        other_landing_name: null,
      },
      {
        segment_id: 503,
        route_id: 32,
        route_name: 'TEST-EMODNET-1',
        route_type: 'SUBMARINE_CABLE',
        status: 'UNDER_CONSTRUCTION',
        cross_border: true,
        is_approximate: true,
        geometry_kind: 'STRAIGHT_APPROX',
        confidence: 'LOW',
        other_city_id: null,
        other_city_name: null,
        other_country_code: 'DE',
        other_landing_id: 42,
        other_landing_name: 'Test Landing B',
      },
    ],
  },
  2: {
    city_id: 2,
    routes: [
      {
        segment_id: 501,
        route_id: 31,
        route_name: 'TEST-CABLE-1',
        route_type: 'SUBMARINE_CABLE',
        status: 'ACTIVE',
        cross_border: true,
        is_approximate: false,
        geometry_kind: 'SOURCE_GEOMETRY',
        confidence: 'HIGH',
        other_city_id: 1,
        other_city_name: 'Testowo',
        other_country_code: 'PL',
        other_landing_id: null,
        other_landing_name: null,
      },
    ],
  },
}

export const networkBandwidthAnalytics = {
  generated_at: FIXTURE_NOW,
  gated: false,
  declared_ixp_available: true,
  country_bandwidth_available: true,
  measured_available: true,
  declared_ixp: {
    total_declared_speed_mbps: 140000,
    total_operational_speed_mbps: 100000,
    total_declared_port_count: 2,
    total_operational_port_count: 1,
    ixp_count: 1,
    top_ixps: [
      {
        ixp_id: 200,
        name: 'TEST-IX-A',
        city_name: 'Testowo',
        country_code: 'PL',
        declared_speed_mbps: 140000,
        operational_speed_mbps: 100000,
        declared_port_count: 2,
        operational_port_count: 1,
        source_key: 'PEERINGDB',
      },
    ],
  },
  country_bandwidth: [
    {
      country_code: 'PL',
      country_name_pl: 'Polska',
      year: 2024,
      indicator: 'IT.NET.BNDW',
      value: 1234.5,
      unit: 'Mbps',
      source_key: 'WORLD_BANK_BANDWIDTH',
    },
    {
      country_code: 'PL',
      country_name_pl: 'Polska',
      year: 2024,
      indicator: 'IT.NET.BNDW.PC',
      value: 0.42,
      unit: 'bps_per_user',
      source_key: 'WORLD_BANK_BANDWIDTH',
    },
  ],
  measured: [
    {
      source_key: 'MLAB_NDT',
      country_code: 'PL',
      city_id: 1,
      city_name: 'Testowo',
      operator_id: null,
      operator_name: null,
      network_kind: 'ALL',
      period_start: '2026-01-01',
      period_end: '2026-01-31',
      sample_count: 250,
      median_download_mbps: 350.5,
      median_upload_mbps: 120.2,
      median_latency_ms: 18.4,
    },
    {
      source_key: 'OOKLA_OPEN',
      country_code: 'DE',
      city_id: 2,
      city_name: 'Testburg',
      operator_id: null,
      operator_name: 'Test ISP',
      network_kind: 'FIXED',
      period_start: '2026-01-01',
      period_end: '2026-03-31',
      sample_count: 250,
      median_download_mbps: 850,
      median_upload_mbps: 200,
      median_latency_ms: 12,
    },
  ],
  by_source: [
    { source_key: 'PEERINGDB', records: 1, data_available: true },
    { source_key: 'WORLD_BANK_BANDWIDTH', records: 2, data_available: true },
    { source_key: 'MLAB_NDT', records: 1, data_available: true },
    { source_key: 'OOKLA_OPEN', records: 1, data_available: true },
  ],
  freshness: [
    networkSourceByKey('PEERINGDB'),
    networkSourceByKey('WORLD_BANK_BANDWIDTH'),
    networkSourceByKey('MLAB_NDT'),
    networkSourceByKey('OOKLA_OPEN'),
  ],
}

// ---------------------------------------------------------------------------
// Wave 7 logical ASN routing fixtures (synthetic TEST-NET/documentation data)
// ---------------------------------------------------------------------------

export const networkAsns = [
  {
    id: 1,
    asn: 64500,
    name: 'Test AS',
    country_code: 'PL',
    operator_id: 300,
    operator_name: 'AS64500 Test Network',
    ixp_count: 1,
    city_count: 1,
    prefix_count_v4: 1,
    prefix_count_v6: 1,
    prefix_count_invalid_rpki: 0,
    sources: ['ROUTEVIEWS'],
    observed_at: '2026-12-10',
  },
  {
    id: 2,
    asn: 64501,
    name: 'Test Peer',
    country_code: 'DE',
    operator_id: null,
    operator_name: null,
    ixp_count: 0,
    city_count: 0,
    prefix_count_v4: 0,
    prefix_count_v6: 0,
    prefix_count_invalid_rpki: 0,
    sources: ['ROUTEVIEWS'],
    observed_at: '2026-12-11',
  },
]

export const networkPrefixes = [
  {
    prefix: '198.51.100.0/24',
    af: 4,
    origin_asn: 64500,
    origin_name: 'Test AS',
    country_code: 'PL',
    rpki_status: 'UNKNOWN',
    observed_at: '2026-12-10',
    source_key: 'ROUTEVIEWS',
  },
  {
    prefix: '2001:db8::/32',
    af: 6,
    origin_asn: 64500,
    origin_name: 'Test AS',
    country_code: 'PL',
    rpki_status: 'UNKNOWN',
    observed_at: '2026-12-10',
    source_key: 'ROUTEVIEWS',
  },
]

export const networkPeering = [
  {
    from_asn: 64500,
    from_name: 'Test AS',
    to_asn: 64501,
    to_name: 'Test Peer',
    relationship: 'UPSTREAM',
    collectors_count: 5,
    observed_at: '2026-12-10',
    source_key: 'ROUTEVIEWS',
  },
  {
    from_asn: 64501,
    from_name: 'Test Peer',
    to_asn: 64500,
    to_name: 'Test AS',
    relationship: 'PEER',
    collectors_count: 2,
    observed_at: '2026-12-11',
    source_key: 'ROUTEVIEWS',
  },
  {
    from_asn: 64500,
    from_name: 'Test AS',
    to_asn: 64501,
    to_name: 'Test Peer',
    relationship: 'DOWNSTREAM',
    collectors_count: 1,
    observed_at: '2026-12-09',
    source_key: 'ROUTEVIEWS',
  },
]

export const networkAsnDetails = {
  64500: {
    asn: networkAsns[0],
    prefixes: networkPrefixes.filter((prefix) => prefix.origin_asn === 64500),
    edges: networkPeering.filter(
      (edge) => edge.from_asn === 64500 || edge.to_asn === 64500,
    ),
    ixps: [
      {
        ix_name: 'TEST-IX-A',
        city_name: 'Testowo',
        country_code: 'PL',
        location_precision: 'CITY',
      },
    ],
    logical_notice:
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
  },
  64501: {
    asn: networkAsns[1],
    prefixes: networkPrefixes.filter((prefix) => prefix.origin_asn === 64501),
    edges: networkPeering.filter(
      (edge) => edge.from_asn === 64501 || edge.to_asn === 64501,
    ),
    ixps: [],
    logical_notice:
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
  },
}

export const networkRoutingAnalytics = {
  generated_at: FIXTURE_NOW,
  gated: false,
  logical_notice:
    'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
  totals: {
    asns: 2,
    prefixes_v4: 1,
    prefixes_v6: 1,
    edges: 2,
    peering_edges: 3,
    observations: 2,
    collectors: 2,
  },
  by_country: [
    {
      country_code: 'PL',
      country_name_pl: 'Polska',
      asns: 1,
      prefixes_v4: 1,
      prefixes_v6: 1,
      edges: 3,
      observations: 2,
    },
    {
      country_code: 'DE',
      country_name_pl: 'Niemcy',
      asns: 1,
      prefixes_v4: 0,
      prefixes_v6: 0,
      edges: 3,
      observations: 0,
    },
  ],
  by_relationship: [
    { relationship: 'DOWNSTREAM', edges: 1 },
    { relationship: 'PEER', edges: 1 },
    { relationship: 'UPSTREAM', edges: 1 },
  ],
  by_source: [
    {
      source_key: 'ROUTEVIEWS',
      asns: 2,
      prefixes: 2,
      edges: 3,
      observations: 2,
      data_available: true,
    },
    {
      source_key: 'RIPE_RIS',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'RIPESTAT',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'RPKI_RIPE',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'CAIDA_AS_RANK',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'CAIDA_ITDK',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'BGP_TOOLS',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
    {
      source_key: 'TOPOLOGY_ZOO',
      asns: 0,
      prefixes: 0,
      edges: 0,
      observations: 0,
      data_available: false,
    },
  ],
  freshness: [
    networkSourceByKey('ROUTEVIEWS'),
    networkSourceByKey('RIPE_RIS'),
    networkSourceByKey('RIPESTAT'),
    networkSourceByKey('RPKI_RIPE'),
    networkSourceByKey('CAIDA_AS_RANK'),
    networkSourceByKey('CAIDA_ITDK'),
    networkSourceByKey('BGP_TOOLS'),
    networkSourceByKey('TOPOLOGY_ZOO'),
  ],
}
