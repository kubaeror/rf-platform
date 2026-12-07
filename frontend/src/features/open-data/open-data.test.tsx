import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { OpenDataPage } from '@/routes/OpenDataPage'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type {
  AirQualityStation,
  AirQualitySummary,
  AmateurNetwork,
  AmateurNode,
  AmateurReflector,
  AmateurTalkgroup,
  AtlasProbe,
  BroadcastDabSummary,
  BroadcastSite,
  BroadcastSummary,
  CellSite,
  Equipment,
  EquipmentStation,
  ExternalOperator,
  InfraSource,
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
  NumberingPlan,
  SatelliteSummary,
} from '@/types/api'
import { DAB_ATTRIBUTION } from '@/features/broadcast/dab'
import { DVB_ATTRIBUTION } from '@/features/broadcast/dvb'
import {
  CELLS_ATTRIBUTION,
  CELLS_DEFAULT_BBOX,
} from '@/features/cells/cells'
import {
  AMATEUR_BRANDMEISTER_ATTRIBUTION,
  AMATEUR_DVREF_PENDING,
  AMATEUR_M17_ATTRIBUTION,
} from '@/features/amateur/amateur'
import {
  ATLAS_ATTRIBUTION,
  ATLAS_PEERINGDB_PENDING,
} from '@/features/atlas/atlas'
import {
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_HABITATS_ATTRIBUTION,
} from '@/features/maritime/maritime'

const operatorRequests: URL[] = []
const equipmentRequests: URL[] = []
const numberingRequests: URL[] = []
const satelliteRequests: URL[] = []
const detailRequests: URL[] = []
const atlasProbeRequests: URL[] = []
const cellSiteRequests: URL[] = []

beforeAll(() => {
  // Radix Dialog, Sheet, and Select use pointer-capture and scroll APIs that
  // jsdom does not implement.
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  operatorRequests.length = 0
  equipmentRequests.length = 0
  numberingRequests.length = 0
  satelliteRequests.length = 0
  detailRequests.length = 0
  atlasProbeRequests.length = 0
  cellSiteRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

function makeOperator(
  overrides: Partial<ExternalOperator> = {},
): ExternalOperator {
  const base: ExternalOperator = {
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
    fetched_at: '2026-12-01T10:00:00Z',
  }

  return Object.assign(base, overrides)
}

function makeEquipment(overrides: Partial<Equipment> = {}): Equipment {
  const base: Equipment = {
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
    fetched_at: '2026-12-01T10:00:00Z',
  }

  return Object.assign(base, overrides)
}

function makeStation(
  overrides: Partial<EquipmentStation> = {},
): EquipmentStation {
  return {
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
    ...overrides,
  }
}

function makePlan(overrides: Partial<NumberingPlan> = {}): NumberingPlan {
  const base: NumberingPlan = {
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
  }

  return Object.assign(base, overrides)
}

function makeSatellite(
  overrides: Partial<SatelliteSummary> = {},
): SatelliteSummary {
  const base: SatelliteSummary = {
    id: '33333333-3333-4333-8333-333333333333',
    norad_cat_id: 25544,
    name: 'ISS',
    alt_names: 'ZARYA, RS0ISS',
    status: 'IN_ORBIT',
    categories: ['active', 'amateur', 'stations'],
    tle_epoch: '2026-12-03T14:29:06Z',
    tle_age_hours: 12.5,
    active_transponder_count: 2,
    has_transponders: true,
  }

  return Object.assign(base, overrides)
}

function page<T>(items: T[]) {
  return { items, total: items.length, limit: 50, offset: 0 }
}

function operatorsHandler(getItems: () => ExternalOperator[] = () => []) {
  return http.get('/api/v1/external-operators', ({ request }) => {
    operatorRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function equipmentHandler(getItems: () => Equipment[] = () => []) {
  return http.get('/api/v1/equipment', ({ request }) => {
    equipmentRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function numberingHandler(getItems: () => NumberingPlan[] = () => []) {
  return http.get('/api/v1/numbering-plans', ({ request }) => {
    numberingRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function satelliteHandler(getItems: () => SatelliteSummary[] = () => []) {
  return http.get('/api/v1/satellites', ({ request }) => {
    satelliteRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function lorawanHandler(getItems: () => unknown[] = () => []) {
  return http.get('/api/v1/lorawan/gateways', () => {
    return HttpResponse.json(page(getItems()))
  })
}

function airQualitySummaryHandler() {
  const summary: AirQualitySummary = {
    source_key: 'GIOS',
    generated_at: '2026-12-04T09:30:00Z',
    station_count: 288,
    station_with_aqi_count: 280,
    worst_aqi: 3,
    worst_category: 'Dostateczny',
    mean_aqi: 1.42,
    as_of: '2026-12-04T09:20:00Z',
    stale: false,
    source: null,
  }

  return http.get('/api/v1/environment/air-quality/summary', () =>
    HttpResponse.json(summary),
  )
}

function airQualityHandler() {
  const station: AirQualityStation = {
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
    observed_at: '2026-12-04T09:20:00Z',
    stale: false,
  }

  return http.get('/api/v1/environment/air-quality/stations', () =>
    HttpResponse.json(page([station])),
  )
}

function dabSummaryHandler() {
  const summary: BroadcastDabSummary = {
    source_key: 'UKE_DAB',
    service: 'dab',
    generated_at: '2026-12-05T08:00:00Z',
    network_count: 3,
    multiplex_count: 5,
    site_count: 99,
    transmitter_count: 104,
    as_of: '2026-11-30T08:00:00Z',
    stale: false,
    source: null,
  }

  return http.get('/api/v1/broadcast/dab/summary', () =>
    HttpResponse.json(summary),
  )
}

function dabSitesHandler() {
  const site: BroadcastSite = {
    id: 42,
    source_key: 'UKE_DAB',
    external_id: 'DAB-42',
    name: 'RTCN Warszawa',
    city: 'Warszawa',
    address: 'ul. Testowa 1',
    voivodeship: 'MAZOWIECKIE',
    site_type: 'RTCN',
    height_amsl_m: 300,
    lat: 52.2,
    lon: 21.0,
    transmitter_count: 2,
    networks: ['MUXR3'],
    blocks: ['11A'],
    license: 'CC BY 4.0',
    attribution: DAB_ATTRIBUTION,
  }

  return http.get('/api/v1/broadcast/dab/sites', () =>
    HttpResponse.json(page([site])),
  )
}

function dabNetworksHandler() {
  return http.get('/api/v1/broadcast/dab/networks', () =>
    HttpResponse.json(page([])),
  )
}

function dvbSummaryHandler() {
  const summary: BroadcastSummary = {
    service: 'dvb',
    source_key: 'UKE_DVB',
    generated_at: '2026-12-05T08:00:00Z',
    network_count: 13,
    multiplex_count: 93,
    site_count: 629,
    transmitter_count: 647,
    as_of: '2026-11-30T08:00:00Z',
    stale: false,
    source: null,
  }

  return http.get('/api/v1/broadcast/dvb/summary', () =>
    HttpResponse.json(summary),
  )
}

function dvbSitesHandler() {
  const site: BroadcastSite = {
    id: 84,
    source_key: 'UKE_DVB',
    external_id: 'TV-84',
    name: 'RTCN Warszawa',
    city: 'Warszawa',
    address: 'ul. Testowa 1',
    voivodeship: 'MAZOWIECKIE',
    site_type: 'RTCN',
    height_amsl_m: 300,
    lat: 52.2,
    lon: 21.0,
    transmitter_count: 2,
    networks: ['MUX3'],
    blocks: ['33'],
    license: 'CC BY 4.0',
    attribution: DVB_ATTRIBUTION,
  }

  return http.get('/api/v1/broadcast/dvb/sites', () =>
    HttpResponse.json(page([site])),
  )
}

function dvbNetworksHandler() {
  return http.get('/api/v1/broadcast/dvb/networks', () =>
    HttpResponse.json(page([])),
  )
}

const amateurNetworks: AmateurNetwork[] = [
  {
    network_id: 'BRANDMEISTER',
    name: 'BrandMeister',
    mode: 'DMR',
    operator: 'BrandMeister',
    homepage: null,
    source_key: 'BRANDMEISTER_TALKGROUPS',
    license: null,
    attribution: AMATEUR_BRANDMEISTER_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'WEEKLY',
    last_success_at: '2026-12-01T04:00:00Z',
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
    last_success_at: '2026-12-04T04:00:00Z',
    stale: false,
    node_count: 647,
    talkgroup_count: 0,
    reflector_count: 0,
  },
  {
    network_id: 'M17',
    name: 'M17 Project',
    mode: 'M17',
    operator: 'M17 Project',
    homepage: null,
    source_key: 'M17',
    license: 'CC BY 4.0',
    attribution: AMATEUR_M17_ATTRIBUTION,
    terms_url: null,
    auth_mode: 'FREE_NO_KEY',
    enabled: true,
    license_status: 'approved',
    data_freshness: 'DAILY',
    last_success_at: '2026-12-04T04:00:00Z',
    stale: false,
    node_count: 0,
    talkgroup_count: 0,
    reflector_count: 234,
  },
  {
    network_id: 'DVREF',
    name: 'DVRef YSF reflectors',
    mode: 'YSF',
    operator: 'DVRef',
    homepage: null,
    source_key: 'DVREF',
    license: 'CC BY 4.0',
    attribution: 'Reflector data provided by DVRef',
    terms_url: null,
    auth_mode: 'FREE_APPROVAL',
    enabled: false,
    license_status: 'approved',
    data_freshness: 'HOURLY',
    last_success_at: null,
    stale: false,
    node_count: 0,
    talkgroup_count: 0,
    reflector_count: 0,
  },
]

function amateurNetworksHandler() {
  return http.get('/api/v1/amateur/networks', () =>
    HttpResponse.json(page(amateurNetworks)),
  )
}

function amateurTalkgroupsHandler() {
  const talkgroup: AmateurTalkgroup = {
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
    attribution: AMATEUR_BRANDMEISTER_ATTRIBUTION,
    fetched_at: '2026-12-01T04:00:00Z',
  }

  return http.get('/api/v1/amateur/talkgroups', () =>
    HttpResponse.json(page([talkgroup])),
  )
}

function amateurNodesHandler() {
  const node: AmateurNode = {
    id: 1,
    network_id: 'PZK',
    network_name: 'PZK repeater map',
    external_id: '1906',
    callsign: 'SR5PZK',
    name: 'Warszawa Ursynów',
    modes: ['DMR', 'FM'],
    freq_hz: 439_400_000,
    offset_hz: -7_600_000,
    color_code: 1,
    ran: null,
    nac: null,
    lat: 52.2,
    lon: 21.0,
    location_text: 'Warszawa Ursynów',
    country_code: 'PL',
    status: 'on_air',
    last_seen_at: '2026-12-02T10:00:00Z',
    source_key: 'PZK',
    license: 'PZK database rights',
    attribution: 'Dane: przemienniki.net / PZK',
    confidence: 'HIGH',
    fetched_at: '2026-12-02T10:05:00Z',
  }

  return http.get('/api/v1/amateur/nodes', () =>
    HttpResponse.json(page([node])),
  )
}

function amateurReflectorsHandler() {
  const reflector: AmateurReflector = {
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
    last_verified_at: '2026-12-01T04:00:00Z',
    source_key: 'M17',
    license: 'CC BY 4.0',
    attribution: AMATEUR_M17_ATTRIBUTION,
    fetched_at: '2026-12-04T04:00:00Z',
  }

  return http.get('/api/v1/amateur/reflectors', () =>
    HttpResponse.json(page([reflector])),
  )
}

function equipmentDetailHandler(
  equipment: Equipment,
  stations: EquipmentStation[],
) {
  return http.get('/api/v1/equipment/:id', ({ params, request }) => {
    detailRequests.push(new URL(request.url))

    if (params.id !== equipment.id) {
      return HttpResponse.json(
        { error: { code: 'not_found', message: 'equipment not found' } },
        { status: 404 },
      )
    }

    return HttpResponse.json({ equipment, stations })
  })
}

function makeMaritimeFeature(
  overrides: Partial<MaritimeFeature> = {},
): MaritimeFeature {
  return {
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
    attribution: MARITIME_SIPAM_ATTRIBUTION,
    source_url: 'https://sipam.gov.pl/',
    confidence: 'HIGH',
    fetched_at: '2026-12-05T10:00:00Z',
    properties: { area_official: '500' },
    geometry: null,
    bbox: null,
    ...overrides,
  }
}

function maritimeZonesHandler() {
  return http.get('/api/v1/maritime/zones', () =>
    HttpResponse.json(
      page([
        makeMaritimeFeature({
          dataset: 'a_view_eez',
          external_id: 'eez-1',
          name: 'Polska strefa ekonomiczna',
          name_short: 'EEZ',
          feature_type: 'EEZ',
          properties: { area_official: '32000' },
        }),
      ]),
    ),
  )
}

function maritimePortsHandler() {
  return http.get('/api/v1/maritime/ports', () =>
    HttpResponse.json(page([makeMaritimeFeature()])),
  )
}

function maritimeFeaturesHandler() {
  const wreck = makeMaritimeFeature({
    dataset: 'a_view_wreck',
    external_id: 'wreck-1',
    name: 'Wrak testowy',
    feature_type: 'WRECK',
    properties: { min_wreck_depth: '42.5' },
  })

  return http.get('/api/v1/maritime/features', ({ request }) => {
    const type = new URL(request.url).searchParams.get('type')
    return HttpResponse.json(page(type === 'wreck' ? [wreck] : []))
  })
}

function maritimeBathymetryHandler() {
  const contour: MaritimeContour = {
    id: 1,
    source: 'EMODNET_BATHY',
    dataset: 'DTM_2024',
    external_id: 'contours:1',
    elevation_m: -50,
    license: 'CC BY 4.0',
    attribution: MARITIME_BATHYMETRY_ATTRIBUTION,
    source_url: 'https://emodnet.ec.europa.eu/en/bathymetry',
    fetched_at: '2026-12-05T10:00:00Z',
    geometry: { type: 'LineString', coordinates: [[18, 54], [19, 55]] },
    bbox: [18, 54, 19, 55],
  }

  return http.get('/api/v1/maritime/bathymetry', () =>
    HttpResponse.json({
      ...page([contour]),
      source: 'EMODNET_BATHY',
      not_for_navigation: true,
      notice: 'Dane batymetryczne nie są przeznaczone do nawigacji.',
    }),
  )
}

function maritimeHabitatsHandler() {
  const habitat: MaritimeHabitat = {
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
    attribution: MARITIME_HABITATS_ATTRIBUTION,
    source_url: 'https://emodnet.ec.europa.eu/en/seabed-habitats',
    confidence: 'MEDIUM',
    fetched_at: '2026-12-05T10:00:00Z',
    geometry: {
      type: 'MultiPolygon',
      coordinates: [
        [
          [
            [18, 54],
            [19, 54],
            [19, 55],
            [18, 54],
          ],
        ],
      ],
    },
    bbox: [18, 54, 19, 55],
  }

  return http.get('/api/v1/maritime/habitats', () =>
    HttpResponse.json(page([habitat])),
  )
}

function atlasSourcesHandler() {
  const sources: InfraSource[] = [
    {
      key: 'RIPE_ATLAS',
      name: 'RIPE Atlas probes',
      license: 'RIPE Atlas Service Terms v3.5',
      attribution: ATLAS_ATTRIBUTION,
      terms_url:
        'https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/',
      enabled: true,
      license_status: 'approved',
      data_freshness: 'DAILY',
      last_success_at: '2026-12-05T03:00:00Z',
      last_attempt_at: '2026-12-05T03:00:00Z',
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
      data_freshness: 'DAILY',
      last_success_at: null,
      last_attempt_at: null,
      stale: true,
      record_count: 0,
      data_available: false,
    },
  ]

  return http.get('/api/infra/v1/sources', () =>
    HttpResponse.json({ sources }),
  )
}

function atlasProbesHandler() {
  const probe: AtlasProbe = {
    id: 1001,
    status: 'Connected',
    status_id: 1,
    country_code: 'PL',
    asn: 5617,
    asn_v4: 5617,
    asn_v6: null,
    is_anchor: true,
    is_public: true,
    tags: ['Anchor', 'IPv4'],
    prefix_v4: '192.0.2.0/24',
    prefix_v6: null,
    first_connected: '2015-01-01T00:00:00Z',
    last_connected: '2026-12-01T00:00:00Z',
    total_uptime: 100_000,
    lat: 52.2297,
    lon: 21.0122,
    precision: 'obfuscated',
    source: 'RIPE_ATLAS',
    license: 'RIPE Atlas Service Terms v3.5',
    attribution: ATLAS_ATTRIBUTION,
    external_url: 'https://atlas.ripe.net/probes/1001/',
    geometry: { type: 'Point', coordinates: [21.0122, 52.2297] },
    bbox: [21.0122, 52.2297, 21.0122, 52.2297],
  }

  return http.get('/api/infra/v1/probes', ({ request }) => {
    atlasProbeRequests.push(new URL(request.url))
    return HttpResponse.json(page([probe]))
  })
}

function cellsHandler() {
  const cell: CellSite = {
    id: 1,
    source: 'OPENCELLID',
    external_id: 'LTE:260:6:123:456',
    radio: 'LTE',
    mcc: 260,
    mnc: 6,
    lac: 123,
    cid: 456,
    pci_psc: 17,
    range_m: 1500,
    samples: 42,
    first_seen_at: '2024-01-01T00:00:00Z',
    updated_at: '2026-12-01T00:00:00Z',
    fetched_at: '2026-12-05T03:15:00Z',
    precision: 'estimated',
    license: 'CC BY-SA 4.0',
    attribution: CELLS_ATTRIBUTION,
    lat: 52.2297,
    lon: 21.0122,
    geometry: { type: 'Point', coordinates: [21.0122, 52.2297] },
    bbox: [21.0122, 52.2297, 21.0122, 52.2297],
  }

  return http.get('/api/v1/cell-sites', ({ request }) => {
    cellSiteRequests.push(new URL(request.url))
    return HttpResponse.json(page([cell]))
  })
}

function renderPage() {
  return renderWithProviders(<OpenDataPage />, { route: '/open-data' })
}

async function selectOption(
  user: ReturnType<typeof userEvent.setup>,
  combobox: string,
  option: string,
) {
  await user.click(screen.getByRole('combobox', { name: combobox }))
  await user.click(await screen.findByRole('option', { name: option }))
}

describe('OpenDataPage', () => {
  it('renders the tabs and switches between datasets', async () => {
    const user = userEvent.setup()
    server.use(
      operatorsHandler(() => [makeOperator()]),
      equipmentHandler(() => [makeEquipment()]),
      numberingHandler(() => [makePlan()]),
      satelliteHandler(() => [makeSatellite()]),
    )

    renderPage()

    expect(
      await screen.findByRole('tab', { name: 'Operatorzy' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
    expect(screen.getByText('5261040828')).toBeInTheDocument()
    expect(screen.getByText('PSTN, VOIP')).toBeInTheDocument()
    expect(screen.getByText(/CC0 1\.0/)).toBeInTheDocument()
    expect(
      screen.getByText(/Urząd Komunikacji Elektronicznej/),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Urządzenia' }))

    expect(
      await screen.findByRole('tab', { name: 'Urządzenia' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findByText('ACME Radio')).toBeInTheDocument()
    expect(
      within(screen.getByTestId('open-data-equipment')).getByText(
        /CC BY 4\.0/,
      ),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Numeracja' }))

    expect(
      await screen.findByRole('tab', { name: 'Numeracja' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findByText('12(5,7)')).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Satelity' }))

    expect(
      await screen.findByRole('tab', { name: 'Satelity' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(await screen.findByText('ISS')).toBeInTheDocument()
    expect(screen.getByText('25544')).toBeInTheDocument()
    expect(screen.getByText('Na orbicie')).toBeInTheDocument()
    expect(screen.getByText('amateur')).toBeInTheDocument()
    expect(screen.getByText(/CC BY-SA 4\.0/)).toBeInTheDocument()
  })

  it('opens the LoRaWAN tab with the pending-permission banner', async () => {
    const user = userEvent.setup()
    server.use(lorawanHandler())

    renderPage()

    await user.click(await screen.findByRole('tab', { name: 'LoRaWAN' }))

    expect(await screen.findByTestId('open-data-lorawan')).toBeInTheDocument()
    expect(
      await screen.findByText(/oczekuje na pisemną zgodę/i),
    ).toBeInTheDocument()
    expect(screen.getByText('Pending data-reuse permission')).toBeInTheDocument()
  })

  it('opens the air-quality tab with GIOŚ attribution and stations', async () => {
    const user = userEvent.setup()
    server.use(airQualitySummaryHandler(), airQualityHandler())

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Jakość powietrza' }),
    )

    expect(
      await screen.findByTestId('open-data-air-quality'),
    ).toBeInTheDocument()
    expect(await screen.findByText('Warszawa Krucza')).toBeInTheDocument()
    expect(screen.getByTestId('air-quality-provenance')).toHaveTextContent(
      'Źródło danych: GIOŚ - EKOINFONET',
    )
    expect(screen.getByTestId('air-quality-provenance')).toHaveTextContent(
      'CC BY 4.0',
    )
  })

  it('opens the Radiofonia DAB+ tab with UKE sites and attribution', async () => {
    const user = userEvent.setup()
    server.use(dabSummaryHandler(), dabSitesHandler(), dabNetworksHandler())

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Radiofonia DAB+' }),
    )

    expect(await screen.findByTestId('open-data-dab')).toBeInTheDocument()
    expect(await screen.findByText('RTCN Warszawa')).toBeInTheDocument()
    expect(screen.getByText('DAB-42')).toBeInTheDocument()
    expect(screen.getByTestId('dab-provenance')).toHaveTextContent(
      DAB_ATTRIBUTION,
    )
    expect(screen.getByTestId('dab-summary')).toHaveTextContent('Stacje: 99')
  })

  it('opens the Telewizja DVB-T tab with UKE sites and attribution', async () => {
    const user = userEvent.setup()
    server.use(dvbSummaryHandler(), dvbSitesHandler(), dvbNetworksHandler())

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Telewizja DVB-T' }),
    )

    expect(await screen.findByTestId('open-data-dvb')).toBeInTheDocument()
    expect(
      await screen.findByRole('tab', { name: 'Telewizja DVB-T' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(screen.getByText('TV-84')).toBeInTheDocument()
    expect(screen.getByTestId('dvb-provenance')).toHaveTextContent(
      DVB_ATTRIBUTION,
    )
    expect(screen.getByTestId('dvb-summary')).toHaveTextContent('Stacje: 629')
    expect(screen.queryByText(/5G/)).not.toBeInTheDocument()
  })

  it('opens the Sieci amatorskie tab with its three sections', async () => {
    const user = userEvent.setup()
    server.use(
      amateurNetworksHandler(),
      amateurTalkgroupsHandler(),
      amateurNodesHandler(),
      amateurReflectorsHandler(),
    )

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Sieci amatorskie' }),
    )

    expect(
      await screen.findByRole('button', { name: 'Talkgrupy' }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(await screen.findByText('Poland')).toBeInTheDocument()
    expect(screen.getByTestId('amateur-attribution')).toHaveTextContent(
      AMATEUR_BRANDMEISTER_ATTRIBUTION,
    )

    await user.click(screen.getByRole('button', { name: 'Węzły' }))
    expect(await screen.findByText('SR5PZK')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Reflektory' }))
    expect(await screen.findByText('M17-PL1')).toBeInTheDocument()
    expect(screen.getByTestId('amateur-attribution')).toHaveTextContent(
      AMATEUR_M17_ATTRIBUTION,
    )
    expect(screen.getByTestId('amateur-pending-networks')).toHaveTextContent(
      AMATEUR_DVREF_PENDING,
    )
  })

  it('opens the Infrastruktura sieci tab with Atlas probes and the pending PeeringDB note', async () => {
    const user = userEvent.setup()
    server.use(atlasSourcesHandler(), atlasProbesHandler())

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Infrastruktura sieci' }),
    )

    expect(await screen.findByTestId('open-data-atlas')).toBeInTheDocument()
    expect(await screen.findByTestId('atlas-probes-table')).toBeInTheDocument()
    expect(screen.getByText('1001')).toBeInTheDocument()
    expect(screen.getByText('Połączony')).toBeInTheDocument()
    expect(screen.getByText('5617')).toBeInTheDocument()
    expect(screen.getByTestId('atlas-attribution')).toHaveTextContent(
      ATLAS_ATTRIBUTION,
    )
    expect(screen.getByTestId('atlas-pending-sources')).toHaveTextContent(
      ATLAS_PEERINGDB_PENDING,
    )
    expect(atlasProbeRequests.at(-1)?.searchParams.get('status')).toBe(
      'connected',
    )
    expect(atlasProbeRequests.at(-1)?.searchParams.get('country')).toBe('PL')
  })

  it('opens the Sieć komórkowa tab with OpenCelliD cells and CC BY-SA attribution', async () => {
    const user = userEvent.setup()
    server.use(cellsHandler())

    renderPage()

    await user.click(
      await screen.findByRole('tab', { name: 'Sieć komórkowa' }),
    )

    expect(await screen.findByTestId('open-data-cells')).toBeInTheDocument()
    expect(await screen.findByTestId('cells-table')).toBeInTheDocument()
    expect(screen.getByText('456')).toBeInTheDocument()
    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      CELLS_ATTRIBUTION,
    )
    expect(screen.getByTestId('cells-attribution')).toHaveTextContent(
      'CC BY-SA 4.0',
    )
    expect(screen.getByTestId('cells-scope-note')).toHaveTextContent('MCC 260')

    const params = cellSiteRequests.at(-1)?.searchParams
    expect(params?.get('bbox')).toBe(CELLS_DEFAULT_BBOX)
    expect(params?.get('limit')).toBe('50')
    expect(params?.get('offset')).toBe('0')
  })

  it('opens the Link-outy tab without fetching any external source', async () => {
    const user = userEvent.setup()
    const requests = [
      operatorRequests,
      equipmentRequests,
      numberingRequests,
      satelliteRequests,
      detailRequests,
      atlasProbeRequests,
      cellSiteRequests,
    ]
    const before = requests.map((list) => list.length)

    renderPage()

    await user.click(await screen.findByRole('tab', { name: 'Link-outy' }))

    expect(
      await screen.findByRole('heading', { name: 'Link-outy do źródeł' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Otwórz GPSJam w nowej karcie' }),
    ).toHaveAttribute('href', 'https://gpsjam.org')
    expect(
      screen.getByRole('link', { name: 'Otwórz SOTA w nowej karcie' }),
    ).toHaveAttribute('href', 'https://www.sota.org.uk')

    expect(requests.map((list) => list.length)).toEqual(
      requests.map((_, index) => before[index]),
    )
  })

  it('opens the Morze tab with its sections, tables and attribution', async () => {
    const user = userEvent.setup()
    server.use(
      maritimeZonesHandler(),
      maritimePortsHandler(),
      maritimeFeaturesHandler(),
      maritimeBathymetryHandler(),
      maritimeHabitatsHandler(),
    )

    renderPage()

    await user.click(await screen.findByRole('tab', { name: 'Morze' }))

    expect(await screen.findByTestId('open-data-maritime')).toBeInTheDocument()
    expect(
      screen.getByRole('button', { name: 'Strefy i porty' }),
    ).toHaveAttribute('aria-pressed', 'true')
    expect(
      await screen.findByText('Polska strefa ekonomiczna'),
    ).toBeInTheDocument()
    expect(screen.getByText('Port Gdańsk')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-attribution')).toHaveTextContent(
      MARITIME_SIPAM_ATTRIBUTION,
    )

    await user.click(screen.getByRole('button', { name: 'Bezpieczeństwo' }))
    expect(await screen.findByText('Wrak testowy')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Dno morskie' }))
    expect(
      await screen.findByTestId('maritime-bathymetry-warning'),
    ).toHaveTextContent('nie do nawigacji')
    expect(
      await screen.findByTestId('maritime-habitats-modelled'),
    ).toHaveTextContent('modelowane')
  })

  it('sends the operator search as a debounced q parameter', async () => {
    const user = userEvent.setup()
    server.use(operatorsHandler(() => [makeOperator()]))

    renderPage()

    await user.type(
      await screen.findByRole('searchbox', { name: 'Szukaj operatora' }),
      'Orange',
    )

    await waitFor(() => {
      expect(operatorRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
      expect(operatorRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
  })

  it('opens the equipment detail drawer and shows station conditions', async () => {
    const user = userEvent.setup()
    const equipment = makeEquipment()
    server.use(
      operatorsHandler(() => []),
      equipmentHandler(() => [equipment]),
      equipmentDetailHandler(equipment, [
        makeStation(),
        makeStation({
          id: 2,
          station_id: 'S-2',
          station_name: 'Station Two',
          city: 'Warszawa',
          system_type: 'LTE',
          erp: 7.5,
          latitude: 52.2297,
          longitude: 21.0122,
        }),
      ]),
    )

    renderPage()
    await user.click(
      await screen.findByRole('tab', { name: 'Urządzenia' }),
    )
    await user.click(
      await screen.findByRole('button', {
        name: 'Szczegóły urządzenia ACME Radio',
      }),
    )

    const drawer = await screen.findByTestId('equipment-detail-drawer')
    expect(within(drawer).getByText('Station One')).toBeInTheDocument()
    expect(within(drawer).getByText('Poznań')).toBeInTheDocument()
    expect(within(drawer).getByText('DMR')).toBeInTheDocument()
    expect(within(drawer).getByText('12.5')).toBeInTheDocument()
    expect(within(drawer).getByText('52.4064')).toBeInTheDocument()
    expect(within(drawer).getByText('Station Two')).toBeInTheDocument()
    expect(within(drawer).getByText(/CC BY 4\.0/)).toBeInTheDocument()
    expect(detailRequests).toHaveLength(1)
    expect(detailRequests[0]?.pathname).toBe(`/api/v1/equipment/${equipment.id}`)
  })

  it('preserves numbering range text and leading zeroes, and filters by category', async () => {
    const user = userEvent.setup()
    server.use(
      operatorsHandler(() => []),
      numberingHandler(() => [
        makePlan(),
        makePlan({
          id: 2,
          external_id: 'NP-2',
          category: 'MNC',
          number_raw: '01',
          provider_name: 'Orange Polska',
          zone_name: 'Strefa 1',
          service_description: 'Sieć ruchoma',
        }),
      ]),
    )

    renderPage()
    await user.click(await screen.findByRole('tab', { name: 'Numeracja' }))

    expect(await screen.findByText('12(5,7)')).toBeInTheDocument()
    expect(screen.getByText('01')).toBeInTheDocument()

    await selectOption(user, 'Filtr kategorii numeracji', 'PSTN')

    await waitFor(() => {
      expect(numberingRequests.at(-1)?.searchParams.get('category')).toBe('PSTN')
      expect(numberingRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(screen.getByText('12(5,7)')).toBeInTheDocument()
  })

  it('sends satellite name, category, status, and frequency filters', async () => {
    const user = userEvent.setup()
    server.use(satelliteHandler(() => [makeSatellite()]))

    renderPage()
    await user.click(await screen.findByRole('tab', { name: 'Satelity' }))

    await user.type(
      await screen.findByRole('searchbox', { name: 'Szukaj satelity' }),
      'ISS',
    )
    await waitFor(() => {
      expect(satelliteRequests.at(-1)?.searchParams.get('q')).toBe('ISS')
      expect(satelliteRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr kategorii satelitów', 'amateur')
    await waitFor(() => {
      expect(satelliteRequests.at(-1)?.searchParams.get('category')).toBe(
        'amateur',
      )
    })

    await selectOption(user, 'Filtr statusu satelitów', 'Na orbicie')
    await waitFor(() => {
      expect(satelliteRequests.at(-1)?.searchParams.get('status')).toBe(
        'IN_ORBIT',
      )
    })

    await user.type(
      screen.getByRole('spinbutton', {
        name: 'Filtr częstotliwości satelitów',
      }),
      '145825000',
    )
    await waitFor(() => {
      expect(satelliteRequests.at(-1)?.searchParams.get('freq_hz')).toBe(
        '145825000',
      )
    })
  })

  it('shows the not-yet-run empty state on every tab', async () => {
    const user = userEvent.setup()
    server.use(
      operatorsHandler(() => []),
      equipmentHandler(() => []),
      numberingHandler(() => []),
      satelliteHandler(() => []),
    )

    renderPage()

    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Urządzenia' }))
    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Numeracja' }))
    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Satelity' }))
    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()
  })

  it('is available to authenticated non-admin users', async () => {
    server.use(
      http.get('/api/v1/auth/me', () =>
        HttpResponse.json({
          user: { id: 'user-1', username: 'anna', role: 'user' },
        }),
      ),
      operatorsHandler(() => [makeOperator()]),
    )

    renderPage()

    expect(await screen.findByTestId('open-data-page')).toBeInTheDocument()
    expect(screen.queryByTestId('access-denied')).not.toBeInTheDocument()
    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
  })
})
