import { describe, expect, it } from 'vitest'

import { GLOSSARY_TERMS, searchGlossary } from './glossary'

describe('glossary', () => {
  it('contains the RF terms used across the application with Polish definitions', () => {
    const terms = GLOSSARY_TERMS.map((entry) => entry.term).join(' | ')

    expect(terms).toMatch(/ERP \/ EIRP/)
    expect(terms).toMatch(/dBm \/ dBW/)
    expect(terms).toMatch(/LOS i strefa Fresnela/)
    expect(terms).toMatch(/Lokator Maidenhead/)
    expect(terms).toMatch(/TERYT/)
    expect(terms).toMatch(/BTS/)
    expect(terms).toMatch(/5G NR/)
    expect(terms).toMatch(/SGP4 i TLE/)

    const ids = new Set<string>()
    for (const entry of GLOSSARY_TERMS) {
      expect(entry.id.trim().length).toBeGreaterThan(0)
      expect(ids.has(entry.id), entry.id).toBe(false)
      ids.add(entry.id)
      expect(entry.term.trim().length).toBeGreaterThan(0)
      expect(entry.definition.trim().length).toBeGreaterThan(20)
      expect(entry.definition).not.toMatch(/<[^>]+>/)
    }

    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === 'ERP / EIRP')?.definition,
    ).toContain('32,15')
    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === 'dBm / dBW')?.definition,
    ).toContain('30 dBm')
    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === 'LOS i strefa Fresnela')
        ?.definition,
    ).toMatch(/bez modelu terenu|nie model terenu/i)
    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === 'TERYT')?.definition,
    ).toMatch(/2 cyfry.*4 cyfry|województwo/i)
    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === '5G NR')?.definition,
    ).toMatch(/MIMO/)
    expect(
      GLOSSARY_TERMS.find((entry) => entry.term === 'BTS')?.definition,
    ).toContain('przypisuje im stany dopasowania')
  })

  it('searches names, aliases, and definitions case- and diacritic-insensitively', () => {
    expect(searchGlossary('').map((entry) => entry.id)).toEqual(
      GLOSSARY_TERMS.map((entry) => entry.id),
    )
    expect(searchGlossary('  ').map((entry) => entry.id)).toEqual(
      GLOSSARY_TERMS.map((entry) => entry.id),
    )

    expect(searchGlossary('fresnel').map((entry) => entry.id)).toEqual([
      'los-fresnel',
    ])
    expect(searchGlossary('FRESNEL').map((entry) => entry.id)).toEqual([
      'los-fresnel',
    ])
    expect(searchGlossary('lokator maidenhead').map((entry) => entry.id)).toEqual(
      ['maidenhead'],
    )
    expect(searchGlossary('teryt').map((entry) => entry.id)).toContain('teryt')
    expect(searchGlossary('eirp').map((entry) => entry.id)).toContain(
      'erp-eirp',
    )
    expect(searchGlossary('dBW').map((entry) => entry.id)).toEqual(
      expect.arrayContaining(['erp-eirp', 'dbm-dbw']),
    )
    expect(searchGlossary('stacja bazowa').map((entry) => entry.id)).toContain(
      'bts',
    )
    expect(searchGlossary('mimo').map((entry) => entry.id)).toEqual(['5g-nr'])
    expect(searchGlossary('predykcje').map((entry) => entry.id)).toEqual([
      'sgp4-tle',
    ])
    expect(searchGlossary('lodz').map((entry) => entry.id)).not.toContain(
      'teryt',
    )
  })

  it('returns an empty list for an unknown phrase', () => {
    expect(searchGlossary('zupełnie nieznana fraza')).toEqual([])
    expect(searchGlossary('xyzzy')).toEqual([])
  })
})
