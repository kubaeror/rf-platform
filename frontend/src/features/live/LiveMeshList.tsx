import { useMemo, useState } from 'react'

import { EmptyState } from '@/components/data/empty-state'
import { LoadingState } from '@/components/data/loading-state'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Field } from '@/components/ui/field'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { useAnalysisPanelClose } from '@/features/map/analysisPanelContext'
import { flyTo } from '@/features/map/mapHandle'
import { formatDateTime } from '@/lib/format'
import { isKnownLabel, labelOf } from '@/lib/labels'
import { useDebouncedValue } from '@/lib/useDebouncedValue'
import {
  useMapUiActions,
  useMapUiCamera,
} from '@/features/map/MapUiProvider'
import type { MeshNodeParams, MeshNodeSummary } from '@/types/api'

import {
  LIVE_PAGE_SIZE,
  LIVE_SEARCH_DEBOUNCE_MS,
  useLiveMeshNodes,
  useLivePagedList,
  usePagedOffset,
} from './useLive'
import { LiveListStatus } from './LiveListStatus'

const ALL_VALUE = '__all__'

const SOURCE_VALUES = ['MESHTASTIC', 'MESHCORE'] as const

const ROLE_VALUES = [
  'CLIENT',
  'CLIENT_BASE',
  'CLIENT_MUTE',
  'CLIENT_HIDDEN',
  'ROUTER',
  'ROUTER_CLIENT',
  'ROUTER_LATE',
  'REPEATER',
  'REPEATER_LATE',
  'ROOM_SERVER',
  'TRACKER',
  'SENSOR',
  'TAK',
  'LOST_AND_FOUND',
] as const

function sourceVariant(source: string): 'default' | 'secondary' | 'outline' {
  return source === 'MESHTASTIC' ? 'default' : 'secondary'
}

function nodeName(node: MeshNodeSummary): string {
  return node.long_name ?? node.short_name ?? node.node_id
}

export function LiveMeshList() {
  const { mapView } = useMapUiCamera()
  const { setPanelOpen } = useMapUiActions()
  const bbox = mapView.bbox
  const closePanel = useAnalysisPanelClose(() => setPanelOpen(false))

  const [q, setQ] = useState('')
  const debouncedQ = useDebouncedValue(q, LIVE_SEARCH_DEBOUNCE_MS)
  const [source, setSource] = useState('')
  const [role, setRole] = useState('')
  const trimmedQ = debouncedQ.trim()
  const filterKey = JSON.stringify({ bbox, q: trimmedQ, source, role })

  const [offset, setOffset] = usePagedOffset(filterKey)

  const params = useMemo<MeshNodeParams>(
    () => ({
      bbox: bbox || undefined,
      q: trimmedQ || undefined,
      source: source || undefined,
      role: role || undefined,
      limit: LIVE_PAGE_SIZE,
      offset,
    }),
    [bbox, offset, role, source, trimmedQ],
  )

  const {
    data,
    isPending,
    isError,
    error,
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
    closePanel()
    if (node.lat !== null && node.lon !== null) {
      flyTo({ lat: node.lat, lon: node.lon }, 11)
    }
  }

  const queryPending = isPending || (isPlaceholderData && items.length === 0)
  const queryEmpty =
    !isPending &&
    !isError &&
    !isPlaceholderData &&
    items.length === 0

  return (
    <div className="flex min-h-0 min-w-0 flex-col gap-3">
      <SearchField
        label="Szukaj węzłów mesh"
        placeholder="Szukaj po nazwie lub Node ID"
        value={q}
        onChange={setQ}
      />

      <div className="grid min-w-0 grid-cols-1 gap-2 min-[420px]:grid-cols-2">
        <Field id="live-mesh-source" label="Źródło mesh" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={source || ALL_VALUE}
              onValueChange={(next) =>
                setSource(next === ALL_VALUE ? '' : next)
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Źródło mesh"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Oba źródła</SelectItem>
                {SOURCE_VALUES.map((value) => (
                  <SelectItem key={value} value={value}>
                    {labelOf('meshSource', value)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>

        <Field id="live-mesh-role" label="Rola węzła mesh" className="min-w-0">
          {({ id, ...controlProps }) => (
            <Select
              value={role || ALL_VALUE}
              onValueChange={(next) =>
                setRole(next === ALL_VALUE ? '' : next)
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Rola węzła mesh"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={ALL_VALUE}>Wszystkie role</SelectItem>
                {ROLE_VALUES.map((value) => (
                  <SelectItem key={value} value={value}>
                    {labelOf('meshRole', value)}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
      </div>

      <LiveListStatus
        total={total}
        isPending={isPending}
        isFetching={isFetching}
        hasBbox={Boolean(bbox)}
      />

      <QueryState
        isPending={queryPending}
        isError={isError}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać listy węzłów mesh."
        loading={<LoadingState variant="table" />}
        isEmpty={queryEmpty}
        empty={
          <EmptyState title="Brak węzłów mesh dla wybranych filtrów." />
        }
      >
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
                  className="pointer-coarse:min-h-11 flex w-full flex-col gap-0.5 border border-transparent px-2 py-1.5 text-left transition-colors hover:bg-muted/60"
                >
                  <span className="flex w-full items-center justify-between gap-2">
                    <span className="truncate font-mono text-sm font-medium">
                      {nodeName(node)}
                    </span>
                    <span className="flex shrink-0 flex-wrap items-center justify-end gap-1">
                      <Badge variant={sourceVariant(node.source)}>
                        {labelOf('meshSource', node.source)}
                        {!isKnownLabel('meshSource', node.source) ? (
                          <code className="font-mono text-[10px] opacity-70">
                            {node.source}
                          </code>
                        ) : null}
                      </Badge>
                      {node.role ? (
                        <Badge variant="outline">
                          {labelOf('meshRole', node.role)}
                          {!isKnownLabel('meshRole', node.role) ? (
                            <code className="font-mono text-[10px] opacity-70">
                              {node.role}
                            </code>
                          ) : null}
                        </Badge>
                      ) : null}
                    </span>
                  </span>
                  <span className="text-xs break-words text-muted-foreground">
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
      </QueryState>

      {hasMore ? (
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="w-full"
          disabled={isFetching}
          onClick={() => setOffset(offset + LIVE_PAGE_SIZE)}
        >
          Wczytaj więcej
        </Button>
      ) : null}

      <p className="text-xs text-muted-foreground">
        Dane: Meshtastic MQTT via MeshMap.net; MeshCore Map. Wyłącznie publiczne
        metadane węzłów. Niepowiązane z projektami Meshtastic/MeshCore.
      </p>
    </div>
  )
}
