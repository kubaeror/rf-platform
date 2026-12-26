import { describe, expect, it } from 'vitest'

import {
  APPROXIMATE_ROUTE_WARNING,
  BANDWIDTH_ATTRIBUTION,
  BANDWIDTH_SOURCE_LABELS,
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COUNTRY_BANDWIDTH_METRIC_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  COVERAGE_GATED_NOTE,
  COVERAGE_GEOGRAPHY_LABELS,
  COVERAGE_LEVEL_LABELS,
  COVERAGE_METRIC_LABELS,
  COVERAGE_PENDING_NOTE,
  COVERAGE_SOURCE_LABELS,
  COVERAGE_TECH_LABELS,
  COVERAGE_UNIT_LABELS,
  DECLARED_IXP_CAPACITY_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  FACILITY_CONTEXT_EMPTY_NOTE,
  FACILITY_CONTEXT_TYPE_LABELS,
  FACILITY_ENERGY_EMPTY_NOTE,
  FACILITY_METRIC_LABELS,
  FACILITY_NO_ENERGY_NOTICE,
  FACILITY_OSM_GRID_NOTICE,
  FACILITY_SOURCE_LABELS,
  FACILITY_UNIT_LABELS,
  FACILITY_WRI_POWER_PLANT_NOTICE,
  GEOMETRY_KIND_LABELS,
  IXP_SAMPLE_KIND_LABELS,
  IXP_TRAFFIC_METRIC_LABELS,
  IXP_TRAFFIC_PENDING_NOTE,
  LANDING_PRECISION_LABELS,
  LANDING_PRECISION_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_ANALYTICS_PORT_COUNT_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_FILTER_SCOPE_NOTE,
  NETWORK_METRIC_LABELS,
  NETWORK_METRIC_UNIT_LABELS,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  NETWORK_SCOPE_LABELS,
  NETWORK_TYPE_LABELS,
  OONI_ANOMALY_NOTE,
  OUTAGES_ATTRIBUTION,
  OUTAGE_SEVERITY_LABELS,
  OUTAGE_SCOPE_LABELS,
  OUTAGE_SOURCE_LABELS,
  PCH_TRAFFIC_UNIT_NOTE,
  PROVENANCE_LABELS,
  RELATIONSHIP_LABELS,
  ROUTING_ATTRIBUTION,
  ROUTING_LOGICAL_NOTICE,
  ROUTING_PENDING_NOTE,
  ROUTING_SOURCE_LABELS,
  ROUTE_CAPACITY_NOTE,
  ROUTE_CONFIDENCE_LABELS,
  ROUTE_STATUS_LABELS,
  ROUTE_TYPE_LABELS,
  RPKI_STATUS_LABELS,
  RPKI_STATUS_NOTE,
  CHANGE_ENTITY_TYPE_LABELS,
  CHANGE_KIND_LABELS,
  HISTORY_ATTRIBUTION,
  HISTORY_GATED_NOTE,
  HISTORY_NOTICE,
  HISTORY_RANGE_LABELS,
  PATH_APPROXIMATE_WARNING,
  PATH_ATTRIBUTION,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  PATH_LOGICAL_NOTICE,
  PATH_SOURCE_LABELS,
  RESILIENCE_ATTRIBUTION,
  RESILIENCE_KIND_LABELS,
  RESILIENCE_LOGICAL_NOTICE,
  RESILIENCE_REASON_LABELS,
  TRAFFIC_CLASS_LABELS,
  TREND_ENTITY_TYPE_LABELS,
  TREND_METRIC_LABELS,
  WATCHLIST_ENTITY_KEY_HINTS,
  WATCHLIST_ENTITY_TYPE_LABELS,
  WATCHLIST_FILTER_LABELS,
  boundaryTypeLabel,
  canonicalizeWatchlistEntityKey,
  changeEntityTypeLabel,
  changeKindLabel,
  changeKindTone,
  cityMapHref,
  facilityContextTypeLabel,
  facilityMetricLabel,
  facilitySourceLabel,
  facilityStatusLabel,
  facilityTypeLabel,
  facilityUnitLabel,
  formatAsn,
  formatCapacityGbps,
  formatDeclaredGbps,
  formatFacilityValue,
  formatObservedDate,
  formatIxpTrafficGbps,
  formatKnownLengthKm,
  formatNetworkMetricValue,
  coverageGeographyLabel,
  coverageLevelLabel,
  coverageMetricLabel,
  coverageSourceLabel,
  coverageTechLabel,
  coverageUnitLabel,
  formatCoverageDate,
  formatCoverageValue,
  formatOutageWindow,
  formatSpeedMbps,
  formatTrendValue,
  geometryKindLabel,
  ixpSampleKindLabel,
  ixpTrafficMetricLabel,
  landingPrecisionLabel,
  metricUnitLabel,
  networkMetricLabel,
  networkSourceKeyLabel,
  networkSourceStatusLabel,
  operatorTypeLabel,
  prefixFamilyLabel,
  provenanceLabel,
  outageScopeLabel,
  outageSeverityLabel,
  outageSourceLabel,
  pathMapHref,
  pathSegmentFromLabel,
  pathSegmentGeometryLabel,
  pathSegmentToLabel,
  pathSourceLabel,
  relationshipLabel,
  resilienceKindLabel,
  resilienceReasonLabel,
  routeMapHref,
  routeStatusLabel,
  routeTypeLabel,
  bandwidthSourceLabel,
  routingSourceLabel,
  rpkiStatusLabel,
  summarizeChangeState,
  trafficClassLabel,
  trendEntityTypeLabel,
  trendMetricLabel,
  trendUnitLabel,
  watchlistEntityKeyHint,
  watchlistEntityTypeLabel,
  watchlistFilterLabel,
} from './network'

describe('network constants', () => {
  it('exports the exact attribution and licence notes', () => {
    expect(NETWORK_ATTRIBUTION).toBe(
      'Dane: GeoNames (CC BY 4.0), GHSL UCDB (CC BY 4.0), Eurostat GISCO / © EuroGeographics dla granic administracyjnych (użycie niekomercyjne), OpenStreetMap (ODbL), PeeringDB (AUP, użycie badawcze/niekomercyjne), Wikidata (CC0)',
    )
    expect(NETWORK_NONCOMMERCIAL_NOTE).toBe(
      'Warstwa sieciowa działa w zakresie niekomercyjnym/badawczym; dane komercyjne i bulk pass-on są wyłączone.',
    )
    expect(NETWORK_PENDING_NOTE).toBe(
      'Źródło oczekuje na weryfikację licencji — dane nie są wyświetlane.',
    )
    expect(DECLARED_IXP_CAPACITY_NOTE).toBe(
      'Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.',
    )
  })

  it('provides Polish labels for every traffic class range', () => {
    expect(Object.keys(TRAFFIC_CLASS_LABELS)).toEqual([
      '0-20Mbps',
      '20-100Mbps',
      '100-1000Mbps',
      '1-5Gbps',
      '5-10Gbps',
      '10-20Gbps',
      '20-50Gbps',
      '50-100Gbps',
      '100-200Gbps',
      '200-300Gbps',
      '300-500Gbps',
      '500-1000Gbps',
      '1-5Tbps',
      '5-10Tbps',
      '10-20Tbps',
      '20-50Tbps',
      '50-100Tbps',
      '100+Tbps',
    ])
    for (const label of Object.values(TRAFFIC_CLASS_LABELS)) {
      expect(label).not.toMatch(/Mbps|Gbps|Tbps/)
      expect(label.length).toBeGreaterThan(0)
    }
    expect(trafficClassLabel('1-5Gbps')).toBe(TRAFFIC_CLASS_LABELS['1-5Gbps'])
    expect(trafficClassLabel('BOGUS')).toBe('Nieznana wartość')
    expect(trafficClassLabel(null)).toBe('—')
  })

  it('provides Polish scope and operator type labels', () => {
    expect(NETWORK_SCOPE_LABELS.Europe).toBe('Europa')
    expect(NETWORK_SCOPE_LABELS.Global).toBe('Globalny')
    expect(NETWORK_TYPE_LABELS.NETWORK).toBe('Sieć')
    expect(operatorTypeLabel('ISP')).toBe('Dostawca internetu')
    expect(operatorTypeLabel('BOGUS')).toBe('Nieznana wartość')
  })
})

describe('network label helpers', () => {
  it('translates facility types, statuses and boundary types without raw enums', () => {
    expect(facilityTypeLabel('DATACENTER')).toBe('Centrum danych')
    expect(facilityTypeLabel('COLOCATION')).toBe('Kolokacja')
    expect(facilityStatusLabel('ACTIVE')).toBe('Aktywne')
    expect(facilityStatusLabel('DECOMMISSIONED')).toBe('Wycofane')
    expect(boundaryTypeLabel('ADMIN')).toBe('Granica administracyjna')
    expect(facilityTypeLabel('SOMETHING_NEW')).toBe('Nieznana wartość')
    expect(facilityStatusLabel('SOMETHING_NEW')).not.toBe('SOMETHING_NEW')
  })

  it('maps source status with pending/rejected winning over disabled', () => {
    expect(
      networkSourceStatusLabel({ enabled: true, license_status: 'approved' }),
    ).toBe('Aktywne')
    expect(
      networkSourceStatusLabel({ enabled: false, license_status: 'approved' }),
    ).toBe('Wyłączone')
    expect(
      networkSourceStatusLabel({ enabled: false, license_status: 'pending' }),
    ).toBe('Oczekuje na zgodę')
    expect(
      networkSourceStatusLabel({ enabled: false, license_status: 'rejected' }),
    ).toBe('Oczekuje na zgodę')
    expect(
      networkSourceStatusLabel({ enabled: true, license_status: 'pending' }),
    ).toBe('Oczekuje na zgodę')
    expect(
      networkSourceStatusLabel({ enabled: false, license_status: 'approved' }),
    ).not.toBe('Aktywne')
  })

  it('formats declared IXP capacity in Gb/s with a Polish decimal comma', () => {
    expect(formatDeclaredGbps(140_000)).toBe('140 Gb/s')
    expect(formatDeclaredGbps(1_200)).toBe('1,2 Gb/s')
    expect(formatDeclaredGbps(100_000)).toBe('100 Gb/s')
    expect(formatDeclaredGbps(0)).toBe('0 Gb/s')
    expect(formatDeclaredGbps(Number.NaN)).toBe('—')
  })

  it('builds the exact map link for a city', () => {
    expect(cityMapHref({ lat: 52.2297, lon: 21.0122 })).toBe(
      '/map?lat=52.2297&lon=21.0122&z=10&layers=network-cities,network-facilities',
    )
  })
})

describe('Wave 7 network route and bandwidth helpers', () => {
  it('exports the exact route, landing and bandwidth notes and attributions', () => {
    expect(APPROXIMATE_ROUTE_WARNING).toBe(
      'Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla.',
    )
    expect(LANDING_PRECISION_NOTE).toBe(
      'Lokalizacja punktu lądowania pochodzi ze źródła lub jest nieznana; nie jest zaokrąglana ani fabrykowana.',
    )
    expect(NETWORK_ROUTES_ATTRIBUTION).toBe(
      'Dane: OpenStreetMap (ODbL), EMODnet Human Activities (CC BY 4.0; originator per warstwa), Wikidata (CC0); OPEN_FIBRE_DATA tylko po weryfikacji licencji zbioru',
    )
    expect(NETWORK_ROUTING_NONCOMMERCIAL_NOTE).toBe(
      'Warstwa łączności działa w zakresie niekomercyjnym/badawczym; źródła restrykcyjne nie są używane w rdzeniu, a przywrócone źródła badawcze pozostają pending/disabled lub approved+disabled bez danych w repo.',
    )
    expect(BANDWIDTH_ATTRIBUTION).toBe(
      'Deklarowana pojemność IXP: PeeringDB (AUP, self-reported) · Międzynarodowa przepustowość: ITU DataHub (CC BY-NC-SA 3.0 IGO) i archiwum World Bank Open Data (CC BY 4.0) · Zmierzona przepustowość: The M-Lab NDT Dataset (CC0 1.0), Speedtest by Ookla (CC BY-NC-SA 4.0)',
    )
    expect(DECLARED_IXP_METRIC_NOTE).toBe(
      'Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.',
    )
    expect(DECLARED_IXP_METRIC_NOTE).toContain('PCH IXP Directory')
    expect(NETWORK_ANALYTICS_PORT_COUNT_NOTE).toContain('PeeringDB / PCH IXP Directory')
    expect(NETWORK_FILTER_SCOPE_NOTE).toContain('operatora')
    expect(NETWORK_FILTER_SCOPE_NOTE).toContain('IXP')
    expect(COUNTRY_BANDWIDTH_METRIC_NOTE).toBe(
      'Międzynarodowa przepustowość internetowa kraju (ITU DataHub / archiwum World Bank) — roczna, krajowa, deklarowana/używana pojemność łączy międzynarodowych; nie jest pomiarem last-mile ani pojedynczej trasy.',
    )
    expect(MEASURED_PERF_METRIC_NOTE).toBe(
      'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla) — pomiar last-mile/ISP w okresie, nie pojemność tras backbone; metodologie i okresy różnią się między źródłami.',
    )
    expect(ROUTE_CAPACITY_NOTE).toBe(
      'Deklarowana przepustowość (dane źródłowe) — tylko gdy zatwierdzony zbiór ją podaje; brak danych nie jest uzupełniany szacunkiem.',
    )
  })

  it('provides Polish labels for route types, statuses, geometry and precision', () => {
    expect(ROUTE_TYPE_LABELS).toEqual({
      TERRESTRIAL_FIBER: 'Światłowód lądowy',
      SUBMARINE_CABLE: 'Kabel podmorski',
    })
    expect(ROUTE_STATUS_LABELS).toEqual({
      ACTIVE: 'Aktywny',
      PLANNED: 'Planowany',
      UNDER_CONSTRUCTION: 'W budowie',
      DECOMMISSIONED: 'Wyłączony',
      UNKNOWN: 'Nieznany',
    })
    expect(GEOMETRY_KIND_LABELS).toEqual({
      SOURCE_GEOMETRY: 'Geometria źródłowa',
      SIMPLIFIED_GEOMETRY: 'Geometria uproszczona',
      STRAIGHT_APPROX: 'Przybliżenie proste (miasto–miasto)',
      CURVED_APPROX: 'Przybliżenie łukowe (miasto–miasto)',
    })
    expect(LANDING_PRECISION_LABELS).toEqual({
      EXACT_PUBLIC: 'Dokładna publiczna',
      APPROXIMATE: 'Przybliżona',
      CITY: 'Miasto',
      UNKNOWN: 'Nieznana',
    })
    expect(Object.keys(ROUTE_CONFIDENCE_LABELS)).toEqual([
      'HIGH',
      'MEDIUM',
      'LOW',
      'UNKNOWN',
    ])
    expect(routeTypeLabel('TERRESTRIAL_FIBER')).toBe('Światłowód lądowy')
    expect(routeTypeLabel('SUBMARINE_CABLE')).toBe('Kabel podmorski')
    expect(routeStatusLabel('UNDER_CONSTRUCTION')).toBe('W budowie')
    expect(geometryKindLabel('CURVED_APPROX')).toBe(
      'Przybliżenie łukowe (miasto–miasto)',
    )
    expect(landingPrecisionLabel('APPROXIMATE')).toBe('Przybliżona')
    expect(routeTypeLabel('BOGUS')).not.toBe('BOGUS')
    expect(routeTypeLabel(null)).toBe('—')
  })

  it('formats known length, declared route capacity and speed without inventing missing values', () => {
    expect(formatKnownLengthKm(null)).toBe('Brak danych')
    expect(formatKnownLengthKm(123.4)).toMatch(/^123,4 km$/)
    expect(formatKnownLengthKm(0)).toBe('0 km')
    expect(formatCapacityGbps(null)).toBe('Brak danych')
    expect(formatCapacityGbps(1.2)).toBe('1,2 Gb/s')
    expect(formatCapacityGbps(10)).toBe('10 Gb/s')
    expect(formatSpeedMbps(140_000)).toBe('140 Gb/s')
    expect(formatSpeedMbps(1_200)).toBe('1,2 Gb/s')
    expect(formatSpeedMbps(350)).toBe('350 Mb/s')
  })

  it('builds map links for terrestrial and submarine routes without centering', () => {
    expect(routeMapHref({ route_type: 'TERRESTRIAL_FIBER' })).toBe(
      '/map?layers=fiber-routes,submarine-landings',
    )
    expect(routeMapHref({ route_type: 'SUBMARINE_CABLE' })).toBe(
      '/map?layers=submarine-cables,submarine-landings',
    )
  })
})

describe('Wave 7 logical ASN routing helpers', () => {
  it('exports the exact routing notices, attribution and Polish labels', () => {
    expect(ROUTING_ATTRIBUTION).toBe(
      'RouteViews (CC BY 4.0, University of Oregon); PeeringDB (AUP, research/non-commercial)',
    )
    expect(ROUTING_LOGICAL_NOTICE).toBe(
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    )
    expect(ROUTING_PENDING_NOTE).toBe(
      'RIPE RIS / RIPEstat oczekują na weryfikację warunków — dane nie są wyświetlane.',
    )
    expect(RELATIONSHIP_LABELS).toEqual({
      UPSTREAM: 'Upstream',
      DOWNSTREAM: 'Downstream',
      PEER: 'Peer',
      UNKNOWN: 'Nieznany',
    })
    expect(RPKI_STATUS_LABELS).toEqual({
      VALID: 'Ważny',
      INVALID: 'Nieważny',
      UNKNOWN: 'Nieznany',
    })
    expect(RPKI_STATUS_NOTE).toMatch(/brak.*RPKI/i)
    expect(ROUTING_SOURCE_LABELS.ROUTEVIEWS).toBe('RouteViews')
    expect(ROUTING_SOURCE_LABELS.RIPE_RIS).toBe('RIPE RIS')
    expect(ROUTING_SOURCE_LABELS.RIPESTAT).toBe('RIPEstat')
  })

  it('formats ASNs and maps relationship, RPKI and source labels without raw enums', () => {
    expect(formatAsn(64500)).toBe('AS64500')
    expect(formatAsn(4294967295)).toBe('AS4294967295')
    expect(formatAsn(null)).toBe('Brak danych')
    expect(formatAsn(Number.NaN)).toBe('Brak danych')
    expect(relationshipLabel('UPSTREAM')).toBe('Upstream')
    expect(relationshipLabel('DOWNSTREAM')).toBe('Downstream')
    expect(relationshipLabel('PEER')).toBe('Peer')
    expect(relationshipLabel('UNKNOWN')).toBe('Nieznany')
    expect(relationshipLabel('BOGUS')).not.toBe('BOGUS')
    expect(rpkiStatusLabel('UNKNOWN')).toBe('Nieznany')
    expect(rpkiStatusLabel('VALID')).toBe('Ważny')
    expect(rpkiStatusLabel('INVALID')).toBe('Nieważny')
    expect(rpkiStatusLabel('BOGUS')).not.toBe('BOGUS')
    expect(routingSourceLabel('ROUTEVIEWS')).toBe('RouteViews')
    expect(routingSourceLabel('RIPESTAT')).toBe('RIPEstat')
    expect(routingSourceLabel('BOGUS')).not.toBe('BOGUS')
    expect(formatObservedDate('2026-12-10')).toBe('10.12.2026')
    expect(formatObservedDate(null)).toBe('Brak danych')
    expect(formatObservedDate(undefined)).toBe('Brak danych')
    expect(prefixFamilyLabel(4)).toBe('IPv4')
    expect(prefixFamilyLabel(6)).toBe('IPv6')
    expect(prefixFamilyLabel(5)).toBe('Brak danych')
  })
})

describe('Wave 7 outages, quality and IXP traffic helpers', () => {
  it('exports the exact outage notices, attribution and unit constraints', () => {
    expect(OUTAGES_ATTRIBUTION).toBe(
      'Cloudflare Radar (CC BY-NC 4.0, użycie niekomercyjne/badawcze); OONI (CC BY-NC-SA 4.0, agregaty kraj/ASN, tylko niekomercyjnie); PCH IXP Directory (CC BY-NC-SA 3.0 — dane API, katalog/publiczne statystyki po weryfikacji); IODA (Georgia Tech — tylko po pisemnej zgodzie); IXP_TRAFFIC_OPTIONAL — po umowie',
    )
    expect(CLOUDFLARE_RADAR_SAMPLE_NOTE).toBe(
      'Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.',
    )
    expect(OONI_ANOMALY_NOTE).toBe(
      'Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.',
    )
    expect(PCH_TRAFFIC_UNIT_NOTE).toBe(
      'PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.',
    )
    expect(IXP_TRAFFIC_PENDING_NOTE).toBe(
      'Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.',
    )
  })

  it('provides Polish labels for every metric, scope, severity, source and IXP value', () => {
    expect(NETWORK_METRIC_LABELS).toEqual({
      TRAFFIC_INDEX: 'Wskaźnik ruchu',
      QUALITY_INDEX: 'Wskaźnik jakości',
      LATENCY_MS: 'Opóźnienie',
      JITTER_MS: 'Jitter',
      PACKET_LOSS_PCT: 'Utrata pakietów',
      OUTAGE_SIGNAL: 'Sygnał awarii',
      ANOMALY_INDEX: 'Wskaźnik anomalii OONI',
    })
    expect(NETWORK_METRIC_UNIT_LABELS).toEqual({
      percent: '%',
      ms: 'ms',
      index: 'indeks',
      Gbps: 'Gb/s',
    })
    expect(OUTAGE_SCOPE_LABELS).toEqual({ COUNTRY: 'Kraj', ASN: 'ASN' })
    expect(OUTAGE_SEVERITY_LABELS).toEqual({
      CRITICAL: 'Krytyczny',
      HIGH: 'Wysoki',
      MEDIUM: 'Średni',
      LOW: 'Niski',
      UNKNOWN: 'Nieznany',
    })
    expect(OUTAGE_SOURCE_LABELS).toEqual({
      CLOUDFLARE_RADAR: 'Cloudflare Radar',
      OONI: 'OONI',
      PCH_IXP_DIRECTORY: 'PCH IXP Directory',
      IODA: 'IODA',
      IXP_TRAFFIC_OPTIONAL: 'Statystyki IXP (opcjonalne)',
      ISOC_PULSE: 'Internet Society Pulse',
    })
    expect(IXP_TRAFFIC_METRIC_LABELS).toEqual({
      TRAFFIC_GBPS_AVG: 'Ruch średni',
      TRAFFIC_GBPS_PEAK: 'Ruch szczytowy',
      TRAFFIC_GBPS_95TH: 'Ruch 95. percentyl',
    })
    expect(IXP_SAMPLE_KIND_LABELS).toEqual({
      PUBLIC_STATS: 'Publiczne statystyki',
      CUSTOMER_SCOPED: 'Dane umowne',
    })

    expect(networkMetricLabel('ANOMALY_INDEX')).toBe(
      'Wskaźnik anomalii OONI',
    )
    expect(networkMetricLabel('QUALITY_INDEX')).toBe('Wskaźnik jakości')
    expect(networkMetricLabel('BOGUS')).not.toBe('BOGUS')
    expect(networkMetricLabel(null)).toBe('—')
    expect(metricUnitLabel('percent')).toBe('%')
    expect(metricUnitLabel('ms')).toBe('ms')
    expect(metricUnitLabel('index')).toBe('indeks')
    expect(metricUnitLabel('Gbps')).toBe('Gb/s')
    expect(metricUnitLabel('bogus')).not.toBe('bogus')
    expect(outageScopeLabel('COUNTRY')).toBe('Kraj')
    expect(outageScopeLabel('ASN')).toBe('ASN')
    expect(outageScopeLabel('REGION')).not.toBe('REGION')
    expect(outageSeverityLabel('HIGH')).toBe('Wysoki')
    expect(outageSeverityLabel('MEDIUM')).toBe('Średni')
    expect(outageSeverityLabel('CRITICAL')).toBe('Krytyczny')
    expect(outageSeverityLabel('LOW')).toBe('Niski')
    expect(outageSeverityLabel('BOGUS')).not.toBe('BOGUS')
    expect(outageSourceLabel('CLOUDFLARE_RADAR')).toBe('Cloudflare Radar')
    expect(outageSourceLabel('PCH_IXP_DIRECTORY')).toBe('PCH IXP Directory')
    expect(outageSourceLabel('ISOC_PULSE')).toBe('Internet Society Pulse')
    expect(outageSourceLabel('BOGUS')).not.toBe('BOGUS')
    expect(ixpTrafficMetricLabel('TRAFFIC_GBPS_AVG')).toBe('Ruch średni')
    expect(ixpTrafficMetricLabel('BOGUS')).not.toBe('BOGUS')
    expect(ixpSampleKindLabel('PUBLIC_STATS')).toBe('Publiczne statystyki')
    expect(ixpSampleKindLabel('BOGUS')).not.toBe('BOGUS')
  })

  it('formats metric values, IXP traffic values and outage windows without inventing data', () => {
    expect(formatNetworkMetricValue(12.5, 'percent')).toBe('12,5%')
    expect(formatNetworkMetricValue(12.5, 'ms')).toBe('12,5 ms')
    expect(formatNetworkMetricValue(4.1, 'index')).toBe('4,1')
    expect(formatNetworkMetricValue(Number.NaN, 'ms')).toBe('Brak danych')
    expect(formatNetworkMetricValue(12.5, 'unknown')).toBe(
      '12,5 (jednostka nieznana)',
    )
    expect(formatNetworkMetricValue(12.5, 'unknown')).not.toContain('unknown')
    expect(formatIxpTrafficGbps(120.5)).toBe('120,5 Gb/s')
    expect(formatIxpTrafficGbps(0)).toBe('0 Gb/s')
    expect(formatIxpTrafficGbps(-1)).toBe('Brak danych')
    expect(formatIxpTrafficGbps(Number.NaN)).toBe('Brak danych')
    expect(formatOutageWindow(null, null)).toBe('Brak danych')
    expect(formatOutageWindow('2026-12-13T08:00:00Z', null)).toMatch(/2026/)
    expect(
      formatOutageWindow('2026-12-13T08:00:00Z', '2026-12-13T10:30:00Z'),
    ).toContain('–')
  })
})

describe('Wave 7 facility energy and context helpers', () => {
  it('exports the exact energy, water and proximity notes', () => {
    expect(FACILITY_ENERGY_EMPTY_NOTE).toBe('Brak danych — nie szacujemy.')
    expect(FACILITY_NO_ENERGY_NOTICE).toBe(
      'Brak danych energii/PUE — nie szacujemy.',
    )
    expect(FACILITY_OSM_GRID_NOTICE).toBe(
      'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.',
    )
    expect(FACILITY_WRI_POWER_PLANT_NOTICE).toBe(
      'Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.',
    )
    expect(FACILITY_CONTEXT_EMPTY_NOTE).toBe(
      'Brak danych kontekstowych — nie szacujemy.',
    )
  })

  it('maps provenance, energy metrics, context types, units and sources to Polish labels', () => {
    expect(PROVENANCE_LABELS).toEqual({
      SOURCE: 'Dane źródłowe',
      SELF_REPORTED: 'Samodzielnie zgłoszone',
      OPERATOR_DISCLOSURE: 'Ujawnienie operatora',
      DERIVED: 'Wartość pochodna',
    })
    expect(Object.keys(FACILITY_METRIC_LABELS)).toEqual([
      'IT_POWER_KW',
      'TOTAL_POWER_MW',
      'ENERGY_KWH_YEAR',
      'PUE',
      'WUE_L_PER_KWH',
      'ERF',
      'REF',
      'WATER_M3_YEAR',
      'RACK_COUNT',
      'OCCUPANCY_PCT',
      'TIER',
    ])
    expect(Object.keys(FACILITY_CONTEXT_TYPE_LABELS)).toEqual([
      'GRID_PROXIMITY',
      'WATER_RISK',
      'SOLAR_PVOUT',
      'WIND_POWER_DENSITY',
      'POWER_PLANT_PROXIMITY',
    ])
    for (const value of [
      ...Object.values(FACILITY_METRIC_LABELS),
      ...Object.values(FACILITY_CONTEXT_TYPE_LABELS),
      ...Object.values(FACILITY_UNIT_LABELS),
      ...Object.values(PROVENANCE_LABELS),
    ]) {
      expect(value.length).toBeGreaterThan(0)
    }
    for (const metric of Object.keys(FACILITY_METRIC_LABELS)) {
      expect(facilityMetricLabel(metric)).not.toBe(metric)
    }
    for (const contextType of Object.keys(FACILITY_CONTEXT_TYPE_LABELS)) {
      expect(facilityContextTypeLabel(contextType)).not.toBe(contextType)
    }
    expect(provenanceLabel('SOURCE')).toBe('Dane źródłowe')
    expect(provenanceLabel('SELF_REPORTED')).toBe('Samodzielnie zgłoszone')
    expect(provenanceLabel('OPERATOR_DISCLOSURE')).toBe('Ujawnienie operatora')
    expect(provenanceLabel('DERIVED')).toBe('Wartość pochodna')
    expect(provenanceLabel('BOGUS')).not.toBe('BOGUS')
    expect(provenanceLabel(null)).toBe('Brak danych')
    expect(facilityMetricLabel('PUE')).toBe(FACILITY_METRIC_LABELS.PUE)
    expect(facilityMetricLabel('BOGUS')).not.toBe('BOGUS')
    expect(facilityMetricLabel(null)).toBe('Brak danych')
    expect(facilityContextTypeLabel('GRID_PROXIMITY')).toBe(
      FACILITY_CONTEXT_TYPE_LABELS.GRID_PROXIMITY,
    )
    expect(facilityContextTypeLabel('POWER_PLANT_PROXIMITY')).toBe(
      FACILITY_CONTEXT_TYPE_LABELS.POWER_PLANT_PROXIMITY,
    )
    expect(facilityContextTypeLabel('BOGUS')).not.toBe('BOGUS')
    expect(facilityContextTypeLabel(undefined)).toBe('Brak danych')
    expect(FACILITY_SOURCE_LABELS.OSM).toBe('OpenStreetMap')
    expect(FACILITY_SOURCE_LABELS.WRI_POWER_PLANTS).toBe(
      'WRI Global Power Plant Database',
    )
    expect(facilitySourceLabel('OSM')).toBe('OpenStreetMap')
    expect(facilitySourceLabel('BOGUS')).toBe('BOGUS')
    expect(facilitySourceLabel(null)).toBe('Brak danych')
    expect(facilityUnitLabel('ratio')).toBe('współczynnik')
    expect(facilityUnitLabel('score')).toBe('wynik')
    expect(facilityUnitLabel('index')).toBe('indeks')
    expect(facilityUnitLabel('level')).toBe('poziom')
    expect(facilityUnitLabel('kWh/kWp/day')).toBe('kWh/kWp/dzień')
    expect(facilityUnitLabel('W/m2')).toBe('W/m²')
    expect(facilityUnitLabel('BOGUS')).not.toBe('BOGUS')
    expect(facilityUnitLabel(null)).toBe('Brak danych')
  })

  it('formats facility values with Polish decimals, units and safe missing fallbacks', () => {
    expect(formatFacilityValue(1.4, 'ratio')).toBe('1,4')
    expect(formatFacilityValue(500, 'kW')).toBe('500 kW')
    expect(formatFacilityValue(1.8, 'L/kWh')).toBe('1,8 L/kWh')
    expect(formatFacilityValue(1.2, 'km')).toBe('1,2 km')
    expect(formatFacilityValue(8.4, 'km')).toBe('8,4 km')
    expect(formatFacilityValue(2.1, 'score')).toBe('2,1')
    expect(formatFacilityValue(4, 'index')).toBe('4')
    expect(formatFacilityValue(2, 'level')).toBe('2')
    expect(formatFacilityValue(3.2, 'kWh/kWp/day')).toBe(
      '3,2 kWh/kWp/dzień',
    )
    expect(formatFacilityValue(420, 'W/m2')).toBe('420 W/m²')
    expect(formatFacilityValue(Number.NaN, 'km')).toBe('Brak danych')
    expect(formatFacilityValue(null, 'km')).toBe('Brak danych')
    expect(formatFacilityValue(12.5, 'BOGUS')).toBe('12,5')
    expect(formatFacilityValue(12.5, 'BOGUS')).not.toContain('BOGUS')
  })
})

describe('Wave 7 country coverage constants and helpers', () => {
  it('exports the exact coverage attribution, aggregate and gated notes', () => {
    expect(COVERAGE_ATTRIBUTION).toBe(
      'ARCEP (Licence Ouverte) · © Ofcom — Connected Nations (OGL v3.0) · Breitbandatlas © RTR-GmbH/Breitbandbüro (CC BY 3.0 AT) · ANACOM — GEO.ANACOM (CC BY 4.0)',
    )
    expect(COVERAGE_AGGREGATE_NOTE).toBe(
      'Dane zagregowane (LAU/gmina/kraj) — bez adresów, punktów, postcode i danych osobowych; brak pokrycia nie oznacza braku usługi.',
    )
    expect(COVERAGE_GATED_NOTE).toBe(
      'Brak zatwierdzonych i włączonych pakietów pokrycia — źródła oczekujące lub wyłączone nie są wyświetlane.',
    )
    expect(COVERAGE_PENDING_NOTE).toBe(
      'Źródła pokrycia są publikowane wyłącznie po zatwierdzeniu licencji i włączeniu — źródła oczekujące lub wyłączone (m.in. IT AGCOM, EU) nie są wyświetlane.',
    )
  })

  it('maps every backend technology, metric, level, geography, unit and source to Polish labels', () => {
    expect(Object.keys(COVERAGE_TECH_LABELS)).toEqual([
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
    ])
    for (const label of Object.values(COVERAGE_TECH_LABELS)) {
      expect(label.length).toBeGreaterThan(0)
    }
    expect(Object.keys(COVERAGE_METRIC_LABELS)).toEqual([
      'COVERAGE_PCT',
      'PREMISES_COVERED',
      'PREMISES_TOTAL',
      'TAKEUP_PCT',
      'MAX_DOWNLOAD_MBPS',
      'MEDIAN_DOWNLOAD_MBPS',
    ])
    expect(COVERAGE_LEVEL_LABELS).toEqual({
      COUNTRY: 'Kraj',
      NUTS: 'Region NUTS',
      LAU: 'Gmina / LAU',
      MUNICIPALITY: 'Gmina',
    })
    expect(COVERAGE_GEOGRAPHY_LABELS).toEqual({
      PREMISES: 'Lokalizacje',
      OUTDOOR: 'Na zewnątrz',
      INDOOR: 'Wewnątrz',
    })
    expect(COVERAGE_UNIT_LABELS).toEqual({
      percent: '%',
      premises: 'lokale',
      Mbps: 'Mbps',
    })
    expect(COVERAGE_SOURCE_LABELS).toMatchObject({
      ARCEP_COVERAGE: 'ARCEP',
      OFCOM_CONNECTED_NATIONS: 'Ofcom Connected Nations',
      RTR_BROADBAND_ATLAS: 'RTR Breitbandatlas',
      ANACOM_COVERAGE: 'ANACOM',
    })

    expect(coverageTechLabel('FTTH')).toBe('Światłowód FTTH')
    expect(coverageTechLabel('5G_SA')).toBe('5G SA (samodzielne)')
    expect(coverageTechLabel('GIGABIT')).toBe('Gigabit (≥1 Gb/s)')
    expect(coverageTechLabel('BOGUS')).toBe('Nieznana wartość')
    expect(coverageTechLabel(null)).toBe('—')
    expect(coverageMetricLabel('COVERAGE_PCT')).toBe('Zasięg pokrycia')
    expect(coverageMetricLabel('MAX_DOWNLOAD_MBPS')).toBe(
      'Maksymalna przepustowość pobierania',
    )
    expect(coverageMetricLabel('AVG')).toBe('Nieznana wartość')
    expect(coverageLevelLabel('LAU')).toBe('Gmina / LAU')
    expect(coverageLevelLabel('REGION')).toBe('Nieznana wartość')
    expect(coverageGeographyLabel('OUTDOOR')).toBe('Na zewnątrz')
    expect(coverageGeographyLabel('ADDRESS')).toBe('Nieznana wartość')
    expect(coverageUnitLabel('percent')).toBe('%')
    expect(coverageUnitLabel('premises')).toBe('lokale')
    expect(coverageUnitLabel('Mbps')).toBe('Mbps')
    expect(coverageUnitLabel('unknown')).toBe('Nieznana wartość')
    expect(coverageSourceLabel('ARCEP_COVERAGE')).toBe('ARCEP')
    expect(coverageSourceLabel('OFCOM_CONNECTED_NATIONS')).toBe(
      'Ofcom Connected Nations',
    )
    expect(coverageSourceLabel('RTR_BROADBAND_ATLAS')).toBe(
      'RTR Breitbandatlas',
    )
    expect(coverageSourceLabel('ANACOM_COVERAGE')).toBe('ANACOM')
    expect(coverageSourceLabel('IT_AGCOM_COVERAGE')).toBe('AGCOM BroadbandMap')
    expect(coverageSourceLabel('BOGUS')).toBe('Nieznana wartość')
  })

  it('formats coverage values with explicit units and safe missing fallbacks', () => {
    expect(formatCoverageValue(80, 'percent')).toBe('80%')
    expect(formatCoverageValue(88.5, 'percent')).toBe('88,5%')
    expect(formatCoverageValue(940.5, 'Mbps')).toBe('940,5 Mbps')
    expect(formatCoverageValue(1, 'premises')).toBe('1 lokal')
    expect(formatCoverageValue(2, 'premises')).toBe('2 lokale')
    expect(formatCoverageValue(4, 'premises')).toBe('4 lokale')
    expect(formatCoverageValue(5, 'premises')).toBe('5 lokali')
    expect(formatCoverageValue(12, 'premises')).toBe('12 lokali')
    expect(formatCoverageValue(21, 'premises')).toBe('21 lokali')
    expect(formatCoverageValue(22, 'premises')).toBe('22 lokale')
    expect(formatCoverageValue(102, 'premises')).toBe('102 lokale')
    expect(formatCoverageValue(0, 'premises')).toBe('0 lokali')
    expect(formatCoverageValue(1200, 'premises')).toMatch(/^1\s?200 lokali$/)
    expect(formatCoverageValue(Number.NaN, 'percent')).toBe('Brak danych')
    expect(formatCoverageValue(12.5, 'unknown')).toBe(
      '12,5 (nieznana jednostka)',
    )
    expect(formatCoverageValue(12.5, 'unknown')).not.toContain('unknown')
    expect(formatCoverageDate(null)).toBe('Brak danych')
    expect(formatCoverageDate('2026-09-30')).toBe('30.09.2026')
    expect(formatCoverageDate('not-a-date')).toBe('Brak danych')
  })

  it('exports exact history notes, attribution and Polish label maps', () => {
    expect(HISTORY_NOTICE).toBe(
      'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.',
    )
    expect(HISTORY_ATTRIBUTION).toBe(
      'Źródła historii: PeeringDB (AUP, użycie badawcze/niekomercyjne), RouteViews (CC BY 4.0), ITU DataHub (CC BY-NC-SA 3.0 IGO), World Bank Open Data / ITU (CC BY 4.0), ARCEP (Licence Ouverte), Ofcom (OGL v3.0) — tylko zatwierdzone źródła.',
    )
    expect(HISTORY_ATTRIBUTION).toContain('PeeringDB')
    expect(HISTORY_ATTRIBUTION).toContain('RouteViews')
    expect(HISTORY_ATTRIBUTION).toContain('ITU DataHub')
    expect(HISTORY_ATTRIBUTION).toContain('World Bank')
    expect(HISTORY_ATTRIBUTION).toContain('ARCEP')
    expect(HISTORY_ATTRIBUTION).toContain('Ofcom')
    expect(HISTORY_ATTRIBUTION).toContain('tylko zatwierdzone źródła')
    expect(HISTORY_GATED_NOTE).toContain('nie są wyświetlane')

    expect(HISTORY_RANGE_LABELS).toEqual({
      '7d': '7 dni',
      '30d': '30 dni',
      '90d': '90 dni',
      '1y': '1 rok',
      '2y': '2 lata',
    })

    expect(Object.keys(CHANGE_KIND_LABELS).sort()).toEqual([
      'CREATED',
      'DEACTIVATED',
      'REACTIVATED',
      'UPDATED',
    ])
    expect(changeKindLabel('UPDATED')).toBe('Zaktualizowano')
    expect(changeKindLabel('CREATED')).toBe('Utworzono')
    expect(changeKindLabel('DEACTIVATED')).toBe('Wyłączono')
    expect(changeKindLabel('REACTIVATED')).toBe('Ponownie aktywowano')
    expect(changeKindTone('CREATED')).toBe('success')
    expect(changeKindTone('UPDATED')).toBe('info')
    expect(changeKindTone('DEACTIVATED')).toBe('danger')
    expect(changeKindTone('REACTIVATED')).toBe('warning')

    expect(Object.keys(TREND_METRIC_LABELS).sort()).toEqual(
      [
        'country_bandwidth_bps_per_user',
        'country_bandwidth_mbps',
        'coverage_5g_pct',
        'coverage_ftth_pct',
        'coverage_gigabit_pct',
        'declared_ixp_port_count',
        'declared_ixp_speed_mbps',
        'landings_active',
        'landings_external',
        'measured_median_download_mbps',
        'measured_median_latency_ms',
        'operational_ixp_speed_mbps',
        'routes_active',
      ].sort(),
    )
    const trendText = Object.values(TREND_METRIC_LABELS).join(' | ')
    for (const unit of ['Gb/s', 'liczba', '%', 'Mbps', 'ms']) {
      expect(trendText).toContain(unit)
    }
    for (const [key, label] of Object.entries(TREND_METRIC_LABELS)) {
      expect(label, key).not.toContain(key)
      expect(label, key).not.toMatch(/coverage_|_pct|_mbps|_ms\b/)
      expect(label, key).not.toContain('percent_median_units')
    }
    expect(trendMetricLabel('routes_active')).toBe('Aktywne trasy (liczba)')
    expect(trendMetricLabel('coverage_5g_pct')).toBe('Pokrycie 5G (%)')
    expect(trendMetricLabel('BOGUS')).not.toContain('BOGUS')

    expect(Object.keys(TREND_ENTITY_TYPE_LABELS).sort()).toEqual([
      'CITY',
      'COUNTRY',
      'COVERAGE',
      'IXP',
      'ROUTE',
      'SOURCE',
    ])
    expect(trendEntityTypeLabel('COVERAGE')).toBe('Pokrycie')
    expect(trendEntityTypeLabel('SOURCE')).toBe('Źródło')
    expect(trendEntityTypeLabel('BOGUS')).not.toContain('BOGUS')

    expect(Object.keys(WATCHLIST_ENTITY_TYPE_LABELS).sort()).toEqual([
      'ASN',
      'CITY',
      'COUNTRY',
      'IXP',
      'ROUTE',
      'SOURCE',
    ])
    expect(watchlistEntityTypeLabel('ASN')).toBe('ASN')
    expect(watchlistEntityTypeLabel('COUNTRY')).toBe('Kraj')
    expect(watchlistEntityTypeLabel('ROUTE')).toBe('Trasa')
    expect(watchlistEntityTypeLabel('BOGUS')).not.toContain('BOGUS')

    expect(Object.keys(WATCHLIST_FILTER_LABELS).sort()).toEqual([
      'ANY',
      'CAPACITY_CHANGED',
      'COVERAGE_CHANGED',
      'FRESHNESS_STALE',
      'OUTAGE',
      'ROUTE_CHANGED',
    ])
    expect(watchlistFilterLabel('ANY')).toBe('Dowolna zmiana')
    expect(watchlistFilterLabel('ROUTE_CHANGED')).toBe('Zmiana trasy')
    expect(watchlistFilterLabel('CAPACITY_CHANGED')).toBe(
      'Zmiana pojemności',
    )
    expect(watchlistFilterLabel('COVERAGE_CHANGED')).toBe('Zmiana pokrycia')
    expect(watchlistFilterLabel('OUTAGE')).toBe('Awaria')
    expect(watchlistFilterLabel('FRESHNESS_STALE')).toBe(
      'Nieaktualne dane źródła',
    )
    for (const [key, label] of Object.entries(WATCHLIST_FILTER_LABELS)) {
      expect(label, key).not.toContain(key)
      expect(label, key).not.toContain('_')
    }
    expect(watchlistFilterLabel('BOGUS')).not.toContain('BOGUS')

    expect(Object.keys(CHANGE_ENTITY_TYPE_LABELS).sort()).toEqual([
      'ASN',
      'CITY',
      'COVERAGE_UNIT',
      'FACILITY',
      'IXP',
      'LANDING',
      'MEMBER',
      'OPERATOR',
      'ROUTE',
    ])
    expect(changeEntityTypeLabel('COVERAGE_UNIT')).toBe(
      'Jednostka pokrycia',
    )
    expect(changeEntityTypeLabel('MEMBER')).toBe('Członek IXP')
    expect(changeEntityTypeLabel('BOGUS')).not.toContain('BOGUS')
  })

  it('formats trend values with Polish locale units and safe fallbacks', () => {
    expect(
      formatTrendValue(140000, 'Mbps', 'declared_ixp_speed_mbps'),
    ).toBe('140 Gb/s')
    expect(
      formatTrendValue(1250, 'Mbps', 'operational_ixp_speed_mbps'),
    ).toBe('1,25 Gb/s')
    expect(formatTrendValue(320.5, 'Mbps')).toBe('320,5 Mbps')
    expect(formatTrendValue(12, 'count')).toBe('12')
    expect(formatTrendValue(12.5, 'percent_median_units')).toBe('12,5%')
    expect(formatTrendValue(13.4, 'ms')).toBe('13,4 ms')
    expect(formatTrendValue(230.5, 'bps_per_user')).toBe(
      '230,5 b/s/użytkownika',
    )
    expect(formatTrendValue(Number.NaN, 'ms')).toBe('Brak danych')
    expect(formatTrendValue(null, 'ms')).toBe('Brak danych')
    expect(formatTrendValue(12.5, 'bogus_unit')).toBe(
      '12,5 (nieznana jednostka)',
    )
    expect(formatTrendValue(12.5, 'bogus_unit')).not.toContain('bogus_unit')

    expect(trendUnitLabel('percent_median_units')).toBe('%')
    expect(trendUnitLabel('count')).toBe('liczba')
    expect(trendUnitLabel('Mbps')).toBe('Mbps')
    expect(trendUnitLabel('ms')).toBe('ms')
    expect(
      trendUnitLabel('Mbps', 'declared_ixp_speed_mbps'),
    ).toBe('Gb/s')
    expect(trendUnitLabel('bogus_unit')).toBe('nieznana jednostka')
    expect(trendUnitLabel('bogus_unit')).not.toContain('bogus_unit')
  })

  it('summarizes change state safely without raw, PII or nested payloads', () => {
    const summary = summarizeChangeState({
      capacity_gbps: 1200,
      active: true,
      owners: ['Test A', 'Test B'],
      nested: { secret: 'hidden' },
      email: 'raw@example.test',
      raw_payload: '{"x":1}',
      contact_phone: '+48 500 000 000',
      lat: 52.23,
      notes: 'private note',
      long_text: 'x'.repeat(200),
      bad_string: 'mail me at a@b.test',
    })
    const fields = summary.map((entry) => entry.field)
    expect(fields).toEqual(
      expect.arrayContaining(['capacity_gbps', 'active', 'owners']),
    )
    for (const forbidden of [
      'nested',
      'email',
      'raw_payload',
      'contact_phone',
      'lat',
      'notes',
    ]) {
      expect(fields).not.toContain(forbidden)
    }
    const serialized = JSON.stringify(summary)
    expect(serialized).not.toContain('raw@example.test')
    expect(serialized).not.toContain('a@b.test')
    expect(serialized).not.toContain('hidden')
    expect(serialized).not.toContain('private note')
    expect(serialized).not.toContain('+48 500')
    expect(summary.find((entry) => entry.field === 'capacity_gbps')?.value).toBe(
      '1200',
    )
    expect(summary.find((entry) => entry.field === 'active')?.value).toBe('tak')
    expect(summary.find((entry) => entry.field === 'owners')?.value).toBe(
      'Test A, Test B',
    )
    const longEntry = summary.find((entry) => entry.field === 'long_text')
    expect(longEntry?.value.endsWith('…')).toBe(true)
    expect((longEntry?.value.length ?? 0)).toBeLessThanOrEqual(121)
    expect(summarizeChangeState(null)).toEqual([])
    expect(summarizeChangeState([])).toEqual([])
    expect(summarizeChangeState('raw')).toEqual([])
  })

  it('canonicalizes watchlist entity keys and exposes canonical key hints', () => {
    expect(canonicalizeWatchlistEntityKey('ROUTE', ' 32 ')).toBe('32')
    expect(canonicalizeWatchlistEntityKey('ROUTE', '032')).toBe('32')
    expect(canonicalizeWatchlistEntityKey('CITY', '1')).toBe('1')
    expect(canonicalizeWatchlistEntityKey('IXP', '10')).toBe('10')
    expect(canonicalizeWatchlistEntityKey('ASN', '2')).toBe('2')
    expect(canonicalizeWatchlistEntityKey('COUNTRY', ' pl ')).toBe('PL')
    expect(canonicalizeWatchlistEntityKey('SOURCE', ' ooni ')).toBe('OONI')
    expect(
      canonicalizeWatchlistEntityKey('SOURCE', 'WORLD_BANK-BANDWIDTH'),
    ).toBe('WORLD_BANK-BANDWIDTH')

    for (const type of ['ROUTE', 'CITY', 'IXP', 'ASN'] as const) {
      for (const bad of ['', '0', '-1', 'abc', '1.5', '99999999999999999999']) {
        expect(canonicalizeWatchlistEntityKey(type, bad), `${type}:${bad}`).toBeNull()
      }
    }
    expect(canonicalizeWatchlistEntityKey('COUNTRY', 'POL')).toBeNull()
    expect(canonicalizeWatchlistEntityKey('COUNTRY', 'P1')).toBeNull()
    expect(canonicalizeWatchlistEntityKey('COUNTRY', 'p@')).toBeNull()
    expect(canonicalizeWatchlistEntityKey('SOURCE', 'bad@source')).toBeNull()
    expect(canonicalizeWatchlistEntityKey('SOURCE', 'A'.repeat(129))).toBeNull()
    expect(canonicalizeWatchlistEntityKey('SOURCE', 'has space')).toBeNull()
    expect(
      canonicalizeWatchlistEntityKey('BOGUS' as never, '1'),
    ).toBeNull()

    expect(Object.keys(WATCHLIST_ENTITY_KEY_HINTS).sort()).toEqual([
      'ASN',
      'CITY',
      'COUNTRY',
      'IXP',
      'ROUTE',
      'SOURCE',
    ])
    expect(watchlistEntityKeyHint('ROUTE')).toContain('liczba')
    expect(watchlistEntityKeyHint('COUNTRY')).toContain('ISO2')
    expect(watchlistEntityKeyHint('SOURCE')).toContain('Klucz źródła')
    expect(watchlistEntityKeyHint('BOGUS')).not.toContain('BOGUS')
  })
})

describe('network graph paths and resilience helpers', () => {
  it('exports exact logical notices, reason/kind labels and attributions', () => {
    expect(PATH_LOGICAL_NOTICE).toBe(
      'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.',
    )
    expect(RESILIENCE_LOGICAL_NOTICE).toBe(
      'To symulacja logiczna, nie przewidywanie rzeczywistej awarii.',
    )
    expect(PATH_ATTRIBUTION).toBe(NETWORK_ROUTES_ATTRIBUTION)
    expect(RESILIENCE_ATTRIBUTION).toBe(NETWORK_ROUTES_ATTRIBUTION)
    expect(PATH_COMPLETE_CAPACITY_NOTE).toContain('wszystkich odcinków')
    expect(PATH_INCOMPLETE_CAPACITY_NOTE).toContain('brak danych')
    expect(PATH_INCOMPLETE_CAPACITY_NOTE.toLowerCase()).toContain(
      'nie jest uzupełniany szacunkiem',
    )
    expect(PATH_APPROXIMATE_WARNING.toLowerCase()).toContain('przybliż')
    expect(RESILIENCE_REASON_LABELS).toEqual({
      CITY_REMOVED: 'Usunięto miasto',
      LANDING_REMOVED: 'Usunięto punkt lądowania',
      ROUTE_REMOVED: 'Usunięto trasę',
      COUNTRY_REMOVED: 'Usunięto kraj',
    })
    expect(RESILIENCE_KIND_LABELS).toEqual({
      CITY: 'Miasto',
      LANDING: 'Punkt lądowania',
      ROUTE: 'Trasa',
      COUNTRY: 'Kraj',
    })
    expect(resilienceReasonLabel('CITY_REMOVED')).toBe('Usunięto miasto')
    expect(resilienceReasonLabel('BOGUS')).not.toContain('BOGUS')
    expect(resilienceReasonLabel(null)).toBe('Nieznany powód')
    expect(resilienceKindLabel('LANDING')).toBe('Punkt lądowania')
    expect(resilienceKindLabel('BOGUS')).not.toContain('BOGUS')
  })

  it('labels path sources and segment endpoints/geometry without raw enum leaks', () => {
    expect(PATH_SOURCE_LABELS.OSM).toBe('OpenStreetMap')
    expect(PATH_SOURCE_LABELS.EMODNET_HA).toContain('EMODnet')
    expect(pathSourceLabel('OSM')).toBe('OpenStreetMap')
    expect(pathSourceLabel('GEONAMES')).toBe('GeoNames')
    expect(pathSourceLabel('BOGUS')).not.toContain('BOGUS')
    expect(pathSourceLabel(null)).toBe('Brak danych')
    expect(networkSourceKeyLabel('GEONAMES')).toBe('GeoNames')
    expect(networkSourceKeyLabel('EUROSTAT_GISCO')).toBe('Eurostat GISCO')
    expect(networkSourceKeyLabel('BOGUS_KEY')).toBe('Nieznane źródło')
    expect(networkSourceKeyLabel('BOGUS_KEY')).not.toContain('BOGUS_KEY')
    expect(networkSourceKeyLabel(null)).toBe('Brak danych')

    expect(
      pathSegmentFromLabel({
        from_name: 'Testowo',
        from_country_code: 'PL',
      }),
    ).toBe('Testowo (PL)')
    expect(
      pathSegmentToLabel({
        to_name: 'Test Landing B',
        to_country_code: null,
      }),
    ).toBe('Test Landing B')
    expect(
      pathSegmentGeometryLabel({
        geometry_kind: 'STRAIGHT_APPROX',
        geometry: {
          type: 'LineString',
          coordinates: [
            [21.0122, 52.2297],
            [13.405, 52.52],
          ],
        },
      }),
    ).toBe('Przybliżenie proste (miasto–miasto) · 2 pkt')
    expect(
      pathSegmentGeometryLabel({
        geometry_kind: 'SOURCE_GEOMETRY',
        geometry: { type: 'LineString', coordinates: [] },
      }),
    ).toBe('Geometria źródłowa · brak geometrii')
    expect(
      pathSegmentGeometryLabel({
        geometry_kind: 'BOGUS',
        geometry: { type: 'Polygon', coordinates: [] } as never,
      }),
    ).not.toContain('BOGUS')
  })

  it('builds the exact path-highlight map URL', () => {
    expect(
      pathMapHref({
        fromCityId: 1,
        toCityId: 2,
        maxHops: 4,
        pathIndex: 0,
      }),
    ).toBe(
      '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0',
    )
    expect(
      pathMapHref({
        fromCityId: 7,
        toCityId: 9,
        maxHops: 2,
        pathIndex: 3,
      }),
    ).toBe(
      '/map?layers=path-highlight&pathFrom=7&pathTo=9&pathMinHops=2&pathIndex=3',
    )
  })
})

describe('Wave 7 bandwidth source keys', () => {
  it('labels the finalized PCH IXP Directory source key without unknown fallback', () => {
    expect(BANDWIDTH_SOURCE_LABELS.PCH_IXP_DIRECTORY).toBe('PCH IXP Directory')
    expect(bandwidthSourceLabel('PCH_IXP_DIRECTORY')).toBe('PCH IXP Directory')
    expect(bandwidthSourceLabel('ITU_DATAHUB_BANDWIDTH')).toBe('ITU DataHub')
    expect(bandwidthSourceLabel('PEERINGDB')).toBe('PeeringDB')
    expect(bandwidthSourceLabel('PCH_IXP_DIRECTORY')).not.toContain('Nieznana')
  })
})
