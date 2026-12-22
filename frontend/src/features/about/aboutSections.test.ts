import { describe, expect, it } from 'vitest'

import {
  ABOUT_METHODOLOGY,
  ABOUT_RODO,
  NETWORK_ATTRIBUTION_ANNEX,
  WAVE7_ATTRIBUTION_ANNEX,
  dataSourceCategoryLabel,
  dataSourceFreshnessLabel,
  dataSourceStatus,
  parseAboutSection,
} from './aboutSections'

describe('aboutSections', () => {
  it('keeps Wave 6 and Wave 7 attribution annexes with required licences', () => {
    expect(NETWORK_ATTRIBUTION_ANNEX.title).toContain('Wave 6')
    expect(WAVE7_ATTRIBUTION_ANNEX.title).toContain('Wave 7')
    const annex = WAVE7_ATTRIBUTION_ANNEX.items.join('\n')
    for (const needle of [
      'RouteViews · CC BY 4.0',
      'Cloudflare Radar · CC BY-NC 4.0',
      'OONI · CC BY-NC-SA 4.0',
      'PCH IXP Directory · CC BY-NC-SA 3.0',
      'HELCOM HOLAS 3 · CC-BY',
      'ARCEP · Licence Ouverte',
      'Ofcom Connected Nations · OGL v3.0',
      'RTR Breitbandatlas · CC BY 3.0 AT',
      'ANACOM GEO.ANACOM · CC BY 4.0',
      'WRI Aqueduct 4.0 · CC BY 4.0',
      'WRI Global Power Plant Database v1.3.0 (2021) · CC BY 4.0',
      'Global Solar Atlas 2.0 / Global Wind Atlas 4.0 · CC BY 4.0',
      'World Bank Open Data / ITU · CC BY 4.0',
      'ITU DataHub · CC BY-NC-SA 3.0 IGO',
      'M-Lab NDT · CC0 1.0',
      'Ookla Open Data · CC BY-NC-SA 4.0',
      'EMODnet Human Activities · CC BY 4.0',
      'OPENCELLID · CC BY-SA 4.0',
      'IT AGCOM CC BY 4.0',
      'EDF DC benchmarks Licence Ouverte 2.0',
      'ENTSO-E free-list CC BY 4.0',
    ]) {
      expect(annex).toContain(needle)
    }
  })

  it('documents Wave 7 methodology, sensitivity and RODO rules', () => {
    const methodology = ABOUT_METHODOLOGY.map(
      (item) => `${item.title}\n${item.body}`,
    ).join('\n')
    expect(methodology).toContain('Logiczna topologia BGP ≠ fizyczna trasa')
    expect(methodology).toContain('`peer_ip`')
    expect(methodology).toContain('próbka sieci Cloudflare')
    expect(methodology).toContain('ANOMALY_INDEX')
    expect(methodology).toContain('Cztery rozdzielone pojęcia przepustowości')
    expect(methodology).toContain('nie fabrykujemy')
    expect(methodology).toContain('Trasa przybliżona')
    expect(methodology).toContain('SUPPRESS')
    expect(methodology).toContain('APPROXIMATE')

    const rodo = ABOUT_RODO.items.map((item) => `${item.title}\n${item.body}`).join(
      '\n',
    )
    expect(rodo).toContain('Dane łączności, routingu, pokrycia i energii (Wave 7)')
    expect(rodo).toContain('peer_ip/next_hop')
    expect(rodo).toContain('postcode')
    expect(rodo).toContain('source_url')
    expect(rodo).toContain('safeExternalUrl')
    expect(rodo).toContain('location_precision')
    expect(rodo).toContain('APPROXIMATE')
    expect(rodo).toContain('SUPPRESSED')
    expect(rodo).toMatch(
      /allowlistowane publiczne linki źródłowe, warunków i atrybucji/i,
    )
    expect(rodo).toMatch(
      /opublikowane publiczne współrzędne z flagami location_precision\/przybliżenia/i,
    )
    expect(rodo).not.toMatch(
      /Nie przechowujemy ani nie zwracamy[^.]*współrzędnych/i,
    )
    expect(rodo).not.toMatch(
      /Nie przechowujemy ani nie zwracamy[^.]*adresów URL/i,
    )
    expect(rodo).toContain('bez danych, workerów i importów')
    expect(rodo).toContain('OPENCELLID')
    expect(rodo).toContain('nie regulator/5G')
    expect(rodo).toContain('Budżet frontendu podniesiony 2026-12-18')
    expect(rodo).toContain('220 KB')
    expect(rodo).toContain('700 KB')
    expect(rodo).toContain('1600 KB')
    expect(rodo).toContain('wcześniej 180/500/60/60/1100 KB')
  })

  it('parses sections and resolves catalog source statuses/labels', () => {
    expect(parseAboutSection('rodo')).toBe('rodo')
    expect(parseAboutSection('unknown')).toBe('o-platformie')
    expect(
      dataSourceStatus({ enabled: false, license_status: 'pending' }).label,
    ).toBe('Oczekuje na zgodę')
    expect(
      dataSourceStatus({ enabled: true, license_status: 'approved' }).label,
    ).toBe('Aktywne')
    expect(
      dataSourceStatus({ enabled: false, license_status: 'approved' }).label,
    ).toBe('Wyłączone')
    expect(dataSourceCategoryLabel('NETWORK_INFRA')).toContain('Infrastruktura')
    expect(dataSourceFreshnessLabel('UNKNOWN')).toBe('Nieznana')
  })
})
