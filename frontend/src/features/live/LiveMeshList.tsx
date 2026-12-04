import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { flyTo } from '@/features/map/mapHandle'
import { formatDateTime } from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { MeshNodeParams, MeshNodeSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  useLiveMeshNodes,
  useLivePagedList,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const SELECT_CLASS =
  'h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11'

const SOURCE_OPTIONS = [
  { value: '', label: 'Oba źródła' },
  { value: 'MESHTASTIC', label: 'Meshtastic' },
  { value: 'MESHCORE', label: 'MeshCore' },
]

const ROLE_OPTIONS = [
  { value: '', label: 'Wszystkie role' },
  { value: 'CLIENT', label: 'Client' },
  { value: 'CLIENT_BASE', label: 'Client base' },
  { value: 'CLIENT_MUTE', label: 'Client mute' },
  { value: 'CLIENT_HIDDEN', label: 'Client hidden' },
  { value: 'ROUTER', label: 'Router' },
  { value: 'ROUTER_CLIENT', label: 'Router client' },
  { value: 'ROUTER_LATE', label: 'Router late' },
  { value: 'REPEATER', label: 'Repeater' },
  { value: 'REPEATER_LATE', label: 'Repeater late' },
  { value: 'ROOM_SERVER', label: 'Room server' },
  { value: 'TRACKER', label: 'Tracker' },
  { value: 'SENSOR', label: 'Sensor' },
  { value: 'TAK', label: 'TAK' },
  { value: 'LOST_AND_FOUND', label: 'Lost and found' },
]

function sourceVariant(source: string): 'default' | 'secondary' | 'outline' {
  return source === 'MESHTASTIC' ? 'default' : 'secondary'
}

function nodeName(node: MeshNodeSummary): string {
  return node.long_name ?? node.short_name ?? node.node_id
}

export function LiveMeshList() {
  const bbox = useUiStore((state) => state.mapView.bbox)
  const setPanelOpen = useUiStore((state) => state.setPanelOpen)

  const [q, setQ] = useState('')
  const [source, setSource] = useState('')
  const [role, setRole] = useState('')
  const filterKey = JSON.stringify({ bbox, q: q.trim(), source, role })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<MeshNodeParams>(
    () => ({
      bbox: bbox || undefined,
      q: q.trim() || undefined,
      source: source || undefined,
      role: role || undefined,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, q, role, source],
  )

  const {
    data,
    isPending,
    isError,
    isFetching,
    isPlaceholderData,
    refetch,
  } = useLiveMeshNodes(params)
  const { items, total, hasMore } = useLivePagedList(
    data,
    isPlaceholderData,
    filterKey,
    (node) => `${node.source}:${node.node_id}`,
  )

  function flyToNode(node: MeshNodeSummary) {
    setPanelOpen(false)
    if (node.lat !== null && node.lon !== null) {
      flyTo({ lat: node.lat, lon: node.lon }, 11)
    }
  }

  return (
    <div className="flex min-h-0 flex-col gap-3">
      <input
        type="search"
        value={q}
        placeholder="Szukaj po nazwie lub Node ID"
        aria-label="Szukaj węzłów mesh"
        onChange={(event) => {
          setOffset(0)
          setQ(event.target.value)
        }}
        className="h-8 w-full rounded-lg border border-input bg-transparent px-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-3 focus-visible:ring-ring/50 dark:bg-input/30 max-lg:min-h-11"
      />

      <div className="grid grid-cols-2 gap-2">
        <select
          aria-label="Źródło mesh"
          value={source}
          onChange={(event) => {
            setOffset(0)
            setSource(event.target.value)
          }}
          className={SELECT_CLASS}
        >
          {SOURCE_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>

        <select
          aria-label="Rola węzła mesh"
          value={role}
          onChange={(event) => {
            setOffset(0)
            setRole(event.target.value)
          }}
          className={SELECT_CLASS}
        >
          {ROLE_OPTIONS.map((option) => (
            <option key={option.value} value={option.value}>
              {option.label}
            </option>
          ))}
        </select>
      </div>

      <LiveListStatus
        total={total}
        isPending={isPending}
        isFetching={isFetching}
        hasBbox={Boolean(bbox)}
      />

      {isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          <p>Nie udało się pobrać listy węzłów mesh.</p>
          <button
            type="button"
            className="mt-2 min-h-8 underline underline-offset-4"
            onClick={() => void refetch()}
          >
            Spróbuj ponownie
          </button>
        </div>
      ) : null}

      {isPending || (isPlaceholderData && items.length === 0) ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie węzłów mesh…
        </p>
      ) : null}

      {!isPending &&
      !isError &&
      !isPlaceholderData &&
      items.length === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak węzłów mesh dla wybranych filtrów.
        </p>
      ) : null}

      {items.length > 0 ? (
        <ul
          aria-label="Węzły mesh"
          className="max-h-[min(60dvh,34rem)] overflow-y-auto overscroll-contain rounded-lg border border-border"
        >
          {items.map((node) => (
            <li key={`${node.source}:${node.node_id}`}>
              <button
                type="button"
                onClick={() => flyToNode(node)}
                className="flex w-full flex-col gap-0.5 border border-transparent px-2 py-1.5 text-left transition-colors hover:bg-muted/60 max-lg:min-h-11"
              >
                <span className="flex w-full items-center justify-between gap-2">
                  <span className="truncate font-mono text-sm font-medium">
                    {nodeName(node)}
                  </span>
                  <span className="flex shrink-0 items-center gap-1">
                    <Badge variant={sourceVariant(node.source)}>
                      {node.source === 'MESHTASTIC' ? 'Meshtastic' : 'MeshCore'}
                    </Badge>
                    {node.role ? (
                      <Badge variant="outline">{node.role}</Badge>
                    ) : null}
                  </span>
                </span>
                <span className="text-xs text-muted-foreground">
                  {node.node_id}
                  {node.region ? ` · ${node.region}` : ''}
                  {node.modem_preset ? ` · ${node.modem_preset}` : ''}
                </span>
                <span className="text-xs text-muted-foreground">
                  {formatDateTime(node.last_seen_at)}
                </span>
              </button>
            </li>
          ))}
        </ul>
      ) : null}

      {hasMore ? (
        <button
          type="button"
          className="min-h-9 rounded-lg border border-border text-sm hover:bg-muted disabled:opacity-50 max-lg:min-h-11"
          disabled={isFetching}
          onClick={() => setOffset(offset + LIVE_PAGE_SIZE)}
        >
          Wczytaj więcej
        </button>
      ) : null}

      <p className="text-xs text-muted-foreground">
        Dane: Meshtastic MQTT via MeshMap.net; MeshCore Map. Wyłącznie publiczne
        metadane węzłów. Niepowiązane z projektami Meshtastic/MeshCore.
      </p>
    </div>
  )
}
