import { describe, expect, it } from 'vitest'

import {
  DECLARED_IXP_CAPACITY_NOTE,
  NETWORK_ATTRIBUTION,
  NETWORK_NONCOMMERCIAL_NOTE,
  NETWORK_PENDING_NOTE,
  NETWORK_SCOPE_LABELS,
  NETWORK_TYPE_LABELS,
  TRAFFIC_CLASS_LABELS,
  boundaryTypeLabel,
  cityMapHref,
  facilityStatusLabel,
  facilityTypeLabel,
  formatDeclaredGbps,
  networkSourceStatusLabel,
  operatorTypeLabel,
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
