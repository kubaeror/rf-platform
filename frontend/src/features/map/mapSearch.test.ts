import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { MIN_AS_OF } from '@/features/time/date'

import {
  buildMapSearch,
  defaultMapLayersWith,
  emptyMapSearch,
  filtersFromLayers,
  MAP_SEARCH_PARAM_KEYS,
  formatLiveParam,
  layersFromFilters,
  mapQueryValidationError,
  normalizeLayerKeys,
  parseLiveParam,
  parseMapSearch,
  savedViewQueryFromSearch,
  stripMapSessionParams,
} from './mapSearch'
import { createDefaultMapFilters } from './mapUiState'

const TODAY = new Date(2026, 9, 28, 12, 0, 0)

beforeEach(() => {
  vi.useFakeTimers()
  vi.setSystemTime(TODAY)
})

afterEach(() => {
  vi.useRealTimers()
})

describe('parseMapSearch / buildMapSearch', () => {
  it('parses and round-trips every supported map field', () => {
    const search =
      '?as_of=2026-09-30&panel=scanner&lat=50.1&lon=19.9&z=9&layers=stations,bts'
    const { value, invalidKeys } = parseMapSearch(search)

    expect(invalidKeys).toEqual([])
    expect(value).toEqual({
      asOf: '2026-09-30',
      panel: 'scanner',
      station: null,
      live: null,
      bts: null,
      lat: 50.1,
      lon: 19.9,
      z: 9,
      layers: ['stations', 'bts'],
      coverageMetric: null,
      pathFrom: null,
      pathTo: null,
      pathMaxHops: null,
      pathIndex: null,
    })

    const built = buildMapSearch(value)
    expect(built.toString()).toBe(
      'as_of=2026-09-30&panel=scanner&lat=50.1&lon=19.9&z=9&layers=stations%2Cbts',
    )
    expect(parseMapSearch(built.toString()).value).toEqual(value)
  })

  it('omits unset fields and invalid values when building', () => {
    expect(buildMapSearch(emptyMapSearch()).toString()).toBe('')
    expect(
      buildMapSearch({
        ...emptyMapSearch(),
        station: '  station-1  ',
        asOf: 'garbage',
        lat: 95,
        lon: 19.9,
        z: 5,
      }).toString(),
    ).toBe('station=station-1')
  })

  it('parses a live selection and normalizes its compact format', () => {
    const { value, invalidKeys } = parseMapSearch(
      '?live=%20repeater:repeater-1%20',
    )

    expect(invalidKeys).toEqual([])
    expect(value.live).toEqual({ kind: 'repeater', id: 'repeater-1' })
    expect(buildMapSearch(value).toString()).toBe(
      'live=repeater%3Arepeater-1',
    )
  })

  it('parses and formats all live kinds, rejecting malformed values', () => {
    expect(parseLiveParam('repeater:rep-1')).toEqual({
      kind: 'repeater',
      id: 'rep-1',
    })
    expect(parseLiveParam('sonde:S1234567')).toEqual({
      kind: 'sonde',
      serial: 'S1234567',
    })
    expect(parseLiveParam('aprs:SP5ABC')).toEqual({
      kind: 'aprs',
      callsign: 'SP5ABC',
    })
    expect(parseLiveParam('websdr:web-sdr-1')).toEqual({
      kind: 'websdr',
      id: 'web-sdr-1',
    })

    for (const invalid of [
      null,
      '',
      '   ',
      'repeater',
      'repeater:',
      'unknown:value',
      'repeater:a:b',
    ]) {
      expect(parseLiveParam(invalid)).toBeNull()
    }

    expect(
      formatLiveParam({ kind: 'sonde', serial: 'S1234567' }),
    ).toBe('sonde:S1234567')
  })

  it('clamps out-of-range as_of values and drops malformed dates', () => {
    expect(parseMapSearch(`?as_of=2025-12-01`).value.asOf).toBe(MIN_AS_OF)
    expect(parseMapSearch('?as_of=2027-01-01').value.asOf).toBe('2026-10-28')

    const garbage = parseMapSearch('?as_of=garbage')
    expect(garbage.value.asOf).toBeNull()
    expect(garbage.invalidKeys).toEqual(['as_of'])
  })

  it('drops invalid params and reports offending keys', () => {
    expect(parseMapSearch('?panel=bogus')).toMatchObject({
      value: { panel: null },
      invalidKeys: ['panel'],
    })

    const camera = parseMapSearch('?lat=91&lon=19.9&z=9')
    expect(camera.value).toMatchObject({ lat: null, lon: null, z: null })
    expect(camera.invalidKeys).toEqual(['lat', 'lon', 'z'])

    const partial = parseMapSearch('?lat=50.1&lon=19.9')
    expect(partial.value).toMatchObject({ lat: null, lon: null, z: null })
    expect(partial.invalidKeys).toEqual(['lat', 'lon'])

    for (const search of [
      '?lat=NaN&lon=19.9&z=9',
      '?lat=50.1&lon=181&z=9',
      '?lat=50.1&lon=19.9&z=19',
    ]) {
      expect(parseMapSearch(search).value).toMatchObject({
        lat: null,
        lon: null,
        z: null,
      })
    }

    expect(parseMapSearch('?station=%20%20').invalidKeys).toEqual(['station'])
    expect(parseMapSearch('?bts=%20').invalidKeys).toEqual(['bts'])
    expect(parseMapSearch('?live=bogus').invalidKeys).toEqual(['live'])
  })

  it('resolves selection precedence while keeping an explicit panel tab', () => {
    const liveWins = parseMapSearch(
      '?live=repeater:r1&station=s1&bts=b1&panel=los',
    )
    expect(liveWins.value).toMatchObject({
      live: { kind: 'repeater', id: 'r1' },
      station: null,
      bts: null,
      panel: 'los',
    })
    expect(liveWins.invalidKeys).toEqual(['station', 'bts'])

    const stationWins = parseMapSearch(
      '?station=s1&bts=b1&panel=stations',
    )
    expect(stationWins.value).toMatchObject({
      station: 's1',
      bts: null,
      panel: 'stations',
      live: null,
    })
    expect(stationWins.invalidKeys).toEqual(['bts'])

    const btsWithPanel = parseMapSearch('?bts=b1&panel=scanner')
    expect(btsWithPanel.value).toMatchObject({
      bts: 'b1',
      panel: 'scanner',
    })
    expect(btsWithPanel.invalidKeys).toEqual([])
  })

  it('round-trips the explicit closed-panel marker beside a selection', () => {
    const closed = parseMapSearch('?station=s1&panel_closed=1')

    expect(closed.invalidKeys).toEqual([])
    expect(closed.value).toMatchObject({
      station: 's1',
      panel: null,
      panelClosed: true,
    })
    expect(buildMapSearch(closed.value).toString()).toBe(
      'station=s1&panel_closed=1',
    )
    expect(
      parseMapSearch(buildMapSearch(closed.value).toString()).value,
    ).toEqual(closed.value)

    const liveClosed = parseMapSearch(
      '?live=repeater:r1&panel_closed=1',
    )
    expect(liveClosed.invalidKeys).toEqual([])
    expect(liveClosed.value).toMatchObject({
      live: { kind: 'repeater', id: 'r1' },
      panelClosed: true,
    })

    // The marker only applies to auto-opening selections without an open
    // panel; otherwise it is dropped as invalid.
    expect(
      parseMapSearch('?panel_closed=1').invalidKeys,
    ).toEqual(['panel_closed'])
    expect(
      parseMapSearch('?station=s1&panel=los&panel_closed=1').invalidKeys,
    ).toEqual(['panel_closed'])
    expect(
      parseMapSearch('?station=s1&panel_closed=0').invalidKeys,
    ).toEqual(['panel_closed'])
  })

  it('encodes and validates the layers list, including the explicit empty list', () => {
    const parsed = parseMapSearch('?layers=bts,stations,stations')
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.layers).toEqual(['stations', 'bts'])

    const invalid = parseMapSearch('?layers=stations,bogus')
    expect(invalid.invalidKeys).toEqual(['layers'])
    expect(invalid.value.layers).toBeNull()

    const empty = parseMapSearch('?layers=')
    expect(empty.invalidKeys).toEqual([])
    expect(empty.value.layers).toEqual([])

    const builtEmpty = buildMapSearch({ ...emptyMapSearch(), layers: [] })
    expect(builtEmpty.toString()).toBe('layers=')
    expect(parseMapSearch(builtEmpty.toString()).value.layers).toEqual([])
  })

  it('maps layer filter state to and from URL layers', () => {
    const defaults = createDefaultMapFilters()
    const defaultLayers = layersFromFilters(defaults)

    expect(defaultLayers).toContain('stations')
    expect(defaultLayers).toContain('links')
    expect(defaultLayers).not.toContain('bts')

    const custom = filtersFromLayers(defaults, ['stations', 'bts'])
    expect(custom.showStations).toBe(true)
    expect(custom.showBtsSites).toBe(true)
    expect(custom.showLinks).toBe(false)
    expect(layersFromFilters(custom)).toEqual(['stations', 'bts'])

    expect(defaults.showMaidenheadGrid).toBe(false)
    const grid = filtersFromLayers(defaults, ['maidenhead-grid'])
    expect(grid.showMaidenheadGrid).toBe(true)
    expect(layersFromFilters(grid)).toEqual(['maidenhead-grid'])
  })

  it('round-trips the network layer keys in canonical order', () => {
    const defaults = createDefaultMapFilters()

    expect(defaults.showNetworkCities).toBe(false)
    expect(defaults.showNetworkCityBoundaries).toBe(false)
    expect(defaults.showNetworkFacilities).toBe(false)
    expect(defaults.showNetworkIxps).toBe(false)

    const parsed = parseMapSearch(
      '?layers=network-ixps,network-facilities,network-cities,network-city-boundaries,network-cities',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.layers).toEqual([
      'network-cities',
      'network-city-boundaries',
      'network-facilities',
      'network-ixps',
    ])
    expect(
      normalizeLayerKeys([
        'network-ixps',
        'network-cities',
        'network-facilities',
        'network-city-boundaries',
      ]),
    ).toEqual([
      'network-cities',
      'network-city-boundaries',
      'network-facilities',
      'network-ixps',
    ])

    const custom = filtersFromLayers(defaults, [
      'network-cities',
      'network-facilities',
    ])
    expect(custom.showNetworkCities).toBe(true)
    expect(custom.showNetworkFacilities).toBe(true)
    expect(custom.showNetworkCityBoundaries).toBe(false)
    expect(custom.showNetworkIxps).toBe(false)
    expect(layersFromFilters(custom)).toEqual([
      'network-cities',
      'network-facilities',
    ])

    const built = buildMapSearch(parsed.value)
    expect(built.toString()).toContain(
      'layers=network-cities%2Cnetwork-city-boundaries%2Cnetwork-facilities%2Cnetwork-ixps',
    )
    expect(parseMapSearch(built.toString()).value.layers).toEqual(
      parsed.value.layers,
    )

    const shared = defaultMapLayersWith(
      'network-facilities',
      'network-cities',
    )
    expect(shared).toContain('network-cities')
    expect(shared).toContain('network-facilities')
    expect(shared).not.toContain('network-ixps')
    expect(shared).not.toContain('network-city-boundaries')
  })

  it('round-trips fiber, submarine cable and landing layer keys in canonical order', () => {
    const defaults = createDefaultMapFilters()

    expect(defaults.showFiberRoutes).toBe(false)
    expect(defaults.showSubmarineCables).toBe(false)
    expect(defaults.showSubmarineLandings).toBe(false)

    const parsed = parseMapSearch(
      '?layers=submarine-landings,submarine-cables,fiber-routes,submarine-cables',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.layers).toEqual([
      'fiber-routes',
      'submarine-cables',
      'submarine-landings',
    ])

    const linked = filtersFromLayers(defaults, [
      'fiber-routes',
      'submarine-cables',
      'submarine-landings',
    ])
    expect(linked.showFiberRoutes).toBe(true)
    expect(linked.showSubmarineCables).toBe(true)
    expect(linked.showSubmarineLandings).toBe(true)
    expect(layersFromFilters(linked)).toEqual([
      'fiber-routes',
      'submarine-cables',
      'submarine-landings',
    ])

    const partial = filtersFromLayers(defaults, [
      'fiber-routes',
      'submarine-landings',
    ])
    expect(partial.showFiberRoutes).toBe(true)
    expect(partial.showSubmarineCables).toBe(false)
    expect(partial.showSubmarineLandings).toBe(true)

    const built = buildMapSearch(parsed.value)
    expect(built.toString()).toContain(
      'layers=fiber-routes%2Csubmarine-cables%2Csubmarine-landings',
    )
    expect(parseMapSearch(built.toString()).value.layers).toEqual(
      parsed.value.layers,
    )

    const shared = defaultMapLayersWith(
      'submarine-landings',
      'fiber-routes',
    )
    expect(shared).toContain('fiber-routes')
    expect(shared).toContain('submarine-landings')
    expect(shared).not.toContain('submarine-cables')
  })

  it('builds canonical content-page layer sets from defaults plus requested layers', () => {
    const defaults = layersFromFilters(createDefaultMapFilters())

    expect(defaultMapLayersWith('drap-haf')).toEqual(
      normalizeLayerKeys([...defaults, 'drap-haf']),
    )
    expect(defaultMapLayersWith('bts')).toEqual(
      normalizeLayerKeys([...defaults, 'bts']),
    )
    expect(defaultMapLayersWith('labels', 'bts')).toEqual(
      normalizeLayerKeys([...defaults, 'bts']),
    )
  })
})

describe('savedViewQueryFromSearch', () => {
  it('keeps only durable map params while dropping site, unknown and duplicate keys', () => {
    const query = savedViewQueryFromSearch(
      '?as_of=2026-09-30&panel=stations&station=s1&live=repeater%3Ar1&bts=b1&lat=52.2&lon=21&z=10&layers=stations&panel_closed=1&site=uke%3A1&unknown=1&as_of=2026-10-01',
    )

    expect(query).toBe(
      'as_of=2026-09-30&panel=stations&station=s1&live=repeater%3Ar1&bts=b1&lat=52.2&lon=21&z=10&layers=stations&panel_closed=1',
    )
  })

  it('returns an empty query when only non-map params are present', () => {
    expect(savedViewQueryFromSearch('?site=uke%3A1&utm_source=test')).toBe('')
  })
})

describe('stripMapSessionParams', () => {
  it('removes map selection/camera/layer params but preserves as_of', () => {
    const search = stripMapSessionParams(
      '?as_of=2026-09-30&station=s1&live=repeater:r1&bts=b1&panel=los&panel_closed=1&lat=50.1&lon=19.9&z=9&layers=stations&site=cell%3A1&keep=1',
    )
    const params = new URLSearchParams(search)

    expect(params.get('as_of')).toBe('2026-09-30')
    expect(params.get('keep')).toBe('1')
    for (const key of [
      'station',
      'live',
      'bts',
      'panel',
      'lat',
      'lon',
      'z',
      'layers',
      'panel_closed',
      'site',
    ]) {
      expect(params.has(key)).toBe(false)
    }
  })
})


describe('Wave 7 map query params', () => {
  it('lists the backend-compatible 16 allowlisted map keys including both path hop aliases', () => {
    expect(MAP_SEARCH_PARAM_KEYS).toEqual([
      'as_of',
      'panel',
      'station',
      'live',
      'bts',
      'lat',
      'lon',
      'z',
      'layers',
      'panel_closed',
      'coverageMetric',
      'pathFrom',
      'pathTo',
      'pathMaxHops',
      'pathMinHops',
      'pathIndex',
    ])
  })

  it('round-trips new layer keys in canonical order', () => {
    const parsed = parseMapSearch(
      '?layers=path-highlight,network-outage-events,network-asn-presence,network-coverage,network-performance,network-coverage',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value.layers).toEqual([
      'network-performance',
      'network-coverage',
      'network-asn-presence',
      'network-outage-events',
      'path-highlight',
    ])
    expect(
      normalizeLayerKeys([
        'path-highlight',
        'network-outage-events',
        'network-performance',
      ]),
    ).toEqual([
      'network-performance',
      'network-outage-events',
      'path-highlight',
    ])
    expect(
      buildMapSearch(parsed.value).toString(),
    ).toContain(
      'layers=network-performance%2Cnetwork-coverage%2Cnetwork-asn-presence%2Cnetwork-outage-events%2Cpath-highlight',
    )
  })

  it('parses and builds coverageMetric and path params, accepting pathMinHops as an alias', () => {
    const parsed = parseMapSearch(
      '?coverageMetric=ftth&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0',
    )
    expect(parsed.invalidKeys).toEqual([])
    expect(parsed.value).toMatchObject({
      coverageMetric: 'ftth',
      pathFrom: 1,
      pathTo: 2,
      pathMaxHops: 4,
      pathIndex: 0,
    })
    expect(buildMapSearch(parsed.value).toString()).toBe(
      'coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=0',
    )

    const explicitMax = parseMapSearch(
      '?pathFrom=7&pathTo=9&pathMaxHops=2&pathIndex=3',
    )
    expect(explicitMax.invalidKeys).toEqual([])
    expect(explicitMax.value).toMatchObject({
      pathFrom: 7,
      pathTo: 9,
      pathMaxHops: 2,
      pathIndex: 3,
    })
    expect(buildMapSearch(explicitMax.value).toString()).toBe(
      'pathFrom=7&pathTo=9&pathMaxHops=2&pathIndex=3',
    )
  })

  it('rejects invalid coverageMetric, city ids, hop ranges and pathIndex', () => {
    expect(parseMapSearch('?coverageMetric=GIGABIT').invalidKeys).toEqual([
      'coverageMetric',
    ])
    expect(
      parseMapSearch('?coverageMetric=ftth&pathFrom=0&pathTo=-1&pathMaxHops=7&pathIndex=-1')
        .invalidKeys,
    ).toEqual(['pathFrom', 'pathTo', 'pathMaxHops', 'pathIndex'])
    expect(
      parseMapSearch('?pathMinHops=9&pathFrom=1.5&pathIndex=abc').invalidKeys,
    ).toEqual(['pathFrom', 'pathMinHops', 'pathIndex'])
    // Blank coverageMetric is treated as absent like the backend.
    expect(parseMapSearch('?coverageMetric=%20').invalidKeys).toEqual([])
    expect(parseMapSearch('?coverageMetric=%20').value.coverageMetric).toBeNull()
    // Conflicting aliases prefer pathMaxHops and flag the alias.
    expect(
      parseMapSearch('?pathMaxHops=2&pathMinHops=4').invalidKeys,
    ).toEqual(['pathMinHops'])
    expect(
      parseMapSearch('?pathMaxHops=2&pathMinHops=4').value.pathMaxHops,
    ).toBe(2)
  })

  it('validates saved-view query allowlists and coverageMetric identically to the backend', () => {
    expect(
      mapQueryValidationError(
        'layers=network-coverage,path-highlight&coverageMetric=fwa&pathFrom=1&pathTo=2&pathMaxHops=4&pathMinHops=1&pathIndex=0',
      ),
    ).toBeNull()
    for (const valid of ['gigabit', 'ftth', '5g', 'fwa', '', '%20ftth%20']) {
      expect(mapQueryValidationError(`coverageMetric=${valid}`), valid).toBeNull()
    }
    for (const invalid of ['GIGABIT', 'bogus', 'lte', 'ftth%20x']) {
      expect(
        mapQueryValidationError(`coverageMetric=${invalid}`),
        invalid,
      ).toBe('coverageMetric must be one of gigabit, ftth, 5g, fwa')
    }
    expect(mapQueryValidationError('unknown=1')).toBe(
      'query parameter is not allowed',
    )
    expect(mapQueryValidationError('pathFrom=1&pathFrom=2')).toBe(
      'query parameters must not repeat',
    )
    expect(mapQueryValidationError('?layers=stations')).toBe(
      "query must not start with a leading '?'",
    )
  })

  it('preserves new durable keys in saved views and strips them on logout', () => {
    expect(
      savedViewQueryFromSearch(
        '?layers=network-coverage,path-highlight&coverageMetric=ftth&coverageMetric=fwa&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0&site=uke%3A1',
      ),
    ).toBe(
      'layers=network-coverage%2Cpath-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0',
    )
    expect(
      savedViewQueryFromSearch(
        '?layers=network-coverage&coverageMetric=bogus&pathFrom=1&pathTo=2',
      ),
    ).toBe('layers=network-coverage&pathFrom=1&pathTo=2')
    expect(
      savedViewQueryFromSearch(
        '?coverageMetric=bogus&coverageMetric=5g&layers=network-coverage',
      ),
    ).toBe('coverageMetric=5g&layers=network-coverage')
    const stripped = new URLSearchParams(
      stripMapSessionParams(
        '?as_of=2026-09-30&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=0&layers=network-coverage,path-highlight&keep=1',
      ),
    )
    expect(stripped.get('as_of')).toBe('2026-09-30')
    expect(stripped.get('keep')).toBe('1')
    for (const key of [
      'coverageMetric',
      'pathFrom',
      'pathTo',
      'pathMaxHops',
      'pathIndex',
      'layers',
    ]) {
      expect(stripped.has(key), key).toBe(false)
    }
  })
})
