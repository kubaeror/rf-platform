import {
  createExpression,
  type StylePropertySpecification,
} from '@maplibre/maplibre-gl-style-spec'
import { describe, expect, it } from 'vitest'

import type { BroadcastSiteDetail, BroadcastTransmitter } from '@/types/api'

import {
  DAB_ATTRIBUTION,
  DAB_LICENSE,
  DAB_SCOPE_COLORS,
  DAB_SCOPE_LEGEND,
  DAB_SCOPE_COLOR_EXPRESSION,
  dabNetworkScope,
  dabScopeLabel,
  dabSitePopupHtml,
  formatDabErp,
  formatDabValidRange,
} from './dab'

function makeTransmitter(
  overrides: Partial<BroadcastTransmitter> = {},
): BroadcastTransmitter {
  return {
    id: 1,
    site_id: 42,
    site_external_id: 'DAB-42',
    site_name: 'RTCN Warszawa',
    network: { id: 1, key: 'dab:muxr3', label: 'MUXR3' },
    multiplex_id: 1,
    multiplex_key: 'dab:muxr3:11a',
    block: '11A',
    frequency_hz: 216_928_000,
    bandwidth_hz: 1_536_000,
    decision_number: 'DC.WRT.1.2026',
    decision_date: '2026-08-20',
    permit_status: 'Pozwolenie',
    is_experimental: false,
    is_current: true,
    erp_watts: 10_000,
    erp_dbw: 40,
    antenna_height_agl_m: 200,
    site_height_amsl_m: 300,
    polarization: 'V',
    antenna_type: 'DAB-1A',
    antenna_configuration: null,
    radiation_pattern: null,
    system: 'T-DAB',
    valid_from: '2026-08-20',
    valid_to: '2030-06-30',
    first_seen: '2026-12-01T00:00:00Z',
    last_seen: '2026-12-01T00:00:00Z',
    ...overrides,
  }
}

function makeDetail(transmitters: BroadcastTransmitter[]): BroadcastSiteDetail {
  return {
    site: {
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
      transmitter_count: transmitters.length,
      networks: ['MUXR3'],
      blocks: ['11A'],
      license: DAB_LICENSE,
      attribution: DAB_ATTRIBUTION,
    },
    transmitters,
  }
}

const COLOR_PROPERTY_SPEC: StylePropertySpecification = {
  type: 'color',
  'property-type': 'data-driven',
  transition: false,
  default: '#000000',
  overridable: true,
}

describe('DAB+ scope helpers', () => {
  it('classifies UKE multiplex labels into national/local/experimental scopes', () => {
    expect(dabNetworkScope('MUXR3')).toBe('national')
    expect(dabNetworkScope('MUXRL WARSZAWA')).toBe('local')
    expect(dabNetworkScope('MUXR-ExpKRAKÓW')).toBe('experimental')
    expect(dabNetworkScope('MUXR-ExpANDRYCHÓW')).toBe('experimental')
    expect(dabNetworkScope(null)).toBe('unknown')
    expect(dabNetworkScope('something else')).toBe('unknown')
  })

  it('has a Polish label and a distinct colour for every scope', () => {
    expect(dabScopeLabel('national')).toBe('Krajowa')
    expect(dabScopeLabel('local')).toBe('Lokalna')
    expect(dabScopeLabel('experimental')).toBe('Eksperymentalna')
    expect(dabScopeLabel('regional')).toBe('Regionalna')
    expect(new Set(Object.values(DAB_SCOPE_COLORS)).size).toBe(
      Object.values(DAB_SCOPE_COLORS).length,
    )
  })

  it('has a legend entry for every scope colour, including unknown', () => {
    expect(DAB_SCOPE_LEGEND.map((entry) => entry.scope)).toEqual([
      'national',
      'regional',
      'local',
      'experimental',
      'unknown',
    ])
    expect(
      DAB_SCOPE_LEGEND.find((entry) => entry.scope === 'unknown'),
    ).toMatchObject({ label: 'Inna', color: DAB_SCOPE_COLORS.unknown })
    expect(new Set(DAB_SCOPE_LEGEND.map((entry) => entry.color)).size).toBe(
      DAB_SCOPE_LEGEND.length,
    )
  })

  it('parses as a real MapLibre expression and evaluates every scope', () => {
    const compiled = createExpression(
      DAB_SCOPE_COLOR_EXPRESSION,
      'circle-color',
      COLOR_PROPERTY_SPEC,
    )

    if (compiled.result !== 'success') {
      throw new Error(
        compiled.value.map((error) => error.message).join(', '),
      )
    }

    const colourFor = (network?: string) =>
      String(
        compiled.value.evaluate(
          { zoom: 6 },
          {
            type: 'Point',
            properties: network === undefined ? {} : { network },
          },
        ),
      )

    expect(colourFor('MUXR3')).toBe('rgba(245,158,11,1)')
    expect(colourFor('MUXRL WARSZAWA')).toBe('rgba(163,230,53,1)')
    expect(colourFor('MUXR-ExpKRAKÓW')).toBe('rgba(244,114,182,1)')
    expect(colourFor('Eksperymentalna')).toBe('rgba(244,114,182,1)')
    expect(colourFor('REGIONAL')).toBe('rgba(56,189,248,1)')
    expect(colourFor('MUXR3, MUXRL WARSZAWA')).toBe('rgba(245,158,11,1)')
    expect(colourFor(undefined)).toBe('rgba(148,163,184,1)')
    expect(colourFor('something else')).toBe('rgba(148,163,184,1)')
  })
})

describe('DAB+ attribution', () => {
  it('pins the exact Global Constraints attribution string', () => {
    expect(DAB_ATTRIBUTION).toBe(
      'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.',
    )
  })
})

describe('DAB+ formatters', () => {
  it('formats ERP as kW above 1000 W and as W below it', () => {
    expect(formatDabErp(10_000)).toBe('10 kW')
    expect(formatDabErp(1_000)).toBe('1 kW')
    expect(formatDabErp(100)).toBe('100 W')
    expect(formatDabErp(null)).toBe('—')
    expect(formatDabErp(undefined)).toBe('—')
  })

  it('formats the validity window from the current transmitters', () => {
    expect(
      formatDabValidRange([
        makeTransmitter({
          valid_from: '2026-08-20',
          valid_to: '2030-06-30',
        }),
        makeTransmitter({
          valid_from: '2025-01-01',
          valid_to: '2027-01-01',
        }),
      ]),
    ).toBe('01.01.2025 – 30.06.2030')
    expect(formatDabValidRange([])).toBe('—')
  })
})

describe('dabSitePopupHtml', () => {
  it('renders the tile fields and the exact attribution', () => {
    const html = dabSitePopupHtml({
      site_id: 42,
      external_id: 'DAB-42',
      name: 'RTCN Warszawa',
      voivodeship: 'MAZOWIECKIE',
      network: 'MUXR3',
      block: '11A',
      erp: 10_000,
      transmitter_count: 2,
    })

    expect(html).toContain('<dt>Stacja</dt><dd>RTCN Warszawa</dd>')
    expect(html).toContain('<dt>UKE ID</dt><dd>DAB-42</dd>')
    expect(html).toContain('<dt>Województwo</dt><dd>MAZOWIECKIE</dd>')
    expect(html).toContain('<dt>Sieci</dt><dd>MUXR3</dd>')
    expect(html).toContain('<dt>Bloki</dt><dd>11A</dd>')
    expect(html).toContain('<dt>ERP (maks.)</dt><dd>10 kW</dd>')
    expect(html).toContain('<dt>Nadajniki</dt><dd>2</dd>')
    expect(html).toContain(DAB_ATTRIBUTION)
    expect(html).not.toContain('<dt>Częstotliwości</dt>')
  })

  it('adds frequency, polarization and validity from the detail payload', () => {
    const html = dabSitePopupHtml(
      {
        site_id: 42,
        external_id: 'DAB-42',
        name: 'RTCN Warszawa',
        voivodeship: 'MAZOWIECKIE',
        network: 'MUXR3',
        block: '11A',
        erp: 10_000,
        transmitter_count: 2,
      },
      makeDetail([
        makeTransmitter({
          frequency_hz: 201_072_000,
          polarization: 'V',
          valid_from: '2026-08-20',
          valid_to: '2030-06-30',
        }),
        makeTransmitter({
          id: 2,
          frequency_hz: 176_640_000,
          polarization: 'H',
          valid_from: '2025-01-01',
          valid_to: '2027-01-01',
        }),
      ]),
    )

    expect(html).toContain(
      '<dt>Częstotliwości</dt><dd>201,072 MHz, 176,640 MHz</dd>',
    )
    expect(html).toContain('<dt>Polaryzacja</dt><dd>V, H</dd>')
    expect(html).toContain('<dt>Ważność</dt><dd>01.01.2025 – 30.06.2030</dd>')
    expect(html).toContain(DAB_ATTRIBUTION)
  })

  it('keeps a missing ERP as an em dash and escapes source text', () => {
    const html = dabSitePopupHtml({
      external_id: 'DAB-42',
      name: '<script>alert(1)</script>',
      erp: null,
    })

    expect(html).toContain('<dt>ERP (maks.)</dt><dd>—</dd>')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
  })
})
