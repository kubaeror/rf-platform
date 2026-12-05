import {
  createExpression,
  type StylePropertySpecification,
} from '@maplibre/maplibre-gl-style-spec'
import { describe, expect, it } from 'vitest'

import type { BroadcastSiteDetail, BroadcastTransmitter } from '@/types/api'

import {
  DVB_ATTRIBUTION,
  DVB_LICENSE,
  DVB_SCOPE_COLORS,
  DVB_SCOPE_COLOR_EXPRESSION,
  DVB_SCOPE_LEGEND,
  DVB_SOURCE_LINK_LABEL,
  DVB_SOURCE_URL,
  dvbNetworkScope,
  dvbScopeLabel,
  dvbSitePopupHtml,
  formatDvbBandwidth,
  formatDvbErp,
  formatDvbValidRange,
} from './dvb'

function makeTransmitter(
  overrides: Partial<BroadcastTransmitter> = {},
): BroadcastTransmitter {
  return {
    id: 1,
    site_id: 42,
    site_external_id: 'TV-42',
    site_name: 'RTCN Warszawa',
    network: { id: 1, key: 'dvb:mux3', label: 'MUX3' },
    multiplex_id: 1,
    multiplex_key: 'dvb:mux3:uhf-33',
    block: '33',
    frequency_hz: 570_000_000,
    bandwidth_hz: 8_000_000,
    decision_number: 'DC.WRT.1.2026',
    decision_date: '2026-08-20',
    permit_status: 'Pozwolenie',
    is_experimental: false,
    is_current: true,
    erp_watts: 100_000,
    erp_dbw: 50,
    antenna_height_agl_m: 200,
    site_height_amsl_m: 300,
    polarization: 'H',
    antenna_type: 'DVB-1',
    antenna_configuration: null,
    radiation_pattern: null,
    system: 'DVB-T2',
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
      source_key: 'UKE_DVB',
      external_id: 'TV-42',
      name: 'RTCN Warszawa',
      city: 'Warszawa',
      address: 'ul. Testowa 1',
      voivodeship: 'MAZOWIECKIE',
      site_type: 'RTCN',
      height_amsl_m: 300,
      lat: 52.2,
      lon: 21.0,
      transmitter_count: transmitters.length,
      networks: ['MUX3'],
      blocks: ['33'],
      license: DVB_LICENSE,
      attribution: DVB_ATTRIBUTION,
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

describe('DVB scope helpers', () => {
  it('classifies UKE multiplex labels into national/local/experimental/cross-border scopes', () => {
    expect(dvbNetworkScope('MUX3')).toBe('national')
    expect(dvbNetworkScope('MUX8')).toBe('national')
    expect(dvbNetworkScope('MUXL1')).toBe('local')
    expect(dvbNetworkScope('MUXL7')).toBe('local')
    expect(dvbNetworkScope('DVB-T2 EKSPERYMENT')).toBe('experimental')
    expect(dvbNetworkScope('DVB-T2 eksperyment')).toBe('experimental')
    expect(dvbNetworkScope('MUX Litwa')).toBe('cross_border')
    // The map expression gives experimental precedence over every other scope.
    expect(dvbNetworkScope('MUX LITWA EKSPERYMENT')).toBe('experimental')
    expect(dvbNetworkScope('MUXL1 EKSPERYMENT')).toBe('experimental')
    expect(dvbNetworkScope(null)).toBe('unknown')
    expect(dvbNetworkScope(undefined)).toBe('unknown')
    expect(dvbNetworkScope('something else')).toBe('unknown')
  })

  it('has a Polish label and a distinct colour for every scope', () => {
    expect(dvbScopeLabel('national')).toBe('Krajowa')
    expect(dvbScopeLabel('local')).toBe('Lokalna')
    expect(dvbScopeLabel('experimental')).toBe('Eksperymentalna')
    expect(dvbScopeLabel('cross_border')).toBe('Przygraniczna')
    expect(dvbScopeLabel('unknown')).toBe('Inna')
    expect(new Set(Object.values(DVB_SCOPE_COLORS)).size).toBe(
      Object.values(DVB_SCOPE_COLORS).length,
    )
    expect(DVB_SCOPE_COLORS).toEqual({
      national: '#0ea5e9',
      local: '#84cc16',
      experimental: '#f472b6',
      cross_border: '#a78bfa',
      unknown: '#94a3b8',
    })
  })

  it('has a legend entry for every scope colour, including unknown', () => {
    expect(DVB_SCOPE_LEGEND.map((entry) => entry.scope)).toEqual([
      'national',
      'local',
      'experimental',
      'cross_border',
      'unknown',
    ])
    expect(
      DVB_SCOPE_LEGEND.find((entry) => entry.scope === 'unknown'),
    ).toMatchObject({ label: 'Inna', color: DVB_SCOPE_COLORS.unknown })
    expect(new Set(DVB_SCOPE_LEGEND.map((entry) => entry.color)).size).toBe(
      DVB_SCOPE_LEGEND.length,
    )
  })

  it('parses as a real MapLibre expression and gives experimental precedence', () => {
    const compiled = createExpression(
      DVB_SCOPE_COLOR_EXPRESSION,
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

    expect(colourFor('MUX3')).toBe('rgba(14,165,233,1)')
    expect(colourFor('MUXL1')).toBe('rgba(132,204,22,1)')
    expect(colourFor('DVB-T2 EKSPERYMENT')).toBe('rgba(244,114,182,1)')
    expect(colourFor('MUX Litwa')).toBe('rgba(167,139,250,1)')
    expect(colourFor('MUX3, MUXL1, DVB-T2 EKSPERYMENT')).toBe(
      'rgba(244,114,182,1)',
    )
    expect(colourFor('MUXL1, MUX Litwa')).toBe('rgba(167,139,250,1)')
    expect(colourFor('MUX3, MUXL1')).toBe('rgba(132,204,22,1)')
    expect(colourFor('MUX3, MUX8')).toBe('rgba(14,165,233,1)')
    expect(colourFor(undefined)).toBe('rgba(148,163,184,1)')
    expect(colourFor('something else')).toBe('rgba(148,163,184,1)')
  })
})

describe('DVB attribution and sources', () => {
  it('pins the exact Global Constraints attribution string', () => {
    expect(DVB_ATTRIBUTION).toBe(
      'Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji telewizyjnych pracujących w służbie radiodyfuzyjnej (DVB-T/T2), CC BY 4.0; dane przetworzone przez RF Platform.',
    )
    expect(DVB_LICENSE).toBe('CC BY 4.0')
    expect(DVB_SOURCE_URL).toBe('https://dane.gov.pl/pl/dataset/994')
    expect(DVB_SOURCE_LINK_LABEL).toBe('dane.gov.pl — zbiór 994')
  })
})

describe('DVB formatters', () => {
  it('formats ERP as kW above 1000 W and as W below it', () => {
    expect(formatDvbErp(100_000)).toBe('100 kW')
    expect(formatDvbErp(1_000)).toBe('1 kW')
    expect(formatDvbErp(100)).toBe('100 W')
    expect(formatDvbErp(null)).toBe('—')
    expect(formatDvbErp(undefined)).toBe('—')
  })

  it('formats bandwidth in whole MHz', () => {
    expect(formatDvbBandwidth(8_000_000)).toBe('8 MHz')
    expect(formatDvbBandwidth(7_000_000)).toBe('7 MHz')
    expect(formatDvbBandwidth(null)).toBe('—')
    expect(formatDvbBandwidth(0)).toBe('—')
  })

  it('formats the validity window from the current transmitters', () => {
    expect(
      formatDvbValidRange([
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
    expect(formatDvbValidRange([])).toBe('—')
  })
})

describe('dvbSitePopupHtml', () => {
  const properties = {
    site_id: 42,
    external_id: 'TV-42',
    name: 'RTCN Warszawa',
    voivodeship: 'MAZOWIECKIE',
    network: 'MUX3',
    block: '33',
    erp: 100_000,
    transmitter_count: 2,
  }

  it('renders the tile fields and the exact attribution', () => {
    const html = dvbSitePopupHtml(properties)

    expect(html).toContain('<dt>Stacja</dt><dd>RTCN Warszawa</dd>')
    expect(html).toContain('<dt>UKE ID</dt><dd>TV-42</dd>')
    expect(html).toContain('<dt>Województwo</dt><dd>MAZOWIECKIE</dd>')
    expect(html).toContain('<dt>Sieci</dt><dd>MUX3</dd>')
    expect(html).toContain('<dt>Bloki</dt><dd>33</dd>')
    expect(html).toContain('<dt>ERP (maks.)</dt><dd>100 kW</dd>')
    expect(html).toContain('<dt>Nadajniki</dt><dd>2</dd>')
    expect(html).toContain(`<p class="rf-popup__warning">${DVB_ATTRIBUTION}</p>`)
    expect(html).toContain(`href="${DVB_SOURCE_URL}"`)
    expect(html).toContain(DVB_SOURCE_LINK_LABEL)
    expect(html).not.toContain('<dt>Częstotliwości</dt>')
    expect(html).not.toContain('<dt>System</dt>')
  })

  it('adds frequency, system, bandwidth, polarization and validity from the detail payload', () => {
    const html = dvbSitePopupHtml(
      properties,
      makeDetail([
        makeTransmitter({
          frequency_hz: 570_000_000,
          system: 'DVB-T2',
          bandwidth_hz: 8_000_000,
          polarization: 'H',
          valid_from: '2026-08-20',
          valid_to: '2030-06-30',
        }),
        makeTransmitter({
          id: 2,
          frequency_hz: 191_500_000,
          system: 'DVB-T/T2',
          bandwidth_hz: 7_000_000,
          polarization: 'V',
          valid_from: '2025-01-01',
          valid_to: '2027-01-01',
        }),
      ]),
    )

    expect(html).toContain(
      '<dt>Częstotliwości</dt><dd>570,000 MHz, 191,500 MHz</dd>',
    )
    expect(html).toContain('<dt>System</dt><dd>DVB-T2, DVB-T/T2</dd>')
    expect(html).toContain('<dt>Szerokość</dt><dd>8 MHz, 7 MHz</dd>')
    expect(html).toContain('<dt>Polaryzacja</dt><dd>H, V</dd>')
    expect(html).toContain('<dt>Ważność</dt><dd>01.01.2025 – 30.06.2030</dd>')
    expect(html).toContain(DVB_ATTRIBUTION)
  })

  it('keeps a missing ERP as an em dash and escapes source text', () => {
    const html = dvbSitePopupHtml({
      external_id: 'TV-42',
      name: '<script>alert(1)</script>',
      erp: null,
    })

    expect(html).toContain('<dt>ERP (maks.)</dt><dd>—</dd>')
    expect(html).toContain('&lt;script&gt;alert(1)&lt;/script&gt;')
  })
})
