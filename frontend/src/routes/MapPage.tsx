import { useEffect, useMemo, useRef } from 'react'

import { BtsMapPopover } from '@/features/bts/BtsMapPopover'
import { useBtsDetail } from '@/features/bts/useBts'
import { LiveDetailPopover } from '@/features/live/LiveDetailPopover'
import {
  useLiveRepeaterDetail,
  useLiveTileVersion,
  useLiveWebSdrDetail,
  useSondeDetail,
} from '@/features/live/useLive'
import { registerMapHandle } from '@/features/map/mapHandle'
import { MapView, type MapHandle } from '@/features/map/MapView'
import { useDrapGrid } from '@/features/propagation/usePropagation'
import { useStationDetail } from '@/features/stations/useStations'
import { useUiStore, type LiveSelection } from '@/stores/ui'
import type { GeoPoint, PropagationDrapFeatureCollection } from '@/types/api'

export function MapPage() {
  const asOf = useUiStore((state) => state.asOf)
  const filters = useUiStore((state) => state.filters)
  const mapTool = useUiStore((state) => state.mapTool)
  const mapViewFromUrl = useUiStore((state) => state.mapViewFromUrl)
  const mapViewRequest = useUiStore((state) => state.mapViewRequest)
  const scanPoint = useUiStore((state) => state.scanPoint)
  const scanRadiusKm = useUiStore((state) => state.scanRadiusKm)
  const losLine = useUiStore((state) => state.losLine)
  const selectedStationId = useUiStore((state) => state.selectedStationId)
  const liveSelection = useUiStore((state) => state.liveSelection)
  const selectedBtsSiteKey = useUiStore(
    (state) => state.selectedBtsSiteKey,
  )
  const deepLinkLiveFocus = useUiStore((state) => state.deepLinkLiveFocus)
  const setAsOf = useUiStore((state) => state.setAsOf)
  const setMapView = useUiStore((state) => state.setMapView)
  const setSelectedStationId = useUiStore(
    (state) => state.setSelectedStationId,
  )
  const setLiveSelection = useUiStore((state) => state.setLiveSelection)
  const setSelectedBtsSiteKey = useUiStore(
    (state) => state.setSelectedBtsSiteKey,
  )
  const setDeepLinkLiveFocus = useUiStore(
    (state) => state.setDeepLinkLiveFocus,
  )
  const setScanPoint = useUiStore((state) => state.setScanPoint)
  const setLosTarget = useUiStore((state) => state.setLosTarget)
  const setMapTool = useUiStore((state) => state.setMapTool)

  const mapRef = useRef<MapHandle>(null)
  // Capture the URL camera once. Subscribing to `mapView` would re-render the
  // page on every pan just to hand MapView a value it only reads at mount.
  const initialView = useMemo(() => {
    if (!mapViewFromUrl) {
      return undefined
    }

    const { lat, lon, zoom } = useUiStore.getState().mapView

    return { lat, lon, zoom }
  }, [mapViewFromUrl])
  const liveTileVersion = useLiveTileVersion()
  const { data: selectedStation } = useStationDetail(
    selectedStationId,
    asOf,
  )
  const { data: drapGridData } = useDrapGrid(
    asOf === null && filters.showDrapHaf,
  )
  const drapGrid = useMemo<PropagationDrapFeatureCollection | null>(
    () =>
      drapGridData
        ? { type: 'FeatureCollection', features: drapGridData.features }
        : null,
    [drapGridData],
  )

  const selectedSondeSerial =
    asOf === null && liveSelection?.kind === 'sonde'
      ? liveSelection.serial
      : null
  const { data: selectedSonde } = useSondeDetail(selectedSondeSerial)
  const sondeTrack = useMemo(
    () =>
      selectedSonde
        ? { serial: selectedSonde.serial, positions: selectedSonde.positions }
        : null,
    [selectedSonde],
  )

  const deepLinkRepeaterId =
    deepLinkLiveFocus?.kind === 'repeater' ? deepLinkLiveFocus.id : null
  const deepLinkWebSdrId =
    deepLinkLiveFocus?.kind === 'websdr' ? deepLinkLiveFocus.id : null
  const { data: deepLinkRepeater } =
    useLiveRepeaterDetail(deepLinkRepeaterId)
  const { data: deepLinkWebSdr } = useLiveWebSdrDetail(deepLinkWebSdrId)
  // The popover fetches the same query key, so this detail is shared. It is
  // only enabled in the present: a BTS site is never a historical selection.
  const { data: selectedBtsDetail } = useBtsDetail(selectedBtsSiteKey, {
    enabled: asOf === null,
  })
  // A deep link or click flies once per selected site; polling/refetches must
  // not keep re-centring the camera.
  const flownBtsSiteRef = useRef<string | null>(null)

  function handleSelectStation(stationId: string) {
    setLiveSelection(null)
    setSelectedStationId(stationId)
  }

  function handleSelectLive(selection: LiveSelection) {
    setSelectedStationId(null)
    setLiveSelection(selection)
  }

  function handleSelectBts(siteKey: string) {
    // The store setter clears the station and live selections.
    setSelectedBtsSiteKey(siteKey)
  }

  // The unified BTS layer is current-only. A stale historical view must never
  // paint a canonical BTS popover; a `bts` deep link returns to live first.
  useEffect(() => {
    if (asOf !== null && selectedBtsSiteKey !== null) {
      setAsOf(null)
    }
  }, [asOf, selectedBtsSiteKey, setAsOf])

  // Fly once the detail (and its location) resolves. `keepPreviousData` can
  // expose the previous site while the new one loads, so the key must match.
  useEffect(() => {
    if (selectedBtsSiteKey === null) {
      flownBtsSiteRef.current = null
      return
    }

    if (asOf !== null || flownBtsSiteRef.current === selectedBtsSiteKey) {
      return
    }

    if (
      !selectedBtsDetail ||
      selectedBtsDetail.site.site_key !== selectedBtsSiteKey
    ) {
      return
    }

    flownBtsSiteRef.current = selectedBtsSiteKey

    if (selectedBtsDetail.site.location) {
      // The handle defaults to `max(currentZoom, 12)`, so a click at a high
      // zoom never zooms the user out; a deep link from the country view
      // still lands at a readable zoom.
      mapRef.current?.flyTo(selectedBtsDetail.site.location)
    }
  }, [asOf, selectedBtsDetail, selectedBtsSiteKey])

  // A deep link arrives before the item's detail query resolves. Fly once the
  // detail is available, then clear the pending focus so polling never
  // re-centres the map.
  useEffect(() => {
    if (!deepLinkLiveFocus) {
      return
    }

    if (!liveSelection) {
      setDeepLinkLiveFocus(null)
      return
    }

    const matches =
      (deepLinkLiveFocus.kind === 'repeater' &&
        liveSelection.kind === 'repeater' &&
        deepLinkLiveFocus.id === liveSelection.id) ||
      (deepLinkLiveFocus.kind === 'sonde' &&
        liveSelection.kind === 'sonde' &&
        deepLinkLiveFocus.serial === liveSelection.serial) ||
      (deepLinkLiveFocus.kind === 'websdr' &&
        liveSelection.kind === 'websdr' &&
        deepLinkLiveFocus.id === liveSelection.id)

    if (!matches) {
      setDeepLinkLiveFocus(null)
      return
    }

    let point: GeoPoint | null = null
    let resolved = false
    let zoom = 12

    if (
      deepLinkLiveFocus.kind === 'repeater' &&
      deepLinkRepeater?.id === deepLinkLiveFocus.id
    ) {
      resolved = true
      point = deepLinkRepeater.location
    } else if (
      deepLinkLiveFocus.kind === 'sonde' &&
      selectedSonde?.serial === deepLinkLiveFocus.serial
    ) {
      resolved = true
      point = selectedSonde.latest_position
      zoom = 11
    } else if (
      deepLinkLiveFocus.kind === 'websdr' &&
      deepLinkWebSdr?.receiver?.id === deepLinkLiveFocus.id
    ) {
      resolved = true
      point = deepLinkWebSdr.receiver.location
      zoom = 11
    }

    if (!resolved) {
      return
    }

    // Clear the pending focus even when the item has no coordinates; there is
    // nothing to fly to and polling must not keep retrying.
    if (!point) {
      setDeepLinkLiveFocus(null)
      return
    }

    mapRef.current?.flyTo(point, zoom)
    setDeepLinkLiveFocus(null)
  }, [
    deepLinkLiveFocus,
    deepLinkRepeater,
    deepLinkWebSdr,
    liveSelection,
    selectedSonde,
    setDeepLinkLiveFocus,
  ])

  useEffect(() => {
    registerMapHandle(mapRef.current)

    return () => {
      registerMapHandle(null)
    }
  }, [])

  return (
    <section
      data-testid="map-page"
      aria-label="Mapa"
      className="relative h-full w-full"
    >
      <MapView
        ref={mapRef}
        asOf={asOf}
        initialView={initialView}
        viewRequest={mapViewRequest}
        filters={filters}
        liveTileVersion={liveTileVersion}
        liveSelection={liveSelection}
        selectedStation={selectedStation ?? null}
        sondeTrack={sondeTrack}
        drapGrid={drapGrid}
        scanArea={
          scanPoint ? { ...scanPoint, radiusKm: scanRadiusKm } : null
        }
        losLine={losLine}
        tool={mapTool}
        onSelectStation={handleSelectStation}
        onSelectLive={handleSelectLive}
        onSelectBts={handleSelectBts}
        onMapPoint={(point) => {
          if (mapTool === 'scan') {
            setScanPoint(point)
            // A single map click picks the receiver point; disarm the tool so
            // the next click selects stations again.
            setMapTool('none')
          } else if (mapTool === 'los') {
            setLosTarget(point)
            // The LOS target is a single point too; re-arm to pick another.
            setMapTool('none')
          }
        }}
        onViewChange={setMapView}
      />

      {asOf === null && liveSelection ? (
        <LiveDetailPopover
          selection={liveSelection}
          onClose={() => setLiveSelection(null)}
        />
      ) : null}

      {asOf === null && selectedBtsSiteKey ? (
        <BtsMapPopover
          siteKey={selectedBtsSiteKey}
          onClose={() => setSelectedBtsSiteKey(null)}
        />
      ) : null}
    </section>
  )
}
