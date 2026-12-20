import { describe, expect, it } from 'vitest'

import {
  buildNetworkSearch,
  emptyNetworkSearch,
  isValidHistoryDateRange,
  NETWORK_SEARCH_PARAM_KEYS,
  parseAvoidCountriesDraft,
  parseAvoidIdsDraft,
  parseNetworkSearch,
  resolveHistoryDateRange,
  type NetworkSearch,
} from './networkSearch'

const HISTORY_TEST_NOW = new Date('2026-12-14T12:00:00Z')

function parse(search: string) {
  return parseNetworkSearch(new URLSearchParams(search), {
    now: HISTORY_TEST_NOW,
  })
}

describe('networkSearch', () => {
  it('returns defaults for an empty query and omits defaults on build', () => {
    expect(parse('')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: [],
    })
    expect(emptyNetworkSearch()).toEqual({
      tab: 'cities',
      country: null,
      q: null,
      city: null,
      compare: [],
      operator: null,
      type: null,
      status: null,
      scope: 'EUROPE',
      page: 1,
      routeType: null,
      routeStatus: null,
      owner: null,
      year: null,
      crossBorder: null,
      route: null,
      facility: null,
      bwSource: null,
      networkKind: null,
      measuredCity: null,
      routingAsn: null,
      routingCountry: null,
      routingRelationship: null,
      routingPrefix: null,
      outagesFrom: null,
      outagesTo: null,
      outagesCountry: null,
      outagesAsn: null,
      coverageTech: null,
      coverageMetric: null,
      coverageLevel: null,
      coveragePeriod: null,
      historyRange: '90d',
      historyMetric: null,
      historyEntityType: null,
      historyEntityKey: null,
      historyFrom: null,
      historyTo: null,
      graphFrom: null,
      graphTo: null,
      graphMaxHops: 4,
      avoidCountries: [],
      avoidRoutes: [],
      avoidLandings: [],
    })
    expect(buildNetworkSearch(emptyNetworkSearch())).toBe('')
  })

  it('round-trips canonical values in stable parameter order', () => {
    const value: NetworkSearch = {
      tab: 'facilities',
      country: 'PL',
      q: 'Warszawa',
      city: 12,
      compare: [2, 5, 9],
      operator: 'Orange',
      type: 'DATACENTER',
      status: 'ACTIVE',
      scope: 'EXTERNAL',
      traffic_class: '1-5Gbps',
      page: 3,
      routeType: 'SUBMARINE_CABLE',
      routeStatus: 'UNDER_CONSTRUCTION',
      owner: 'Orange',
      year: 2024,
      crossBorder: 'true',
      route: 31,
      facility: 100,
      bwSource: 'OOKLA_OPEN',
      networkKind: 'FIXED',
      measuredCity: 1,
      routingAsn: 64500,
      routingCountry: 'PL',
      routingRelationship: 'PEER',
      routingPrefix: '198.51.100.0/24',
      outagesFrom: '2026-12-01',
      outagesTo: '2026-12-31',
      outagesCountry: 'PL',
      outagesAsn: 64500,
      coverageTech: 'FTTH',
      coverageMetric: 'COVERAGE_PCT',
      coverageLevel: 'LAU',
      coveragePeriod: '2026-09-30',
      historyRange: '1y',
      historyMetric: 'routes_active',
      historyEntityType: 'SOURCE',
      historyEntityKey: 'ROUTEVIEWS',
      historyFrom: '2026-01-01',
      historyTo: '2026-12-01',
      graphFrom: 1,
      graphTo: 2,
      graphMaxHops: 2,
      avoidCountries: ['DE', 'FR'],
      avoidRoutes: [31, 33],
      avoidLandings: [41],
    }
    const built = buildNetworkSearch(value)

    expect(built).toBe(
      'tab=facilities&country=PL&q=Warszawa&city=12&compare=2%2C5%2C9&operator=Orange&type=DATACENTER&status=ACTIVE&scope=EXTERNAL&traffic_class=1-5Gbps&page=3&route_type=SUBMARINE_CABLE&route_status=UNDER_CONSTRUCTION&owner=Orange&year=2024&cross_border=true&route=31&facility=100&source=OOKLA_OPEN&network_kind=FIXED&city_id=1&asn=64500&routing_country=PL&relationship=PEER&prefix=198.51.100.0%2F24&outages_from=2026-12-01&outages_to=2026-12-31&outages_country=PL&outages_asn=64500&coverage_tech=FTTH&coverage_metric=COVERAGE_PCT&coverage_level=LAU&coverage_period=2026-09-30&history_range=1y&history_metric=routes_active&history_entity_type=SOURCE&history_entity_key=ROUTEVIEWS&history_from=2026-01-01&history_to=2026-12-01&graph_from=1&graph_to=2&graph_max_hops=2&avoid_countries=DE%2CFR&avoid_routes=31%2C33&avoid_landings=41',
    )
    expect(parse(`?${built}`)).toEqual({ value, invalidKeys: [] })
    expect(Array.from(new URLSearchParams(built).keys())).toEqual([
      ...NETWORK_SEARCH_PARAM_KEYS,
    ])
  })

  it('accepts the new Wave 7 tabs and canonicalizes new filter values', () => {
    for (const tab of ['routes', 'landings', 'connectivity', 'bandwidth']) {
      expect(parse(`?tab=${tab}`).value.tab).toBe(tab)
    }
    const parsed = parse(
      '?tab=bandwidth&owner=%20Orange%20&year=2024&cross_border=true&route=31&source=OOKLA_OPEN&network_kind=FIXED&city_id=7',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      tab: 'bandwidth',
      owner: 'Orange',
      year: 2024,
      crossBorder: 'true',
      route: 31,
      bwSource: 'OOKLA_OPEN',
      networkKind: 'FIXED',
      measuredCity: 7,
    })
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'routes',
        routeType: 'SUBMARINE_CABLE',
        routeStatus: 'UNDER_CONSTRUCTION',
        owner: '  Orange  ',
        year: 2024,
        crossBorder: 'false',
        route: 31,
        bwSource: 'MLAB_NDT',
        networkKind: 'ALL',
        measuredCity: 7,
      }),
    ).toBe(
      'tab=routes&route_type=SUBMARINE_CABLE&route_status=UNDER_CONSTRUCTION&owner=Orange&year=2024&cross_border=false&route=31&source=MLAB_NDT&network_kind=ALL&city_id=7',
    )
  })

  it('marks invalid Wave 7 filter values without breaking defaults', () => {
    const parsed = parse(
      '?route_type=BAD&route_status=NOPE&owner=&year=1949&cross_border=yes&route=0&source=BAD&network_kind=WRONG&city_id=-1',
    )
    expect(parsed.value).toEqual(emptyNetworkSearch())
    expect(parsed.invalidKeys).toEqual([
      'route_type',
      'route_status',
      'owner',
      'year',
      'cross_border',
      'route',
      'source',
      'network_kind',
      'city_id',
    ])
    expect(parse('?year=2101').invalidKeys).toEqual(['year'])
    expect(parse('?year=1950').invalidKeys).toEqual(['year'])
    expect(parse('?year=1999').invalidKeys).toEqual(['year'])
    expect(parse('?year=2000').value.year).toBe(2000)
    expect(parse('?year=2100').value.year).toBe(2100)
    expect(parse('?city_id=0').invalidKeys).toEqual(['city_id'])
    expect(parse('?cross_border=True').invalidKeys).toEqual(['cross_border'])
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routeType: 'BAD' as NetworkSearch['routeType'],
        year: 1900,
        crossBorder: 'maybe' as NetworkSearch['crossBorder'],
        bwSource: 'BAD' as NetworkSearch['bwSource'],
      }),
    ).toBe('')
  })

  it('canonicalizes country uppercase and trims text', () => {
    const built = buildNetworkSearch({
      ...emptyNetworkSearch(),
      country: ' pl ',
      q: '  Warszawa  ',
      operator: '  Orange  ',
    })

    expect(built).toContain('country=PL')
    expect(built).toContain('q=Warszawa')
    expect(built).toContain('operator=Orange')
    expect(parse('?country=PL&q=%20Warszawa%20&operator=Orange').value).toMatchObject({
      country: 'PL',
      q: 'Warszawa',
      operator: 'Orange',
    })
  })

  it('parses landing scopes from the URL and shares avoid draft helpers', () => {
    expect(parse('?tab=landings&scope=EXTERNAL').value.scope).toBe('EXTERNAL')
    expect(parse('?tab=landings&scope=ALL').value.scope).toBe('ALL')
    expect(parse('?tab=landings&scope=EUROPE').value.scope).toBe('EUROPE')
    expect(parse('?tab=landings&scope=NOPE').invalidKeys).toEqual(['scope'])
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        scope: 'EUROPE',
      }),
    ).toBe('')
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'landings',
        scope: 'EXTERNAL',
      }),
    ).toBe('tab=landings&scope=EXTERNAL')

    expect(parseAvoidCountriesDraft('')).toEqual([])
    expect(parseAvoidCountriesDraft(' de, fr,DE ')).toEqual(['DE', 'FR'])
    expect(parseAvoidCountriesDraft('de,' )).toBeNull()
    expect(parseAvoidCountriesDraft('POL')).toBeNull()
    expect(
      parseAvoidCountriesDraft(
        Array.from({ length: 21 }, (_, index) =>
          `${String.fromCharCode(65 + index)}A`,
        ).join(','),
      ),
    ).toBeNull()
    expect(parseAvoidIdsDraft('', 20)).toEqual([])
    expect(parseAvoidIdsDraft(' 31, 33,31 ', 20)).toEqual([31, 33])
    expect(parseAvoidIdsDraft('0', 20)).toBeNull()
    expect(parseAvoidIdsDraft('31,', 20)).toBeNull()
    expect(parseAvoidIdsDraft('1,2', 1)).toBeNull()
  })

  it('marks invalid values and falls back to defaults', () => {
    const parsed = parse(
      '?tab=nope&country=pl&q=&city=0&compare=1,abc&operator=%20&type=BAD&status=X&traffic_class=WAT&page=0',
    )

    expect(parsed.value).toEqual(emptyNetworkSearch())
    expect(parsed.invalidKeys).toEqual([
      'tab',
      'country',
      'q',
      'city',
      'compare',
      'operator',
      'type',
      'status',
      'traffic_class',
      'page',
    ])
  })

  it('accepts only facility types on the facilities tab', () => {
    expect(parse('?tab=cities&type=DATACENTER')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: ['type'],
    })
    expect(parse('?tab=ixps&type=DATACENTER').invalidKeys).toEqual(['type'])
    expect(parse('?tab=facilities&type=COLOCATION').value.type).toBe(
      'COLOCATION',
    )
    expect(parse('?tab=facilities&status=DECOMMISSIONED').value.status).toBe(
      'DECOMMISSIONED',
    )
  })

  it('splits route-only statuses from the facility/IXP allowlist shared with landing points', () => {
    expect(parse('?tab=facilities&status=UNDER_CONSTRUCTION').invalidKeys).toEqual([
      'status',
    ])
    expect(parse('?tab=ixps&status=UNDER_CONSTRUCTION').invalidKeys).toEqual([
      'status',
    ])
    expect(parse('?tab=landings&status=UNDER_CONSTRUCTION').value.status).toBe(
      'UNDER_CONSTRUCTION',
    )
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'facilities',
        status: 'UNDER_CONSTRUCTION',
      }),
    ).toBe('tab=facilities')
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'landings',
        status: 'UNDER_CONSTRUCTION',
      }),
    ).toBe('tab=landings&status=UNDER_CONSTRUCTION')
  })

  it('validates compare ids as unique positive integers capped at three', () => {
    expect(parse('?compare=3,1,3').value.compare).toEqual([3, 1])
    expect(parse('?compare=1,2,3,4')).toEqual({
      value: emptyNetworkSearch(),
      invalidKeys: ['compare'],
    })
    expect(parse('?compare=1&&compare=2').value.compare).toEqual([1, 2])
    expect(parse('?compare=-1').invalidKeys).toEqual(['compare'])
    expect(parse('?compare=').invalidKeys).toEqual(['compare'])
  })

  it('rejects text longer than 120 characters and invalid pages', () => {
    const long = 'x'.repeat(121)
    const parsed = parse(
      `?q=${long}&operator=${long}&page=abc`,
    )

    expect(parsed.value.q).toBeNull()
    expect(parsed.value.operator).toBeNull()
    expect(parsed.value.page).toBe(1)
    expect(parsed.invalidKeys).toEqual(['q', 'operator', 'page'])
    expect(buildNetworkSearch({
      ...emptyNetworkSearch(),
      q: long,
      operator: long,
      page: 0,
    })).toBe('')
  })

  it('drops type from the built URL on non-facility tabs', () => {
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'cities',
        type: 'DATACENTER',
      }),
    ).toBe('')
  })

  it('accepts the routing tab and canonicalizes routing filters', () => {
    expect(parse('?tab=routing')).toEqual({
      value: { ...emptyNetworkSearch(), tab: 'routing' },
      invalidKeys: [],
    })
    const parsed = parse(
      '?tab=routing&q=%20Test%20&asn=64500&routing_country=PL&relationship=UPSTREAM&prefix=198.51.100.0%2F24',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      tab: 'routing',
      q: 'Test',
      routingAsn: 64500,
      routingCountry: 'PL',
      routingRelationship: 'UPSTREAM',
      routingPrefix: '198.51.100.0/24',
    })
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'routing',
        routingAsn: 64501,
        routingCountry: ' de ',
        routingRelationship: 'PEER',
        routingPrefix: ' 2001:0db8::/32 ',
      }),
    ).toBe(
      'tab=routing&asn=64501&routing_country=DE&relationship=PEER&prefix=2001%3Adb8%3A%3A%2F32',
    )
  })

  it('canonicalizes routing prefixes like the API and rejects unsafe values', () => {
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routingPrefix: '198.51.100.5/24',
      }),
    ).toBe('prefix=198.51.100.0%2F24')
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routingPrefix: '192.0.2.10',
      }),
    ).toBe('prefix=192.0.2.10%2F32')
    expect(
      parse('?prefix=2001%3A0DB8%3A%3A%2F32').value.routingPrefix,
    ).toBe('2001:db8::/32')
    // Parities with the API/worker u16 prefix parser: leading zeros canonicalize.
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routingPrefix: '198.51.100.5/0024',
      }),
    ).toBe('prefix=198.51.100.0%2F24')
    expect(
      parse('?prefix=2001%3Adb8%3A%3A%2F032').value.routingPrefix,
    ).toBe('2001:db8::/32')
    expect(
      parse('?prefix=198.51.100.0%2F000').value.routingPrefix,
    ).toBe('0.0.0.0/0')

    for (const unsafe of [
      'not-a-prefix',
      "198.51.100.0/24' OR 1=1",
      '198.51.100.0/33',
      '2001:db8::/129',
      '198.51.100.0/-1',
      '198.51.100.0/',
      'x'.repeat(121),
    ]) {
      const result = parse(`?prefix=${encodeURIComponent(unsafe)}`)
      expect(result.value.routingPrefix, unsafe).toBeNull()
      expect(result.invalidKeys, unsafe).toEqual(['prefix'])
    }
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routingPrefix: "198.51.100.0/24' OR 1=1",
      }),
    ).toBe('')
  })

  it('marks invalid routing filters and preserves existing params', () => {
    const parsed = parse(
      '?tab=routing&country=PL&asn=0&routing_country=pl&relationship=peer&prefix=bad&page=2',
    )
    expect(parsed.value.country).toBe('PL')
    expect(parsed.value.page).toBe(2)
    expect(parsed.value.routingAsn).toBeNull()
    expect(parsed.value.routingCountry).toBeNull()
    expect(parsed.value.routingRelationship).toBeNull()
    expect(parsed.value.routingPrefix).toBeNull()
    expect(parsed.invalidKeys).toEqual([
      'asn',
      'routing_country',
      'relationship',
      'prefix',
    ])
    expect(parse('?asn=4294967296').invalidKeys).toEqual(['asn'])
    expect(parse('?asn=-1').invalidKeys).toEqual(['asn'])
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        routingAsn: 0,
        routingCountry: 'pl',
        routingRelationship: 'UP' as NetworkSearch['routingRelationship'],
        routingPrefix: 'bad',
      }),
    ).toBe('routing_country=PL')
  })

  it('accepts the coverage tab and canonicalizes coverage filters', () => {
    expect(parse('?tab=coverage')).toEqual({
      value: { ...emptyNetworkSearch(), tab: 'coverage' },
      invalidKeys: [],
    })
    const parsed = parse(
      '?tab=coverage&country=PL&coverage_tech=FTTH&coverage_metric=COVERAGE_PCT&coverage_level=LAU&coverage_period=2026-09-30',
    )
    expect(parsed.value.tab).toBe('coverage')
    expect(parsed.value.country).toBe('PL')
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      coverageTech: 'FTTH',
      coverageMetric: 'COVERAGE_PCT',
      coverageLevel: 'LAU',
      coveragePeriod: '2026-09-30',
    })
    expect(
      parse(
        '?tab=coverage&country=PL&coverage_tech=GIGABIT&coverage_metric=MAX_DOWNLOAD_MBPS&coverage_level=MUNICIPALITY&coverage_period=2026-09-30',
      ),
    ).toMatchObject({
      value: {
        tab: 'coverage',
        country: 'PL',
        coverageTech: 'GIGABIT',
        coverageMetric: 'MAX_DOWNLOAD_MBPS',
        coverageLevel: 'MUNICIPALITY',
        coveragePeriod: '2026-09-30',
      },
      invalidKeys: [],
    })
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'coverage',
        country: ' de ',
        coverageTech: '5G_SA',
        coverageMetric: 'TAKEUP_PCT',
        coverageLevel: 'NUTS',
        coveragePeriod: '2026-09-30',
      }),
    ).toBe(
      'tab=coverage&country=DE&coverage_tech=5G_SA&coverage_metric=TAKEUP_PCT&coverage_level=NUTS&coverage_period=2026-09-30',
    )
  })

  it('rejects invalid coverage enums and non-calendar period dates', () => {
    const parsed = parse(
      '?tab=coverage&coverage_tech=ftth&coverage_metric=AVG&coverage_level=REGION&coverage_period=2026-02-30',
    )
    expect(parsed.value).toMatchObject({
      tab: 'coverage',
      coverageTech: null,
      coverageMetric: null,
      coverageLevel: null,
      coveragePeriod: null,
    })
    expect(parsed.invalidKeys).toEqual([
      'coverage_tech',
      'coverage_metric',
      'coverage_level',
      'coverage_period',
    ])
    for (const invalid of [
      '2026-13-01',
      '2026-1-1',
      '20260930',
      '2026-09-30T00:00:00Z',
      '',
    ]) {
      const result = parse(
        `?tab=coverage&coverage_period=${encodeURIComponent(invalid)}`,
      )
      expect(result.value.coveragePeriod, invalid).toBeNull()
      expect(result.invalidKeys, invalid).toEqual(['coverage_period'])
    }
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'coverage',
        coverageTech: 'BAD' as NetworkSearch['coverageTech'],
        coverageMetric: 'BAD' as NetworkSearch['coverageMetric'],
        coverageLevel: 'BAD' as NetworkSearch['coverageLevel'],
        coveragePeriod: 'not-a-date',
      }),
    ).toBe('tab=coverage')
  })

  it('accepts the facility detail param and validates positive integer ids', () => {
    expect(parse('?tab=facilities&facility=100&country=PL')).toEqual({
      value: {
        ...emptyNetworkSearch(),
        tab: 'facilities',
        country: 'PL',
        facility: 100,
      },
      invalidKeys: [],
    })
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'facilities',
        country: 'PL',
        facility: 100,
      }),
    ).toBe('tab=facilities&country=PL&facility=100')

    for (const invalid of ['0', '-1', 'abc', '1.5', '']) {
      const parsed = parse(
        `?tab=facilities&facility=${encodeURIComponent(invalid)}`,
      )
      expect(parsed.value.facility, invalid).toBeNull()
      expect(parsed.invalidKeys, invalid).toEqual(['facility'])
    }
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'facilities',
        facility: 0,
      }),
    ).toBe('tab=facilities')
  })

  it('preserves coverage filters alongside existing search values', () => {
    const parsed = parse(
      '?tab=coverage&country=GB&q=Test&coverage_tech=FTTH&page=2',
    )
    expect(parsed.value).toMatchObject({
      tab: 'coverage',
      country: 'GB',
      q: 'Test',
      page: 2,
      coverageTech: 'FTTH',
    })
    expect(
      buildNetworkSearch({
        ...parsed.value,
        coverageMetric: 'COVERAGE_PCT',
        coverageLevel: 'LAU',
        coveragePeriod: '2026-09-30',
      }),
    ).toBe(
      'tab=coverage&country=GB&q=Test&page=2&coverage_tech=FTTH&coverage_metric=COVERAGE_PCT&coverage_level=LAU&coverage_period=2026-09-30',
    )
  })

  it('accepts the outages tab and canonicalizes outage filters', () => {
    expect(parse('?tab=outages')).toEqual({
      value: { ...emptyNetworkSearch(), tab: 'outages' },
      invalidKeys: [],
    })
    const parsed = parse(
      '?tab=outages&outages_from=2026-12-01&outages_to=2026-12-31&outages_country=PL&outages_asn=64500',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      tab: 'outages',
      outagesFrom: '2026-12-01',
      outagesTo: '2026-12-31',
      outagesCountry: 'PL',
      outagesAsn: 64500,
    })
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'outages',
        outagesFrom: ' 2026-12-01 ',
        outagesTo: '2026-12-31',
        outagesCountry: ' pl ',
        outagesAsn: 64500,
      }),
    ).toBe(
      'tab=outages&outages_from=2026-12-01&outages_to=2026-12-31&outages_country=PL&outages_asn=64500',
    )
  })

  it('validates outage dates and rejects inverted or over-366-day ranges', () => {
    for (const invalid of [
      '2026-02-30',
      '2026-13-01',
      '2026-1-1',
      '2026-12-01T00:00:00Z',
      'not-a-date',
      '',
    ]) {
      const parsed = parse(
        `?outages_from=${encodeURIComponent(invalid)}`,
      )
      expect(parsed.value.outagesFrom, invalid).toBeNull()
      expect(parsed.invalidKeys, invalid).toEqual(['outages_from'])
    }

    // Single-sided dates are accepted; date-only to is inclusive end-of-day.
    expect(parse('?outages_to=2026-12-31').value.outagesTo).toBe('2026-12-31')
    expect(parse('?outages_from=2026-12-01').value.outagesFrom).toBe(
      '2026-12-01',
    )

    const inverted = parse(
      '?outages_from=2026-12-31&outages_to=2026-12-01',
    )
    expect(inverted.value.outagesFrom).toBeNull()
    expect(inverted.value.outagesTo).toBeNull()
    expect(inverted.invalidKeys).toEqual(['outages_from', 'outages_to'])

    // 2025-01-01..2026-01-01 is 365 days + end-of-day and stays within 366 days.
    expect(
      parse('?outages_from=2025-01-01&outages_to=2026-01-01').invalidKeys,
    ).toEqual([])
    expect(
      parse('?outages_from=2024-12-31&outages_to=2026-01-01').invalidKeys,
    ).toEqual(['outages_from', 'outages_to'])

    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        outagesFrom: '2026-02-30',
        outagesTo: '2026-12-31',
      }),
    ).toBe('outages_to=2026-12-31')
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        outagesFrom: '2026-12-31',
        outagesTo: '2026-12-01',
      }),
    ).toBe('')
  })

  it('validates outage country and ASN and preserves existing params', () => {
    expect(parse('?tab=outages&outages_country=pl').value.outagesCountry).toBeNull()
    expect(parse('?tab=outages&outages_country=pl').invalidKeys).toEqual([
      'outages_country',
    ])
    expect(parse('?tab=outages&outages_country=POL').invalidKeys).toEqual([
      'outages_country',
    ])
    expect(parse('?outages_country=PL').value.outagesCountry).toBe('PL')

    for (const invalid of ['0', '-1', '4294967296', 'abc', '64500.5']) {
      const parsed = parse(`?outages_asn=${invalid}`)
      expect(parsed.value.outagesAsn, invalid).toBeNull()
      expect(parsed.invalidKeys, invalid).toEqual(['outages_asn'])
    }
    expect(parse('?outages_asn=1').value.outagesAsn).toBe(1)
    expect(parse('?outages_asn=4294967295').value.outagesAsn).toBe(4294967295)

    const parsed = parse(
      '?tab=outages&country=PL&page=2&outages_country=DE&outages_asn=64501&outages_from=2026-12-01&outages_to=bad',
    )
    expect(parsed.value).toMatchObject({
      tab: 'outages',
      country: 'PL',
      page: 2,
      outagesCountry: 'DE',
      outagesAsn: 64501,
      outagesFrom: '2026-12-01',
      outagesTo: null,
    })
    expect(parsed.invalidKeys).toEqual(['outages_to'])
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        outagesAsn: 0,
        outagesCountry: 'pl!',
        outagesFrom: 'bad',
        outagesTo: '2026-12-31',
      }),
    ).toBe('outages_to=2026-12-31')
  })

  it('accepts the history tab and canonicalizes history search params', () => {
    expect(parse('?tab=history').value.tab).toBe('history')
    const parsed = parse(
      '?tab=history&history_range=30d&history_metric=declared_ixp_speed_mbps&history_entity_type=IXP&history_entity_key=%2010%20&history_from=2026-09-01&history_to=2026-12-01',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      tab: 'history',
      historyRange: '30d',
      historyMetric: 'declared_ixp_speed_mbps',
      historyEntityType: 'IXP',
      historyEntityKey: '10',
      historyFrom: '2026-09-01',
      historyTo: '2026-12-01',
    })

    const value: NetworkSearch = {
      ...emptyNetworkSearch(),
      tab: 'history',
      historyRange: '1y',
      historyMetric: 'routes_active',
      historyEntityType: 'SOURCE',
      historyEntityKey: 'ROUTEVIEWS',
      historyFrom: '2026-01-01',
      historyTo: '2026-12-01',
    }
    const built = buildNetworkSearch(value)
    expect(built).toBe(
      'tab=history&history_range=1y&history_metric=routes_active&history_entity_type=SOURCE&history_entity_key=ROUTEVIEWS&history_from=2026-01-01&history_to=2026-12-01',
    )
    expect(parse(`?${built}`)).toEqual({ value, invalidKeys: [] })

    for (const range of ['7d', '30d', '90d', '1y', '2y']) {
      expect(parse(`?history_range=${range}`).value.historyRange).toBe(range)
      expect(parse(`?history_range=${range}`).invalidKeys).toEqual([])
    }
    // Default range (90d) is omitted from the canonical URL.
    expect(
      buildNetworkSearch({ ...emptyNetworkSearch(), historyRange: '90d' }),
    ).toBe('')
    expect(
      buildNetworkSearch({ ...emptyNetworkSearch(), historyRange: '2y' }),
    ).toBe('history_range=2y')
  })

  it('rejects invalid history values and preserves unrelated search params', () => {
    const parsed = parse(
      '?tab=history&country=PL&history_range=10d&history_metric=BAD&history_entity_type=COVERAGE_UNIT&history_entity_key=bad%40key&history_from=2026-12-31&history_to=2026-01-01',
    )
    expect(parsed.value).toMatchObject({
      tab: 'history',
      country: 'PL',
      historyRange: '90d',
      historyMetric: null,
      historyEntityType: null,
      historyEntityKey: null,
      historyFrom: null,
      historyTo: null,
    })
    expect(parsed.invalidKeys).toEqual([
      'history_range',
      'history_metric',
      'history_entity_type',
      'history_entity_key',
      'history_from',
      'history_to',
    ])

    // Every trend metric and trend entity type is accepted.
    for (const metric of [
      'declared_ixp_speed_mbps',
      'operational_ixp_speed_mbps',
      'declared_ixp_port_count',
      'routes_active',
      'landings_active',
      'landings_external',
      'coverage_gigabit_pct',
      'coverage_5g_pct',
      'coverage_ftth_pct',
      'country_bandwidth_mbps',
      'country_bandwidth_bps_per_user',
      'measured_median_download_mbps',
      'measured_median_latency_ms',
    ]) {
      expect(parse(`?history_metric=${metric}`).value.historyMetric).toBe(metric)
      expect(parse(`?history_metric=${metric}`).invalidKeys).toEqual([])
    }
    for (const entityType of [
      'COUNTRY',
      'CITY',
      'IXP',
      'ROUTE',
      'SOURCE',
      'COVERAGE',
    ]) {
      expect(parse(`?history_entity_type=${entityType}`).value.historyEntityType).toBe(
        entityType,
      )
    }

    // Key validation: 1..128 chars, no @ or control characters.
    expect(parse(`?history_entity_key=${'k'.repeat(128)}`).value.historyEntityKey).toBe(
      'k'.repeat(128),
    )
    expect(parse(`?history_entity_key=${'k'.repeat(129)}`).invalidKeys).toEqual([
      'history_entity_key',
    ])
    expect(parse('?history_entity_key=bad%00key').invalidKeys).toEqual([
      'history_entity_key',
    ])
    expect(parse('?history_entity_key=%20%20').invalidKeys).toEqual([
      'history_entity_key',
    ])
    expect(parse('?history_entity_key=%40handle').invalidKeys).toEqual([
      'history_entity_key',
    ])
    // Case-sensitive allowlists mirror the canonical API values.
    expect(parse('?history_metric=ROUTES_ACTIVE').invalidKeys).toEqual([
      'history_metric',
    ])
    expect(parse('?history_entity_type=ixp').invalidKeys).toEqual([
      'history_entity_type',
    ])

    // 730-day dates are accepted; 731 days or calendar-invalid dates rejected.
    expect(parse('?history_from=2024-12-14&history_to=2026-12-14').invalidKeys).toEqual(
      [],
    )
    for (const query of [
      'history_from=2024-12-13&history_to=2026-12-14',
      'history_from=not-a-date',
    ]) {
      const invalid = parse(`?${query}`)
      expect(invalid.invalidKeys.length, query).toBeGreaterThan(0)
      expect(invalid.value.historyFrom, query).toBeNull()
      expect(invalid.value.historyTo, query).toBeNull()
    }
    const badDay = parse('?history_from=2026-02-30&history_to=2026-03-01')
    expect(badDay.invalidKeys).toEqual(['history_from'])
    expect(badDay.value.historyFrom).toBeNull()
    expect(badDay.value.historyTo).toBe('2026-03-01')
    expect(isValidHistoryDateRange('2024-12-14', '2026-01-01')).toBe(true)
    expect(isValidHistoryDateRange('2026-01-01', '2026-01-01')).toBe(true)
    expect(
      isValidHistoryDateRange('2026-01-02', '2026-01-01'),
    ).toBe(false)

    // Existing non-history search params survive history round-trips.
    const combined = parse(
      '?tab=history&country=PL&page=2&history_range=7d&history_metric=routes_active',
    )
    expect(combined.invalidKeys).toEqual([])
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'history',
        country: 'PL',
        page: 2,
        historyRange: '7d',
        historyMetric: 'routes_active',
      }),
    ).toBe(
      'tab=history&country=PL&page=2&history_range=7d&history_metric=routes_active',
    )

    // Building ignores invalid history values without leaking them into URLs.
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'history',
        historyRange: '10d' as NetworkSearch['historyRange'],
        historyMetric: 'BOGUS' as NetworkSearch['historyMetric'],
        historyEntityType: 'BOGUS' as NetworkSearch['historyEntityType'],
        historyEntityKey: 'bad@key',
        historyFrom: '2026-12-31',
        historyTo: '2026-01-01',
      }),
    ).toBe('tab=history')
  })

  it('resolves history date ranges deterministically from range or custom dates', () => {
    const now = new Date('2026-12-14T12:00:00Z')
    expect(
      resolveHistoryDateRange({ range: '90d', from: null, to: null, now }),
    ).toEqual({ from: '2026-09-15', to: '2026-12-14', custom: false })
    expect(
      resolveHistoryDateRange({ range: '7d', from: null, to: null, now }),
    ).toEqual({ from: '2026-12-07', to: '2026-12-14', custom: false })
    expect(
      resolveHistoryDateRange({ range: '30d', from: null, to: null, now }),
    ).toEqual({ from: '2026-11-14', to: '2026-12-14', custom: false })
    expect(
      resolveHistoryDateRange({ range: '1y', from: null, to: null, now }),
    ).toEqual({ from: '2025-12-14', to: '2026-12-14', custom: false })
    expect(
      resolveHistoryDateRange({ range: '2y', from: null, to: null, now }),
    ).toEqual({ from: '2024-12-14', to: '2026-12-14', custom: false })

    // Custom dates override the selected range; a missing bound falls back.
    expect(
      resolveHistoryDateRange({
        range: '30d',
        from: '2026-01-01',
        to: '2026-06-30',
        now,
      }),
    ).toEqual({ from: '2026-01-01', to: '2026-06-30', custom: true })
    expect(
      resolveHistoryDateRange({
        range: '7d',
        from: null,
        to: '2026-03-10',
        now,
      }),
    ).toEqual({ from: '2026-03-03', to: '2026-03-10', custom: true })
    expect(
      resolveHistoryDateRange({
        range: '7d',
        from: '2026-03-01',
        to: null,
        now,
      }),
    ).toEqual({ from: '2026-03-01', to: '2026-12-14', custom: true })
  })
  it('accepts the graph tab and parses/canonicalizes graph path parameters', () => {
    expect(parse('?tab=graph').value.tab).toBe('graph')
    expect(NETWORK_SEARCH_PARAM_KEYS).toEqual(
      expect.arrayContaining([
        'graph_from',
        'graph_to',
        'graph_max_hops',
        'avoid_countries',
        'avoid_routes',
        'avoid_landings',
      ]),
    )

    const parsed = parse(
      '?tab=graph&graph_from=1&graph_to=2&graph_max_hops=6&avoid_countries=pl,de,PL&avoid_routes=31,abc,31&avoid_landings=41,42',
    )
    expect(parsed.invalidKeys).toEqual(['avoid_routes'])
    expect(parsed.value).toMatchObject({
      tab: 'graph',
      graphFrom: 1,
      graphTo: 2,
      graphMaxHops: 6,
      avoidCountries: ['PL', 'DE'],
      avoidRoutes: [],
      avoidLandings: [41, 42],
    })
    expect(parse('?graph_max_hops=4').value.graphMaxHops).toBe(4)
    expect(parse('?graph_max_hops=0').invalidKeys).toEqual(['graph_max_hops'])
    expect(parse('?graph_max_hops=7').value.graphMaxHops).toBe(4)
    expect(parse('?graph_from=0&graph_to=-1').invalidKeys).toEqual([
      'graph_from',
      'graph_to',
    ])
    expect(parse('?avoid_countries=POL').invalidKeys).toEqual([
      'avoid_countries',
    ])
    expect(parse('?avoid_countries=').invalidKeys).toEqual([
      'avoid_countries',
    ])
    expect(parse('?avoid_routes=0,abc').invalidKeys).toEqual(['avoid_routes'])
    // Repeated and CSV forms are both accepted and canonicalized to unique CSV.
    const repeated = parse(
      '?avoid_countries=de&avoid_countries=fr,de&avoid_routes=31&avoid_routes=33,31&avoid_landings=41&avoid_landings=42',
    )
    expect(repeated.invalidKeys).toEqual([])
    expect(repeated.value.avoidCountries).toEqual(['DE', 'FR'])
    expect(repeated.value.avoidRoutes).toEqual([31, 33])
    expect(repeated.value.avoidLandings).toEqual([41, 42])
    // Caps at 20 entries.
    const tooManyCountries = Array.from({ length: 21 }, (_, i) =>
      `A${String.fromCharCode(65 + (i % 26))}`,
    ).join(',')
    expect(
      parse(`?avoid_countries=${tooManyCountries}`).invalidKeys,
    ).toEqual(['avoid_countries'])
    const tooManyRoutes = Array.from({ length: 21 }, (_, i) => i + 1).join(',')
    expect(parse(`?avoid_routes=${tooManyRoutes}`).invalidKeys).toEqual([
      'avoid_routes',
    ])
    expect(parse(`?avoid_landings=${tooManyRoutes}`).invalidKeys).toEqual([
      'avoid_landings',
    ])
  })

  it('builds graph parameters canonically, omits defaults and preserves existing searches', () => {
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'graph',
        graphFrom: 1,
        graphTo: 2,
        graphMaxHops: 4,
        avoidCountries: ['de', 'PL', 'de'],
        avoidRoutes: [31, 33],
        avoidLandings: [41],
      }),
    ).toBe(
      'tab=graph&graph_from=1&graph_to=2&avoid_countries=DE%2CPL&avoid_routes=31%2C33&avoid_landings=41',
    )
    expect(
      buildNetworkSearch({
        ...emptyNetworkSearch(),
        tab: 'graph',
        graphMaxHops: 7,
        avoidCountries: ['BAD1'],
        avoidRoutes: [0],
        avoidLandings: [-2],
      }),
    ).toBe('tab=graph')
    const combined = parse(
      '?tab=graph&country=PL&page=2&graph_from=1&graph_to=2&graph_max_hops=3&avoid_countries=DE',
    )
    expect(combined.invalidKeys).toEqual([])
    expect(buildNetworkSearch(combined.value)).toBe(
      'tab=graph&country=PL&page=2&graph_from=1&graph_to=2&graph_max_hops=3&avoid_countries=DE',
    )
  })

  it('validates single-bound custom history dates against effective today', () => {
    const now = HISTORY_TEST_NOW

    // Lone from bound: must be on/before today and within 730 days of today.
    for (const invalidFrom of [
      '2020-01-01',
      '2024-12-13',
      '2026-12-15',
    ]) {
      const parsed = parse(`?history_from=${invalidFrom}`)
      expect(parsed.invalidKeys, invalidFrom).toEqual(['history_from'])
      expect(parsed.value.historyFrom, invalidFrom).toBeNull()
      expect(parsed.value.historyTo, invalidFrom).toBeNull()
    }
    const exactBoundary = parse('?history_from=2024-12-14')
    expect(exactBoundary.invalidKeys).toEqual([])
    expect(exactBoundary.value.historyFrom).toBe('2024-12-14')
    expect(exactBoundary.value.historyTo).toBeNull()
    expect(
      resolveHistoryDateRange({
        range: '90d',
        from: exactBoundary.value.historyFrom,
        to: null,
        now,
      }),
    ).toEqual({ from: '2024-12-14', to: '2026-12-14', custom: true })

    const todayFrom = parse('?history_from=2026-12-14')
    expect(todayFrom.invalidKeys).toEqual([])
    expect(todayFrom.value.historyFrom).toBe('2026-12-14')
    expect(
      resolveHistoryDateRange({
        range: '90d',
        from: '2026-12-14',
        to: null,
        now,
      }),
    ).toEqual({ from: '2026-12-14', to: '2026-12-14', custom: true })

    // Lone to bound within 730 days stays valid and resolves from the range.
    const loneTo = parse('?history_range=7d&history_to=2026-03-10')
    expect(loneTo.invalidKeys).toEqual([])
    expect(loneTo.value.historyFrom).toBeNull()
    expect(loneTo.value.historyTo).toBe('2026-03-10')
    expect(
      resolveHistoryDateRange({
        range: '7d',
        from: loneTo.value.historyFrom,
        to: loneTo.value.historyTo,
        now,
      }),
    ).toEqual({ from: '2026-03-03', to: '2026-03-10', custom: true })

    // Building also validates lone bounds against the supplied date and drops
    // invalid effective ranges instead of leaking them into URLs.
    expect(
      buildNetworkSearch(
        { ...emptyNetworkSearch(), historyFrom: '2020-01-01' },
        { now },
      ),
    ).toBe('')
    expect(
      buildNetworkSearch(
        { ...emptyNetworkSearch(), historyFrom: '2026-12-15' },
        { now },
      ),
    ).toBe('')
    expect(
      buildNetworkSearch(
        { ...emptyNetworkSearch(), historyFrom: '2026-03-01' },
        { now },
      ),
    ).toBe('history_from=2026-03-01')
    expect(
      buildNetworkSearch(
        {
          ...emptyNetworkSearch(),
          historyRange: '7d',
          historyTo: '2026-03-10',
        },
        { now },
      ),
    ).toBe('history_range=7d&history_to=2026-03-10')
  })
})
