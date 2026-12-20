import { describe, expect, it } from 'vitest'

import { EMPTY_VALUE, formatDateTime } from '@/lib/format'

import {
  ATLAS_ANCHOR_LABEL,
  ATLAS_APPROXIMATE_NOTE,
  ATLAS_ATTRIBUTION,
  ATLAS_PEERINGDB_PENDING,
  ATLAS_PEERINGDB_SECTION_NOTE,
  ATLAS_STATUS_COLORS,
  ATLAS_STATUS_LEGEND,
  atlasProbeExternalUrl,
  atlasProbePopupHtml,
  atlasStatusLabel,
  atlasStatusVariant,
  atlasTagLabel,
  formatAtlasLocation,
  formatAtlasTags,
  formatAtlasUptime,
  normalizeAtlasStatus,
} from './atlas'

describe('Atlas status helpers', () => {
  it('normalizes the stored status names case-insensitively', () => {
    expect(normalizeAtlasStatus('Connected')).toBe('connected')
    expect(normalizeAtlasStatus('DISCONNECTED')).toBe('disconnected')
    expect(normalizeAtlasStatus('Abandoned')).toBe('abandoned')
    expect(normalizeAtlasStatus('maintenance')).toBe('other')
    expect(normalizeAtlasStatus(null)).toBe('other')
  })

  it('labels every status and keeps unknown values distinct', () => {
    expect(atlasStatusLabel('Connected')).toBe('Połączony')
    expect(atlasStatusLabel('Disconnected')).toBe('Rozłączony')
    expect(atlasStatusLabel('Abandoned')).toBe('Porzucony')
    expect(atlasStatusLabel('Never Connected')).toBe('Nigdy niepołączony')
    expect(atlasStatusLabel('Written Off')).toBe('Wycofany')
    expect(atlasStatusLabel(null)).toBe('Inny')
    expect(atlasStatusVariant('connected')).toBe('success')
    expect(atlasStatusVariant('disconnected')).toBe('secondary')
    expect(atlasStatusVariant('abandoned')).toBe('outline')
  })

  it('covers every status with a unique colour and legend entry', () => {
    expect(Object.keys(ATLAS_STATUS_COLORS).sort()).toEqual([
      'abandoned',
      'connected',
      'disconnected',
      'never_connected',
      'other',
      'written_off',
    ])
    expect(new Set(Object.values(ATLAS_STATUS_COLORS)).size).toBe(6)
    expect(new Set(ATLAS_STATUS_LEGEND.map((entry) => entry.status)).size).toBe(
      6,
    )
    for (const entry of ATLAS_STATUS_LEGEND) {
      expect(entry.color).toBe(ATLAS_STATUS_COLORS[entry.status])
    }
  })
})

describe('Atlas probe formatting', () => {
  it('joins JSON arrays and MVT comma strings without duplicates', () => {
    expect(formatAtlasTags(['IPv4', 'Anchor'])).toBe('IPv4, Kotwica')
    expect(formatAtlasTags('Anchor,IPv4,Anchor')).toBe('Kotwica, IPv4')
    expect(formatAtlasTags('')).toBe(EMPTY_VALUE)
    expect(formatAtlasTags(null)).toBe(EMPTY_VALUE)
  })

  it('translates known Atlas source tags and preserves free-form tags', () => {
    expect(ATLAS_ANCHOR_LABEL).toBe('Kotwica')
    expect(atlasTagLabel('Anchor')).toBe('Kotwica')
    expect(atlasTagLabel('system:anchor')).toBe('Kotwica systemowa')
    expect(atlasTagLabel('IPv4')).toBe('IPv4')
    expect(atlasTagLabel('custom-tag')).toBe('custom-tag')
    expect(atlasTagLabel(null)).toBe(EMPTY_VALUE)
  })

  it('formats total uptime seconds from numbers and MVT text', () => {
    expect(formatAtlasUptime(100_000)).toBe('1 d 3 h 46 min')
    expect(formatAtlasUptime('3600')).toBe('1 h')
    expect(formatAtlasUptime(59)).toBe('59 s')
    expect(formatAtlasUptime(0)).toBe('0 s')
    expect(formatAtlasUptime(null)).toBe(EMPTY_VALUE)
    expect(formatAtlasUptime('oops')).toBe(EMPTY_VALUE)
  })

  it('shows approximate coordinates and the country when available', () => {
    expect(formatAtlasLocation(52.2297, 21.0122, 'pl')).toBe(
      '52.23, 21.01 · PL',
    )
    expect(formatAtlasLocation(null, null, 'PL')).toBe('PL')
    expect(formatAtlasLocation(52.2, 21.0, null)).toBe('52.20, 21.00')
    expect(formatAtlasLocation(null, null, null)).toBe(EMPTY_VALUE)
  })

  it('only links a positive numeric probe id', () => {
    expect(atlasProbeExternalUrl(1001)).toBe(
      'https://atlas.ripe.net/probes/1001/',
    )
    expect(atlasProbeExternalUrl('1001')).toBe(
      'https://atlas.ripe.net/probes/1001/',
    )
    expect(atlasProbeExternalUrl(null)).toBeNull()
    expect(atlasProbeExternalUrl('abc')).toBeNull()
    expect(atlasProbeExternalUrl(-1)).toBeNull()
  })
})

describe('atlasProbePopupHtml', () => {
  it('reads every enriched MVT field and links the public probe page', () => {
    const html = atlasProbePopupHtml({
      probe_id: 1001,
      status: 'Connected',
      asn_v4: 5617,
      is_anchor: true,
      tags: 'Anchor,IPv4',
      country_code: 'PL',
      first_connected: '2015-01-01T00:00:00Z',
      last_connected: '2026-12-01T00:00:00Z',
      total_uptime: '100000',
    })

    expect(html).toContain('<dt>ID</dt><dd>1001</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Połączony</dd>')
    expect(html).toContain('<dt>ASN</dt><dd>5617</dd>')
    expect(html).toContain('<dt>Kotwica</dt><dd>Tak</dd>')
    expect(html).toContain('<dt>Tagi</dt><dd>Kotwica, IPv4</dd>')
    expect(html).not.toContain('Anchor')
    expect(html).toContain('<dt>Kraj</dt><dd>PL</dd>')
    expect(html).toContain(
      `<dt>Pierwsze połączenie</dt><dd>${formatDateTime(
        '2015-01-01T00:00:00Z',
      )}</dd>`,
    )
    expect(html).toContain(
      `<dt>Ostatnie połączenie</dt><dd>${formatDateTime(
        '2026-12-01T00:00:00Z',
      )}</dd>`,
    )
    expect(html).toContain('<dt>Czas działania</dt><dd>1 d 3 h 46 min</dd>')
    expect(html).toContain(
      'href="https://atlas.ripe.net/probes/1001/"',
    )
    expect(html).toContain('target="_blank"')
    expect(html).toContain(ATLAS_APPROXIMATE_NOTE)
    expect(html).toContain(ATLAS_ATTRIBUTION)
    expect(html).not.toContain('description')
  })

  it('hides absent enriched values instead of inventing them', () => {
    const html = atlasProbePopupHtml({
      probe_id: 1002,
      status: 'Disconnected',
      asn_v4: null,
      is_anchor: null,
      tags: '',
      country_code: null,
      first_connected: null,
      last_connected: null,
      total_uptime: null,
    })

    expect(html).toContain('<dt>ID</dt><dd>1002</dd>')
    expect(html).toContain('<dt>Status</dt><dd>Rozłączony</dd>')
    expect(html).not.toContain('<dt>ASN')
    expect(html).not.toContain('<dt>Kotwica')
    expect(html).not.toContain('<dt>Tagi')
    expect(html).not.toContain('<dt>Kraj')
    expect(html).not.toContain('<dt>Pierwsze połączenie')
    expect(html).not.toContain('<dt>Ostatnie połączenie')
    expect(html).not.toContain('<dt>Czas działania')
    expect(html).toContain(ATLAS_ATTRIBUTION)
    expect(html).toContain(ATLAS_APPROXIMATE_NOTE)
  })

  it('omits the status row when the tile has no status', () => {
    const html = atlasProbePopupHtml({
      probe_id: 1004,
      asn_v4: 5617,
    })

    expect(html).toContain('<dt>ID</dt><dd>1004</dd>')
    expect(html).toContain('<dt>ASN</dt><dd>5617</dd>')
    expect(html).not.toContain('<dt>Status')
    expect(html).not.toContain('Inny')
    expect(html).toContain('RIPE Atlas, RIPE NCC')
  })

  it('escapes tile values before interpolating them into HTML', () => {
    const html = atlasProbePopupHtml({
      probe_id: 1003,
      status: 'Connected',
      tags: '<script>alert(1)</script>',
      country_code: 'P<L',
    })

    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;')
    expect(html).toContain('P&lt;L')
  })

  it('documents PeeringDB as available on the network section, not pending', () => {
    expect(ATLAS_PEERINGDB_SECTION_NOTE).toContain('PeeringDB')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).toContain('Sieć i miasta')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).toContain('AUP')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).toContain('niekomercyjne')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).not.toContain('oczekuje')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).not.toContain('Brak danych')
    expect(ATLAS_PEERINGDB_SECTION_NOTE).not.toContain(ATLAS_ATTRIBUTION)
    // Legacy export name kept as an alias for out-of-scope consumers.
    expect(ATLAS_PEERINGDB_PENDING).toBe(ATLAS_PEERINGDB_SECTION_NOTE)
  })
})
