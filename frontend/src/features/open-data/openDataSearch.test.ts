import { describe, expect, it } from 'vitest'

import {
  AIR_QUALITY_SEARCH_PARAM_KEYS,
  AMATEUR_SEARCH_PARAM_KEYS,
  ATLAS_SEARCH_PARAM_KEYS,
  DAB_SEARCH_PARAM_KEYS,
  DVB_SEARCH_PARAM_KEYS,
  LORAWAN_SEARCH_PARAM_KEYS,
  buildAirQualitySearch,
  buildAmateurSearch,
  buildAtlasSearch,
  buildDabSearch,
  buildDvbSearch,
  buildEquipmentSearch,
  buildLorawanSearch,
  buildMaritimeSearch,
  buildNumberingSearch,
  buildOperatorsSearch,
  buildSatellitesSearch,
  emptyAirQualitySearch,
  emptyAmateurSearch,
  emptyAtlasSearch,
  emptyDabSearch,
  emptyDvbSearch,
  emptyEquipmentSearch,
  emptyLorawanSearch,
  emptyMaritimeSearch,
  emptyNumberingSearch,
  emptyOperatorsSearch,
  emptySatellitesSearch,
  EQUIPMENT_SEARCH_PARAM_KEYS,
  NUMBERING_SEARCH_PARAM_KEYS,
  OPERATORS_SEARCH_PARAM_KEYS,
  parseAirQualitySearch,
  parseAmateurSearch,
  parseAtlasSearch,
  parseDabSearch,
  parseDvbSearch,
  parseEquipmentSearch,
  parseLorawanSearch,
  parseMaritimeSearch,
  parseNumberingSearch,
  parseOperatorsSearch,
  parseSatellitesSearch,
  SATELLITES_SEARCH_PARAM_KEYS,
} from './openDataSearch'

describe('openDataSearch parsers/builders', () => {
  describe('operators', () => {
    it('returns defaults for an empty query and omits defaults on build', () => {
      expect(parseOperatorsSearch('')).toEqual({
        value: { q: '', status: 'all', page: 1 },
        invalidKeys: [],
      })
      expect(emptyOperatorsSearch()).toEqual(
        parseOperatorsSearch('').value,
      )
      expect(buildOperatorsSearch(emptyOperatorsSearch()).toString()).toBe('')
    })

    it('round-trips canonical values in stable parameter order', () => {
      const value = {
        q: 'Orange Polska',
        status: 'active',
        page: 3,
      }
      const params = buildOperatorsSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...OPERATORS_SEARCH_PARAM_KEYS,
      ])
      expect(parseOperatorsSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('trims text and drops invalid or unknown values', () => {
      const parsed = parseOperatorsSearch(
        '?q=%20Orange%20&status=bogus&page=0&unknown=1',
      )

      expect(parsed).toEqual({
        value: { q: 'Orange', status: 'all', page: 1 },
        invalidKeys: ['status', 'page'],
      })

      const blank = parseOperatorsSearch('?q=%20%20')
      expect(blank.value).toEqual(emptyOperatorsSearch())
      expect(blank.invalidKeys).toEqual(['q'])
    })

    it('accepts explicit defaults without marking them invalid and normalizes pages', () => {
      expect(parseOperatorsSearch('?status=all&page=1')).toEqual({
        value: emptyOperatorsSearch(),
        invalidKeys: [],
      })
      expect(parseOperatorsSearch('?page=03').value.page).toBe(3)
      expect(buildOperatorsSearch({ q: '  ', status: 'nope', page: 0 }).toString()).toBe(
        '',
      )
    })
  })

  describe('equipment', () => {
    it('round-trips search, status and page', () => {
      const value = { q: 'ACME', status: 'aktualny', page: 2 }
      const params = buildEquipmentSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...EQUIPMENT_SEARCH_PARAM_KEYS,
      ])
      expect(parseEquipmentSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
      expect(parseEquipmentSearch('?status=removed&page=abc')).toEqual({
        value: emptyEquipmentSearch(),
        invalidKeys: ['status', 'page'],
      })
    })
  })

  describe('numbering', () => {
    it('round-trips category, provider, zone and page with canonical order', () => {
      const value = {
        category: 'PSTN',
        provider: 'Orange',
        zone: 'Strefa 2',
        page: 4,
      }
      const params = buildNumberingSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...NUMBERING_SEARCH_PARAM_KEYS,
      ])
      expect(parseNumberingSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('rejects unknown category and malformed page, keeping valid text', () => {
      const parsed = parseNumberingSearch(
        '?category=UNKNOWN&provider=%20Orange%20&zone=%20&page=-1',
      )

      expect(parsed).toEqual({
        value: {
          category: 'all',
          provider: 'Orange',
          zone: '',
          page: 1,
        },
        invalidKeys: ['category', 'zone', 'page'],
      })
      expect(emptyNumberingSearch()).toEqual({
        category: 'all',
        provider: '',
        zone: '',
        page: 1,
      })
    })
  })

  describe('satellites', () => {
    it('round-trips all filters including frequency, page, and detail norad id', () => {
      const value = {
        q: 'ISS',
        category: 'amateur',
        status: 'IN_ORBIT',
        freqHz: 145_825_000,
        page: 2,
        sat: 25544,
      }
      const params = buildSatellitesSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...SATELLITES_SEARCH_PARAM_KEYS,
      ])
      expect(params.get('freq_hz')).toBe('145825000')
      expect(params.get('sat')).toBe('25544')
      expect(parseSatellitesSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('parses a standalone sat parameter and omits it from defaults', () => {
      expect(parseSatellitesSearch('?sat=43017')).toEqual({
        value: { ...emptySatellitesSearch(), sat: 43017 },
        invalidKeys: [],
      })
      expect(emptySatellitesSearch().sat).toBeNull()
      expect(buildSatellitesSearch(emptySatellitesSearch()).toString()).toBe(
        '',
      )
      expect(buildSatellitesSearch({ ...emptySatellitesSearch(), sat: 43017 }).toString()).toBe(
        'sat=43017',
      )
    })

    it('drops invalid category, status, frequency, page and sat', () => {
      const parsed = parseSatellitesSearch(
        '?category=weather2&status=DEAD&freq_hz=abc&page=1.5&sat=abc',
      )

      expect(parsed.value).toEqual(emptySatellitesSearch())
      expect(parsed.invalidKeys).toEqual([
        'category',
        'status',
        'freq_hz',
        'page',
        'sat',
      ])

      for (const raw of ['0', '-2', '1.5', '9007199254740992']) {
        const result = parseSatellitesSearch(
          `?freq_hz=${encodeURIComponent(raw)}`,
        )
        expect(result.value.freqHz).toBeNull()
        expect(result.invalidKeys).toEqual(['freq_hz'])
      }

      for (const raw of ['0', '-2', '1.5', 'abc', '9007199254740992']) {
        const result = parseSatellitesSearch(
          `?sat=${encodeURIComponent(raw)}`,
        )
        expect(result.value.sat).toBeNull()
        expect(result.invalidKeys).toEqual(['sat'])
      }
    })

    it('omits defaults and invalid values when building', () => {
      expect(
        buildSatellitesSearch({
          q: ' ',
          category: 'all',
          status: 'all',
          freqHz: 0,
          page: 1,
          sat: 0,
        }).toString(),
      ).toBe('')
      expect(
        buildSatellitesSearch({
          q: 'ISS',
          category: 'bad',
          status: 'bad',
          freqHz: Number.NaN,
          page: Number.NaN,
          sat: Number.NaN,
        }).toString(),
      ).toBe('q=ISS')
    })
  })

  describe('lorawan', () => {
    it('round-trips search, online, tenant, placement and page', () => {
      const value = {
        q: 'gateway-1',
        online: 'ONLINE',
        tenant: 'ttn',
        placement: 'OUTDOOR',
        page: 2,
      }
      const params = buildLorawanSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...LORAWAN_SEARCH_PARAM_KEYS,
      ])
      expect(parseLorawanSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('drops invalid enums, blank text and malformed pages', () => {
      const parsed = parseLorawanSearch(
        '?online=MAYBE&placement=ROOF&tenant=%20&page=0&q=%20',
      )

      expect(parsed.value).toEqual(emptyLorawanSearch())
      expect(parsed.invalidKeys).toEqual([
        'q',
        'online',
        'tenant',
        'placement',
        'page',
      ])
      expect(buildLorawanSearch(emptyLorawanSearch()).toString()).toBe('')
    })
  })

  describe('air quality', () => {
    it('round-trips search, aqi and page', () => {
      const value = { q: 'Warszawa', aqi: '3', page: 2 }
      const params = buildAirQualitySearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...AIR_QUALITY_SEARCH_PARAM_KEYS,
      ])
      expect(parseAirQualitySearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('accepts only 0-5 aqi values and drops invalid ones', () => {
      expect(parseAirQualitySearch('').value).toEqual(emptyAirQualitySearch())
      expect(parseAirQualitySearch('?aqi=6').value.aqi).toBe('all')
      expect(parseAirQualitySearch('?aqi=6').invalidKeys).toEqual(['aqi'])
      expect(parseAirQualitySearch('?aqi=0').value.aqi).toBe('0')
      expect(
        buildAirQualitySearch({ q: ' ', aqi: 'all', page: 1 }).toString(),
      ).toBe('')
    })
  })

  describe('DAB and DVB', () => {
    it('round-trips filters in canonical order for both broadcast services', () => {
      const dab = {
        q: 'RTCN',
        voivodeship: 'MAZOWIECKIE',
        network: 'dab:muxr3',
        scope: 'national',
        page: 2,
      }
      const dvb = { ...dab, network: 'dvb:mux3', scope: 'cross_border' }

      expect(Array.from(buildDabSearch(dab).keys())).toEqual([
        ...DAB_SEARCH_PARAM_KEYS,
      ])
      expect(parseDabSearch(`?${buildDabSearch(dab).toString()}`)).toEqual({
        value: dab,
        invalidKeys: [],
      })
      expect(Array.from(buildDvbSearch(dvb).keys())).toEqual([
        ...DVB_SEARCH_PARAM_KEYS,
      ])
      expect(parseDvbSearch(`?${buildDvbSearch(dvb).toString()}`)).toEqual({
        value: dvb,
        invalidKeys: [],
      })
    })

    it('drops unknown voivodeships, scopes and malformed pages', () => {
      expect(
        parseDabSearch('?voivodeship=ATLANTYDA&scope=galactic&page=abc'),
      ).toEqual({
        value: emptyDabSearch(),
        invalidKeys: ['voivodeship', 'scope', 'page'],
      })
      expect(
        parseDvbSearch('?voivodeship=ATLANTYDA&scope=galactic&page=abc'),
      ).toEqual({
        value: emptyDvbSearch(),
        invalidKeys: ['voivodeship', 'scope', 'page'],
      })
      expect(
        buildDabSearch({ ...emptyDabSearch(), network: ' dab:x ' }).toString(),
      ).toBe('network=dab%3Ax')
    })
  })

  describe('amateur', () => {
    it('round-trips the nodes segment with all filters', () => {
      const value = {
        segment: 'nodes' as const,
        q: 'SP5',
        network: 'PZK',
        mode: 'DMR',
        country: 'all',
        status: 'on_air',
        page: 2,
      }
      const params = buildAmateurSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...AMATEUR_SEARCH_PARAM_KEYS,
      ])
      expect(parseAmateurSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
    })

    it('omits defaults and ignores segment-irrelevant filters on build', () => {
      expect(buildAmateurSearch(emptyAmateurSearch()).toString()).toBe('')
      expect(
        buildAmateurSearch({
          ...emptyAmateurSearch(),
          segment: 'reflectors',
          country: 'all',
        }).toString(),
      ).toBe('segment=reflectors&country=all')
      expect(
        buildAmateurSearch({
          ...emptyAmateurSearch(),
          segment: 'talkgroups',
          country: 'all',
          mode: 'DMR',
          status: 'on_air',
        }).toString(),
      ).toBe('')
    })

    it('drops unknown segment, mode, country, status and bad page', () => {
      const parsed = parseAmateurSearch(
        '?segment=unknown&mode=XYZ&country=DE&status=bogus&page=0',
      )

      expect(parsed).toEqual({
        value: emptyAmateurSearch(),
        invalidKeys: ['segment', 'mode', 'country', 'status', 'page'],
      })
    })
  })

  describe('maritime', () => {
    it('round-trips zones/ports search and page', () => {
      const params = buildMaritimeSearch({
        ...emptyMaritimeSearch(),
        q: 'Gdańsk',
        page: 2,
      })

      expect(Array.from(params.keys())).toEqual(['q', 'page'])
      expect(parseMaritimeSearch(`?${params.toString()}`)).toEqual({
        value: { ...emptyMaritimeSearch(), q: 'Gdańsk', page: 2 },
        invalidKeys: [],
      })
    })

    it('round-trips feature section type/status/page with section-specific allowlists', () => {
      const safety = {
        ...emptyMaritimeSearch(),
        section: 'safety' as const,
        q: 'wrak',
        type: 'WRECK',
        page: 2,
      }
      expect(Array.from(buildMaritimeSearch(safety).keys())).toEqual([
        'section',
        'q',
        'type',
        'page',
      ])
      expect(
        parseMaritimeSearch(`?${buildMaritimeSearch(safety).toString()}`),
      ).toEqual({ value: safety, invalidKeys: [] })

      const human = {
        ...emptyMaritimeSearch(),
        section: 'human-activity' as const,
        q: 'farma',
        type: 'wind_farm',
        status: 'Operational',
        page: 2,
      }
      expect(
        parseMaritimeSearch(`?${buildMaritimeSearch(human).toString()}`),
      ).toEqual({ value: human, invalidKeys: [] })

      expect(
        parseMaritimeSearch('?section=safety&type=wind_farm&status=Active'),
      ).toEqual({
        value: { ...emptyMaritimeSearch(), section: 'safety' },
        invalidKeys: ['type', 'status'],
      })
    })

    it('round-trips seabed elevation/habitat filters and independent pages', () => {
      const seabed = {
        ...emptyMaritimeSearch(),
        section: 'seabed' as const,
        minElevation: -100,
        maxElevation: 0,
        bathymetryPage: 2,
        eunis: 'MB33',
        substrate: 'Coarse substrate',
        habitatPage: 3,
      }
      const params = buildMaritimeSearch(seabed)

      expect(Array.from(params.keys())).toEqual([
        'section',
        'min_elevation_m',
        'max_elevation_m',
        'bathymetry_page',
        'eunis',
        'substrate',
        'habitat_page',
      ])
      expect(parseMaritimeSearch(`?${params.toString()}`)).toEqual({
        value: seabed,
        invalidKeys: [],
      })
    })

    it('rejects q and page for seabed so canonical URLs stay stable', () => {
      expect(
        parseMaritimeSearch('?section=seabed&q=wrak&page=2'),
      ).toEqual({
        value: { ...emptyMaritimeSearch(), section: 'seabed' },
        invalidKeys: ['q', 'page'],
      })
      expect(
        parseMaritimeSearch('?section=seabed&q=%20&page=0'),
      ).toEqual({
        value: { ...emptyMaritimeSearch(), section: 'seabed' },
        invalidKeys: ['q', 'page'],
      })
      expect(
        buildMaritimeSearch({
          ...emptyMaritimeSearch(),
          section: 'seabed',
          q: 'wrak',
          page: 2,
        }).toString(),
      ).toBe('section=seabed')
    })

    it('drops invalid section, type, status, elevation and pages', () => {
      const parsed = parseMaritimeSearch(
        '?section=atlantis&type=WRECK&min_elevation_m=abc&bathymetry_page=0&page=-1',
      )

      expect(parsed.value).toEqual(emptyMaritimeSearch())
      expect(parsed.invalidKeys).toEqual([
        'section',
        'type',
        'min_elevation_m',
        'bathymetry_page',
        'page',
      ])
      expect(
        buildMaritimeSearch(emptyMaritimeSearch()).toString(),
      ).toBe('')
    })

    it('canonical build drops irrelevant keys for the active section', () => {
      const built = buildMaritimeSearch({
        ...emptyMaritimeSearch(),
        q: 'x',
        type: 'WRECK',
        status: 'Active',
        minElevation: 5,
        eunis: 'MB1',
        page: 2,
      })

      expect(built.toString()).toBe('q=x&page=2')
    })
  })

  describe('atlas', () => {
    it('round-trips status, search and page with connected as default', () => {
      const value = { status: 'all' as const, q: '1001', page: 2 }
      const params = buildAtlasSearch(value)

      expect(Array.from(params.keys())).toEqual([
        ...ATLAS_SEARCH_PARAM_KEYS,
      ])
      expect(parseAtlasSearch(`?${params.toString()}`)).toEqual({
        value,
        invalidKeys: [],
      })
      expect(buildAtlasSearch(emptyAtlasSearch()).toString()).toBe('')
      expect(parseAtlasSearch('?status=connected&page=1')).toEqual({
        value: emptyAtlasSearch(),
        invalidKeys: [],
      })
    })

    it('drops unknown status, blank search and malformed page', () => {
      const parsed = parseAtlasSearch(
        '?status=maintenance&q=%20&page=0',
      )

      expect(parsed.value).toEqual(emptyAtlasSearch())
      expect(parsed.invalidKeys).toEqual(['status', 'q', 'page'])
    })
  })
})
