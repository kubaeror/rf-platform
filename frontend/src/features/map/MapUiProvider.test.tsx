import { act, render, renderHook } from '@testing-library/react'
import type { ReactNode } from 'react'
import { toast } from 'sonner'
import { describe, expect, it, vi } from 'vitest'

import {
  MapUiProvider,
  useMapUi,
  useMapUiActions,
  useMapUiCamera,
  useMapUiEphemeral,
  useMapUiFilters,
  useMapUiLayersOpen,
  useMapUiLosForm,
  useMapUiLosLine,
  useMapUiMeasure,
  useMapUiScan,
  useMapUiSearchFocusNonce,
  useMapUiSelection,
  useMapUiTool,
  useMapUiViewRequest,
  type MapUiActions,
  type MapUiInitialState,
} from './MapUiProvider'
import { parseMapSearch } from './mapSearch'
import {
  createDefaultMapFilters,
  createDefaultMapUiState,
} from './mapUiState'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

function renderMapUi(initialState?: MapUiInitialState) {
  return renderHook(() => useMapUi(), {
    wrapper: ({ children }: { children: ReactNode }) => (
      <MapUiProvider initialState={initialState}>{children}</MapUiProvider>
    ),
  })
}

describe('MapUiProvider', () => {
  it('starts from fresh defaults with the documented layers and tool state', () => {
    const { result } = renderMapUi()
    const defaults = createDefaultMapUiState()

    expect(result.current.asOf).toBeNull()
    expect(result.current.panel).toBe('stations')
    expect(result.current.panelOpen).toBe(false)
    expect(result.current.filters).toEqual(createDefaultMapFilters())
    expect(result.current.mapView).toEqual(defaults.mapView)
    expect(result.current.scanRadiusKm).toBe(50)
    expect(result.current.mapTool).toBe('none')
    expect(result.current.layersOpen).toBe(false)
  })

  it('keeps selections mutually exclusive and clears live/BTS on time travel', () => {
    const { result } = renderMapUi()

    act(() => result.current.setSelectedStationId('station-1'))
    act(() =>
      result.current.setLiveSelection({ kind: 'repeater', id: 'rep-1' }),
    )
    expect(result.current.selectedStationId).toBeNull()
    expect(result.current.liveSelection).toEqual({
      kind: 'repeater',
      id: 'rep-1',
    })

    act(() => result.current.setSelectedBtsSiteKey('uke:1'))
    expect(result.current.selectedStationId).toBeNull()
    expect(result.current.liveSelection).toBeNull()
    expect(result.current.selectedBtsSiteKey).toBe('uke:1')

    act(() => result.current.setSelectedStationId('station-2'))
    expect(result.current.selectedStationId).toBe('station-2')
    expect(result.current.selectedBtsSiteKey).toBeNull()
    expect(result.current.liveSelection).toBeNull()

    act(() => result.current.setSelectedBtsSiteKey('uke:1'))
    act(() => result.current.setAsOf('2026-09-30'))
    expect(result.current.asOf).toBe('2026-09-30')
    expect(result.current.selectedBtsSiteKey).toBeNull()
    expect(result.current.liveSelection).toBeNull()
  })

  it('merges filters and tracks panel/drawer/tool ephemeral state', () => {
    const { result } = renderMapUi()

    act(() => result.current.setFilters({ showAprs: true }))
    expect(result.current.filters.showAprs).toBe(true)
    expect(result.current.filters.showStations).toBe(true)

    act(() => result.current.setPanel('los'))
    act(() => result.current.setPanelOpen(true))
    expect(result.current.panel).toBe('los')
    expect(result.current.panelOpen).toBe(true)

    act(() => result.current.setMapTool('los'))
    expect(result.current.mapTool).toBe('los')
    act(() => result.current.setScanPoint({ lat: 52.2, lon: 21 }))
    act(() => result.current.setScanRadiusKm(120))
    expect(result.current.scanPoint).toEqual({ lat: 52.2, lon: 21 })
    expect(result.current.scanRadiusKm).toBe(120)

    act(() => result.current.toggleLayers())
    expect(result.current.layersOpen).toBe(true)
    act(() => result.current.setLayersOpen(false))
    expect(result.current.layersOpen).toBe(false)

    act(() => result.current.requestSearchFocus())
    expect(result.current.searchFocusNonce).toBe(1)
  })

  it('deduplicates identical camera requests and preserves a monotonic sequence', () => {
    const { result } = renderMapUi()

    act(() => result.current.requestMapView({ lat: 50, lon: 20, zoom: 8 }))
    const first = result.current.mapViewRequest
    expect(first).toMatchObject({ lat: 50, lon: 20, zoom: 8 })
    expect(first?.seq).toBeGreaterThan(0)

    act(() => result.current.requestMapView({ lat: 50, lon: 20, zoom: 8 }))
    expect(result.current.mapViewRequest?.seq).toBe(first?.seq)

    act(() => result.current.clearMapViewRequest(first!.seq))
    expect(result.current.mapViewRequest).toBeNull()

    act(() => result.current.requestMapView({ lat: 51, lon: 21, zoom: 6 }))
    expect(result.current.mapViewRequest?.seq).toBeGreaterThan(first!.seq)

    act(() => result.current.clearMapViewRequest(first!.seq))
    expect(result.current.mapViewRequest).not.toBeNull()
  })

  it('resets to fresh nested defaults and does not leak state across mounts', () => {
    const first = renderMapUi()
    act(() => {
      first.result.current.setFilters({ showAprs: true })
      first.result.current.setMapView({
        lat: 50,
        lon: 20,
        zoom: 9,
        bbox: '14,49,24,55',
      })
      first.result.current.setMapTool('scan')
      first.result.current.setScanPoint({ lat: 50, lon: 20 })
      first.result.current.setAsOf('2026-09-30')
      first.result.current.setPanelOpen(true)
    })

    const poisonedFilters = first.result.current.filters
    poisonedFilters.kinds.push('leak')
    const poisonedMapView = first.result.current.mapView
    poisonedMapView.zoom = 99

    act(() => first.result.current.resetUiState())
    expect(first.result.current.filters).not.toBe(poisonedFilters)
    expect(first.result.current.filters.kinds).toEqual([])
    expect(first.result.current.mapView).not.toBe(poisonedMapView)
    expect(first.result.current.mapView.zoom).toBe(5)
    expect(first.result.current.asOf).toBeNull()
    expect(first.result.current.mapTool).toBe('none')
    expect(first.result.current.scanPoint).toBeNull()
    expect(first.result.current.panelOpen).toBe(false)

    act(() => {
      first.result.current.setMapTool('los')
      first.result.current.setFilters({ showBtsSites: true })
    })
    first.unmount()

    const second = renderMapUi()
    expect(second.result.current.mapTool).toBe('none')
    expect(second.result.current.filters.showBtsSites).toBe(false)
    expect(second.result.current.filters.showStations).toBe(true)
    expect(second.result.current).not.toBe(first.result.current)
  })

  it('rerenders only consumers of the state slice that changed', () => {
    const renders = {
      selection: 0,
      filters: 0,
      camera: 0,
      viewRequest: 0,
      ephemeral: 0,
    }
    let actions: MapUiActions | null = null

    function SelectionProbe() {
      renders.selection += 1
      useMapUiSelection()
      return null
    }

    function FiltersProbe() {
      renders.filters += 1
      useMapUiFilters()
      return null
    }

    function CameraProbe() {
      renders.camera += 1
      useMapUiCamera()
      return null
    }

    function ViewRequestProbe() {
      renders.viewRequest += 1
      useMapUiViewRequest()
      return null
    }

    function EphemeralProbe() {
      renders.ephemeral += 1
      useMapUiEphemeral()
      return null
    }

    function ActionsProbe() {
      actions = useMapUiActions()
      return null
    }

    render(
      <MapUiProvider>
        <SelectionProbe />
        <FiltersProbe />
        <CameraProbe />
        <ViewRequestProbe />
        <EphemeralProbe />
        <ActionsProbe />
      </MapUiProvider>,
    )

    expect(renders).toEqual({
      selection: 1,
      filters: 1,
      camera: 1,
      viewRequest: 1,
      ephemeral: 1,
    })

    act(() => {
      actions?.setMapView({
        lat: 51.25,
        lon: 20.75,
        zoom: 8,
        bbox: '19.8,50.4,21.7,52.1',
      })
    })
    expect(renders.camera).toBe(2)
    expect(renders.selection).toBe(1)
    expect(renders.filters).toBe(1)
    expect(renders.viewRequest).toBe(1)
    expect(renders.ephemeral).toBe(1)

    act(() => {
      actions?.setFilters({ showAprs: true })
    })
    expect(renders.filters).toBe(2)
    expect(renders.selection).toBe(1)
    expect(renders.camera).toBe(2)
    expect(renders.viewRequest).toBe(1)
    expect(renders.ephemeral).toBe(1)

    act(() => {
      actions?.setPanel('scanner')
    })
    expect(renders.selection).toBe(2)
    expect(renders.filters).toBe(2)
    expect(renders.camera).toBe(2)
    expect(renders.viewRequest).toBe(1)
    expect(renders.ephemeral).toBe(1)

    act(() => {
      actions?.setMapTool('scan')
    })
    expect(renders.ephemeral).toBe(2)
    expect(renders.selection).toBe(2)
    expect(renders.filters).toBe(2)
    expect(renders.camera).toBe(2)
    expect(renders.viewRequest).toBe(1)

    act(() => {
      actions?.requestMapView({ lat: 50.1, lon: 19.9, zoom: 9 })
    })
    expect(renders.camera).toBe(3)
    expect(renders.viewRequest).toBe(2)
    expect(renders.selection).toBe(2)
    expect(renders.filters).toBe(2)
    expect(renders.ephemeral).toBe(2)
  })

  it('rerenders narrow ephemeral consumers only for the slice that changed', () => {
    const renders = {
      layers: 0,
      searchFocus: 0,
      tool: 0,
      scan: 0,
      losForm: 0,
      losLine: 0,
      ephemeral: 0,
    }
    let actions: MapUiActions | null = null

    function LayersProbe() {
      renders.layers += 1
      useMapUiLayersOpen()
      return null
    }

    function SearchFocusProbe() {
      renders.searchFocus += 1
      useMapUiSearchFocusNonce()
      return null
    }

    function ToolProbe() {
      renders.tool += 1
      useMapUiTool()
      return null
    }

    function ScanProbe() {
      renders.scan += 1
      useMapUiScan()
      return null
    }

    function LosFormProbe() {
      renders.losForm += 1
      useMapUiLosForm()
      return null
    }

    function LosLineProbe() {
      renders.losLine += 1
      useMapUiLosLine()
      return null
    }

    function EphemeralProbe() {
      renders.ephemeral += 1
      useMapUiEphemeral()
      return null
    }

    function ActionsProbe() {
      actions = useMapUiActions()
      return null
    }

    render(
      <MapUiProvider>
        <LayersProbe />
        <SearchFocusProbe />
        <ToolProbe />
        <ScanProbe />
        <LosFormProbe />
        <LosLineProbe />
        <EphemeralProbe />
        <ActionsProbe />
      </MapUiProvider>,
    )

    expect(renders).toEqual({
      layers: 1,
      searchFocus: 1,
      tool: 1,
      scan: 1,
      losForm: 1,
      losLine: 1,
      ephemeral: 1,
    })

    act(() => actions?.setLayersOpen(true))
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 1,
      tool: 1,
      scan: 1,
      losForm: 1,
      losLine: 1,
      ephemeral: 2,
    })

    act(() => actions?.requestSearchFocus())
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 2,
      tool: 1,
      scan: 1,
      losForm: 1,
      losLine: 1,
      ephemeral: 3,
    })

    act(() => {
      actions?.setLosStationId('station-1')
      actions?.setLosChannelKey('channel-a')
      actions?.setLosTarget({ lat: 52.1, lon: 21.3 })
    })
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 2,
      tool: 1,
      scan: 1,
      losForm: 2,
      losLine: 1,
      ephemeral: 4,
    })

    act(() => actions?.setScanPoint({ lat: 52.2, lon: 21 }))
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 2,
      tool: 1,
      scan: 2,
      losForm: 2,
      losLine: 1,
      ephemeral: 5,
    })

    act(() => actions?.setMapTool('scan'))
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 2,
      tool: 2,
      scan: 2,
      losForm: 2,
      losLine: 1,
      ephemeral: 6,
    })

    act(() =>
      actions?.setLosLine({
        from: { lat: 52.1, lon: 21.1 },
        to: { lat: 52.3, lon: 21.4 },
        clear: true,
      }),
    )
    expect(renders).toEqual({
      layers: 2,
      searchFocus: 2,
      tool: 2,
      scan: 2,
      losForm: 2,
      losLine: 2,
      ephemeral: 7,
    })
  })

  it('applies URL search state atomically, including BTS layer reveal', () => {
    const { result } = renderMapUi()
    const btsValue = parseMapSearch(
      '?panel=scanner&bts=uke%3A1&lat=50.1&lon=19.9&z=8&layers=bts,cell-sites',
    ).value

    act(() => result.current.applyUrlSearch(btsValue, true))

    expect(result.current.panel).toBe('scanner')
    expect(result.current.panelOpen).toBe(true)
    expect(result.current.selectedBtsSiteKey).toBe('uke:1')
    expect(result.current.selectedStationId).toBeNull()
    expect(result.current.filters.showBtsSites).toBe(true)
    expect(result.current.filters.showCellSites).toBe(true)
    expect(result.current.filters.showStations).toBe(false)
    expect(result.current.mapView).toMatchObject({
      lat: 50.1,
      lon: 19.9,
      zoom: 8,
    })
    expect(result.current.mapViewRequest).toMatchObject({
      lat: 50.1,
      lon: 19.9,
      zoom: 8,
    })

    act(() =>
      result.current.applyUrlSearch(
        parseMapSearch('?bts=uke%3A1').value,
        false,
      ),
    )
    expect(result.current.filters.showBtsSites).toBe(true)
    expect(result.current.filters.showStations).toBe(true)
    expect(result.current.panel).toBe('stations')
    expect(result.current.panelOpen).toBe(false)

    act(() =>
      result.current.applyUrlSearch(
        parseMapSearch('?station=s1&panel_closed=1').value,
        false,
      ),
    )
    expect(result.current.selectedStationId).toBe('s1')
    expect(result.current.selectedBtsSiteKey).toBeNull()
    expect(result.current.panel).toBe('stations')
    expect(result.current.panelOpen).toBe(false)

    act(() =>
      result.current.applyUrlSearch(
        {
          ...parseMapSearch('?bts=uke%3A2').value,
          station: 's2',
          live: { kind: 'repeater', id: 'rep-1' },
        },
        false,
      ),
    )
    expect(result.current.liveSelection).toEqual({
      kind: 'repeater',
      id: 'rep-1',
    })
    expect(result.current.selectedStationId).toBeNull()
    expect(result.current.selectedBtsSiteKey).toBeNull()
  })

  it('manages distance and radius measurements and clears them on tool/panel/reset', () => {
    const { result } = renderMapUi()

    act(() => result.current.setMapTool('measure'))
    expect(result.current.mapTool).toBe('measure')
    expect(result.current.measure).toEqual({
      mode: 'distance',
      points: [],
      radiusKm: null,
    })

    const warsaw = { lat: 52.2297, lon: 21.0122 }
    const krakow = { lat: 50.0647, lon: 19.945 }
    act(() => result.current.addMeasurePoint(warsaw))
    expect(result.current.measure?.points).toEqual([warsaw])
    act(() => result.current.addMeasurePoint(krakow))
    expect(result.current.measure?.points).toEqual([warsaw, krakow])

    act(() => result.current.startMeasure('radius'))
    expect(result.current.mapTool).toBe('measure')
    expect(result.current.measure).toEqual({
      mode: 'radius',
      points: [],
      radiusKm: null,
    })
    act(() => result.current.addMeasurePoint(warsaw))
    expect(result.current.measure?.points).toEqual([warsaw])
    expect(result.current.measure?.radiusKm).toBeNull()
    act(() =>
      result.current.addMeasurePoint({ lat: 52.2297, lon: 21.1122 }),
    )
    expect(result.current.measure?.points).toEqual([warsaw])
    expect(result.current.measure?.radiusKm).toBeGreaterThan(6)
    expect(result.current.measure?.radiusKm).toBeLessThan(7)

    act(() => result.current.setMeasureRadiusKm(15))
    expect(result.current.measure?.radiusKm).toBe(15)

    act(() => result.current.clearMeasure())
    expect(result.current.mapTool).toBe('none')
    expect(result.current.measure).toBeNull()

    act(() => {
      result.current.startMeasure('radius')
      result.current.setMapTool('measure')
    })
    expect(result.current.measure).toEqual({
      mode: 'distance',
      points: [],
      radiusKm: null,
    })

    act(() => {
      result.current.startMeasure('radius')
      result.current.setMapTool('scan')
    })
    expect(result.current.mapTool).toBe('scan')
    expect(result.current.measure).toBeNull()

    act(() => {
      result.current.startMeasure('radius')
      result.current.addMeasurePoint(warsaw)
    })
    act(() => result.current.setPanel('scanner'))
    expect(result.current.panel).toBe('scanner')
    expect(result.current.mapTool).toBe('none')
    expect(result.current.measure).toBeNull()

    act(() => {
      result.current.startMeasure('radius')
      result.current.addMeasurePoint(warsaw)
    })
    act(() => result.current.resetUiState())
    expect(result.current.mapTool).toBe('none')
    expect(result.current.measure).toBeNull()
  })

  it('rerenders measure consumers only when measurement state changes', () => {
    let renders = 0
    let actions: MapUiActions | null = null

    function MeasureProbe() {
      renders += 1
      useMapUiMeasure()
      return null
    }

    function ActionsProbe() {
      actions = useMapUiActions()
      return null
    }

    render(
      <MapUiProvider>
        <MeasureProbe />
        <ActionsProbe />
      </MapUiProvider>,
    )
    expect(renders).toBe(1)

    act(() => actions?.setScanPoint({ lat: 52, lon: 21 }))
    expect(renders).toBe(1)

    act(() => actions?.setMapTool('measure'))
    expect(renders).toBe(2)

    act(() => actions?.addMeasurePoint({ lat: 52.2297, lon: 21.0122 }))
    expect(renders).toBe(3)

    act(() => actions?.setPanel('stations'))
    expect(renders).toBe(4)

    act(() => actions?.setLayersOpen(true))
    expect(renders).toBe(4)
  })

  it('manages an ephemeral station comparison selection with labels, limit, toggle and reset', () => {
    vi.mocked(toast.error).mockClear()
    const { result } = renderMapUi()

    expect(result.current.compareStationIds).toEqual([])
    expect(result.current.compareStationLabels).toEqual({})

    act(() => result.current.toggleCompareStation('station-1', 'Alpha FM'))
    expect(result.current.compareStationIds).toEqual(['station-1'])
    expect(result.current.compareStationLabels).toEqual({
      'station-1': 'Alpha FM',
    })

    act(() => result.current.toggleCompareStation('station-2'))
    expect(result.current.compareStationLabels['station-2']).toBe('station-2')

    act(() => result.current.toggleCompareStation('station-3', 'Gamma FM'))
    expect(result.current.compareStationIds).toEqual([
      'station-1',
      'station-2',
      'station-3',
    ])

    act(() => result.current.toggleCompareStation('station-4', 'Delta FM'))
    expect(result.current.compareStationIds).toEqual([
      'station-1',
      'station-2',
      'station-3',
    ])
    expect(toast.error).toHaveBeenCalledWith(
      'Można porównać maksymalnie 3 stacje.',
    )

    act(() => result.current.toggleCompareStation('station-2'))
    expect(result.current.compareStationIds).toEqual([
      'station-1',
      'station-3',
    ])
    expect(result.current.compareStationLabels).not.toHaveProperty(
      'station-2',
    )

    act(() => result.current.toggleCompareStation('station-4', 'Delta FM'))
    expect(result.current.compareStationIds).toEqual([
      'station-1',
      'station-3',
      'station-4',
    ])

    act(() => result.current.clearCompareStations())
    expect(result.current.compareStationIds).toEqual([])
    expect(result.current.compareStationLabels).toEqual({})

    act(() => {
      result.current.toggleCompareStation('station-1', 'Alpha FM')
      result.current.resetUiState()
    })
    expect(result.current.compareStationIds).toEqual([])
    expect(result.current.compareStationLabels).toEqual({})
  })

  it('normalizes seeded comparison state: dedupes, limits to three and drops orphan labels', () => {
    const { result } = renderMapUi({
      compareStationIds: ['a', 'a', 'b', 'c', 'd'],
      compareStationLabels: { a: 'A', b: 'B', orphan: 'X' },
    })

    expect(result.current.compareStationIds).toEqual(['a', 'b', 'c'])
    expect(result.current.compareStationLabels).toEqual({
      a: 'A',
      b: 'B',
      c: 'c',
    })
  })
})
