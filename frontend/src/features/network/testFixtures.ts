import type {
  CityConnectivityResponse,
  NetworkAnalyticsResponse,
  NetworkBackboneAnalyticsResponse,
  NetworkBandwidthAnalyticsResponse,
  NetworkChangeEventSummary,
  NetworkCityBoundarySummary,
  NetworkCoverageAnalyticsResponse,
  NetworkCoverageCountryStats,
  NetworkCoveragePackSummary,
  NetworkCoverageSourceStats,
  NetworkCoverageTechStats,
  NetworkCoverageUnitSummary,
  NetworkAsnDetail,
  NetworkAsnIxpPresence,
  NetworkAsnSummary,
  NetworkCityDetail,
  NetworkCitySummary,
  NetworkFacilityContext,
  NetworkFacilityDetail,
  NetworkFacilityEnergy,
  NetworkFacilitySummary,
  NetworkIxpTrafficResponse,
  NetworkIxpTrafficSummary,
  NetworkIxpSummary,
  NetworkLandingPointSummary,
  NetworkOperatorSummary,
  NetworkOutageEventSummary,
  NetworkOutagesAnalyticsResponse,
  NetworkPath,
  NetworkPathSearchResponse,
  NetworkPathSegment,
  NetworkPeeringEdgeSummary,
  NetworkPrefixSummary,
  NetworkRouteDetail,
  NetworkRouteSegmentSummary,
  NetworkRouteSummary,
  NetworkResilienceResponse,
  NetworkRoutingAnalyticsResponse,
  NetworkSource,
  NetworkTrendPoint,
  NetworkTrendSeries,
  NetworkTrendsResponse,
  NetworkWatchlistItem,
  WatchdogSummary,
} from '@/types/api'

import {
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  HISTORY_NOTICE,
  IXP_TRAFFIC_PENDING_NOTE,
  OONI_ANOMALY_NOTE,
  PATH_LOGICAL_NOTICE,
  RESILIENCE_LOGICAL_NOTICE,
  PCH_TRAFFIC_UNIT_NOTE,
} from './network'

export function makeNetworkSource(
  overrides: Partial<NetworkSource> = {},
): NetworkSource {
  return {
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
    ...overrides,
  }
}

export const GEONAMES_SOURCE = makeNetworkSource()

export const GHSL_SOURCE = makeNetworkSource({
  key: 'GHSL_UCDB',
  name: 'GHSL UCDB',
  license: 'CC BY 4.0',
  attribution:
    '© European Union, Joint Research Centre — GHSL Urban Centre Database R2024A (CC BY 4.0)',
  terms_url: 'https://ghsl.jrc.ec.europa.eu/ghs_ucdb_2024.php',
  data_freshness: 'YEARLY',
  record_count: 400,
})

export const GISCO_SOURCE = makeNetworkSource({
  key: 'EUROSTAT_GISCO',
  name: 'Eurostat GISCO',
  license:
    'Eurostat/GISCO non-commercial use (© EuroGeographics for the administrative boundaries)',
  attribution:
    '© EuroGeographics for the administrative boundaries; Eurostat/GISCO',
  terms_url:
    'https://ec.europa.eu/eurostat/web/gisco/geodata/statistical-units',
  data_freshness: 'YEARLY',
  record_count: 200,
})

export const PEERINGDB_SOURCE = makeNetworkSource({
  key: 'PEERINGDB',
  name: 'PeeringDB',
  license:
    'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
  attribution: 'PeeringDB',
  terms_url: 'https://www.peeringdb.com/aup',
  data_freshness: 'DAILY',
  record_count: 50,
})

export const OSM_SOURCE = makeNetworkSource({
  key: 'OSM',
  name: 'OpenStreetMap',
  license: 'ODbL',
  attribution: '© OpenStreetMap contributors',
  terms_url: 'https://www.openstreetmap.org/copyright',
  record_count: 800,
})

export const WIKIDATA_SOURCE = makeNetworkSource({
  key: 'WIKIDATA',
  name: 'Wikidata',
  license: 'CC0 1.0',
  attribution: 'Wikidata (https://www.wikidata.org/)',
  terms_url: 'https://www.wikidata.org/wiki/Wikidata:Licensing',
  record_count: 30,
})

export const EMODNET_SOURCE = makeNetworkSource({
  key: 'EMODNET_HA',
  name: 'EMODnet Human Activities',
  license: 'CC BY 4.0',
  attribution: 'EMODnet Human Activities',
  terms_url: 'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
  record_count: 320,
})

export const WORLD_BANK_SOURCE = makeNetworkSource({
  key: 'WORLD_BANK_BANDWIDTH',
  name: 'World Bank Open Data (ITU)',
  license: 'CC BY 4.0',
  attribution: 'International Telecommunication Union (ITU) via World Bank Open Data (CC BY 4.0)',
  terms_url: 'https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets',
  data_freshness: 'YEARLY',
  record_count: 80,
})

export const ITU_DATAHUB_SOURCE = makeNetworkSource({
  key: 'ITU_DATAHUB_BANDWIDTH',
  name: 'ITU DataHub bandwidth indicators',
  license: 'CC BY-NC-SA 3.0 IGO',
  attribution: 'International Telecommunication Union, ITU DataHub, https://datahub.itu.int/ (CC BY-NC-SA 3.0 IGO)',
  terms_url: 'https://datahub.itu.int/about/',
  data_freshness: 'YEARLY',
  record_count: 120,
})

export const MLAB_SOURCE = makeNetworkSource({
  key: 'MLAB_NDT',
  name: 'M-Lab NDT',
  license: 'CC0 1.0',
  attribution: 'The M-Lab NDT Dataset',
  terms_url: 'https://www.measurementlab.net/data/ndt/',
  data_freshness: 'WEEKLY',
  record_count: 50,
})

export const OOKLA_SOURCE = makeNetworkSource({
  key: 'OOKLA_OPEN',
  name: 'Speedtest by Ookla',
  license: 'CC BY-NC-SA 4.0',
  attribution: 'Speedtest by Ookla Global Fixed and Mobile Network Performance Map Tiles (CC BY-NC-SA 4.0)',
  terms_url: 'https://github.com/teamookla/ookla-open-data',
  data_freshness: 'QUARTERLY',
  record_count: 30,
})

export const OPEN_FIBRE_SOURCE = makeNetworkSource({
  key: 'OPEN_FIBRE_DATA',
  name: 'Open Fibre Data Standard',
  license: 'Per-dataset licence — verify before enabling',
  attribution: 'Open Fibre Data Standard publishers',
  terms_url: 'https://standard.ofds.info/en/latest/',
  enabled: false,
  license_status: 'pending',
  consent_required: false,
  data_freshness: 'UNKNOWN',
  last_success_at: null,
  record_count: 0,
  data_available: false,
})

export const FUTURE_SOURCE = makeNetworkSource({
  key: 'FUTURE_SOURCE',
  name: 'Future research source',
  license: 'Research licence pending',
  attribution: 'Future source',
  terms_url: 'https://example.test/future-terms',
  enabled: false,
  license_status: 'pending',
  consent_required: true,
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export function makeCitySummary(
  overrides: Partial<NetworkCitySummary> = {},
): NetworkCitySummary {
  return {
    id: 1,
    city_key: 'pl:warszawa-1',
    name: 'Warszawa',
    country_code: 'PL',
    lat: 52.2297,
    lon: 21.0122,
    population: 1_860_281,
    population_year: 2024,
    timezone: 'Europe/Warsaw',
    facility_count: 12,
    ixp_count: 3,
    operator_count: 21,
    boundary_count: 2,
    declared_ixp_speed_mbps: 140_000,
    declared_ixp_port_count: 2,
    sources: ['GEONAMES', 'OSM', 'PEERINGDB'],
    active: true,
    ...overrides,
  }
}

export function makeBoundary(
  overrides: Partial<NetworkCityBoundarySummary> = {},
): NetworkCityBoundarySummary {
  return {
    id: 10,
    name: 'Warszawa — granica administracyjna',
    boundary_type: 'ADMIN',
    country_code: 'PL',
    admin_code: '1465',
    nuts_code: 'PL911',
    lau_code: 'PL911',
    teryt_code: '146501',
    population: 1_860_281,
    area_km2: 517.24,
    source_key: 'EUROSTAT_GISCO',
    ...overrides,
  }
}

export function makeFacility(
  overrides: Partial<NetworkFacilitySummary> = {},
): NetworkFacilitySummary {
  return {
    id: 100,
    name: 'Test Data Center A',
    operator_name: 'Test Operator',
    city_id: 1,
    city_name: 'Warszawa',
    country_code: 'PL',
    facility_type: 'DATACENTER',
    status: 'ACTIVE',
    location_precision: 'EXACT_PUBLIC',
    lat: 52.23,
    lon: 21.01,
    net_count: 30,
    ix_count: 2,
    carrier_count: 5,
    declared_ixp_speed_mbps: 140_000,
    operational_ixp_speed_mbps: 100_000,
    declared_ixp_port_count: 2,
    source_key: 'PEERINGDB',
    fetched_at: '2026-12-01T03:00:00Z',
    ...overrides,
  }
}

export function makeFacilityEnergy(
  overrides: Partial<NetworkFacilityEnergy> = {},
): NetworkFacilityEnergy {
  return {
    metric: 'PUE',
    value: 1.4,
    unit: 'ratio',
    period_year: 2024,
    provenance: 'SOURCE',
    source_key: 'TEST_ENERGY_DISCLOSURE',
    source_url: 'https://example.test/disclosures/test-facility-pue-2024',
    ...overrides,
  }
}

export function makeFacilityContext(
  overrides: Partial<NetworkFacilityContext> = {},
): NetworkFacilityContext {
  return {
    context_type: 'GRID_PROXIMITY',
    value: 1.2,
    unit: 'km',
    period_year: 2024,
    provenance: 'DERIVED',
    source_key: 'OSM',
    ...overrides,
  }
}

export function makeFacilityDetail(
  overrides: Partial<NetworkFacilityDetail> = {},
): NetworkFacilityDetail {
  const facility = overrides.facility ?? makeFacility()
  return {
    facility,
    energy: [
      makeFacilityEnergy(),
      makeFacilityEnergy({
        metric: 'IT_POWER_KW',
        value: 500,
        unit: 'kW',
        provenance: 'SELF_REPORTED',
        source_url: null,
      }),
      makeFacilityEnergy({
        metric: 'WUE_L_PER_KWH',
        value: 1.8,
        unit: 'L/kWh',
        provenance: 'OPERATOR_DISCLOSURE',
        source_url: null,
      }),
    ],
    context: [
      makeFacilityContext(),
      makeFacilityContext({
        context_type: 'POWER_PLANT_PROXIMITY',
        value: 8.4,
        unit: 'km',
        period_year: 2021,
        provenance: 'DERIVED',
        source_key: 'WRI_POWER_PLANTS',
      }),
      makeFacilityContext({
        context_type: 'WATER_RISK',
        value: 2.1,
        unit: 'score',
        period_year: 2024,
        provenance: 'SOURCE',
        source_key: 'WRI_AQUEDUCT',
      }),
      makeFacilityContext({
        context_type: 'SOLAR_PVOUT',
        value: 3.2,
        unit: 'kWh/kWp/day',
        period_year: 2024,
        provenance: 'SOURCE',
        source_key: 'GLOBAL_SOLAR_ATLAS',
      }),
      makeFacilityContext({
        context_type: 'WIND_POWER_DENSITY',
        value: 420,
        unit: 'W/m2',
        period_year: 2024,
        provenance: 'SOURCE',
        source_key: 'GLOBAL_WIND_ATLAS',
      }),
    ],
    attributions: [
      {
        source_key: 'GLOBAL_SOLAR_ATLAS',
        license:
          'CC BY 4.0 (World Bank/Solargis with mandatory World Bank terms and attribution)',
        attribution:
          'Data/information/map obtained from the Global Solar Atlas 2.0 (Solargis s.r.o. for World Bank Group/ESMAP, CC BY 4.0)',
        terms_url: 'https://globalsolaratlas.info/support/terms-of-use',
      },
      {
        source_key: 'GLOBAL_WIND_ATLAS',
        license: 'CC BY 4.0 (DTU/World Bank)',
        attribution:
          'Data/information/map obtained from the Global Wind Atlas 4.0 (DTU Wind and Energy Systems/World Bank Group/ESMAP, CC BY 4.0)',
        terms_url: 'https://globalwindatlas.info/en/about/TermsOfUse',
      },
      {
        source_key: 'OSM',
        license: 'ODbL',
        attribution: '© OpenStreetMap contributors',
        terms_url: 'https://www.openstreetmap.org/copyright',
      },
      {
        source_key: 'PEERINGDB',
        license:
          'PeeringDB Acceptable Use Policy (Internet research and analysis, non-commercial)',
        attribution: 'PeeringDB',
        terms_url: 'https://www.peeringdb.com/aup',
      },
      {
        source_key: 'TEST_ENERGY_DISCLOSURE',
        license: 'CC BY 4.0 (synthetic fixture)',
        attribution:
          'Synthetic energy disclosure for fixture tests — dane wyłącznie testowe',
        terms_url: 'https://example.test/energy/terms',
      },
      {
        source_key: 'WRI_AQUEDUCT',
        license: 'CC BY 4.0',
        attribution:
          'Source: WRI Aqueduct 4.0 (World Resources Institute, CC BY 4.0)',
        terms_url: 'https://www.wri.org/aqueduct/faq',
      },
      {
        source_key: 'WRI_POWER_PLANTS',
        license: 'CC BY 4.0',
        attribution:
          'Global Energy Observatory, Google, KTH Royal Institute of Technology in Stockholm, Enipedia, World Resources Institute. 2021. Global Power Plant Database v1.3.0 (CC BY 4.0)',
        terms_url:
          'https://datasets.wri.org/datasets/global-power-plant-database',
      },
    ],
    notices: [
      'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.',
      'Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.',
    ],
    ...overrides,
  }
}

export function makeIxp(
  overrides: Partial<NetworkIxpSummary> = {},
): NetworkIxpSummary {
  return {
    id: 200,
    name: 'TEST-IX-A',
    operator_name: 'Test IX Operator',
    city_id: 1,
    city_name: 'Warszawa',
    country_code: 'PL',
    status: 'ACTIVE',
    location_precision: 'CITY',
    lat: 52.2297,
    lon: 21.0122,
    net_count: 120,
    fac_count: 4,
    declared_speed_mbps: 140_000,
    operational_speed_mbps: 100_000,
    declared_port_count: 2,
    operational_port_count: 1,
    rs_peer_port_count: 1,
    source_key: 'PEERINGDB',
    fetched_at: '2026-12-01T03:00:00Z',
    ...overrides,
  }
}

export function makeOperator(
  overrides: Partial<NetworkOperatorSummary> = {},
): NetworkOperatorSummary {
  return {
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
    declared_ixp_speed_mbps: 140_000,
    source_key: 'PEERINGDB',
    ...overrides,
  }
}

export function makeCityDetail(
  overrides: Partial<NetworkCityDetail> = {},
): NetworkCityDetail {
  const city = overrides.city ?? makeCitySummary()
  return {
    city,
    boundaries: [makeBoundary()],
    facilities: [makeFacility()],
    ixps: [makeIxp()],
    operators: [makeOperator()],
    sources: city.sources,
    ...overrides,
  }
}

export function makeAnalytics(
  overrides: Partial<NetworkAnalyticsResponse> = {},
): NetworkAnalyticsResponse {
  const city = makeCitySummary()
  return {
    generated_at: '2026-12-01T03:00:00Z',
    gated: false,
    totals: {
      cities: 10,
      boundaries: 8,
      facilities: 25,
      ixps: 6,
      operators: 40,
      facility_operators: 15,
      ixp_members: 90,
      declared_ixp_speed_mbps: 140_000,
      operational_ixp_speed_mbps: 100_000,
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
        cities: 10,
        boundaries: 8,
        facilities: 25,
        ixps: 6,
        operators: 40,
        declared_ixp_speed_mbps: 140_000,
      },
    ],
    top_cities: [city],
    by_source: [
      {
        source_key: 'GEONAMES',
        record_count: 1200,
        data_available: true,
        stale: false,
      },
    ],
    freshness: [GEONAMES_SOURCE, PEERINGDB_SOURCE],
    ...overrides,
  }
}

export function makeRoute(
  overrides: Partial<NetworkRouteSummary> = {},
): NetworkRouteSummary {
  return {
    id: 31,
    source_key: 'OSM',
    external_id: 'osm:relation/31',
    name: 'Test Fiber A–B',
    route_type: 'TERRESTRIAL_FIBER',
    status: 'ACTIVE',
    cross_border: true,
    owners: ['Test Operator A', 'Test Operator B'],
    length_km: 123.4,
    capacity_gbps: 1.2,
    fiber_pairs: 48,
    rfs_year: 2022,
    confidence: 'MEDIUM',
    has_approximate_segments: false,
    segment_count: 2,
    landing_count: 0,
    active: true,
    ...overrides,
  }
}

export function makeRouteSegment(
  overrides: Partial<NetworkRouteSegmentSummary> = {},
): NetworkRouteSegmentSummary {
  return {
    id: 501,
    external_id: 'osm:way/501:0',
    from_city_id: 1,
    from_city_name: 'Warszawa',
    to_city_id: 2,
    to_city_name: 'Kraków',
    from_landing_id: null,
    from_landing_name: null,
    to_landing_id: null,
    to_landing_name: null,
    from_country_code: 'PL',
    to_country_code: 'DE',
    geometry_kind: 'SOURCE_GEOMETRY',
    is_approximate: false,
    confidence: 'MEDIUM',
    geometry: { type: 'LineString', coordinates: [[21, 52], [19, 50]] },
    ...overrides,
  }
}

export function makeLanding(
  overrides: Partial<NetworkLandingPointSummary> = {},
): NetworkLandingPointSummary {
  return {
    id: 41,
    name: 'Test Landing A',
    scope: 'EUROPE',
    city_id: 1,
    city_name: 'Warszawa',
    country_code: 'PL',
    external_country_code: null,
    external_country_name: null,
    location_precision: 'EXACT_PUBLIC',
    status: 'ACTIVE',
    lat: 52.23,
    lon: 21.01,
    source_key: 'OSM',
    ...overrides,
  }
}

export function makeRouteDetail(
  overrides: Partial<NetworkRouteDetail> = {},
): NetworkRouteDetail {
  const route = overrides.route ?? makeRoute()
  return {
    route,
    segments: [makeRouteSegment()],
    landings: [makeLanding()],
    attribution: {
      source_key: route.source_key,
      license: 'ODbL',
      attribution: '© OpenStreetMap contributors',
      terms_url: 'https://www.openstreetmap.org/copyright',
    },
    ...overrides,
  }
}

export function makeCityConnectivity(
  overrides: Partial<CityConnectivityResponse> = {},
): CityConnectivityResponse {
  return {
    city_id: 1,
    routes: [
      {
        segment_id: 501,
        route_id: 31,
        route_name: 'Test Cable 1',
        route_type: 'SUBMARINE_CABLE',
        status: 'ACTIVE',
        cross_border: true,
        is_approximate: false,
        geometry_kind: 'SOURCE_GEOMETRY',
        confidence: 'MEDIUM',
        other_city_id: 2,
        other_city_name: 'Kraków',
        other_country_code: 'PL',
        other_landing_id: null,
        other_landing_name: null,
      },
    ],
    ...overrides,
  }
}

export function makeBackboneAnalytics(
  overrides: Partial<NetworkBackboneAnalyticsResponse> = {},
): NetworkBackboneAnalyticsResponse {
  return {
    generated_at: '2026-12-01T03:00:00Z',
    gated: false,
    totals: {
      routes: 12,
      active_routes: 10,
      cross_border_routes: 6,
      submarine_cables: 4,
      terrestrial_fiber: 8,
      landing_points: 9,
      segments: 20,
      approximate_segments: 3,
    },
    known_length_km: 1234.5,
    by_country: [
      {
        country_code: 'PL',
        country_name_pl: 'Polska',
        routes: 8,
        submarine_cables: 2,
        cross_border_routes: 5,
        landings: 4,
      },
    ],
    by_status: [
      { status: 'ACTIVE', routes: 10 },
      { status: 'UNDER_CONSTRUCTION', routes: 2 },
    ],
    by_type: [
      {
        route_type: 'TERRESTRIAL_FIBER',
        routes: 8,
        known_length_km: 1000.5,
      },
      { route_type: 'SUBMARINE_CABLE', routes: 4, known_length_km: null },
    ],
    top_owners: [{ owner: 'Test Operator A', routes: 5 }],
    by_source: [
      { source_key: 'OSM', routes: 8, landings: 5, data_available: true },
    ],
    freshness: [OSM_SOURCE, WIKIDATA_SOURCE],
    ...overrides,
  }
}

export function makeBandwidthAnalytics(
  overrides: Partial<NetworkBandwidthAnalyticsResponse> = {},
): NetworkBandwidthAnalyticsResponse {
  return {
    generated_at: '2026-12-01T03:00:00Z',
    gated: false,
    declared_ixp_available: true,
    country_bandwidth_available: true,
    measured_available: true,
    declared_ixp: {
      total_declared_speed_mbps: 140_000,
      total_operational_speed_mbps: 100_000,
      total_declared_port_count: 2,
      total_operational_port_count: 1,
      ixp_count: 1,
      top_ixps: [
        {
          ixp_id: 200,
          name: 'TEST-IX-A',
          city_name: 'Warszawa',
          country_code: 'PL',
          declared_speed_mbps: 140_000,
          operational_speed_mbps: 100_000,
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
        city_name: 'Warszawa',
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
        city_id: null,
        city_name: 'Testburg',
        operator_id: null,
        operator_name: 'Test ISP',
        network_kind: 'FIXED',
        period_start: '2026-01-01',
        period_end: '2026-03-31',
        sample_count: 500,
        median_download_mbps: 850,
        median_upload_mbps: 200,
        median_latency_ms: 12,
      },
    ],
    by_source: [
      { source_key: 'PEERINGDB', records: 2, data_available: true },
      { source_key: 'WORLD_BANK_BANDWIDTH', records: 80, data_available: true },
      { source_key: 'ITU_DATAHUB_BANDWIDTH', records: 120, data_available: true },
      { source_key: 'MLAB_NDT', records: 50, data_available: true },
      { source_key: 'OOKLA_OPEN', records: 30, data_available: true },
    ],
    freshness: [
      PEERINGDB_SOURCE,
      WORLD_BANK_SOURCE,
      ITU_DATAHUB_SOURCE,
      MLAB_SOURCE,
      OOKLA_SOURCE,
    ],
    ...overrides,
  }
}

export const ROUTEVIEWS_SOURCE = makeNetworkSource({
  key: 'ROUTEVIEWS',
  name: 'RouteViews BGP observations',
  license: 'CC BY 4.0',
  attribution: 'RouteViews (University of Oregon)',
  terms_url: 'https://www.routeviews.org/routeviews/',
  data_freshness: 'WEEKLY',
  record_count: 9,
})

export const RIPE_RIS_SOURCE = makeNetworkSource({
  key: 'RIPE_RIS',
  name: 'RIPE NCC Routing Information Service (RIS)',
  license: 'RIPE NCC RIS Terms (research/non-commercial)',
  attribution: 'RIPE NCC RIS',
  terms_url:
    'https://www.ripe.net/about-us/legal/ripe-data-repository-terms-and-conditions',
  enabled: false,
  license_status: 'pending',
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export const RIPESTAT_SOURCE = makeNetworkSource({
  key: 'RIPESTAT',
  name: 'RIPE NCC RIPEstat',
  license: 'RIPE NCC RIPEstat Terms (research/analysis; no redistribution)',
  attribution: 'RIPE NCC RIPEstat',
  terms_url:
    'https://www.ripe.net/about-us/legal/ripestat-service-terms-and-conditions',
  enabled: false,
  license_status: 'pending',
  data_freshness: 'DAILY',
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export const ROUTING_SOURCE_FIXTURES = [
  ROUTEVIEWS_SOURCE,
  RIPE_RIS_SOURCE,
  RIPESTAT_SOURCE,
] as const

export function makeAsnSummary(
  overrides: Partial<NetworkAsnSummary> = {},
): NetworkAsnSummary {
  return {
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
    ...overrides,
  }
}

export function makePrefix(
  overrides: Partial<NetworkPrefixSummary> = {},
): NetworkPrefixSummary {
  return {
    prefix: '198.51.100.0/24',
    af: 4,
    origin_asn: 64500,
    origin_name: 'Test AS',
    country_code: 'PL',
    rpki_status: 'UNKNOWN',
    observed_at: '2026-12-10',
    source_key: 'ROUTEVIEWS',
    ...overrides,
  }
}

export function makePeeringEdge(
  overrides: Partial<NetworkPeeringEdgeSummary> = {},
): NetworkPeeringEdgeSummary {
  return {
    from_asn: 64500,
    from_name: 'Test AS',
    to_asn: 64501,
    to_name: 'Test Peer',
    relationship: 'UPSTREAM',
    collectors_count: 5,
    observed_at: '2026-12-10',
    source_key: 'ROUTEVIEWS',
    ...overrides,
  }
}

export function makeIxpPresence(
  overrides: Partial<NetworkAsnIxpPresence> = {},
): NetworkAsnIxpPresence {
  return {
    ix_name: 'TEST-IX-A',
    city_name: 'Testowo',
    country_code: 'PL',
    location_precision: 'CITY',
    ...overrides,
  }
}

export function makeAsnDetail(
  overrides: Partial<NetworkAsnDetail> = {},
): NetworkAsnDetail {
  const asn = overrides.asn ?? makeAsnSummary()
  return {
    asn,
    prefixes: [
      makePrefix({
        origin_asn: asn.asn,
        origin_name: asn.name,
        country_code: asn.country_code,
      }),
      makePrefix({
        prefix: '2001:db8::/32',
        af: 6,
        origin_asn: asn.asn,
        origin_name: asn.name,
        country_code: asn.country_code,
      }),
    ],
    edges: [makePeeringEdge()],
    ixps: asn.ixp_count > 0 ? [makeIxpPresence()] : [],
    logical_notice:
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    ...overrides,
  }
}

export function makeRoutingAnalytics(
  overrides: Partial<NetworkRoutingAnalyticsResponse> = {},
): NetworkRoutingAnalyticsResponse {
  return {
    generated_at: '2026-12-01T03:00:00Z',
    gated: false,
    logical_notice:
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    totals: {
      asns: 2,
      prefixes_v4: 1,
      prefixes_v6: 1,
      edges: 2,
      peering_edges: 2,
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
        edges: 2,
        observations: 2,
      },
      {
        country_code: 'DE',
        country_name_pl: 'Niemcy',
        asns: 1,
        prefixes_v4: 0,
        prefixes_v6: 0,
        edges: 2,
        observations: 0,
      },
    ],
    by_relationship: [
      { relationship: 'PEER', edges: 1 },
      { relationship: 'UPSTREAM', edges: 1 },
    ],
    by_source: [
      {
        source_key: 'ROUTEVIEWS',
        asns: 2,
        prefixes: 2,
        edges: 2,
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
    ],
    freshness: [ROUTEVIEWS_SOURCE, RIPE_RIS_SOURCE, RIPESTAT_SOURCE],
    ...overrides,
  }
}

export const CLOUDFLARE_RADAR_SOURCE = makeNetworkSource({
  key: 'CLOUDFLARE_RADAR',
  name: 'Cloudflare Radar',
  license: 'CC BY-NC 4.0',
  attribution: 'Cloudflare Radar (https://radar.cloudflare.com/)',
  terms_url: 'https://developers.cloudflare.com/radar/',
  data_freshness: 'DAILY',
  record_count: 8,
})

export const OONI_SOURCE = makeNetworkSource({
  key: 'OONI',
  name: 'OONI aggregated network interference',
  license: 'CC BY-NC-SA 4.0',
  attribution:
    'Open Observatory of Network Interference (OONI) — data CC BY-NC-SA 4.0',
  terms_url:
    'https://github.com/ooni/license/blob/master/data/LICENSE.md',
  data_freshness: 'MONTHLY',
  record_count: 1,
})

export const PCH_IXP_SOURCE = makeNetworkSource({
  key: 'PCH_IXP_DIRECTORY',
  name: 'PCH IXP Directory',
  license:
    'CC BY-NC-SA 3.0 Unported (PCH API data; site footer CC BY-NC-SA 4.0; non-commercial, attribution, share-alike)',
  attribution: 'PCH IXP Directory (https://www.pch.net/ixp/data) — CC BY-NC-SA',
  terms_url: 'https://www.pch.net/ixp/data',
  data_freshness: 'WEEKLY',
  record_count: 2,
})

export const IODA_SOURCE = makeNetworkSource({
  key: 'IODA',
  name: 'IODA (Internet Outage Detection and Analysis)',
  license:
    'No formal open license — Copyright Georgia Tech Research Corporation; written permission required',
  attribution: 'IODA, Georgia Institute of Technology',
  terms_url: 'https://api.ioda.inetintel.cc.gatech.edu/v2/',
  enabled: false,
  license_status: 'pending',
  consent_required: true,
  data_freshness: 'UNKNOWN',
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export const IXP_TRAFFIC_OPTIONAL_SOURCE = makeNetworkSource({
  key: 'IXP_TRAFFIC_OPTIONAL',
  name: 'IXP traffic statistics (per-IXP agreement)',
  license:
    'Per-IXP written agreement (IX-API partner/contract; public stats pages have no verified open licence)',
  attribution: 'Per-IXP (do ustalenia w umowie)',
  terms_url: 'https://www.ix-api.net/',
  enabled: false,
  license_status: 'pending',
  consent_required: true,
  data_freshness: 'UNKNOWN',
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export const ISOC_PULSE_SOURCE = makeNetworkSource({
  key: 'ISOC_PULSE',
  name: 'Internet Society Pulse',
  license:
    'Internet Society Pulse T&C (non-commercial, aggregated only, no resale/sublicense)',
  attribution: 'Provided by Internet Society — Pulse',
  terms_url: 'https://pulse.internetsociety.org/terms',
  enabled: false,
  license_status: 'pending',
  consent_required: false,
  data_freshness: 'UNKNOWN',
  last_success_at: null,
  stale: true,
  record_count: 0,
  data_available: false,
})

export function makeOutageEvent(
  overrides: Partial<NetworkOutageEventSummary> = {},
): NetworkOutageEventSummary {
  return {
    id: 901,
    source_key: 'CLOUDFLARE_RADAR',
    external_id: 'synthetic-radar-pl-001',
    title: 'Testowa awaria sieci w Polsce (dane syntetyczne)',
    scope: 'COUNTRY',
    country_code: 'PL',
    asn: null,
    city_id: 1,
    city_name: 'Testowo',
    ixp_id: null,
    severity: 'HIGH',
    started_at: '2026-12-13T08:00:00Z',
    ended_at: '2026-12-13T10:30:00Z',
    detected_at: '2026-12-13T08:05:00Z',
    source_url: 'https://example.test/radar/outages/synthetic-pl-001',
    ...overrides,
  }
}

export function makeIxpTrafficSummary(
  overrides: Partial<NetworkIxpTrafficSummary> = {},
): NetworkIxpTrafficSummary {
  return {
    source_key: 'PCH_IXP_DIRECTORY',
    ixp_id: 200,
    ixp_external_id: 'ix:pl-test-a',
    ixp_name: 'TEST-IX-A',
    metric: 'TRAFFIC_GBPS_AVG',
    period_start: '2026-12-01',
    period_end: '2026-12-02',
    value: 120.5,
    unit: 'Gbps',
    sample_kind: 'PUBLIC_STATS',
    ...overrides,
  }
}

export function makeIxpTrafficResponse(
  overrides: Partial<NetworkIxpTrafficResponse> = {},
): NetworkIxpTrafficResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    available: true,
    gated: false,
    notice: `${PCH_TRAFFIC_UNIT_NOTE} ${IXP_TRAFFIC_PENDING_NOTE}`,
    samples: [
      makeIxpTrafficSummary(),
      makeIxpTrafficSummary({
        metric: 'TRAFFIC_GBPS_PEAK',
        value: 180.25,
      }),
    ],
    ...overrides,
  }
}

export function makeOutageAnalytics(
  overrides: Partial<NetworkOutagesAnalyticsResponse> = {},
): NetworkOutagesAnalyticsResponse {
  const outages = [
    makeOutageEvent(),
    makeOutageEvent({
      id: 902,
      external_id: 'synthetic-radar-as64500-002',
      title: 'Testowa awaria sieci AS64500 (dane syntetyczne)',
      scope: 'ASN',
      country_code: 'PL',
      asn: 64500,
      severity: 'MEDIUM',
      started_at: '2026-12-12T14:00:00Z',
      ended_at: null,
      detected_at: '2026-12-12T14:10:00Z',
      source_url: null,
    }),
    makeOutageEvent({
      id: 903,
      external_id: 'synthetic-radar-de-003',
      title: 'Testowa awaria sieci w Niemczech (dane syntetyczne)',
      scope: 'COUNTRY',
      country_code: 'DE',
      asn: null,
      city_id: 2,
      city_name: 'Testburg',
      severity: 'LOW',
      started_at: '2026-12-11T09:00:00Z',
      ended_at: '2026-12-11T09:45:00Z',
      detected_at: '2026-12-11T09:05:00Z',
      source_url: null,
    }),
  ]
  const ixpSamples = [
    makeIxpTrafficSummary(),
    makeIxpTrafficSummary({
      metric: 'TRAFFIC_GBPS_PEAK',
      value: 180.25,
    }),
  ]
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    outages_available: true,
    metrics_available: true,
    ixp_traffic_available: true,
    notices: [
      CLOUDFLARE_RADAR_SAMPLE_NOTE,
      OONI_ANOMALY_NOTE,
      PCH_TRAFFIC_UNIT_NOTE,
      IXP_TRAFFIC_PENDING_NOTE,
    ],
    totals: { outages: 3, countries: 2, asns: 1, metric_points: 14 },
    by_country: [
      {
        country_code: 'PL',
        country_name_pl: 'Polska',
        outages: 2,
        asns: 1,
        metric_points: 14,
      },
      {
        country_code: 'DE',
        country_name_pl: 'Niemcy',
        outages: 1,
        asns: 0,
        metric_points: 0,
      },
    ],
    by_metric: [
      {
        metric: 'ANOMALY_INDEX',
        unit: 'percent',
        points: 2,
        latest_value: 12.5,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
      {
        metric: 'JITTER_MS',
        unit: 'ms',
        points: 2,
        latest_value: 4.2,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
      {
        metric: 'LATENCY_MS',
        unit: 'ms',
        points: 2,
        latest_value: 12.5,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
      {
        metric: 'PACKET_LOSS_PCT',
        unit: 'percent',
        points: 2,
        latest_value: 0.8,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
      {
        metric: 'QUALITY_INDEX',
        unit: 'index',
        points: 3,
        latest_value: 4.1,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
      {
        metric: 'TRAFFIC_INDEX',
        unit: 'index',
        points: 3,
        latest_value: 3.6,
        latest_period_end: '2026-12-13T00:00:00Z',
      },
    ],
    outages,
    ixp_samples: ixpSamples,
    by_source: [
      {
        source_key: 'CLOUDFLARE_RADAR',
        outages: 3,
        metrics: 5,
        ixp_samples: 0,
        data_available: true,
      },
      {
        source_key: 'OONI',
        outages: 0,
        metrics: 1,
        ixp_samples: 0,
        data_available: true,
      },
      {
        source_key: 'PCH_IXP_DIRECTORY',
        outages: 0,
        metrics: 0,
        ixp_samples: 2,
        data_available: true,
      },
      {
        source_key: 'IODA',
        outages: 0,
        metrics: 0,
        ixp_samples: 0,
        data_available: false,
      },
      {
        source_key: 'IXP_TRAFFIC_OPTIONAL',
        outages: 0,
        metrics: 0,
        ixp_samples: 0,
        data_available: false,
      },
      {
        source_key: 'ISOC_PULSE',
        outages: 0,
        metrics: 0,
        ixp_samples: 0,
        data_available: false,
      },
    ],
    freshness: [
      CLOUDFLARE_RADAR_SOURCE,
      OONI_SOURCE,
      PCH_IXP_SOURCE,
      IODA_SOURCE,
      IXP_TRAFFIC_OPTIONAL_SOURCE,
      ISOC_PULSE_SOURCE,
    ],
    ...overrides,
  }
}

export function makeCoverageUnit(
  overrides: Partial<NetworkCoverageUnitSummary> = {},
): NetworkCoverageUnitSummary {
  return {
    unit_id: 101,
    unit_code: 'FR-LAU-1',
    unit_name: 'Testbourg Alpha',
    country_code: 'FR',
    level: 'LAU',
    technology: 'FTTH',
    metric: 'COVERAGE_PCT',
    value: 80,
    unit: 'percent',
    period_date: '2026-09-30',
    geography_type: 'PREMISES',
    source_key: 'ARCEP_COVERAGE',
    has_geometry: true,
    ...overrides,
  }
}

export function makeCoveragePack(
  overrides: Partial<NetworkCoveragePackSummary> = {},
): NetworkCoveragePackSummary {
  return {
    source_key: 'ARCEP_COVERAGE',
    country_code: 'FR',
    license: 'Licence Ouverte / Open Licence (Etalab)',
    attribution:
      'ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)',
    terms_url: 'https://www.data.gouv.fr/datasets/mon-reseau-mobile',
    dataset_version: 'arcep-2026-q3',
    latest_period: '2026-09-30',
    unit_count: 4,
    data_available: true,
    ...overrides,
  }
}

export function makeCoveragePacks(): NetworkCoveragePackSummary[] {
  return [
    makeCoveragePack({
      source_key: 'ANACOM_COVERAGE',
      country_code: 'PT',
      license: 'CC BY 4.0',
      attribution:
        'ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)',
      terms_url:
        'https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas',
      dataset_version: 'anacom-2026-q3',
      unit_count: 1,
    }),
    makeCoveragePack(),
    makeCoveragePack({
      source_key: 'OFCOM_CONNECTED_NATIONS',
      country_code: 'GB',
      license: 'Open Government Licence v3.0',
      attribution:
        '© Ofcom — Connected Nations (Open Government Licence v3.0)',
      terms_url:
        'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
      dataset_version: 'ofcom-2026-q3',
      unit_count: 3,
    }),
    makeCoveragePack({
      source_key: 'RTR_BROADBAND_ATLAS',
      country_code: 'AT',
      license: 'CC BY 3.0 AT',
      attribution:
        'Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)',
      terms_url: 'https://www.data.gv.at/breitbandatlas',
      dataset_version: 'rtr-2026-q3',
      unit_count: 2,
    }),
  ]
}

export function makeCoverageTechStats(
  overrides: Partial<NetworkCoverageTechStats> = {},
): NetworkCoverageTechStats {
  return {
    technology: 'FTTH',
    metric: 'COVERAGE_PCT',
    unit: 'percent',
    units: 4,
    min_value: 60,
    median_value: 80,
    max_value: 90,
    period_max: '2026-09-30',
    source_key: 'ARCEP_COVERAGE',
    ...overrides,
  }
}

export function makeCoverageCountryStats(
  overrides: Partial<NetworkCoverageCountryStats> = {},
): NetworkCoverageCountryStats {
  return {
    country_code: 'FR',
    country_name_pl: 'Francja',
    units: 4,
    latest_period: '2026-09-30',
    technology_breakdown: [
      makeCoverageTechStats({ technology: '5G', units: 1, min_value: 91, median_value: 91, max_value: 91 }),
      makeCoverageTechStats(),
    ],
    ...overrides,
  }
}

export function makeCoverageSourceStats(
  overrides: Partial<NetworkCoverageSourceStats> = {},
): NetworkCoverageSourceStats {
  return {
    source_key: 'ARCEP_COVERAGE',
    units: 4,
    stats: 5,
    latest_period: '2026-09-30',
    data_available: true,
    ...overrides,
  }
}

export function makeCoverageAnalytics(
  overrides: Partial<NetworkCoverageAnalyticsResponse> = {},
): NetworkCoverageAnalyticsResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    available: true,
    country_code: null,
    packs: makeCoveragePacks(),
    by_country: [
      makeCoverageCountryStats({
        country_code: 'AT',
        country_name_pl: 'Austria',
        units: 2,
        technology_breakdown: [
          makeCoverageTechStats({
            technology: 'FTTH',
            units: 1,
            min_value: 40,
            median_value: 40,
            max_value: 40,
            source_key: 'RTR_BROADBAND_ATLAS',
          }),
          makeCoverageTechStats({
            technology: 'GIGABIT',
            units: 2,
            min_value: 66.5,
            median_value: 77.5,
            max_value: 88.5,
            source_key: 'RTR_BROADBAND_ATLAS',
          }),
        ],
      }),
      makeCoverageCountryStats(),
      makeCoverageCountryStats({
        country_code: 'GB',
        country_name_pl: 'Wielka Brytania',
        units: 3,
        technology_breakdown: [
          makeCoverageTechStats({
            units: 3,
            min_value: 75,
            median_value: 85,
            max_value: 95,
            source_key: 'OFCOM_CONNECTED_NATIONS',
          }),
        ],
      }),
      makeCoverageCountryStats({
        country_code: 'PT',
        country_name_pl: 'Portugalia',
        units: 1,
        technology_breakdown: [
          makeCoverageTechStats({
            technology: '5G',
            units: 1,
            min_value: 95,
            median_value: 95,
            max_value: 95,
            source_key: 'ANACOM_COVERAGE',
          }),
          makeCoverageTechStats({
            technology: 'FIXED',
            metric: 'MAX_DOWNLOAD_MBPS',
            unit: 'Mbps',
            units: 1,
            min_value: 940.5,
            median_value: 940.5,
            max_value: 940.5,
            source_key: 'ANACOM_COVERAGE',
          }),
          makeCoverageTechStats({
            units: 1,
            min_value: 72,
            median_value: 72,
            max_value: 72,
            source_key: 'ANACOM_COVERAGE',
          }),
        ],
      }),
    ],
    by_technology: [
      makeCoverageTechStats({
        technology: '5G',
        units: 1,
        min_value: 95,
        median_value: 95,
        max_value: 95,
        source_key: 'ANACOM_COVERAGE',
      }),
      makeCoverageTechStats({
        technology: '5G',
        units: 1,
        min_value: 91,
        median_value: 91,
        max_value: 91,
      }),
      makeCoverageTechStats({
        technology: 'FIXED',
        metric: 'MAX_DOWNLOAD_MBPS',
        unit: 'Mbps',
        units: 1,
        min_value: 940.5,
        median_value: 940.5,
        max_value: 940.5,
        source_key: 'ANACOM_COVERAGE',
      }),
      makeCoverageTechStats({
        units: 1,
        min_value: 72,
        median_value: 72,
        max_value: 72,
        source_key: 'ANACOM_COVERAGE',
      }),
      makeCoverageTechStats(),
      makeCoverageTechStats({
        units: 3,
        min_value: 75,
        median_value: 85,
        max_value: 95,
        source_key: 'OFCOM_CONNECTED_NATIONS',
      }),
      makeCoverageTechStats({
        units: 1,
        min_value: 40,
        median_value: 40,
        max_value: 40,
        source_key: 'RTR_BROADBAND_ATLAS',
      }),
      makeCoverageTechStats({
        technology: 'GIGABIT',
        units: 2,
        min_value: 66.5,
        median_value: 77.5,
        max_value: 88.5,
        source_key: 'RTR_BROADBAND_ATLAS',
      }),
    ],
    by_source: [
      makeCoverageSourceStats({
        source_key: 'ANACOM_COVERAGE',
        units: 1,
        stats: 3,
      }),
      makeCoverageSourceStats(),
      makeCoverageSourceStats({
        source_key: 'OFCOM_CONNECTED_NATIONS',
        units: 3,
        stats: 3,
      }),
      makeCoverageSourceStats({
        source_key: 'RTR_BROADBAND_ATLAS',
        units: 2,
        stats: 3,
      }),
    ],
    ...overrides,
  }
}

export function makePage<T>(items: T[], total = items.length, offset = 0) {
  return { items, total, limit: 50, offset }
}

export function makeChangeEvent(
  overrides: Partial<NetworkChangeEventSummary> = {},
): NetworkChangeEventSummary {
  return {
    id: 1,
    entity_type: 'ROUTE',
    entity_id: 32,
    entity_key: '32',
    source_key: 'OSM',
    change_kind: 'UPDATED',
    changed_fields: ['capacity_gbps'],
    before: { capacity_gbps: 800 },
    after: { capacity_gbps: 1200 },
    snapshot_date: '2026-12-10',
    created_at: '2026-12-10T03:00:00Z',
    ...overrides,
  }
}

export function makeChangePage(
  items: NetworkChangeEventSummary[],
  total = items.length,
  offset = 0,
) {
  return { items, total, limit: 50, offset }
}

export function makeTrendPoint(
  overrides: Partial<NetworkTrendPoint> = {},
): NetworkTrendPoint {
  return {
    period_date: '2026-12-01',
    value: 140000,
    ...overrides,
  }
}

export function makeTrendSeries(
  overrides: Partial<NetworkTrendSeries> = {},
): NetworkTrendSeries {
  return {
    metric: 'declared_ixp_speed_mbps',
    entity_type: 'IXP',
    entity_key: '10',
    unit: 'Mbps',
    points: [
      makeTrendPoint({ period_date: '2026-10-01', value: 120000 }),
      makeTrendPoint({ period_date: '2026-11-01', value: 130000 }),
      makeTrendPoint({ period_date: '2026-12-01', value: 140000 }),
    ],
    ...overrides,
  }
}

export function makeTrendsResponse(
  overrides: Partial<NetworkTrendsResponse> = {},
): NetworkTrendsResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    from: '2026-09-15',
    to: '2026-12-14',
    metrics: [],
    available: true,
    gated: false,
    notices: [HISTORY_NOTICE],
    ...overrides,
  }
}

export function makeWatchlistItem(
  overrides: Partial<NetworkWatchlistItem> = {},
): NetworkWatchlistItem {
  return {
    id: 1,
    watchdog_id: 'watchdog-1',
    entity_type: 'COUNTRY',
    entity_key: 'PL',
    change_filter: 'ANY',
    active: true,
    created_at: '2026-12-01T10:00:00Z',
    updated_at: '2026-12-01T10:00:00Z',
    ...overrides,
  }
}

export function makeWatchdogSummary(
  overrides: Partial<WatchdogSummary> = {},
): WatchdogSummary {
  return {
    id: 'watchdog-1',
    name: 'Watchdog Warszawa',
    channel_type: 'DISCORD_WEBHOOK',
    target_endpoint: null,
    target_masked: true,
    center: null,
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
    event_types: ['STATION_NEW'],
    is_active: true,
    quiet_hours_start_min: null,
    quiet_hours_end_min: null,
    quiet_hours_timezone: 'Europe/Warsaw',
    digest_enabled: false,
    digest_hour: 8,
    last_digest_at: null,
    last_fired_at: null,
    created_at: '2026-10-01T10:00:00Z',
    updated_at: '2026-10-01T10:00:00Z',
    ...overrides,
  }
}


export function makeNetworkPathSegment(
  overrides: Partial<NetworkPathSegment> = {},
): NetworkPathSegment {
  return {
    segment_id: 501,
    route_id: 31,
    route_name: 'TEST-CABLE-1',
    route_type: 'SUBMARINE_CABLE',
    from_city_id: 1,
    from_landing_id: null,
    from_name: 'Testowo',
    to_city_id: 2,
    to_landing_id: null,
    to_name: 'Testburg',
    from_country_code: 'PL',
    to_country_code: 'DE',
    length_km: 123.4,
    capacity_gbps: 1.2,
    fiber_pairs: 48,
    is_approximate: false,
    geometry_kind: 'SOURCE_GEOMETRY',
    geometry: {
      type: 'LineString',
      coordinates: [
        [21.0122, 52.2297],
        [13.405, 52.52],
      ],
    },
    ...overrides,
  }
}

export function makeNetworkPath(
  overrides: Partial<NetworkPath> = {},
): NetworkPath {
  return {
    hops: 1,
    segments: [makeNetworkPathSegment()],
    total_length_km: 123.4,
    bottleneck_capacity_gbps: 1.2,
    has_approximate_segment: false,
    complete_capacity: true,
    source_keys: ['GEONAMES', 'OSM'],
    ...overrides,
  }
}

export function makePathSearchResponse(
  overrides: Partial<NetworkPathSearchResponse> = {},
): NetworkPathSearchResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    from_city_id: 1,
    to_city_id: 2,
    max_hops: 4,
    logical_notice: PATH_LOGICAL_NOTICE,
    paths: [],
    ...overrides,
  }
}

export function makeResilienceResponse(
  overrides: Partial<NetworkResilienceResponse> = {},
): NetworkResilienceResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    gated: false,
    removed: { kind: 'CITY', id_code: '1', name: 'Testowo' },
    before: { routes: 3, landings: 3, connected_pairs: 1 },
    after: {
      routes: 1,
      landings: 2,
      affected_routes: 2,
      affected_landings: 1,
    },
    affected_routes: [
      { route_id: 31, name: 'TEST-CABLE-1', reason: 'CITY_REMOVED' },
    ],
    isolated_cities: [
      { city_id: 2, city_name: 'Testburg', country_code: 'DE' },
    ],
    logical_notice: RESILIENCE_LOGICAL_NOTICE,
    ...overrides,
  }
}
