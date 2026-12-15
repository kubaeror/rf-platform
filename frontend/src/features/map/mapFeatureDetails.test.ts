import { describe, expect, it } from 'vitest'

import { LAYER_IDS } from './mapLayers'
import {
  buildFeatureDetail,
  buildFeaturePopupHtml,
  renderFeaturePopupHtml,
} from './mapFeatureDetails'

function detailMap(
  layerId: string,
  properties: Record<string, unknown>,
): Record<string, string> {
  return Object.fromEntries(
    buildFeatureDetail(layerId, properties).map(({ label, value }) => [
      label,
      value,
    ]),
  )
}

describe('buildFeatureDetail', () => {
  it('maps network-site tile keys to Polish labels and translated values', () => {
    const details = detailMap(LAYER_IDS.networkSiteCircles, {
      site_category: 'BTS',
      network_type: 'NR',
      site_ref: 'SITE-42',
      status: 'ACTIVE',
      location_name: 'Warszawa Centrum',
    })

    expect(details).toMatchObject({
      Kategoria: 'BTS',
      'Typ sieci': '5G NR',
      Identyfikator: 'SITE-42',
      Status: 'Aktywna',
      Lokalizacja: 'Warszawa Centrum',
    })
  })

  it('formats airport, navaid, airspace and broadband values', () => {
    const airport = detailMap(LAYER_IDS.airportCircles, {
      ident: 'EPBA',
      icao: null,
      name: 'Bielsko',
      airport_type: 'large_airport',
      municipality: 'Bielsko-Biała',
      elevation_m: 0,
      source: 'OURAIRPORTS',
      license: 'Public Domain',
      attribution: 'OurAirports',
    })
    expect(airport.ICAO).toBe('EPBA')
    expect(airport.Typ).toBe('Duże lotnisko')
    expect(airport.Elewacja).toBe('0 m')

    const navaid = detailMap(LAYER_IDS.navaidCircles, {
      ident: 'WAW',
      frequency_hz: 114_900_000,
    })
    expect(navaid['Częstotliwość']).toBe('114.900 MHz')

    const airspace = detailMap(LAYER_IDS.airspaceFill, {
      name: 'CTR EPWA',
      lower_limit_m: 0,
      upper_limit_m: 1000,
    })
    expect(airspace['Dolna granica']).toBe('0 m')

    const broadband = detailMap(LAYER_IDS.broadbandSiteCircles, {
      name: 'SIIS node',
      snapshot_date: '2020-12-31',
    })
    expect(broadband['Data migawki']).toBe('31.12.2020')
  })

  it('uses the LoRaWAN formatting helpers and hides owner data', () => {
    const details = detailMap(LAYER_IDS.lorawanGatewayCircles, {
      gateway_id: 'gateway-1',
      net_id: '000013',
      tenant_id: 'ttn',
      eui: '0000000000000001',
      online: true,
      altitude_m: 0,
      source_updated_at: 1_764_840_000,
    })

    expect(details.Bramka).toBe('gateway-1')
    expect(details.Sieć).toBe('000013 / ttn')
    expect(details.EUI).toBe('00:00:00:00:00:00:00:01')
    expect(details.Status).toBe('Online')
    expect(details.Wysokość).toContain('0 m')
    expect(details['Aktualizacja źródła']).not.toBe('—')
    expect(Object.keys(details).join(' ')).not.toMatch(/owner|contact/i)
  })

  it('maps mesh role and source to Polish labels', () => {
    const details = detailMap(LAYER_IDS.meshNodeCirclesMeshtastic, {
      long_name: 'W7FED SANDIA',
      source: 'MESHTASTIC',
      role: 'ROUTER',
      node_id: '!010b5c24',
      battery_pct: 55,
      confidence: 0.9,
    })

    expect(details['Nazwa']).toBe('W7FED SANDIA')
    expect(details['Źródło']).toBe('Meshtastic')
    expect(details.Rola).toBe('Router')
    expect(details.Bateria).toBe('55%')
    expect(details.Pewność).toBe('0.90')
  })

  it('falls back to humanized rows with the raw key kept secondary', () => {
    expect(
      buildFeatureDetail('unknown-layer', { custom_key: '<b>x</b>' }),
    ).toEqual([
      { label: 'Custom key', value: '<b>x</b>', rawKey: 'custom_key' },
    ])
  })
})

describe('renderFeaturePopupHtml', () => {
  it('escapes labels, values and options and uses rf-popup classes', () => {
    const html = renderFeaturePopupHtml(
      [
        {
          label: 'Nazwa <script>',
          value: `Tom & Jerry "quoted" 'single' <img src=x>`,
        },
      ],
      {
        title: '<b>Title</b>',
        warning: 'Uwaga & <ostrzeżenie>',
        source: 'Źródło <x>',
        link: {
          href: 'https://example.test/?a=1&b="2"',
          label: 'Otwórz <link>',
        },
      },
    )

    expect(html).toContain('class="rf-popup"')
    expect(html).toContain('class="rf-popup__title"')
    expect(html).toContain('class="rf-popup__warning"')
    expect(html).toContain('class="rf-popup__source"')
    expect(html).toContain('class="rf-popup__link"')
    expect(html).toContain('&lt;script&gt;')
    expect(html).toContain(
      'Tom &amp; Jerry &quot;quoted&quot; &#39;single&#39; &lt;img src=x&gt;',
    )
    expect(html).toContain('&lt;b&gt;Title&lt;/b&gt;')
    expect(html).toContain('Uwaga &amp; &lt;ostrzeżenie&gt;')
    expect(html).not.toContain('<script>')
    expect(html).not.toContain('<img')
    expect(html).not.toContain('<b>')
  })

  it('drops unsafe link URLs and renders em dash for missing values', () => {
    const html = renderFeaturePopupHtml(
      [{ label: 'Brak', value: '' }],
      {
        link: { href: 'javascript:alert(1)', label: 'Zły link' },
      },
    )

    expect(html).toContain('<dt>Brak</dt><dd>—</dd>')
    expect(html).not.toContain('javascript:')
    expect(html).not.toContain('Zły link')
  })
})

describe('buildFeaturePopupHtml', () => {
  it('adds layer-specific warnings and translated rows', () => {
    const broadband = buildFeaturePopupHtml(
      LAYER_IDS.broadbandSiteCircles,
      { name: 'SIIS node', snapshot_date: '2020-12-31' },
    )
    expect(broadband).toContain('SIIS 2020 — dane archiwalne')
    expect(broadband).toContain('SIIS node')

    const airspace = buildFeaturePopupHtml(LAYER_IDS.airspaceFill, {
      name: 'CTR EPWA',
    })
    expect(airspace).toContain('Dane referencyjne — nie do nawigacji.')

    const lorawan = buildFeaturePopupHtml(
      LAYER_IDS.lorawanGatewayCircles,
      { gateway_id: 'gateway-1' },
    )
    expect(lorawan).toContain('Lokalizacja publiczna opublikowana')

    const mesh = buildFeaturePopupHtml(
      LAYER_IDS.meshNodeCirclesMeshtastic,
      { long_name: 'W7FED' },
    )
    expect(mesh).toContain('Meshtastic MQTT via MeshMap.net')
  })
})
