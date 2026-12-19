import type {
  NetworkAnalyticsResponse,
  NetworkCityBoundarySummary,
  NetworkCityDetail,
  NetworkCitySummary,
  NetworkFacilitySummary,
  NetworkIxpSummary,
  NetworkOperatorSummary,
  NetworkSource,
} from '@/types/api'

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

export function makePage<T>(items: T[], total = items.length, offset = 0) {
  return { items, total, limit: 50, offset }
}
