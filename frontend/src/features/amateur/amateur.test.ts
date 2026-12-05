import { describe, expect, it } from 'vitest'

import { formatDateTime } from '@/lib/format'
import type { AmateurNode } from '@/types/api'

import {
  AMATEUR_ALLSTAR_ATTRIBUTION,
  AMATEUR_ATTRIBUTIONS,
  AMATEUR_BRANDMEISTER_ATTRIBUTION,
  AMATEUR_DVREF_PENDING,
  AMATEUR_M17_ATTRIBUTION,
  AMATEUR_PZK_ATTRIBUTION,
  AMATEUR_STATUS_COLORS,
  AMATEUR_STATUS_COLOR_EXPRESSION,
  AMATEUR_STATUS_LEGEND,
  amateurNodePopupHtml,
  amateurStatusLabel,
  formatAmateurModes,
  formatAmateurOffsetHz,
  formatAmateurRxHz,
} from './amateur'

function makeNode(overrides: Partial<AmateurNode> = {}): AmateurNode {
  return {
    id: 1,
    network_id: 'PZK',
    network_name: 'PZK repeater map',
    external_id: '1906',
    callsign: 'SR5PZK',
    name: 'Warszawa Ursynów',
    modes: ['DMR', 'FM'],
    freq_hz: 439_400_000,
    offset_hz: -7_600_000,
    color_code: 1,
    ran: null,
    nac: null,
    lat: 52.2,
    lon: 21.0,
    location_text: 'Warszawa Ursynów',
    country_code: 'PL',
    status: 'on_air',
    last_seen_at: '2026-12-02T10:00:00Z',
    source_key: 'PZK',
    license: 'PZK database rights (private/non-commercial only)',
    attribution: AMATEUR_PZK_ATTRIBUTION,
    confidence: 'HIGH',
    fetched_at: '2026-12-02T10:05:00Z',
    ...overrides,
  }
}

describe('amateur source attributions', () => {
  it('uses the exact source strings required by each licence', () => {
    expect(AMATEUR_PZK_ATTRIBUTION).toBe('Dane: przemienniki.net / PZK')
    expect(AMATEUR_BRANDMEISTER_ATTRIBUTION).toBe('Dane: BrandMeister')
    expect(AMATEUR_ALLSTAR_ATTRIBUTION).toBe(
      'Dane: AllStarLink (CC BY-SA 4.0)',
    )
    expect(AMATEUR_M17_ATTRIBUTION).toBe(
      'M17 Project hostfiles (CC BY 4.0); data provided by DVRef',
    )
    expect(AMATEUR_ATTRIBUTIONS.PZK).toBe(AMATEUR_PZK_ATTRIBUTION)
    expect(AMATEUR_ATTRIBUTIONS.BRANDMEISTER).toBe(
      AMATEUR_BRANDMEISTER_ATTRIBUTION,
    )
    expect(AMATEUR_ATTRIBUTIONS.ALLSTAR).toBe(AMATEUR_ALLSTAR_ATTRIBUTION)
    expect(AMATEUR_ATTRIBUTIONS.M17).toBe(AMATEUR_M17_ATTRIBUTION)
  })

  it('keeps DVRef as a pending source, not as data attribution', () => {
    expect(AMATEUR_DVREF_PENDING).toContain('DVRef')
    expect(AMATEUR_DVREF_PENDING).toContain('oczekuje')
    expect(AMATEUR_ATTRIBUTIONS).not.toHaveProperty('DVREF')
  })
})

describe('amateur formatting helpers', () => {
  it('joins modes and shows unknown when the mask has no modes', () => {
    expect(formatAmateurModes(['DMR', 'FM'])).toBe('DMR, FM')
    expect(formatAmateurModes('DMR,FM')).toBe('DMR, FM')
    expect(formatAmateurModes([])).toBe('Nieznane')
    expect(formatAmateurModes('')).toBe('Nieznane')
    expect(formatAmateurModes(null)).toBe('Nieznane')
    expect(formatAmateurModes(undefined)).toBe('Nieznane')
  })

  it('formats signed offsets and the derived RX frequency', () => {
    expect(formatAmateurOffsetHz(600_000)).toBe('+0,600 MHz')
    expect(formatAmateurOffsetHz(-600_000)).toBe('-0,600 MHz')
    expect(formatAmateurOffsetHz(0)).toBe('0 MHz')
    expect(formatAmateurOffsetHz(null)).toBe('—')
    expect(formatAmateurRxHz(439_400_000, -7_600_000)).toBe('431,800 MHz')
    expect(formatAmateurRxHz(145_000_000, null)).toBe('145,000 MHz')
    expect(formatAmateurRxHz(null, 600_000)).toBe('—')
  })

  it('labels PZK statuses in Polish', () => {
    expect(amateurStatusLabel('on_air')).toBe('Na powietrzu')
    expect(amateurStatusLabel('off_air')).toBe('Wyłączony')
    expect(amateurStatusLabel('unknown')).toBe('Nieznany')
    expect(amateurStatusLabel(null)).toBe('—')
  })
})

describe('amateur map colours', () => {
  it('defines a status colour and legend entry for every PZK status', () => {
    for (const status of [
      'on_air',
      'off_air',
      'unknown',
      'testing',
      'building',
      'planned',
    ] as const) {
      expect(AMATEUR_STATUS_COLORS[status]).toMatch(/^#[0-9a-f]{6}$/i)
      expect(
        AMATEUR_STATUS_LEGEND.some((entry) => entry.status === status),
      ).toBe(true)
    }

    const expression = JSON.stringify(AMATEUR_STATUS_COLOR_EXPRESSION)
    for (const colour of Object.values(AMATEUR_STATUS_COLORS)) {
      expect(expression).toContain(colour)
    }
  })
})

describe('amateurNodePopupHtml', () => {
  it('shows the MVT fields and the exact PZK attribution before detail loads', () => {
    const html = amateurNodePopupHtml({
      node_id: '1906',
      callsign: 'SR5PZK',
      name: 'Warszawa Ursynów',
      modes: 'DMR,FM',
      status: 'on_air',
      freq_hz: 439_400_000,
      offset_hz: -7_600_000,
    })

    expect(html).toContain('SR5PZK')
    expect(html).toContain('Warszawa Ursynów')
    expect(html).toContain('DMR, FM')
    expect(html).toContain('<dt>TX</dt><dd>439,400 MHz</dd>')
    expect(html).toContain('<dt>RX</dt><dd>431,800 MHz</dd>')
    expect(html).toContain('<dt>Przesunięcie</dt><dd>-7,600 MHz</dd>')
    expect(html).toContain('Na powietrzu')
    expect(html).toContain(AMATEUR_PZK_ATTRIBUTION)
  })

  it('shows unknown modes instead of an empty list', () => {
    const html = amateurNodePopupHtml({
      callsign: 'SP5ABC',
      modes: '',
      status: 'unknown',
    })

    expect(html).toContain('<dt>Tryby</dt><dd>Nieznane</dd>')
  })

  it('adds network, location, updated and provenance from the detail payload', () => {
    const html = amateurNodePopupHtml(
      {
        node_id: '1906',
        callsign: 'SR5PZK',
        modes: 'DMR,FM',
        status: 'on_air',
        freq_hz: 439_400_000,
        offset_hz: -7_600_000,
      },
      makeNode(),
    )

    expect(html).toContain('<dt>Sieć</dt><dd>PZK repeater map</dd>')
    expect(html).toContain('<dt>Lokalizacja</dt><dd>Warszawa Ursynów</dd>')
    expect(html).toContain(
      `<dt>Aktualizacja</dt><dd>${formatDateTime('2026-12-02T10:00:00Z')}</dd>`,
    )
    expect(html).toContain(
      `<dt>Atrybucja</dt><dd>${AMATEUR_PZK_ATTRIBUTION}</dd>`,
    )
    expect(html).toContain(AMATEUR_PZK_ATTRIBUTION)
  })
})
