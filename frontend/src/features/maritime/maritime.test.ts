import { describe, expect, it } from 'vitest'

import { EMPTY_VALUE } from '@/lib/format'
import { LABEL_GROUPS, UNKNOWN_LABEL } from '@/lib/labels'

import {
  MARITIME_BATHYMETRY_ATTRIBUTION,
  MARITIME_BATHYMETRY_LICENSE,
  MARITIME_DEPTH_LEGEND,
  MARITIME_EMODNET_LICENSE,
  MARITIME_EUNIS_LEVEL2_LEGEND,
  MARITIME_HABITATS_ATTRIBUTION,
  MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
  MARITIME_INFRASTRUCTURE_TYPES,
  MARITIME_MSFD_UNKNOWN_LABEL,
  MARITIME_PENDING_NOTE,
  MARITIME_RESTRICTION_LEGEND,
  MARITIME_SECTIONS,
  MARITIME_SIPAM_ATTRIBUTION,
  MARITIME_SIPAM_LICENSE,
  MARITIME_WIND_STATUS_LEGEND,
  bathymetryPopupHtml,
  formatMaritimeNumber,
  habitatPopupHtml,
  maritimeAttribution,
  maritimeBiozoneLabel,
  maritimeConfidenceLabel,
  maritimeDimensionsSummary,
  maritimeEunisLevel2Label,
  maritimeFeaturePopupHtml,
  maritimeFeatureTypeLabel,
  maritimeHabitatEnergyLabel,
  maritimeHabitatOxygenLabel,
  maritimeHabitatSalinityLabel,
  maritimeLicense,
  maritimeMsfdBbht,
  maritimeMsfdBbhtLabel,
  maritimeSourceLabel,
  maritimeStatusLabel,
  maritimeSubstrateLabel,
  maritimeSubstrateQuery,
} from './maritime'

describe('maritime attribution strings', () => {
  it('keeps the exact Phase C12a source strings', () => {
    expect(MARITIME_SIPAM_ATTRIBUTION).toBe(
      'Źródło: SIPAM – System Informacji Przestrzennej Administracji Morskiej (CC BY 3.0 PL)',
    )
    expect(MARITIME_BATHYMETRY_ATTRIBUTION).toBe(
      'EMODnet Bathymetry Consortium (2024). EMODnet Digital Bathymetry (DTM 2024). CC BY 4.0. Not for navigation.',
    )
    expect(MARITIME_HABITATS_ATTRIBUTION).toBe(
      'Licensed under CC-BY 4.0 from the European Marine Observation and Data Network (EMODnet) Seabed Habitats initiative (https://emodnet.ec.europa.eu/en/seabed-habitats), funded by the European Commission.',
    )
    expect(MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION).toBe(
      'This data was downloaded from the EMODnet Portal (https://emodnet.ec.europa.eu/en/). Data originator per layer. CC BY 4.0.',
    )
  })

  it('resolves licences and attributions by source', () => {
    expect(maritimeAttribution('SIPAM')).toBe(MARITIME_SIPAM_ATTRIBUTION)
    expect(maritimeAttribution('EMODNET_BATHY')).toBe(
      MARITIME_BATHYMETRY_ATTRIBUTION,
    )
    expect(maritimeAttribution('EMODNET_HABITATS')).toBe(
      MARITIME_HABITATS_ATTRIBUTION,
    )
    expect(maritimeAttribution('EMODNET_HA')).toBe(
      MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    )
    expect(maritimeAttribution('EFIS')).toBeNull()
    expect(maritimeAttribution('GFW')).toBeNull()

    expect(maritimeLicense('SIPAM')).toBe(MARITIME_SIPAM_LICENSE)
    expect(maritimeLicense('EMODNET_BATHY')).toBe(MARITIME_BATHYMETRY_LICENSE)
    expect(maritimeLicense('EMODNET_HABITATS')).toBe(MARITIME_EMODNET_LICENSE)
    expect(maritimeLicense('EMODNET_HA')).toBe(MARITIME_EMODNET_LICENSE)
    expect(maritimeLicense('EFIS')).toBeNull()
  })
})

describe('maritime page sections', () => {
  it('uses the five required Polish sections', () => {
    expect(MARITIME_SECTIONS.map((section) => section.label)).toEqual([
      'Strefy i porty',
      'Bezpieczeństwo',
      'Infrastruktura',
      'Dno morskie',
      'Aktywność człowieka',
    ])
  })

  it('keeps EFIS and GFW as pending notes only', () => {
    expect(MARITIME_PENDING_NOTE).toContain('EFIS')
    expect(MARITIME_PENDING_NOTE).toContain('GFW')
    expect(MARITIME_PENDING_NOTE).toMatch(/wyłączone|oczekuj/)
  })
})

describe('maritime feature formatting', () => {
  it('maps feature-type codes to Polish labels', () => {
    expect(maritimeFeatureTypeLabel('EEZ')).toBe(
      'Wyłączna strefa ekonomiczna',
    )
    expect(maritimeFeatureTypeLabel('WRECK')).toBe('Wrak')
    expect(maritimeFeatureTypeLabel('WIND_FARM_POINT')).toBe(
      'Farma wiatrowa (punkt)',
    )
    expect(maritimeFeatureTypeLabel(null)).toBe('—')
    expect(maritimeFeatureTypeLabel('UNKNOWN_CODE')).toBe(UNKNOWN_LABEL)
  })

  it('translates maritime status, substrate, biozone, confidence and source codes', () => {
    expect(maritimeStatusLabel('Operational')).toBe('Eksploatowana')
    expect(maritimeStatusLabel('Construction')).toBe('W budowie')
    expect(maritimeStatusLabel('Planned')).toBe('Planowana')
    expect(maritimeStatusLabel('Approved')).toBe('Zatwierdzona')
    expect(maritimeStatusLabel('Active')).toBe('Aktywna')
    expect(maritimeStatusLabel('obowiązujący')).toBe('Obowiązujący')
    expect(maritimeStatusLabel('nieznany-kod')).toBe(UNKNOWN_LABEL)
    expect(maritimeSubstrateLabel('Coarse substrate')).toBe('Grube osady')
    expect(maritimeBiozoneLabel('Infralittoral')).toBe('Infralitoral')
    expect(maritimeConfidenceLabel('MEDIUM')).toBe('Średnia')
    expect(maritimeConfidenceLabel('LOW')).toBe('Niska')
    expect(maritimeSourceLabel('EMODNET_HA')).toBe(
      'EMODnet Aktywność człowieka',
    )
    expect(maritimeSourceLabel('SIPAM')).toBe('SIPAM')
  })

  it('translates EMODnet habitat energy, salinity and oxygen classes', () => {
    expect(maritimeHabitatEnergyLabel('Moderate')).toBe('Umiarkowana')
    expect(maritimeHabitatEnergyLabel('High')).toBe('Wysoka')
    expect(maritimeHabitatEnergyLabel('Low')).toBe('Niska')
    expect(maritimeHabitatSalinityLabel('Brackish')).toBe('Słonawe')
    expect(maritimeHabitatSalinityLabel('Marine')).toBe('Morskie')
    expect(maritimeHabitatSalinityLabel('Freshwater')).toBe('Słodkie')
    expect(maritimeHabitatOxygenLabel('Well oxygenated')).toBe(
      'Dobrze natleniona',
    )
    expect(maritimeHabitatOxygenLabel('Poorly oxygenated')).toBe(
      'Słabo natleniona',
    )
    expect(maritimeHabitatEnergyLabel('UNKNOWN_CLASS')).toBe(UNKNOWN_LABEL)
    expect(maritimeHabitatSalinityLabel('UNKNOWN_CLASS')).toBe(UNKNOWN_LABEL)
    expect(maritimeHabitatOxygenLabel('UNKNOWN_CLASS')).toBe(UNKNOWN_LABEL)
    expect(maritimeHabitatEnergyLabel(null)).toBe('—')
    expect(maritimeHabitatSalinityLabel('')).toBe('—')
    expect(maritimeHabitatOxygenLabel(undefined)).toBe('—')
  })

  it('translates EUNIS level-2 habitat descriptions and keeps unknown values labelled', () => {
    expect(
      maritimeEunisLevel2Label('MB3: Infralittoral coarse sediment'),
    ).toBe('MB3 — grube osady infralitoralu')
    expect(
      maritimeEunisLevel2Label('MC3: Circalittoral coarse sediment'),
    ).toBe('MC3 — grube osady cyrkalitoralu')
    expect(maritimeEunisLevel2Label('MB3')).toBe(
      'MB3 — grube osady infralitoralu',
    )
    expect(maritimeEunisLevel2Label('ZZ9: unknown source class')).toBe(
      UNKNOWN_LABEL,
    )
    expect(maritimeEunisLevel2Label(null)).toBe('—')
  })

  it('maps every distinct substrate label to its exact source value and round-trips', () => {
    const expected: Record<string, string> = {
      'coarse substrate': 'Grube osady',
      'mixed sediment': 'Osady mieszane',
      'fine sediment': 'Drobne osady',
      'hard substrate': 'Twarde dno',
      'soft substrate': 'Miękkie dno',
      mud: 'Muły',
      sand: 'Piaski',
      gravel: 'Żwir',
      rock: 'Skała',
    }
    const entries = Object.entries(LABEL_GROUPS.maritimeSubstrate)
    const labels = entries.map(([, label]) => label)

    expect(new Set(labels).size).toBe(labels.length)
    expect(Object.fromEntries(entries)).toEqual(expected)

    for (const [code, label] of entries) {
      const sourceValue = code.charAt(0).toUpperCase() + code.slice(1)

      expect(maritimeSubstrateLabel(code)).toBe(label)
      expect(maritimeSubstrateLabel(sourceValue)).toBe(label)
      expect(maritimeSubstrateQuery(label)).toBe(sourceValue)
      expect(maritimeSubstrateQuery(sourceValue)).toBe(sourceValue)
    }

    expect(maritimeSubstrateQuery('Twarde dno')).toBe('Hard substrate')
    expect(maritimeSubstrateQuery('Skała')).toBe('Rock')
    expect(maritimeSubstrateQuery('grube osady')).toBe('Coarse substrate')
    expect(maritimeSubstrateQuery('Grube osady')).toBe('Coarse substrate')
    expect(maritimeSubstrateQuery('Coarse substrate')).toBe('Coarse substrate')
    expect(maritimeSubstrateQuery('  ')).toBeUndefined()
    expect(maritimeSubstrateQuery('custom substrate')).toBe('custom substrate')
  })

  it('translates known MSFD BBHT descriptors and keeps unknown text secondary', () => {
    expect(maritimeMsfdBbhtLabel('Infralittoral coarse sediment')).toBe(
      'Grube osady infralitoralu',
    )
    expect(
      maritimeMsfdBbhtLabel('Circalittoral rock and biogenic reef'),
    ).toBe('Skały i rafy biogeniczne cyrkalitoralu')
    expect(
      maritimeMsfdBbhtLabel('Offshore circalittoral mixed sediment'),
    ).toBe('Osady mieszane cyrkalitoralu głębokiego')
    expect(maritimeMsfdBbhtLabel('Deep-sea mud')).toBe(
      'Głębokomorskie muły',
    )
    expect(maritimeMsfdBbhtLabel('Infralittoral rock and biogenic reef')).toBe(
      'Skały i rafy biogeniczne infralitoralu',
    )
    expect(maritimeMsfdBbhtLabel('Upper bathyal sediment')).toBe(
      'Osady batialu górnego',
    )

    expect(maritimeMsfdBbht('Infralittoral coarse sediment')).toEqual({
      label: 'Grube osady infralitoralu',
      raw: null,
    })
    expect(maritimeMsfdBbht('Unmapped benthic phrase')).toEqual({
      label: MARITIME_MSFD_UNKNOWN_LABEL,
      raw: 'Unmapped benthic phrase',
    })
    expect(maritimeMsfdBbht('  ')).toEqual({
      label: EMPTY_VALUE,
      raw: null,
    })
    expect(maritimeMsfdBbht(null)).toEqual({
      label: EMPTY_VALUE,
      raw: null,
    })
  })

  it('translates zone-only MSFD descriptors and keeps unknown single words secondary', () => {
    const zones: readonly (readonly [raw: string, label: string])[] = [
      ['Infralittoral', 'Infralitoral'],
      ['Circalittoral', 'Cyrkalitoral'],
      ['Offshore circalittoral', 'Cyrkalitoral głęboki'],
      ['Supralittoral', 'Supralitoral'],
      ['Mediolittoral', 'Mediolitoral'],
      ['Bathyal', 'Batial'],
      ['Upper bathyal', 'Batial górny'],
      ['Lower bathyal', 'Batial dolny'],
      ['Abyssal', 'Abysal'],
      ['Deep sea', 'Strefa głębokomorska'],
      ['Offshore deep sea', 'Strefa głębokomorska'],
    ]

    for (const [raw, label] of zones) {
      expect(maritimeMsfdBbht(raw), raw).toEqual({ label, raw: null })
      expect(maritimeMsfdBbhtLabel(raw.toUpperCase())).toBe(label)
    }

    expect(maritimeMsfdBbhtLabel('Offshore deep sea mud')).toBe(
      'Głębokomorskie muły',
    )
    expect(maritimeMsfdBbht('Unknownzone')).toEqual({
      label: MARITIME_MSFD_UNKNOWN_LABEL,
      raw: 'Unknownzone',
    })
  })

  it('parses string numerics and formats Polish decimals', () => {
    expect(formatMaritimeNumber('42.5')).toBe('42,5')
    expect(formatMaritimeNumber('120')).toBe('120')
    expect(formatMaritimeNumber('3.50', 2)).toBe('3,5')
    expect(formatMaritimeNumber('', 2)).toBe('—')
    expect(formatMaritimeNumber(null, 2)).toBe('—')
    expect(formatMaritimeNumber('not-a-number', 2)).toBe('—')
  })

  it('summarises only the dimensions present', () => {
    expect(
      maritimeDimensionsSummary({
        min_wreck_depth: '42.5',
        length: '120',
        width: '15',
      }),
    ).toBe('gł. 42,5 m · dł. 120 m')

    // The MVT coalesces to `_m`/`_mw`; both spellings must work.
    expect(
      maritimeDimensionsSummary({
        length_m: '90',
        power_mw: '21',
        n_turbines: '7',
        area_sqkm: '3.5',
      }),
    ).toBe('dł. 90 m · 21 MW · turbin: 7 · 3,5 km²')

    // Real SIPAM/EMODnet worker keys.
    expect(
      maritimeDimensionsSummary({
        length: '120',
        target_mw: '100',
        turbine_count: '8',
        area: '4.25',
      }),
    ).toBe('dł. 120 m · 100 MW · turbin: 8 · 4,25 km²')

    expect(
      maritimeDimensionsSummary({
        length: '120',
        target_mw: '100',
        number_of_turbines: '9',
        area: '4.5',
      }),
    ).toBe('dł. 120 m · 100 MW · turbin: 9 · 4,5 km²')

    expect(maritimeDimensionsSummary({})).toBe('—')
  })
})

describe('maritime popups', () => {
  const sipamProperties = {
    id: 'feature-1',
    name: 'Wrak testowy',
    name_short: 'W-1',
    feature_type: 'WRECK',
    status: 'obowiązujący',
    min_wreck_depth: '42.5',
    depth_m: '30',
    length: '120',
    width: '15',
    height: '8',
    area_official: '1000',
    source: 'SIPAM',
    license: 'CC BY 3.0 PL',
    attribution: MARITIME_SIPAM_ATTRIBUTION,
    description: 'NC-SA free text must never render',
  }

  it('renders a SIPAM feature popup with parsed string dimensions', () => {
    const html = maritimeFeaturePopupHtml(sipamProperties)

    expect(html).toContain('<dt>Nazwa</dt><dd>Wrak testowy</dd>')
    expect(html).toContain('<dt>Nazwa skrócona</dt><dd>W-1</dd>')
    expect(html).toContain('<dt>Typ</dt><dd>Wrak</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Obowiązujący</dd>')
    expect(html).toContain('<dt>Głębokość</dt><dd>42,5 m</dd>')
    expect(html).toContain('<dt>Długość</dt><dd>120 m</dd>')
    expect(html).toContain('<dt>Szerokość</dt><dd>15 m</dd>')
    expect(html).toContain('<dt>Wysokość</dt><dd>8 m</dd>')
    expect(html).toContain('<dt>Powierzchnia</dt><dd>')
    expect(html).toContain('km²')
    expect(html).toContain('<dt>Źródło</dt><dd>SIPAM</dd>')
    expect(html).toContain('<dt>Licencja</dt><dd>CC BY 3.0 PL</dd>')
    expect(html).toContain(MARITIME_SIPAM_ATTRIBUTION)
    expect(html).not.toContain('NC-SA free text')
    expect(html).not.toContain('description')
  })

  it('renders an EMODnet human-activity popup with MW, turbines and km²', () => {
    const html = maritimeFeaturePopupHtml({
      name: 'Farma Bałtyk',
      feature_type: 'WIND_FARM_POINT',
      status: 'Operational',
      power_mw: '21',
      number_of_turbines: '7',
      area: '3.5',
      source: 'EMODNET_HA',
      license: 'CC BY 4.0',
      attribution: MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION,
    })

    expect(html).toContain('<dt>Typ</dt><dd>Farma wiatrowa (punkt)</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Eksploatowana</dd>')
    expect(html).not.toContain('<dd>Operational</dd>')
    expect(html).toContain('<dt>Moc</dt><dd>21 MW</dd>')
    expect(html).toContain('<dt>Turbiny</dt><dd>7</dd>')
    expect(html).toContain('<dt>Powierzchnia (km²)</dt><dd>3,5 km²</dd>')
    expect(html).toContain(MARITIME_HUMAN_ACTIVITIES_ATTRIBUTION)
    expect(html).not.toContain(MARITIME_SIPAM_ATTRIBUTION)
  })

  it('renders an em dash for every missing dimension', () => {
    const html = maritimeFeaturePopupHtml({
      name: 'Bez wymiarów',
      feature_type: 'RESTRICTED_ZONE',
      source: 'SIPAM',
    })

    expect(html).toContain('<dt>Głębokość</dt><dd>—</dd>')
    expect(html).toContain('<dt>Długość</dt><dd>—</dd>')
    expect(html).toContain('<dt>Moc</dt><dd>—</dd>')
    expect(html).toContain('<dt>Turbiny</dt><dd>—</dd>')
    expect(html).toContain('<dt>Powierzchnia (km²)</dt><dd>—</dd>')
  })

  it('warns that bathymetry is not for navigation', () => {
    const html = bathymetryPopupHtml({
      elevation_m: -50,
      source: 'EMODNET_BATHY',
      license: 'CC BY 4.0',
      attribution: MARITIME_BATHYMETRY_ATTRIBUTION,
    })

    expect(html).toContain('<dt>Wysokość</dt><dd>-50 m</dd>')
    expect(html).toContain('nie do nawigacji')
    expect(html).toContain(MARITIME_BATHYMETRY_ATTRIBUTION)
  })

  it('marks habitats as modelled with EUNIS fields', () => {
    const html = habitatPopupHtml({
      eunis2019_code: 'MB33',
      eunis_level2: 'MB3: Infralittoral coarse sediment',
      substrate: 'Coarse substrate',
      biozone: 'Infralittoral',
      energy_class: 'Moderate',
      salinity: 'Brackish',
      oxygen: 'Well oxygenated',
      msfd_bbht: 'Infralittoral coarse sediment',
      confidence: 'MEDIUM',
      source: 'EMODNET_HABITATS',
      license: 'CC BY 4.0',
      attribution: MARITIME_HABITATS_ATTRIBUTION,
    })

    expect(html).toContain('<dt>Kod EUNIS</dt><dd>MB33</dd>')
    expect(html).toContain(
      '<dt>Poziom 2</dt><dd>MB3 — grube osady infralitoralu</dd>',
    )
    expect(html).not.toContain('MB3: Infralittoral coarse sediment')
    expect(html).toContain('<dt>Substrat</dt><dd>Grube osady</dd>')
    expect(html).toContain('<dt>Biozona</dt><dd>Infralitoral</dd>')
    expect(html).toContain('<dt>Klasa energii</dt><dd>Umiarkowana</dd>')
    expect(html).toContain('<dt>Zasolenie</dt><dd>Słonawe</dd>')
    expect(html).toContain('<dt>Tlen</dt><dd>Dobrze natleniona</dd>')
    expect(html).toContain(
      '<dt>MSFD BBHT</dt><dd>Grube osady infralitoralu</dd>',
    )
    expect(html).not.toContain('Infralittoral coarse sediment')
    expect(html).toContain('<dt>Pewność</dt><dd>Średnia</dd>')
    expect(html).toContain('<dt>Źródło</dt><dd>EMODnet Siedliska</dd>')
    expect(html).not.toContain('<dd>Coarse substrate</dd>')
    expect(html).not.toContain('<dd>Infralittoral</dd>')
    expect(html).not.toContain('<dd>Moderate</dd>')
    expect(html).not.toContain('<dd>Brackish</dd>')
    expect(html).not.toContain('<dd>Well oxygenated</dd>')
    expect(html).not.toContain('<dd>MEDIUM</dd>')
    expect(html).toContain('modelowane')
    expect(html).toContain(MARITIME_HABITATS_ATTRIBUTION)
  })

  it('shows a Polish fallback for an unknown MSFD BBHT descriptor with escaped raw secondary code', () => {
    const html = habitatPopupHtml({
      msfd_bbht: 'Unmapped <descriptor> & more',
      source: 'EMODNET_HABITATS',
    })

    expect(html).toContain(
      `<dt>MSFD BBHT</dt><dd>${MARITIME_MSFD_UNKNOWN_LABEL}` +
        `<code class="rf-popup__raw">Unmapped &lt;descriptor&gt; &amp; more</code></dd>`,
    )
    expect(html).not.toContain('<descriptor>')
  })

  it('translates circalittoral rock and biogenic reef in habitat popups', () => {
    const html = habitatPopupHtml({
      msfd_bbht: 'Circalittoral rock and biogenic reef',
      source: 'EMODNET_HABITATS',
    })

    expect(html).toContain(
      '<dt>MSFD BBHT</dt><dd>Skały i rafy biogeniczne cyrkalitoralu</dd>',
    )
    expect(html).not.toContain('Circalittoral rock and biogenic reef')
  })
})

describe('maritime legends', () => {
  it('defines depth intervals with distinct colours', () => {
    expect(MARITIME_DEPTH_LEGEND.map((entry) => entry.label)).toEqual([
      '0–20 m',
      '20–50 m',
      '50–100 m',
      'powyżej 100 m',
    ])
    expect(new Set(MARITIME_DEPTH_LEGEND.map((entry) => entry.color)).size).toBe(
      4,
    )
  })

  it('defines EUNIS level-2 colours for the Baltic classes', () => {
    const codes = MARITIME_EUNIS_LEVEL2_LEGEND.map((entry) => entry.code)

    expect(codes).toEqual(
      expect.arrayContaining(['MB1', 'MB3', 'MC1', 'MC3']),
    )
    expect(
      new Set(MARITIME_EUNIS_LEVEL2_LEGEND.map((entry) => entry.color)).size,
    ).toBe(MARITIME_EUNIS_LEVEL2_LEGEND.length)
  })

  it('lists restriction and wind-farm status entries', () => {
    expect(
      MARITIME_RESTRICTION_LEGEND.map((entry) => entry.type),
    ).toEqual(
      expect.arrayContaining([
        'RESTRICTED_ZONE',
        'SAFETY_ZONE',
        'TRAFFIC_ROUTE',
        'WRECK',
        'CABLE_PIPELINE',
      ]),
    )
    expect(MARITIME_WIND_STATUS_LEGEND.map((entry) => entry.status)).toEqual([
      'Operational',
      'Construction',
      'Planned',
      'Approved',
      'unknown',
    ])
  })

  it('never exposes the un-ingested investment-permit option', () => {
    expect(MARITIME_INFRASTRUCTURE_TYPES).not.toContain('INVESTMENT_PERMIT')
    expect(MARITIME_RESTRICTION_LEGEND.map((entry) => entry.type)).not.toContain(
      'INVESTMENT_PERMIT',
    )
  })
})
