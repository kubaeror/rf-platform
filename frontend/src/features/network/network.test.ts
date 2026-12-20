import { describe, expect, it } from 'vitest'

import {
  APPROXIMATE_ROUTE_WARNING,
  BANDWIDTH_ATTRIBUTION,
  COUNTRY_BANDWIDTH_METRIC_NOTE,
  DECLARED_IXP_CAPACITY_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  GEOMETRY_KIND_LABELS,
  LANDING_PRECISION_LABELS,
  LANDING_PRECISION_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
  NETWORK_ROUTES_ATTRIBUTION,
  NETWORK_ROUTING_NONCOMMERCIAL_NOTE,
  NETWORK_SCOPE_LABELS,
  NETWORK_TYPE_LABELS,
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
  TRAFFIC_CLASS_LABELS,
  boundaryTypeLabel,
  cityMapHref,
  facilityStatusLabel,
  facilityTypeLabel,
  formatAsn,
  formatCapacityGbps,
  formatDeclaredGbps,
  formatKnownLengthKm,
  formatSpeedMbps,
  geometryKindLabel,
  landingPrecisionLabel,
  networkSourceStatusLabel,
  operatorTypeLabel,
  relationshipLabel,
  routeMapHref,
  routeStatusLabel,
  routeTypeLabel,
  routingSourceLabel,
  rpkiStatusLabel,
  trafficClassLabel,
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
      'Deklarowana pojemność IXP: PeeringDB (AUP, self-reported) · Międzynarodowa przepustowość: ITU via World Bank Open Data (CC BY 4.0) · Zmierzona przepustowość: The M-Lab NDT Dataset (CC0 1.0), Speedtest by Ookla (CC BY-NC-SA 4.0)',
    )
    expect(DECLARED_IXP_METRIC_NOTE).toBe(
      'Deklarowana pojemność portów IXP (PeeringDB, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.',
    )
    expect(COUNTRY_BANDWIDTH_METRIC_NOTE).toBe(
      'Międzynarodowa przepustowość internetowa kraju (ITU/World Bank) — roczna, krajowa, deklarowana/używana pojemność łączy międzynarodowych; nie jest pomiarem last-mile ani pojedynczej trasy.',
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
  })
})
