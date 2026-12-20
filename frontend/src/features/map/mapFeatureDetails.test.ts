import { describe, expect, it } from 'vitest'

import { formatCount } from '@/lib/format'
import {
  APPROXIMATE_ROUTE_WARNING,
  CLOUDFLARE_RADAR_SAMPLE_NOTE,
  COVERAGE_AGGREGATE_NOTE,
  COVERAGE_ATTRIBUTION,
  DECLARED_IXP_CAPACITY_NOTE,
  DECLARED_IXP_METRIC_NOTE,
  LANDING_PRECISION_NOTE,
  MEASURED_PERF_METRIC_NOTE,
  NETWORK_ATTRIBUTION,
  PATH_APPROXIMATE_WARNING,
  PATH_COMPLETE_CAPACITY_NOTE,
  PATH_INCOMPLETE_CAPACITY_NOTE,
  ROUTE_CAPACITY_NOTE,
} from '@/features/network/network'

import { LAYER_IDS } from './mapLayers'
import {
  buildFeatureDetail,
  buildFeaturePopupHtml,
  buildFeatureSummary,
  isApproximateFlag,
  isLandingLayer,
  isNetworkLayer,
  isRouteLayer,
  landingDetailRows,
  renderFeaturePopupHtml,
  routeDetailRows,
  withPopupContextLinks,
} from './mapFeatureDetails'
import {
  ASN_PRESENCE_LOGICAL_NOTE,
  EXTERNAL_LANDING_LABEL,
  NETWORK_CITY_LOCATION_WARNING,
  PATH_HIGHLIGHT_NOTICE,
  pathHighlightFeatureCollection,
} from './networkLayers'
import type { NetworkPath } from '@/types/api'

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

  it('translates booleans and enums for every specialized layer family', () => {
    const bts = detailMap(LAYER_IDS.btsSiteCircles, {
      site_key: 'uke:1',
      operator_key: 'orange',
      match_state: 'MATCHED',
      confidence: 99,
      network_types: 'LTE,NR',
      status: 'ACTIVE',
      has_uke: true,
      has_opencellid: false,
    })
    expect(bts).toMatchObject({
      Operator: 'Orange',
      'Stan dopasowania': 'Połączone',
      'Typy sieci': 'LTE, 5G NR',
      Status: 'Aktywna',
      'Pozwolenie UKE': 'Tak',
      'Obserwacja OpenCelliD': 'Nie',
      Pewność: '99%',
    })

    const drap = detailMap(LAYER_IDS.drapHaf, {
      haf_mhz: 7.2,
      lat: 52,
      lon: 21,
      valid_at: '2026-12-04T09:31:00Z',
    })
    expect(drap['HAF 1 dB']).toBe('7,2 MHz')
    expect(drap.Szerokość).toBe('52,0°N')
    expect(drap.Długość).toBe('21,0°E')
    expect(drap.Ważne).toBe('04.12.2026 09:31 UTC')

    const air = detailMap(LAYER_IDS.airQualityCircles, {
      name: 'Warszawa Krucza',
      city: 'Warszawa',
      aqi: 3,
      category: 'Umiarkowany',
      observed_at: 1_764_840_000,
    })
    expect(air.Stacja).toBe('Warszawa Krucza')
    expect(air['Kategoria AQI']).toBe('Dostateczny (3)')

    const dab = detailMap(LAYER_IDS.broadcastSiteCircles, {
      name: 'RTCN Warszawa',
      external_id: 'DAB-42',
      voivodeship: 'MAZOWIECKIE',
      network: 'MUXR3',
      block: '11A',
      erp: 10_000,
      transmitter_count: 2,
    })
    expect(dab).toMatchObject({
      Stacja: 'RTCN Warszawa',
      'ERP (maks.)': '10 kW',
      Nadajniki: '2',
      Licencja: 'CC BY 4.0',
    })

    const dvb = detailMap(LAYER_IDS.broadcastDvbSiteCircles, {
      name: 'RTCN Warszawa',
      external_id: 'TV-42',
      network: 'MUX3',
      block: '33',
      erp: 100_000,
      transmitter_count: 2,
    })
    expect(dvb['ERP (maks.)']).toBe('100 kW')

    const amateur = detailMap(LAYER_IDS.amateurNodeCircles, {
      node_id: '1906',
      callsign: 'SR5PZK',
      name: 'Warszawa Ursynów',
      modes: 'DMR,FM',
      status: 'on_air',
      freq_hz: 439_400_000,
      offset_hz: -7_600_000,
    })
    expect(amateur).toMatchObject({
      Tryby: 'DMR, FM',
      Status: 'Na powietrzu',
      TX: '439,400 MHz',
      RX: '431,800 MHz',
      Przesunięcie: '-7,600 MHz',
    })

    const maritime = detailMap(LAYER_IDS.maritimeFeatureWreckCircles, {
      name: 'Wrak testowy',
      feature_type: 'WRECK',
      status: 'obowiązujący',
      min_wreck_depth: '42.5',
      length_m: '120',
      source: 'SIPAM',
    })
    expect(maritime).toMatchObject({
      Nazwa: 'Wrak testowy',
      Typ: 'Wrak',
      Status: 'Obowiązujący',
      Głębokość: '42,5 m',
      Długość: '120 m',
      Źródło: 'SIPAM',
    })

    const bathymetry = detailMap(LAYER_IDS.bathymetryLines, {
      external_id: 'B-1',
      elevation_m: -50,
      source: 'EMODNET_BATHY',
    })
    expect(bathymetry.Wysokość).toBe('-50 m')

    const habitat = detailMap(LAYER_IDS.seabedHabitatFill, {
      eunis2019_code: 'MB33',
      eunis_level2: 'MB3: Infralittoral coarse sediment',
      substrate: 'Coarse substrate',
      biozone: 'Infralittoral',
      energy_class: 'Moderate',
      salinity: 'Brackish',
      oxygen: 'Well oxygenated',
      msfd_bbht: 'Circalittoral rock and biogenic reef',
      confidence: 'MEDIUM',
      source: 'EMODNET_HABITATS',
    })
    expect(habitat).toMatchObject({
      'Kod EUNIS': 'MB33',
      'Poziom 2': 'MB3 — grube osady infralitoralu',
      Substrat: 'Grube osady',
      Biozona: 'Infralitoral',
      'Klasa energii': 'Umiarkowana',
      Zasolenie: 'Słonawe',
      Tlen: 'Dobrze natleniona',
      'MSFD BBHT': 'Skały i rafy biogeniczne cyrkalitoralu',
      Pewność: 'Średnia',
    })
    expect(
      buildFeatureDetail(LAYER_IDS.seabedHabitatFill, {
        msfd_bbht: 'Circalittoral rock and biogenic reef',
      }),
    ).toContainEqual({
      label: 'MSFD BBHT',
      value: 'Skały i rafy biogeniczne cyrkalitoralu',
    })
    expect(
      buildFeatureDetail(LAYER_IDS.seabedHabitatFill, {
        msfd_bbht: 'Unmapped source text',
      }),
    ).toContainEqual({
      label: 'MSFD BBHT',
      value: 'Nieznany opis siedliska',
      rawValue: 'Unmapped source text',
    })
    expect(Object.values(habitat)).not.toContain('Moderate')
    expect(Object.values(habitat)).not.toContain('Brackish')
    expect(Object.values(habitat)).not.toContain('Well oxygenated')
    expect(Object.values(habitat)).not.toContain(
      'MB3: Infralittoral coarse sediment',
    )

    const atlas = detailMap(LAYER_IDS.atlasProbeCircles, {
      probe_id: 1001,
      status: 'Connected',
      asn_v4: 5617,
      is_anchor: true,
      tags: 'Anchor,IPv4',
      country_code: 'PL',
      total_uptime: '100000',
    })
    expect(atlas).toMatchObject({
      ID: '1001',
      Status: 'Połączony',
      ASN: '5617',
      Kotwica: 'Tak',
      Tagi: 'Kotwica, IPv4',
      Kraj: 'PL',
    })
    expect(atlas).not.toHaveProperty('Anchor')

    const cell = detailMap(LAYER_IDS.cellSiteCircles, {
      cell_id: 123456,
      external_id: 'NR:260:6:123:456',
      radio: 'NR',
      mcc: 260,
      mnc: 6,
      lac: 123,
      range_m: 1500,
      samples: 42,
    })
    expect(cell).toMatchObject({
      Radio: '5G NR',
      MCC: '260',
      CID: '123456',
      Zasięg: '1500 m',
      Próbki: '42',
    })

    const satellite = detailMap(LAYER_IDS.satellitePositionCircles, {
      name: 'ISS',
      norad_cat_id: 25544,
      altitude_km: 420,
      velocity_km_s: 7.66,
      tle_age_hours: 1.5,
    })
    expect(satellite.NORAD).toBe('25544')
    expect(satellite.Wysokość).toContain('km')
    expect(satellite.Prędkość).toContain('km/s')
    expect(satellite['Wiek TLE']).toContain('h')

    const repeater = detailMap(LAYER_IDS.liveRepeaterCircles, {
      id: 'repeater-1',
      source_type: 'BRANDMEISTER',
      callsign: 'SP5E2E',
      name: 'Warszawa',
      status: 'ONLINE',
      repeater_kind: 'REPEATER',
      freq_tx_hz: 439_375_000,
    })
    expect(repeater).toMatchObject({
      Rodzaj: 'Przemiennik',
      Status: 'Online',
      Źródło: 'BrandMeister',
      'Częstotliwość TX': '439.375 MHz',
    })

    const sonde = detailMap(LAYER_IDS.liveSondeCircles, {
      serial: 'E2E-SONDE',
      status: 'ACTIVE',
      sonde_type: 'RS41',
      frequency_hz: 403_000_000,
      latest_alt_m: 12_345,
    })
    expect(sonde).toMatchObject({
      Serial: 'E2E-SONDE',
      Status: 'Aktywna',
      'Typ sondy': 'RS41',
    })
    expect(sonde['Częstotliwość']).toBe('403.000 MHz')

    const aprs = detailMap(LAYER_IDS.liveAprsCircles, {
      callsign: 'SQ9IAB-13',
      packet_type: 'WEATHER',
      altitude_m: 100,
      speed_kmh: 12.5,
      course_deg: 90,
      symbol_table: '/',
      symbol_code: '_',
      confidence: 'HIGH',
      last_seen: 1_764_840_000,
      has_weather: true,
      temp_c: 10.5,
    })
    expect(aprs).toMatchObject({
      'Typ pakietu': 'Pogoda',
      Prędkość: '12,5 km/h',
      Kurs: '90,0°',
      Pewność: 'Wysoka',
      Pogoda: 'Tak',
      Temperatura: '10,5 °C',
    })

    const webSdr = detailMap(LAYER_IDS.webSdrCircles, {
      id: 'web-sdr-1',
      name: 'WebSDR Warszawa',
      sdr_type: 'WEBSDR',
      status: 'ONLINE',
      bands: '80m,40m',
      users: 3,
      users_max: 20,
      ext_api: 0,
    })
    expect(webSdr).toMatchObject({
      Typ: 'WebSDR',
      Status: 'Online',
      Użytkownicy: '3 / 20',
      API: 'Tylko web',
    })
  })

  it('maps every style layer id to curated rows or an intentional empty overlay', () => {
    const overlayIds = new Set<string>([
      LAYER_IDS.selectedHalo,
      LAYER_IDS.scanCircle,
      LAYER_IDS.sondeTrackLine,
      LAYER_IDS.sondeHalo,
      LAYER_IDS.losLine,
      LAYER_IDS.losTarget,
      LAYER_IDS.measureLine,
      LAYER_IDS.measureCircle,
      LAYER_IDS.measurePoints,
      LAYER_IDS.maidenheadGridLines,
      LAYER_IDS.maidenheadGridLabels,
    ])
    const sample: Record<string, unknown> = {
      id: 'obj-1',
      name: 'Obiekt testowy',
      station_name: 'Stacja testowa',
      callsign: 'SP1ABC',
      site_category: 'BTS',
      network_type: 'LTE',
      site_ref: 'SITE-1',
      status: 'ACTIVE',
      location_name: 'Warszawa',
      city: 'Warszawa',
      commune: 'Warszawa',
      street: 'Testowa',
      source: 'SIPAM',
      license: 'CC BY 4.0',
      attribution: 'Atrybucja',
      category: 'TOWER',
      operator: 'Operator',
      operator_name: 'Operator',
      snapshot_date: '2020-12-31',
      ident: 'WAW',
      icao: 'EPWA',
      iata: 'WAW',
      airport_type: 'large_airport',
      municipality: 'Warszawa',
      elevation_m: 110,
      navaid_type: 'VOR',
      frequency_hz: 114_900_000,
      freq_tx_hz: 439_375_000,
      freq_hz: 439_400_000,
      offset_hz: -7_600_000,
      associated_airport: 'EPWA',
      airspace_type: 'CTR',
      airspace_class: 'C',
      lower_limit_m: 0,
      upper_limit_m: 1000,
      gateway_id: 'gw-1',
      external_id: 'ext-1',
      net_id: '000013',
      tenant_id: 'ttn',
      eui: '0000000000000001',
      online: true,
      antenna_placement: 'OUTDOOR',
      antenna_count: 1,
      altitude_m: 10,
      latest_alt_m: 12_345,
      frequency_plan: 'EU_863_870',
      frequency_plan_source: 'inferred_pl',
      source_updated_at: 1_764_840_000,
      long_name: 'Węzeł testowy',
      short_name: 'WT',
      role: 'ROUTER',
      node_id: '!1',
      battery_pct: 50,
      confidence: 0.9,
      last_seen: 1_764_840_000,
      station_kind: 'FB',
      source_type: 'BRANDMEISTER',
      site_key: 'uke:1',
      operator_key: 'orange',
      match_state: 'MATCHED',
      has_uke: true,
      has_opencellid: false,
      network_types: 'LTE,NR',
      haf_mhz: 7.2,
      lat: 52,
      lon: 21,
      valid_at: '2026-12-04T09:31:00Z',
      aqi: 3,
      observed_at: 1_764_840_000,
      voivodeship: 'MAZOWIECKIE',
      network: 'MUXR3',
      block: '11A',
      erp: 10_000,
      transmitter_count: 2,
      modes: 'DMR,FM',
      probe_id: 1001,
      asn_v4: 5617,
      is_anchor: true,
      tags: 'Anchor,IPv4',
      country_code: 'PL',
      first_connected: '2025-01-01T00:00:00Z',
      last_connected: '2026-12-01T00:00:00Z',
      total_uptime: '100000',
      radio: 'NR',
      mcc: 260,
      mnc: 6,
      lac: 123,
      cell_id: 456,
      range_m: 1500,
      samples: 42,
      norad_cat_id: 25544,
      altitude_km: 420,
      velocity_km_s: 7.66,
      tle_age_hours: 1.5,
      min_wreck_depth: '42.5',
      depth_m: '40',
      length_m: '120',
      width_m: '15',
      height_m: '8',
      area_official: '1200',
      area_calculated: '1100',
      area_sqkm: '3.5',
      power_mw: '21',
      target_mw: '20',
      n_turbines: '7',
      turbine_count: '7',
      number_of_turbines: '7',
      feature_type: 'WRECK',
      eunis2019_code: 'MB33',
      eunis_level2: 'MB3',
      substrate: 'Coarse substrate',
      biozone: 'Infralittoral',
      energy_class: 'Moderate',
      salinity: 'Brackish',
      oxygen: 'Well oxygenated',
      msfd_bbht: 'x',
      repeater_kind: 'REPEATER',
      sonde_type: 'RS41',
      packet_type: 'WEATHER',
      speed_kmh: 12.5,
      course_deg: 90,
      symbol_table: '/',
      symbol_code: '_',
      has_weather: true,
      temp_c: 10.5,
      sdr_type: 'WEBSDR',
      bands: '80m,40m',
      users: 3,
      users_max: 20,
      ext_api: 0,
    }

    for (const [key, layerId] of Object.entries(LAYER_IDS)) {
      const rows = buildFeatureDetail(layerId, sample)

      if (overlayIds.has(layerId)) {
        expect(rows, `${key}:${layerId}`).toEqual([])
      } else {
        expect(rows.length, `${key}:${layerId}`).toBeGreaterThan(0)
      }

      for (const row of rows) {
        expect(row.rawKey, `${layerId}:${row.label}`).toBeUndefined()
        expect(row.label, layerId).not.toBe('')
        expect(row.label, layerId).not.toContain('_')
        expect(row.value, `${layerId}:${row.label}`).not.toMatch(
          /^(true|false)$/i,
        )
      }

      const summary = buildFeatureSummary(layerId, {}, [21, 52])
      expect(summary.title, layerId).not.toBe('')
      expect(summary.title, layerId).not.toBe(layerId)
    }
  })

  it('falls back to a Polish generic title for an unknown style layer', () => {
    expect(
      buildFeatureSummary('some-unknown-style', {}, [21, 52]).title,
    ).toBe('Obiekt mapy')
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

  it('renders raw secondary values as escaped code', () => {
    const html = renderFeaturePopupHtml([
      {
        label: 'MSFD BBHT',
        value: 'Nieznany opis siedliska',
        rawValue: 'Unmapped <source> & text',
      },
    ])

    expect(html).toContain(
      '<dt>MSFD BBHT</dt><dd>Nieznany opis siedliska' +
        '<code class="rf-popup__raw">Unmapped &lt;source&gt; &amp; text</code></dd>',
    )
    expect(html).not.toContain('<source>')
  })
})

describe('BTS cluster feature details', () => {
  it('formats the cluster count as a Polish detail row and summary', () => {
    for (const layerId of [
      LAYER_IDS.btsClusterCircles,
      LAYER_IDS.btsClusterLabels,
    ]) {
      expect(detailMap(layerId, { count: 12 })).toEqual({
        'Liczba stacji': '12',
      })
      const summary = buildFeatureSummary(layerId, { count: 12 }, [21, 52])
      expect(summary.title).toBe('Klaster BTS')
      expect(summary.subtitle).toBe('12 stacji')
    }
  })

  it('builds the count popup with the Przybliż action and safe text', () => {
    const html = buildFeaturePopupHtml(LAYER_IDS.btsClusterCircles, {
      count: 12,
    })

    expect(html).toContain('Klaster BTS: 12 stacji — przybliż')
    expect(html).toContain('<dt>Liczba stacji</dt><dd>12</dd>')
    expect(html).toContain('class="rf-popup__action"')
    expect(html).toContain('data-bts-cluster-zoom="true"')
    expect(html).toContain('>Przybliż</button>')
    expect(html).not.toContain('<script')

    const missing = buildFeaturePopupHtml(LAYER_IDS.btsClusterCircles, {})
    expect(missing).toContain('Klaster BTS: 0 stacji — przybliż')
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

describe('network feature details', () => {
  it('detects every network style layer', () => {
    for (const layerId of [
      LAYER_IDS.networkCityCircles,
      LAYER_IDS.networkCityLabels,
      LAYER_IDS.networkCityBoundaryFill,
      LAYER_IDS.networkCityBoundaryLines,
      LAYER_IDS.networkFacilityCircles,
      LAYER_IDS.networkIxpCircles,
    ]) {
      expect(isNetworkLayer(layerId), layerId).toBe(true)
    }
    expect(isNetworkLayer(LAYER_IDS.stationCircles)).toBe(false)
    expect(isNetworkLayer('unknown')).toBe(false)
  })

  it('renders city network rows with declared capacity, note and attributions', () => {
    const properties = {
      city_id: 7,
      name: 'Testowo',
      country_code: 'PL',
      population: 1200000,
      facility_count: 12,
      ixp_count: 3,
      declared_ixp_speed_mbps: 140000,
      raw: 'SHOULD_NOT_LEAK',
      contact_email: 'secret@example.test',
    }

    expect(
      detailMap(LAYER_IDS.networkCityCircles, properties),
    ).toEqual({
      Kraj: 'PL',
      Populacja: formatCount(1_200_000),
      Obiekty: '12',
      IXP: '3',
      'Deklarowana pojemność IXP': `140 Gb/s — ${DECLARED_IXP_CAPACITY_NOTE}`,
      Źródła: NETWORK_ATTRIBUTION,
    })

    const html = buildFeaturePopupHtml(
      LAYER_IDS.networkCityCircles,
      properties,
      { point: { lat: 52.2297, lon: 21.0122 }, zoom: 8 },
    )
    expect(html).toContain(
      '<p class="rf-popup__title">Miasto — sieć</p>',
    )
    expect(html).toContain('<dt>Kraj</dt><dd>PL</dd>')
    expect(html).toContain(`<dt>Populacja</dt><dd>${formatCount(1_200_000)}</dd>`)
    expect(html).toContain('<dt>Obiekty</dt><dd>12</dd>')
    expect(html).toContain('<dt>IXP</dt><dd>3</dd>')
    expect(html).toContain('140 Gb/s')
    expect(html).toContain(DECLARED_IXP_CAPACITY_NOTE)
    expect(html).toContain(NETWORK_ATTRIBUTION)
    expect(html).not.toContain('SHOULD_NOT_LEAK')
    expect(html).not.toContain('secret@example.test')
    expect(html).not.toContain('rf-popup__raw')
    expect(html).not.toContain('href="/network')
    expect(html).not.toContain('raw')
  })

  it('renders boundary network rows with translated boundary type', () => {
    const details = detailMap(LAYER_IDS.networkCityBoundaryFill, {
      boundary_id: 44,
      city_id: 7,
      name: 'Testowo',
      country_code: 'PL',
      boundary_type: 'URBAN_AREA',
      source_key: 'GHSL_UCDB',
    })

    expect(details).toEqual({
      'Typ granicy': 'Obszar miejski',
      Kod: '44',
      Kraj: 'PL',
      Źródło: 'GHSL_UCDB',
    })
    expect(detailMap(LAYER_IDS.networkCityBoundaryLines, {
      boundary_type: 'METRO',
    })['Typ granicy']).toBe('Obszar metropolitalny')
  })

  it('renders facility rows, location labels and CITY precision warning', () => {
    const properties = {
      facility_id: 9,
      name: 'Test Data Center A',
      operator_name: 'AS64500 Test Network',
      city_id: 7,
      city_name: 'Testowo',
      country_code: 'PL',
      facility_type: 'DATACENTER',
      status: 'ACTIVE',
      location_precision: 'CITY',
      net_count: 10,
      ix_count: 2,
      carrier_count: 4,
      declared_ixp_speed_mbps: 140000,
      declared_ixp_port_count: 2,
      raw: 'PRIVATE',
    }

    const details = detailMap(LAYER_IDS.networkFacilityCircles, properties)
    expect(details).toMatchObject({
      Operator: 'AS64500 Test Network',
      Miasto: 'Testowo',
      Kraj: 'PL',
      Typ: 'Centrum danych',
      Status: 'Aktywne',
      Lokalizacja: 'Miasto',
      'Sieci/IXP/Carrierzy': 'Sieci: 10 · IXP: 2 · Carrierzy: 4',
    })
    expect(details['Deklarowana pojemność IXP']).toContain('140 Gb/s')
    expect(details['Deklarowana pojemność IXP']).toContain('porty: 2')
    expect(details['Deklarowana pojemność IXP']).toContain(
      DECLARED_IXP_CAPACITY_NOTE,
    )

    const html = buildFeaturePopupHtml(
      LAYER_IDS.networkFacilityCircles,
      properties,
    )
    expect(html).toContain(NETWORK_CITY_LOCATION_WARNING)
    expect(html).not.toContain('PRIVATE')
    expect(html).not.toContain('rf-popup__raw')

    const exact = detailMap(LAYER_IDS.networkFacilityCircles, {
      ...properties,
      location_precision: 'EXACT_PUBLIC',
    })
    expect(exact.Lokalizacja).toBe('Dokładna publiczna')
    expect(
      buildFeaturePopupHtml(LAYER_IDS.networkFacilityCircles, {
        ...properties,
        location_precision: 'EXACT_PUBLIC',
      }),
    ).not.toContain(NETWORK_CITY_LOCATION_WARNING)

    const unknown = detailMap(LAYER_IDS.networkFacilityCircles, {
      location_precision: 'UNKNOWN',
    })
    expect(unknown.Lokalizacja).toBe('Nieznana')
  })

  it('renders IXP rows with declared/operational capacity, ports, warning and note', () => {
    const properties = {
      ixp_id: 3,
      name: 'TEST-IX-A',
      operator_name: 'Test IX Operator',
      city_id: 7,
      city_name: 'Testowo',
      country_code: 'PL',
      status: 'ACTIVE',
      location_precision: 'CITY',
      net_count: 20,
      fac_count: 1,
      declared_speed_mbps: 140000,
      operational_speed_mbps: 100000,
      declared_port_count: 2,
      operational_port_count: 1,
      rs_peer_port_count: 1,
      raw: 'PRIVATE',
    }

    const details = detailMap(LAYER_IDS.networkIxpCircles, properties)
    expect(details).toMatchObject({
      Operator: 'Test IX Operator',
      Miasto: 'Testowo',
      Kraj: 'PL',
      Status: 'Aktywne',
      Lokalizacja: 'Miasto',
      Sieci: '20',
      Obiekty: '1',
    })
    const capacity = details['Deklarowana pojemność portów IXP']
    expect(capacity).toContain('140 Gb/s')
    expect(capacity).toContain('100 Gb/s')
    expect(capacity).toContain('porty: 2')
    expect(capacity).toContain('operacyjne: 1')
    expect(capacity).toContain(DECLARED_IXP_CAPACITY_NOTE)

    const html = buildFeaturePopupHtml(LAYER_IDS.networkIxpCircles, properties)
    expect(html).toContain(NETWORK_CITY_LOCATION_WARNING)
    expect(html).not.toContain('PRIVATE')
    expect(html).not.toContain('rf-popup__raw')
    expect(html).not.toContain('href="/network')
  })

  it('hides absent values with an em dash and never leaks unknown raw enum codes', () => {
    const facility = detailMap(LAYER_IDS.networkFacilityCircles, {
      facility_type: 'MYSTERY_TYPE',
      status: 'MYSTERY_STATUS',
      location_precision: 'MYSTERY_PRECISION',
    })
    expect(facility.Typ).toBe('Nieznana wartość')
    expect(facility.Status).toBe('Nieznana wartość')
    expect(facility.Lokalizacja).toBe('Nieznana wartość')
    expect(JSON.stringify(facility)).not.toContain('MYSTERY')
    expect(facility.Operator).toBe('—')
    expect(facility.Miasto).toBe('—')
  })

  it('uses Polish fallback summary titles and subtitles for network layers', () => {
    expect(
      buildFeatureSummary(LAYER_IDS.networkCityCircles, {}, [21, 52]),
    ).toMatchObject({ title: 'Miasto — sieć' })
    expect(
      buildFeatureSummary(
        LAYER_IDS.networkFacilityCircles,
        { status: 'ACTIVE' },
        [21, 52],
      ).title,
    ).toBe('Obiekt sieciowy')
    expect(
      buildFeatureSummary(
        LAYER_IDS.networkFacilityCircles,
        { status: 'ACTIVE' },
        [21, 52],
      ).subtitle,
    ).toBe('Aktywne')
  })
})

describe('route and landing feature details', () => {
  const routeProperties = {
    route_id: 11,
    segment_id: 22,
    name: 'Test Fiber A–B',
    route_type: 'TERRESTRIAL_FIBER',
    status: 'ACTIVE',
    cross_border: true,
    is_approximate: false,
    geometry_kind: 'SOURCE_GEOMETRY',
    confidence: 'HIGH',
    owners: 'Orange; Test Fiber',
    capacity_gbps: 400,
    fiber_pairs: 48,
    raw: 'PRIVATE_RAW',
    contact_email: 'secret@example.test',
  }

  it('detects route and landing layers as network layers', () => {
    for (const layerId of [
      LAYER_IDS.fiberRouteLines,
      LAYER_IDS.fiberRouteApproxLines,
      LAYER_IDS.submarineCableLines,
      LAYER_IDS.submarineCableApproxLines,
    ]) {
      expect(isRouteLayer(layerId), layerId).toBe(true)
      expect(isNetworkLayer(layerId), layerId).toBe(true)
    }
    expect(isRouteLayer(LAYER_IDS.submarineLandingCircles)).toBe(false)
    expect(isLandingLayer(LAYER_IDS.submarineLandingCircles)).toBe(true)
    expect(isNetworkLayer(LAYER_IDS.submarineLandingCircles)).toBe(true)
    expect(isRouteLayer(LAYER_IDS.stationCircles)).toBe(false)
    expect(isLandingLayer(LAYER_IDS.stationCircles)).toBe(false)
  })

  it('renders route rows with declared capacity, owners and no raw or contact fields', () => {
    expect(routeDetailRows(routeProperties)).toEqual([
      { label: 'Typ', value: 'Światłowód lądowy' },
      { label: 'Status', value: 'Aktywny' },
      { label: 'Właściciele', value: 'Orange; Test Fiber' },
      {
        label: 'Deklarowana przepustowość (dane źródłowe)',
        value: `400 Gb/s — ${ROUTE_CAPACITY_NOTE}`,
      },
      { label: 'Włókna', value: '48' },
      { label: 'Przebieg', value: 'Geometria źródłowa' },
      { label: 'Transgraniczna', value: 'Tak' },
      { label: 'Dokładność', value: 'Wysoka' },
    ])
    expect(detailMap(LAYER_IDS.fiberRouteLines, routeProperties)).toEqual({
      Typ: 'Światłowód lądowy',
      Status: 'Aktywny',
      Właściciele: 'Orange; Test Fiber',
      'Deklarowana przepustowość (dane źródłowe)': `400 Gb/s — ${ROUTE_CAPACITY_NOTE}`,
      Włókna: '48',
      Przebieg: 'Geometria źródłowa',
      Transgraniczna: 'Tak',
      Dokładność: 'Wysoka',
    })

    const missing = detailMap(LAYER_IDS.submarineCableLines, {
      name: 'Test Cable',
      route_type: 'SUBMARINE_CABLE',
      status: 'PLANNED',
      cross_border: false,
      geometry_kind: 'SIMPLIFIED_GEOMETRY',
      confidence: 'LOW',
    })
    expect(missing).toMatchObject({
      Typ: 'Kabel podmorski',
      Status: 'Planowany',
      Właściciele: 'Brak danych',
      'Deklarowana przepustowość (dane źródłowe)': `Brak danych — ${ROUTE_CAPACITY_NOTE}`,
      Włókna: 'Brak danych',
      Przebieg: 'Geometria uproszczona',
      Transgraniczna: 'Nie',
      Dokładność: 'Niska',
    })

    const html = buildFeaturePopupHtml(
      LAYER_IDS.fiberRouteLines,
      routeProperties,
      { point: { lat: 52.23, lon: 21.01 }, zoom: 6 },
    )
    expect(html).toContain('Test Fiber A–B')
    expect(html).toContain('400 Gb/s')
    expect(html).toContain(ROUTE_CAPACITY_NOTE)
    expect(html).not.toContain('PRIVATE_RAW')
    expect(html).not.toContain('secret@example.test')
    expect(html).not.toContain('rf-popup__raw')
    expect(html).not.toContain('href="/network')
    expect(html).not.toContain(APPROXIMATE_ROUTE_WARNING)
  })

  it('normalizes approximate flags and shows the route approximation warning', () => {
    for (const value of [true, 1, 'true']) {
      expect(isApproximateFlag(value), String(value)).toBe(true)
    }
    for (const value of [false, 0, 'false', '0', null, undefined, '']) {
      expect(isApproximateFlag(value), String(value)).toBe(false)
    }

    for (const flag of [true, 1, 'true']) {
      const html = buildFeaturePopupHtml(LAYER_IDS.fiberRouteApproxLines, {
        ...routeProperties,
        is_approximate: flag,
        geometry_kind: 'STRAIGHT_APPROX',
      })
      expect(html).toContain(APPROXIMATE_ROUTE_WARNING)
      expect(html).toContain('Przybliżenie proste (miasto–miasto)')
    }

    const curved = buildFeaturePopupHtml(
      LAYER_IDS.submarineCableApproxLines,
      {
        ...routeProperties,
        route_type: 'SUBMARINE_CABLE',
        is_approximate: true,
        geometry_kind: 'CURVED_APPROX',
      },
    )
    expect(curved).toContain(APPROXIMATE_ROUTE_WARNING)
    expect(curved).toContain('Przybliżenie łukowe (miasto–miasto)')
  })

  it('renders landing rows, precision note and external country safely', () => {
    const exactProperties = {
      landing_id: 5,
      name: 'Test Landing A',
      scope: 'EUROPE',
      country_code: 'PL',
      external_country_code: null,
      city_name: 'Gdańsk',
      location_precision: 'EXACT_PUBLIC',
      status: 'ACTIVE',
      raw: 'PRIVATE_RAW',
      contact_email: 'secret@example.test',
    }
    expect(landingDetailRows(exactProperties)).toEqual([
      { label: 'Miasto', value: 'Gdańsk' },
      { label: 'Kraj', value: 'PL' },
      { label: 'Precyzja lokalizacji', value: 'Dokładna publiczna' },
      { label: 'Status', value: 'Aktywny' },
    ])
    expect(detailMap(LAYER_IDS.submarineLandingCircles, exactProperties)).toEqual({
      Miasto: 'Gdańsk',
      Kraj: 'PL',
      'Precyzja lokalizacji': 'Dokładna publiczna',
      Status: 'Aktywny',
    })

    const exactHtml = buildFeaturePopupHtml(
      LAYER_IDS.submarineLandingCircles,
      exactProperties,
      { point: { lat: 54.35, lon: 18.65 }, zoom: 6 },
    )
    expect(exactHtml).toContain('Test Landing A')
    expect(exactHtml).not.toContain(LANDING_PRECISION_NOTE)
    expect(exactHtml).not.toContain('PRIVATE_RAW')
    expect(exactHtml).not.toContain('secret@example.test')
    expect(exactHtml).not.toContain('rf-popup__raw')
    expect(exactHtml).not.toContain('href="/network')

    const externalCity = {
      landing_id: 6,
      name: 'Test External Landing',
      scope: 'EXTERNAL',
      country_code: null,
      external_country_code: 'US',
      city_name: null,
      location_precision: 'CITY',
      status: 'PLANNED',
    }
    expect(detailMap(LAYER_IDS.submarineLandingCircles, externalCity)).toMatchObject({
      Miasto: '—',
      Kraj: 'US',
      'Precyzja lokalizacji': 'Miasto',
      Status: 'Planowany',
    })
    const externalHtml = buildFeaturePopupHtml(
      LAYER_IDS.submarineLandingCircles,
      externalCity,
    )
    expect(externalHtml).toContain(LANDING_PRECISION_NOTE)
    expect(externalHtml).not.toContain('EXACT_PUBLIC')

    const unknown = detailMap(LAYER_IDS.submarineLandingCircles, {
      ...exactProperties,
      location_precision: 'ALIEN_PRECISION',
      status: 'ALIEN_STATUS',
    })
    expect(unknown['Precyzja lokalizacji']).toBe('Nieznana wartość')
    expect(unknown.Status).toBe('Nieznana wartość')
  })

  it('translates unknown route enums to Polish instead of raw codes', () => {
    const details = detailMap(LAYER_IDS.fiberRouteLines, {
      name: 'Unknown route',
      route_type: 'ALIEN_TYPE',
      status: 'ALIEN_STATUS',
      geometry_kind: 'ALIEN_GEOMETRY',
      confidence: 'ALIEN_CONFIDENCE',
    })
    expect(details).toMatchObject({
      Typ: 'Nieznana wartość',
      Status: 'Nieznana wartość',
      Przebieg: 'Nieznana wartość',
      Dokładność: 'Nieznana wartość',
    })
    const html = buildFeaturePopupHtml(LAYER_IDS.fiberRouteLines, {
      name: 'Unknown route',
      route_type: 'ALIEN_TYPE',
      status: 'ALIEN_STATUS',
      geometry_kind: 'ALIEN_GEOMETRY',
      confidence: 'ALIEN_CONFIDENCE',
    })
    expect(html).not.toContain('ALIEN_')
  })
})

describe('context links in popups', () => {
  it('renders safe external links for a popup with a point', () => {
    const html = buildFeaturePopupHtml(
      LAYER_IDS.networkSiteCircles,
      { site_ref: 'SITE-1', location_name: 'Warszawa' },
      { point: { lat: 52.2297, lon: 21.0122 }, zoom: 9 },
    )

    expect(html).toContain('class="rf-popup__links"')
    expect(html).toContain('data-popup-context-links="true"')
    expect(html).toContain('<section class="rf-popup__links"')
    expect(html).toContain(
      '<h3 class="rf-popup__links-title">Linki zewnętrzne</h3>',
    )
    expect(html).toContain('aria-label="Linki zewnętrzne"')
    expect(html).toContain('class="rf-popup__link-icon"')
    expect(html).toContain('aria-hidden="true"')
    expect(html).toContain('Linki zewnętrzne')
    expect(html).toContain(
      'href="https://gpsjam.org/?lat=52.22970&amp;lon=21.01220&amp;z=9"',
    )
    expect(html).toContain('target="_blank"')
    expect(html).toContain('rel="noopener noreferrer"')
    expect(html).toContain(
      'aria-label="GPSJam — zakłócenia GNSS (otwiera nową kartę)"',
    )
    expect(html).not.toContain('javascript:')
  })

  it('omits the section without a valid point and never renders unsafe labels', () => {
    expect(
      buildFeaturePopupHtml(LAYER_IDS.networkSiteCircles, { site_ref: 'SITE-1' }),
    ).not.toContain('rf-popup__links')
    expect(
      buildFeaturePopupHtml(LAYER_IDS.networkSiteCircles, { site_ref: 'SITE-1' }, {
        point: { lat: 95, lon: 21 },
      }),
    ).not.toContain('rf-popup__links')

    const html = renderFeaturePopupHtml(
      [{ label: 'Nazwa', value: 'OK' }],
      { point: { lat: 52, lon: 21 } },
    )
    expect(html).toContain('rf-popup__links')
    expect(html).toContain('gpsjam.org')
  })
})


describe('withPopupContextLinks', () => {
  it('appends safe context links to specialized popup HTML once', () => {
    const base = '<div class="rf-popup"><p>Treść</p></div>'
    const once = withPopupContextLinks(base, {
      point: { lat: 52.2297, lon: 21.0122 },
      zoom: 9,
    })
    expect(once).toContain('<p>Treść</p>')
    expect(once).toContain('Linki zewnętrzne')
    expect(once).toContain('https://gpsjam.org/?lat=52.22970&amp;lon=21.01220&amp;z=9')
    expect(once.match(/class="rf-popup__links"/g)).toHaveLength(1)
    expect(once).toContain('data-popup-context-links="true"')

    expect(
      withPopupContextLinks(once, {
        point: { lat: 52.2297, lon: 21.0122 },
      }),
    ).toBe(once)
    expect(withPopupContextLinks(base, { point: null })).toBe(base)
    expect(withPopupContextLinks(base, { point: { lat: 95, lon: 0 } })).toBe(
      base,
    )

    // Arbitrary text containing the class name must not suppress the section.
    const tricky =
      '<div class="rf-popup"><p>rf-popup__links mentioned in data</p></div>'
    expect(
      withPopupContextLinks(tricky, {
        point: { lat: 52.2297, lon: 21.0122 },
      }),
    ).toContain('data-popup-context-links="true"')
  })
})


describe('Wave 7 enriched network feature details', () => {
  it('detects performance, coverage, ASN presence, outage and path layers as network layers', () => {
    for (const layerId of [
      LAYER_IDS.networkPerformanceDeclared,
      LAYER_IDS.networkPerformanceMeasured,
      LAYER_IDS.networkCoverageFill,
      LAYER_IDS.networkAsnPresenceCircles,
      LAYER_IDS.networkOutageEventsCircles,
      LAYER_IDS.pathHighlightLines,
      LAYER_IDS.pathHighlightApproxLines,
      LAYER_IDS.pathHighlightEndpoints,
    ]) {
      expect(isNetworkLayer(layerId), layerId).toBe(true)
      const summary = buildFeatureSummary(layerId, {}, [21, 52])
      expect(summary.title, layerId).not.toBe('')
      expect(summary.title, layerId).not.toBe(layerId)
    }
  })

  it('renders performance rows with separate declared Gb/s and measured Mbps scales, notes and safe sources', () => {
    const props = {
      city_id: 1,
      name: 'Testowo',
      country_code: 'PL',
      declared_ixp_speed_mbps: 140_000,
      declared_ixp_port_count: 2,
      measured_median_download_mbps: 325,
      measured_median_upload_mbps: 85,
      measured_median_latency_ms: 13.5,
      measured_sample_count: 1200,
      measured_period_end: '2026-11-30',
      source_keys: 'MLAB_NDT,OOKLA_OPEN',
      raw: 'PRIVATE_RAW',
      contact_email: 'secret@example.test',
    }
    const declared = detailMap(LAYER_IDS.networkPerformanceDeclared, props)
    expect(declared['Miasto']).toBe('Testowo')
    expect(declared['Kraj']).toBe('PL')
    expect(declared['Deklarowana pojemność IXP (Gb/s)']).toContain('140 Gb/s')
    expect(declared['Deklarowana pojemność IXP (Gb/s)']).toContain('porty: 2')
    expect(declared['Deklarowana pojemność IXP (Gb/s)']).toContain(
      DECLARED_IXP_METRIC_NOTE,
    )
    expect(declared['Zmierzona przepustowość pobierania (Mbps)']).toContain(
      '325',
    )
    expect(declared['Zmierzona przepustowość pobierania (Mbps)']).toContain(
      'Mbps',
    )
    expect(declared['Zmierzona przepustowość wysyłania (Mbps)']).toContain('85')
    expect(declared['Opóźnienie pomiaru (ms)']).toContain('ms')
    expect(declared['Liczba próbek pomiaru']).toContain('1')
    expect(declared['Okres pomiaru']).toContain('2026')
    expect(declared['Nota pomiarowa']).toBe(MEASURED_PERF_METRIC_NOTE)
    expect(declared['Źródła']).toContain('M-Lab NDT')
    expect(declared['Źródła']).toContain('Speedtest by Ookla')
    expect(declared['Źródła']).not.toContain('Nieznana')
    expect(JSON.stringify(declared)).not.toContain('PRIVATE_RAW')
    expect(JSON.stringify(declared)).not.toContain('secret@example.test')

    const missing = detailMap(LAYER_IDS.networkPerformanceMeasured, {
      name: 'Testburg',
      country_code: 'DE',
    })
    expect(missing['Deklarowana pojemność IXP (Gb/s)']).toContain('Brak danych')
    expect(missing['Deklarowana pojemność IXP (Gb/s)']).toContain(
      DECLARED_IXP_METRIC_NOTE,
    )
    expect(missing['Zmierzona przepustowość pobierania (Mbps)']).toContain(
      'Brak danych',
    )
    expect(missing['Okres pomiaru']).toContain('Brak danych')

    const html = buildFeaturePopupHtml(
      LAYER_IDS.networkPerformanceDeclared,
      props,
      { point: { lat: 52, lon: 21 } },
    )
    expect(html).toContain('Testowo')
    expect(html).toContain('140 Gb/s')
    expect(html).toContain('Mbps')
    expect(html).not.toContain('PRIVATE_RAW')
    expect(html).not.toContain('secret@example.test')
    expect(html).not.toContain('href="/network')
  })

  it('renders coverage rows with unit, period, technology percentages and aggregate note', () => {
    const props = {
      unit_id: 1,
      unit_code: 'PL-LAU-1',
      country_code: 'PL',
      period_date: '2026-09-30',
      gigabit_pct: 62.5,
      ftth_pct: 48.25,
      '5g_pct': 70,
      fwa_pct: null,
      raw: 'PRIVATE_RAW',
    }
    const rows = detailMap(LAYER_IDS.networkCoverageFill, props)
    expect(rows['Jednostka']).toBe('PL-LAU-1')
    expect(rows['Kraj']).toBe('PL')
    expect(rows['Okres']).toContain('2026')
    expect(rows['Gigabit (≥1 Gb/s)']).toBe('62,5%')
    expect(rows['Światłowód FTTH']).toBe('48,25%')
    expect(rows['5G']).toBe('70%')
    expect(rows['FWA (dostęp bezprzewodowy)']).toBe('Brak danych')
    expect(rows['Nota agregacji']).toBe(COVERAGE_AGGREGATE_NOTE)
    expect(rows['Źródła']).toBe(COVERAGE_ATTRIBUTION)
    expect(JSON.stringify(rows)).not.toContain('PRIVATE_RAW')
    const html = buildFeaturePopupHtml(LAYER_IDS.networkCoverageFill, props)
    expect(html).toContain(COVERAGE_AGGREGATE_NOTE)
    expect(html).not.toContain('PRIVATE_RAW')
    expect(html).not.toContain('href="/network')
  })

  it('renders ASN logical presence rows with observed/declared prefix kinds and no BGP implication', () => {
    const observed = detailMap(LAYER_IDS.networkAsnPresenceCircles, {
      asn: 64500,
      name: 'Test Network',
      country_code: 'PL',
      city_id: 1,
      city_name: 'Testowo',
      ixp_count: 2,
      prefix_count: 3,
      prefix_count_kind: 'OBSERVED',
      location_precision: 'CITY',
      raw: 'PRIVATE_RAW',
      bgp_edges: 'should-not-render',
    })
    expect(observed['ASN']).toBe('AS64500')
    expect(observed['Operator']).toBe('Test Network')
    expect(observed['Miasto']).toBe('Testowo')
    expect(observed['Kraj']).toBe('PL')
    expect(observed['Liczba IXP']).toBe('2')
    expect(observed['Liczba prefiksów']).toContain('3')
    expect(observed['Liczba prefiksów']).toContain('obserwowane')
    expect(observed['Precyzja lokalizacji']).toBe('Miasto')
    expect(observed['Uwaga']).toBe(ASN_PRESENCE_LOGICAL_NOTE)
    expect(JSON.stringify(observed)).not.toContain('PRIVATE_RAW')
    expect(JSON.stringify(observed)).not.toContain('should-not-render')

    const declared = detailMap(LAYER_IDS.networkAsnPresenceCircles, {
      asn: 64501,
      name: 'Declared Network',
      country_code: 'DE',
      city_name: 'Testburg',
      ixp_count: 1,
      prefix_count: 17,
      prefix_count_kind: 'DECLARED',
      location_precision: 'CITY',
    })
    expect(declared['Liczba prefiksów']).toContain('17')
    expect(declared['Liczba prefiksów']).toContain('deklarowane')

    const missing = detailMap(LAYER_IDS.networkAsnPresenceCircles, {
      asn: 64502,
      name: 'Missing Network',
      city_name: 'Testowo',
      ixp_count: 1,
      location_precision: 'CITY',
    })
    expect(missing['Liczba prefiksów']).toBe('Brak danych')
    expect(missing['Liczba prefiksów']).not.toContain('0')

    const html = buildFeaturePopupHtml(
      LAYER_IDS.networkAsnPresenceCircles,
      {
        asn: 64500,
        name: 'Test Network',
        city_name: 'Testowo',
        ixp_count: 2,
        prefix_count: 3,
        prefix_count_kind: 'OBSERVED',
        location_precision: 'CITY',
      },
    )
    expect(html).toContain(ASN_PRESENCE_LOGICAL_NOTE)
    expect(html).toContain('AS64500')
    expect(html).not.toContain('PRIVATE_RAW')
    expect(html).not.toContain('href="/network')
  })

  it('renders outage rows with Polish scope/severity/source, UTC time and Cloudflare sample note', () => {
    const rows = detailMap(LAYER_IDS.networkOutageEventsCircles, {
      event_id: 1,
      title: 'Test outage',
      scope: 'COUNTRY',
      country_code: 'PL',
      asn: null,
      severity: 'HIGH',
      detected_at: '2026-12-14T12:00:00Z',
      source_key: 'CLOUDFLARE_RADAR',
      raw: 'PRIVATE_RAW',
      contact_email: 'secret@example.test',
    })
    expect(rows['Tytuł']).toBe('Test outage')
    expect(rows['Zakres']).toBe('Kraj')
    expect(rows['Kraj']).toBe('PL')
    expect(rows['ASN']).toBe('Brak danych')
    expect(rows['Ważność']).toBe('Wysoki')
    expect(rows['Wykryto (UTC)']).toContain('2026')
    expect(rows['Wykryto (UTC)']).toContain('UTC')
    expect(rows['Źródło']).toBe('Cloudflare Radar')
    expect(rows['Nota próbki']).toBe(CLOUDFLARE_RADAR_SAMPLE_NOTE)
    expect(JSON.stringify(rows)).not.toContain('PRIVATE_RAW')
    expect(JSON.stringify(rows)).not.toContain('secret@example.test')
    const html = buildFeaturePopupHtml(LAYER_IDS.networkOutageEventsCircles, {
      title: 'Test outage',
      scope: 'COUNTRY',
      severity: 'HIGH',
      detected_at: '2026-12-14T12:00:00Z',
      source_key: 'CLOUDFLARE_RADAR',
    })
    expect(html).toContain(CLOUDFLARE_RADAR_SAMPLE_NOTE)
    expect(html).toContain('Test outage')
  })

  it('renders path-highlight popup rows with analytic notice, hops, approx warning and bottleneck', () => {
    const approximate = detailMap(LAYER_IDS.pathHighlightApproxLines, {
      kind: 'segment',
      route_name: 'TEST-EMODNET-1',
      route_type: 'SUBMARINE_CABLE',
      from_name: 'Testowo',
      to_name: 'Test Landing B',
      is_approximate: true,
      has_approximate_segment: true,
      hops: 2,
      total_length_km: null,
      bottleneck_capacity_gbps: null,
      complete_capacity: false,
      source_keys: 'EMODNET_HA,GEONAMES,OSM',
      raw: 'PRIVATE_RAW',
      contact_email: 'secret@example.test',
      internal_href: '/network?tab=graph',
    })
    expect(approximate['Uwaga']).toBe(PATH_HIGHLIGHT_NOTICE)
    expect(approximate['Przeskoki']).toBe('2')
    expect(approximate['Długość']).toBe('Brak danych')
    expect(approximate['Bottleneck pojemności']).toBe('Brak danych')
    expect(approximate['Pełna pojemność']).toBe(PATH_INCOMPLETE_CAPACITY_NOTE)
    expect(approximate['Źródła']).toContain('EMODnet Human Activities')
    expect(approximate['Źródła']).toContain('OpenStreetMap')
    expect(JSON.stringify(approximate)).not.toContain('PRIVATE_RAW')
    expect(JSON.stringify(approximate)).not.toContain('secret@example.test')
    expect(JSON.stringify(approximate)).not.toContain('/network?tab=graph')

    const html = buildFeaturePopupHtml(
      LAYER_IDS.pathHighlightApproxLines,
      {
        kind: 'segment',
        route_name: 'TEST-EMODNET-1',
        route_type: 'SUBMARINE_CABLE',
        from_name: 'Testowo',
        to_name: 'Test Landing B',
        is_approximate: true,
        has_approximate_segment: true,
        hops: 2,
        total_length_km: null,
        bottleneck_capacity_gbps: null,
        complete_capacity: false,
        source_keys: 'EMODNET_HA,OSM',
      },
    )
    expect(html).toContain(PATH_HIGHLIGHT_NOTICE)
    expect(html).toContain(PATH_APPROXIMATE_WARNING)
    expect(html).toContain(PATH_INCOMPLETE_CAPACITY_NOTE)
    expect(html).toContain('Brak danych')
    expect(html).not.toContain('href="/network')

    const complete = detailMap(LAYER_IDS.pathHighlightLines, {
      kind: 'segment',
      route_name: 'TEST-CABLE-1',
      route_type: 'SUBMARINE_CABLE',
      hops: 1,
      total_length_km: 123.4,
      bottleneck_capacity_gbps: 1.2,
      complete_capacity: true,
      has_approximate_segment: false,
      source_keys: 'GEONAMES,OSM',
    })
    expect(complete['Długość']).toContain('123,4 km')
    expect(complete['Bottleneck pojemności']).toContain('1,2 Gb/s')
    expect(complete['Pełna pojemność']).toBe(PATH_COMPLETE_CAPACITY_NOTE)
    expect(complete['Uwaga']).toBe(PATH_HIGHLIGHT_NOTICE)
  })

  it('labels external landings as points outside Europe', () => {
    const external = detailMap(LAYER_IDS.submarineLandingCircles, {
      landing_id: 6,
      name: 'Test External Landing',
      scope: 'EXTERNAL',
      country_code: null,
      external_country_code: 'US',
      city_name: null,
      location_precision: 'CITY',
      status: 'ACTIVE',
    })
    expect(external['Punkt zewnętrzny']).toBe(EXTERNAL_LANDING_LABEL)
    expect(external['Kraj']).toBe('US')
  })
})


describe('Wave 7 Task 25 review regressions', () => {
  it('translates the finalized PCH_IXP_DIRECTORY performance source key and drops unknown labels', () => {
    const rows = detailMap(LAYER_IDS.networkPerformanceDeclared, {
      city_id: 1,
      name: 'Gdańsk',
      country_code: 'PL',
      declared_ixp_speed_mbps: 40_000,
      declared_ixp_port_count: 1,
      source_keys: 'PCH_IXP_DIRECTORY,PEERINGDB,UNKNOWN_SECRET_KEY',
    })
    expect(rows['Źródła']).toContain('PCH IXP Directory')
    expect(rows['Źródła']).toContain('PeeringDB')
    expect(rows['Źródła']).not.toContain('UNKNOWN_SECRET_KEY')
    expect(rows['Źródła']).not.toContain('Nieznana')
    expect(rows['Źródła']).not.toContain('Brak danych')
    expect(JSON.stringify(rows)).not.toContain('PCH_IXP_DIRECTORY')
  })

  it('renders path sources from real path-highlight GeoJSON properties without double translation', () => {
    const path: NetworkPath = {
      hops: 2,
      total_length_km: null,
      bottleneck_capacity_gbps: null,
      has_approximate_segment: true,
      complete_capacity: false,
      source_keys: ['EMODNET_HA', 'GEONAMES', 'OSM'],
      segments: [
        {
          segment_id: 503,
          route_id: 32,
          route_name: 'TEST-EMODNET-1',
          route_type: 'SUBMARINE_CABLE',
          from_city_id: 1,
          from_landing_id: null,
          from_name: 'Testowo',
          to_city_id: null,
          to_landing_id: 42,
          to_name: 'Test Landing B',
          from_country_code: 'PL',
          to_country_code: 'DE',
          length_km: null,
          capacity_gbps: null,
          fiber_pairs: null,
          is_approximate: true,
          geometry_kind: 'STRAIGHT_APPROX',
          geometry: {
            type: 'LineString',
            coordinates: [
              [21.0122, 52.2297],
              [10.0, 54.0],
            ],
          },
        },
      ],
    }
    const collection = pathHighlightFeatureCollection(path)
    const lineFeature = collection.features.find(
      (feature) => feature.geometry.type === 'LineString',
    )
    expect(lineFeature).toBeDefined()
    const properties = lineFeature!.properties as Record<string, unknown>
    const rows = detailMap(LAYER_IDS.pathHighlightApproxLines, properties)
    expect(rows['Źródła']).toContain('EMODnet Human Activities')
    expect(rows['Źródła']).toContain('OpenStreetMap')
    expect(rows['Źródła']).not.toBe('Brak danych')
    expect(JSON.stringify(rows)).not.toContain('EMODNET_HA')

    const html = buildFeaturePopupHtml(
      LAYER_IDS.pathHighlightApproxLines,
      properties,
    )
    expect(html).toContain('EMODnet Human Activities')
    expect(html).toContain('OpenStreetMap')
    expect(html).toContain(PATH_APPROXIMATE_WARNING)
    expect(html).not.toContain('EMODNET_HA')
    expect(html).not.toContain('UNKNOWN_SECRET_KEY')

    const endpoint = collection.features.find(
      (feature) => feature.geometry.type === 'Point',
    )
    expect(endpoint).toBeDefined()
    const endpointRows = detailMap(
      LAYER_IDS.pathHighlightEndpoints,
      endpoint!.properties as Record<string, unknown>,
    )
    expect(endpointRows['Źródła']).toContain('OpenStreetMap')
  })

  it('renders Brak danych for a path popup with no sources and never leaks unknown raw keys', () => {
    const rows = detailMap(LAYER_IDS.pathHighlightLines, {
      kind: 'segment',
      route_name: 'TEST-CABLE-1',
      route_type: 'SUBMARINE_CABLE',
      hops: 1,
      complete_capacity: true,
      source_keys: 'UNKNOWN_SECRET_KEY,RAW_OTHER',
    })
    expect(rows['Źródła']).toBe('Brak danych')
    expect(JSON.stringify(rows)).not.toContain('UNKNOWN_SECRET_KEY')
    expect(JSON.stringify(rows)).not.toContain('RAW_OTHER')
    const html = buildFeaturePopupHtml(LAYER_IDS.pathHighlightLines, {
      kind: 'segment',
      route_name: 'TEST-CABLE-1',
      route_type: 'SUBMARINE_CABLE',
      hops: 1,
      complete_capacity: true,
      source_keys: '',
    })
    expect(html).toContain('Źródła')
    expect(html).toContain('Brak danych')
  })
})
