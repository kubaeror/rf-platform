import { act, fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderApp } from '@/test/render'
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
  Equipment,
  EquipmentStation,
  ExternalOperator,
  InfraSource,
  MaritimeContour,
  MaritimeFeature,
  MaritimeHabitat,
  NumberingPlan,
  SatelliteDetail,
  SatelliteSummary,
} from '@/types/api'
import { DAB_ATTRIBUTION } from '@/features/broadcast/dab'
import { DVB_ATTRIBUTION } from '@/features/broadcast/dvb'
import { LORAWAN_PENDING_TITLE } from '@/lib/lorawan'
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
const satelliteDetailRequests: URL[] = []
const detailRequests: URL[] = []
const atlasProbeRequests: URL[] = []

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
  satelliteDetailRequests.length = 0
  detailRequests.length = 0
  atlasProbeRequests.length = 0
})

afterEach(() => {
  vi.restoreAllMocks()
  vi.unstubAllGlobals()
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

function installMobileMatchMedia() {
  vi.stubGlobal(
    'matchMedia',
    vi.fn((query: string) => ({
      matches: query === '(max-width: 767px)',
      media: query,
      onchange: null,
      addEventListener: vi.fn(),
      removeEventListener: vi.fn(),
      addListener: vi.fn(),
      removeListener: vi.fn(),
      dispatchEvent: vi.fn(),
    })),
  )
}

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

function makeSatelliteDetail(
  overrides: Partial<SatelliteDetail> = {},
): SatelliteDetail {
  return {
    id: '33333333-3333-4333-8333-333333333333',
    norad_cat_id: 25544,
    name: 'ISS',
    alt_names: 'ZARYA, RS0ISS',
    status: 'IN_ORBIT',
    categories: ['active', 'amateur', 'stations'],
    launched: '1998-11-20',
    decayed: null,
    operator: 'NASA',
    countries: 'US,RU',
    website: 'https://example.test/iss',
    tle_epoch: '2026-12-03T14:29:06Z',
    tle_age_hours: 12.5,
    tle_license: 'USSF GP public data',
    tle_attribution: 'CelesTrak / Dr. T.S. Kelso',
    metadata_license: 'CC BY-SA 4.0',
    metadata_attribution: 'SatNOGS DB contributors / Libre Space Foundation',
    transponders: [],
    ...overrides,
  }
}

function satelliteHandler(getItems: () => SatelliteSummary[] = () => []) {
  return http.get('/api/v1/satellites', ({ request }) => {
    satelliteRequests.push(new URL(request.url))
    return HttpResponse.json(page(getItems()))
  })
}

function satelliteDetailHandler(
  getDetail: () => SatelliteDetail = () => makeSatelliteDetail(),
) {
  return http.get('/api/v1/satellites/:noradId', ({ request, params }) => {
    const url = new URL(request.url)
    satelliteDetailRequests.push(url)
    const detail = getDetail()
    if (String(params.noradId) !== String(detail.norad_cat_id)) {
      return HttpResponse.json(
        { error: { code: 'not_found', message: 'satellite not found' } },
        { status: 404 },
      )
    }
    return HttpResponse.json(detail)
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

function renderPage(route = '/open-data/operators') {
  return renderApp({ route })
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
  it('renders the operators section and navigates between sections', async () => {
    const user = userEvent.setup()
    server.use(
      operatorsHandler(() => [makeOperator()]),
      equipmentHandler(() => [makeEquipment()]),
      numberingHandler(() => [makePlan()]),
      satelliteHandler(() => [makeSatellite()]),
    )

    renderPage()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Dane otwarte' }),
    ).toBeInTheDocument()
    expect(screen.queryByRole('tablist')).not.toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Operatorzy' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
    expect(screen.getByText('5261040828')).toBeInTheDocument()
    expect(screen.getByText('PSTN, VOIP')).toBeInTheDocument()
    expect(screen.getByText(/CC0 1\.0/)).toBeInTheDocument()
    expect(
      screen.getByText(/Urząd Komunikacji Elektronicznej/),
    ).toBeInTheDocument()

    await user.click(await screen.findByRole('link', { name: 'Urządzenia' }))

    expect(await screen.findByText('ACME Radio')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Urządzenia' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(
      within(screen.getByTestId('open-data-equipment')).getByText(
        /CC BY 4\.0/,
      ),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('link', { name: 'Numeracja' }))

    expect(await screen.findByText('12(5,7)')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Numeracja' }),
    ).toHaveAttribute('aria-current', 'page')

    await user.click(screen.getByRole('link', { name: 'Satelity' }))

    expect(await screen.findByText('ISS')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Satelity' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(screen.getByText('25544')).toBeInTheDocument()
    expect(screen.getByText('Na orbicie')).toBeInTheDocument()
    expect(screen.getByText('Amatorski')).toBeInTheDocument()
    expect(screen.queryByText('amateur')).not.toBeInTheDocument()
    expect(screen.getByText(/CC BY-SA 4\.0/)).toBeInTheDocument()
  })

  it('opens the LoRaWAN section with the pending-permission banner', async () => {
    server.use(lorawanHandler())

    renderPage('/open-data/lorawan')

    expect(await screen.findByTestId('open-data-lorawan')).toBeInTheDocument()
    expect(
      await screen.findByText(/oczekuje na pisemną zgodę/i),
    ).toBeInTheDocument()
    expect(screen.getByText(LORAWAN_PENDING_TITLE)).toBeInTheDocument()
    expect(
      screen.queryByText('Pending data-reuse permission'),
    ).not.toBeInTheDocument()
    expect(
      screen.getAllByRole('heading', { level: 2 }),
    ).toHaveLength(1)
    expect(
      screen.getByRole('heading', { level: 2, name: 'LoRaWAN' }),
    ).toBeInTheDocument()
  })

  it('opens the air-quality section with GIOŚ attribution and stations', async () => {
    server.use(airQualitySummaryHandler(), airQualityHandler())

    renderPage('/open-data/air-quality')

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
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Jakość powietrza',
      }),
    ).toBeInTheDocument()
  })

  it('opens the Radiofonia DAB+ section with UKE sites and attribution', async () => {
    server.use(dabSummaryHandler(), dabSitesHandler(), dabNetworksHandler())

    renderPage('/open-data/dab')

    expect(await screen.findByTestId('open-data-dab')).toBeInTheDocument()
    expect(await screen.findByText('RTCN Warszawa')).toBeInTheDocument()
    expect(screen.getByText('DAB-42')).toBeInTheDocument()
    expect(screen.getByTestId('dab-provenance')).toHaveTextContent(
      DAB_ATTRIBUTION,
    )
    expect(screen.getByTestId('dab-summary')).toHaveTextContent('Stacje: 99')
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Radiofonia DAB+',
      }),
    ).toBeInTheDocument()
  })

  it('opens the Telewizja DVB-T section with UKE sites and attribution', async () => {
    server.use(dvbSummaryHandler(), dvbSitesHandler(), dvbNetworksHandler())

    renderPage('/open-data/dvb')

    expect(await screen.findByTestId('open-data-dvb')).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Telewizja DVB-T' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(await screen.findByText('TV-84')).toBeInTheDocument()
    expect(screen.getByTestId('dvb-provenance')).toHaveTextContent(
      DVB_ATTRIBUTION,
    )
    expect(screen.getByTestId('dvb-summary')).toHaveTextContent('Stacje: 629')
    expect(screen.queryByText(/5G/)).not.toBeInTheDocument()
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Telewizja DVB-T',
      }),
    ).toBeInTheDocument()
  })

  it('opens the Sieci amatorskie section with its three sections', async () => {
    const user = userEvent.setup()
    server.use(
      amateurNetworksHandler(),
      amateurTalkgroupsHandler(),
      amateurNodesHandler(),
      amateurReflectorsHandler(),
    )

    renderPage('/open-data/amateur')

    expect(
      await screen.findByRole('radio', { name: 'Talkgrupy' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(await screen.findByText('Poland')).toBeInTheDocument()
    expect(screen.getByTestId('amateur-attribution')).toHaveTextContent(
      AMATEUR_BRANDMEISTER_ATTRIBUTION,
    )
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Sieci amatorskie',
      }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Węzły' }))
    expect(await screen.findByText('SR5PZK')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Reflektory' }))
    expect(await screen.findByText('M17-PL1')).toBeInTheDocument()
    expect(screen.getByTestId('amateur-attribution')).toHaveTextContent(
      AMATEUR_M17_ATTRIBUTION,
    )
    expect(screen.getByTestId('amateur-pending-networks')).toHaveTextContent(
      AMATEUR_DVREF_PENDING,
    )
  })

  it('opens the Infrastruktura sieci section with Atlas probes and the pending PeeringDB note', async () => {
    server.use(atlasSourcesHandler(), atlasProbesHandler())

    renderPage('/open-data/atlas')

    expect(await screen.findByTestId('open-data-atlas')).toBeInTheDocument()
    expect(
      screen.getAllByRole('heading', { level: 2 }),
    ).toHaveLength(1)
    expect(
      screen.getByRole('heading', {
        level: 2,
        name: 'Infrastruktura sieci',
      }),
    ).toBeInTheDocument()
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

  it('links to the unified BTS catalog', async () => {
    renderPage()

    expect(
      await screen.findByRole('link', {
        name: 'BTS — stacje bazowe UKE i OpenCelliD',
      }),
    ).toHaveAttribute('href', '/bts')
    expect(
      screen.queryByRole('tab', { name: 'Sieć komórkowa' }),
    ).not.toBeInTheDocument()
  })

  it('opens the external links section without fetching any external source', async () => {
    const requests = [
      operatorRequests,
      equipmentRequests,
      numberingRequests,
      satelliteRequests,
      satelliteDetailRequests,
      detailRequests,
      atlasProbeRequests,
    ]
    const before = requests.map((list) => list.length)

    renderPage('/open-data/external')

    expect(
      await screen.findByRole('heading', { name: 'Linki zewnętrzne' }),
    ).toBeInTheDocument()
    expect(
      screen.getByRole('link', { name: 'Linki zewnętrzne' }),
    ).toHaveAttribute('aria-current', 'page')
    expect(screen.getAllByTestId('external-source-card')).toHaveLength(11)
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

  it('opens the Morze section with its sections, tables and attribution', async () => {
    const user = userEvent.setup()
    server.use(
      maritimeZonesHandler(),
      maritimePortsHandler(),
      maritimeFeaturesHandler(),
      maritimeBathymetryHandler(),
      maritimeHabitatsHandler(),
    )

    renderPage('/open-data/maritime')

    expect(await screen.findByTestId('open-data-maritime')).toBeInTheDocument()
    expect(
      screen.getByRole('radio', { name: 'Strefy i porty' }),
    ).toHaveAttribute('aria-checked', 'true')
    expect(
      await screen.findByText('Polska strefa ekonomiczna'),
    ).toBeInTheDocument()
    expect(screen.getByText('Port Gdańsk')).toBeInTheDocument()
    expect(screen.getByTestId('maritime-attribution')).toHaveTextContent(
      MARITIME_SIPAM_ATTRIBUTION,
    )
    expect(screen.getAllByRole('heading', { level: 2 })).toHaveLength(1)
    expect(
      screen.getByRole('heading', { level: 2, name: 'Morze' }),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Bezpieczeństwo' }))
    expect(await screen.findByText('Wrak testowy')).toBeInTheDocument()

    await user.click(screen.getByRole('radio', { name: 'Dno morskie' }))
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

    renderPage('/open-data/equipment')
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
    expect(within(drawer).getByText('Wysoka')).toBeInTheDocument()
    expect(
      within(drawer).getByText('UKE — rejestr urządzeń niezlicencjonowanych'),
    ).toBeInTheDocument()
    expect(
      within(drawer).queryByText('UKE_UNLICENSED_EQUIPMENT'),
    ).not.toBeInTheDocument()
    expect(
      within(drawer).getByRole('button', { name: 'Zamknij' }),
    ).toBeInTheDocument()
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

    renderPage('/open-data/numbering')

    expect(await screen.findByText('12(5,7)')).toBeInTheDocument()
    expect(screen.getByText('01')).toBeInTheDocument()

    await selectOption(
      user,
      'Filtr kategorii numeracji',
      'Telefonia stacjonarna',
    )

    await waitFor(() => {
      expect(numberingRequests.at(-1)?.searchParams.get('category')).toBe('PSTN')
      expect(numberingRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })
    expect(screen.getByText('12(5,7)')).toBeInTheDocument()
  })

  it('sends satellite name, category, status, and frequency filters', async () => {
    const user = userEvent.setup()
    server.use(satelliteHandler(() => [makeSatellite()]))

    renderPage('/open-data/satellites')

    await user.type(
      await screen.findByRole('searchbox', { name: 'Szukaj satelity' }),
      'ISS',
    )
    await waitFor(() => {
      expect(satelliteRequests.at(-1)?.searchParams.get('q')).toBe('ISS')
      expect(satelliteRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await selectOption(user, 'Filtr kategorii satelitów', 'Amatorski')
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

  it('opens satellite details from ?sat=, closes back to the preserved list URL, and canonicalizes bad sat params', async () => {
    const user = userEvent.setup()
    server.use(
      satelliteHandler(() => [makeSatellite()]),
      satelliteDetailHandler(),
    )

    const { router } = renderPage('/open-data/satellites?q=ISS&sat=25544')

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'ISS' }),
    ).toBeInTheDocument()
    expect(satelliteDetailRequests.at(-1)?.pathname).toBe(
      '/api/v1/satellites/25544',
    )
    expect(await screen.findByText('25544')).toBeInTheDocument()

    await user.click(within(drawer).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ISS')
    })
    expect(screen.queryByTestId('satellite-detail-drawer')).not.toBeInTheDocument()
  })

  it('closes the selected satellite drawer and clears ?sat on Escape', async () => {
    const user = userEvent.setup()
    server.use(
      satelliteHandler(() => [makeSatellite()]),
      satelliteDetailHandler(),
    )

    const { router } = renderPage('/open-data/satellites?q=ISS&sat=25544')

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'ISS' }),
    ).toBeInTheDocument()

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ISS')
    })
    expect(
      screen.queryByTestId('satellite-detail-drawer'),
    ).not.toBeInTheDocument()
  })

  it('opens satellite details from the row and the Szczegóły button', async () => {
    const user = userEvent.setup()
    server.use(
      satelliteHandler(() => [makeSatellite()]),
      satelliteDetailHandler(),
    )

    const { router } = renderPage('/open-data/satellites?q=ISS')
    const name = await screen.findByText('ISS')

    await user.click(name)
    const drawer = await screen.findByTestId('satellite-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { name: 'ISS' }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ISS&sat=25544')
    })

    await user.click(within(drawer).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByTestId('satellite-detail-drawer')).not.toBeInTheDocument()
    })

    const row = screen.getByText('ISS').closest('tr, li')
    expect(row).not.toBeNull()
    await user.click(
      within(row as HTMLElement).getByRole('button', { name: 'Szczegóły' }),
    )
    expect(await screen.findByTestId('satellite-detail-drawer')).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=ISS&sat=25544')
    })
  })

  it('drops an invalid sat param and never fetches satellite details', async () => {
    server.use(
      satelliteHandler(() => [makeSatellite()]),
      satelliteDetailHandler(),
    )

    const { router } = renderPage('/open-data/satellites?sat=abc')

    expect(await screen.findByText('ISS')).toBeInTheDocument()
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(screen.queryByTestId('satellite-detail-drawer')).not.toBeInTheDocument()
    expect(satelliteDetailRequests).toHaveLength(0)
  })

  it('shows the not-yet-run empty state on the first-group sections', async () => {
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

    await user.click(screen.getByRole('link', { name: 'Urządzenia' }))
    await waitFor(() => {
      expect(
        screen.getByRole('link', { name: 'Urządzenia' }),
      ).toHaveAttribute('aria-current', 'page')
    })
    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('link', { name: 'Numeracja' }))
    await waitFor(() => {
      expect(
        screen.getByRole('link', { name: 'Numeracja' }),
      ).toHaveAttribute('aria-current', 'page')
    })
    expect(
      await screen.findByText(/worker nie uruchomił się jeszcze/i),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('link', { name: 'Satelity' }))
    await waitFor(() => {
      expect(
        screen.getByRole('link', { name: 'Satelity' }),
      ).toHaveAttribute('aria-current', 'page')
    })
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

  it('restores filters and page from the URL and follows back navigation', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/v1/external-operators', ({ request }) => {
        const url = new URL(request.url)
        operatorRequests.push(url)
        return HttpResponse.json({
          items: [makeOperator()],
          total: 120,
          limit: 50,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )

    const { router } = renderPage(
      '/open-data/operators?q=Orange+Polska&status=active&page=2',
    )

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj operatora',
    })
    expect(searchbox).toHaveValue('Orange Polska')
    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
    await waitFor(() => {
      expect(operatorRequests.at(-1)?.searchParams.get('q')).toBe(
        'Orange Polska',
      )
      expect(operatorRequests.at(-1)?.searchParams.get('status')).toBe(
        'active',
      )
      expect(operatorRequests.at(-1)?.searchParams.get('offset')).toBe('50')
    })

    await selectOption(user, 'Filtr statusu operatora', 'Usunięty')

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=Orange+Polska&status=removed',
      )
    })
    await waitFor(() => {
      expect(operatorRequests.at(-1)?.searchParams.get('status')).toBe(
        'removed',
      )
      expect(operatorRequests.at(-1)?.searchParams.get('offset')).toBe('0')
    })

    await act(async () => {
      await router.navigate(-1)
    })

    await waitFor(() => {
      expect(router.state.location.search).toBe(
        '?q=Orange+Polska&status=active&page=2',
      )
    })
    expect(
      await screen.findByRole('searchbox', { name: 'Szukaj operatora' }),
    ).toHaveValue('Orange Polska')
    expect(await screen.findByText('Strona 2 z 3')).toBeInTheDocument()
  })

  it('keeps the raw search draft while typing and commits a trimmed query after debounce', async () => {
    server.use(operatorsHandler(() => [makeOperator()]))
    const { router } = renderPage()

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj operatora',
    })

    fireEvent.change(searchbox, { target: { value: 'Orange ' } })

    expect(searchbox).toHaveValue('Orange ')
    expect(router.state.location.search).toBe('')

    await waitFor(() => {
      expect(router.state.location.search).toBe('?q=Orange')
    })
    expect(searchbox).toHaveValue('Orange ')
    await waitFor(() => {
      expect(operatorRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
    })
  })

  it('keeps a pending sibling draft when another debounced field commits first', async () => {
    server.use(numberingHandler(() => [makePlan()]))
    const { router } = renderPage('/open-data/numbering')

    const provider = await screen.findByRole('searchbox', {
      name: 'Szukaj dostawcy numeracji',
    })
    const zone = screen.getByRole('searchbox', {
      name: 'Szukaj strefy numeracji',
    })

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(provider, { target: { value: 'Orange' } })
      await act(async () => {
        await vi.advanceTimersByTimeAsync(150)
      })
      expect(provider).toHaveValue('Orange')

      fireEvent.change(zone, { target: { value: 'Strefa 2' } })
      expect(zone).toHaveValue('Strefa 2')

      // The provider debounce fires while the zone draft is still inside its
      // 250ms window. The sibling PUSH navigation must not cancel the zone.
      await act(async () => {
        await vi.advanceTimersByTimeAsync(100)
      })
      expect(router.state.location.search).toBe('?provider=Orange')
      expect(provider).toHaveValue('Orange')
      expect(zone).toHaveValue('Strefa 2')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(150)
      })
      expect(router.state.location.search).toBe(
        '?provider=Orange&zone=Strefa+2',
      )
      expect(provider).toHaveValue('Orange')
      expect(zone).toHaveValue('Strefa 2')
    } finally {
      vi.useRealTimers()
    }
  })

  it('cancels a pending debounce and resets the draft when back changes other params with the same q', async () => {
    server.use(operatorsHandler(() => [makeOperator()]))
    const { router } = renderPage('/open-data/operators?q=Orange')

    const searchbox = await screen.findByRole('searchbox', {
      name: 'Szukaj operatora',
    })
    await screen.findByText('Orange Polska')
    expect(searchbox).toHaveValue('Orange')

    await act(async () => {
      await router.navigate('/open-data/operators?q=Orange&status=removed')
    })
    expect(router.state.location.search).toBe(
      '?q=Orange&status=removed',
    )

    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    try {
      fireEvent.change(searchbox, { target: { value: 'OrangeX' } })
      expect(searchbox).toHaveValue('OrangeX')

      await act(async () => {
        await router.navigate(-1)
      })

      expect(router.state.location.search).toBe('?q=Orange')
      expect(searchbox).toHaveValue('Orange')

      await act(async () => {
        await vi.advanceTimersByTimeAsync(300)
      })

      expect(searchbox).toHaveValue('Orange')
      expect(router.state.location.search).toBe('?q=Orange')
      expect(
        operatorRequests.some(
          (url) => url.searchParams.get('q') === 'OrangeX',
        ),
      ).toBe(false)
      expect(operatorRequests.at(-1)?.searchParams.get('q')).toBe('Orange')
    } finally {
      vi.useRealTimers()
    }
  })

  it('drops invalid params and canonicalizes the section URL with replace', async () => {
    server.use(operatorsHandler(() => [makeOperator()]))
    const { router } = renderPage(
      '/open-data/operators?status=bogus&page=0&q=%20&extra=1',
    )

    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj operatora' }),
    ).toHaveValue('')
    await waitFor(() => {
      expect(router.state.location.search).toBe('')
    })
    expect(operatorRequests.at(-1)?.searchParams.get('status')).toBeNull()
    expect(operatorRequests.at(-1)?.searchParams.get('q')).toBeNull()
    expect(operatorRequests.at(-1)?.searchParams.get('offset')).toBe('0')
  })

  it('clears search, filters and page back to the canonical section URL', async () => {
    const user = userEvent.setup()
    server.use(
      http.get('/api/v1/external-operators', ({ request }) => {
        const url = new URL(request.url)
        operatorRequests.push(url)
        return HttpResponse.json({
          items: [makeOperator()],
          total: 120,
          limit: 50,
          offset: Number(url.searchParams.get('offset') ?? 0),
        })
      }),
    )
    const { router } = renderPage(
      '/open-data/operators?q=Orange&status=active&page=2',
    )

    await screen.findByText('Orange Polska')
    await user.click(screen.getByRole('button', { name: 'Wyczyść filtry' }))

    await waitFor(() => {
      expect(router.state.location.search).toBe('')
      const url = operatorRequests.at(-1)
      expect(url?.searchParams.get('q')).toBeNull()
      expect(url?.searchParams.get('status')).toBeNull()
      expect(url?.searchParams.get('offset')).toBe('0')
    })
    expect(
      screen.getByRole('searchbox', { name: 'Szukaj operatora' }),
    ).toHaveValue('')
    expect(await screen.findByText('Strona 1 z 3')).toBeInTheDocument()
  })

  it('summarizes legal form and services/networks without rendering JSON', async () => {
    server.use(
      operatorsHandler(() => [
        makeOperator({
          legal_form: '{"nazwa":"spółka akcyjna","kod":"SA"}',
          services: { PSTN: true, VOIP: false },
          networks: [{ label: 'Sieć stacjonarna' }],
        }),
      ]),
    )

    renderPage()

    expect(await screen.findByText('spółka akcyjna')).toBeInTheDocument()
    const table = screen.getByTestId('operators-table')
    expect(table).toHaveTextContent('PSTN')
    expect(table).toHaveTextContent('Sieć stacjonarna')
    const text = table.textContent ?? ''
    for (const token of ['{', '}', '[', ']', '"']) {
      expect(text).not.toContain(token)
    }
  })

  it('translates numbering category, zone and service codes', async () => {
    server.use(
      numberingHandler(() => [
        makePlan({
          category: 'PSTN',
          zone_name: null,
          zone_ab: '2',
          zone_symbol: 'Z2',
          service_description: null,
          service_code: 'S1',
        }),
      ]),
    )

    renderPage('/open-data/numbering')

    expect(await screen.findByText('Telefonia stacjonarna')).toBeInTheDocument()
    expect(screen.getByText('Strefa 2')).toBeInTheDocument()
    expect(screen.getByText('Usługa telefoniczna')).toBeInTheDocument()
    expect(screen.queryByText('PSTN')).not.toBeInTheDocument()
    expect(screen.queryByText('S1')).not.toBeInTheDocument()
  })


  it('shows an exclusive error state without empty results or pagination', async () => {
    server.use(
      http.get('/api/v1/external-operators', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderPage()

    const alert = await screen.findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(screen.queryByText(/worker nie uruchomił się jeszcze/i)).not.toBeInTheDocument()
    expect(
      screen.queryByRole('navigation', { name: 'Paginacja' }),
    ).not.toBeInTheDocument()
    expect(screen.queryByTestId('operators-table')).not.toBeInTheDocument()
  })

  it('keeps equipment facts visible when the secondary stations query fails', async () => {
    const user = userEvent.setup()
    server.use(
      equipmentHandler(() => [makeEquipment()]),
      http.get('/api/v1/equipment/:id', () =>
        HttpResponse.json(
          { error: { code: 'internal', message: 'boom' } },
          { status: 500 },
        ),
      ),
    )

    renderPage('/open-data/equipment')
    await user.click(
      await screen.findByRole('button', {
        name: 'Szczegóły urządzenia ACME Radio',
      }),
    )

    const drawer = await screen.findByTestId('equipment-detail-drawer')
    expect(within(drawer).getAllByText('ACME Radio').length).toBeGreaterThan(0)
    const alert = await within(drawer).findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    expect(
      within(drawer).queryByText('Brak stacji w tym wpisie.'),
    ).not.toBeInTheDocument()
  })


  it('renders the first-group lists as mobile cards below 768px', async () => {
    installMobileMatchMedia()
    server.use(operatorsHandler(() => [makeOperator()]))

    renderPage()

    expect(await screen.findByText('Orange Polska')).toBeInTheDocument()
    expect(
      document.querySelector('[data-slot="data-table-cards"]'),
    ).not.toBeNull()
    expect(screen.queryByRole('table')).not.toBeInTheDocument()
  })

})
