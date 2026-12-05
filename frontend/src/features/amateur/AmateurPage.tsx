import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { SelectItem } from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { EMPTY_VALUE, formatFrequencyHz } from '@/lib/format'
import type {
  AmateurNetwork,
  AmateurNode,
  AmateurReflector,
  AmateurTalkgroup,
} from '@/types/api'
import {
  FilterSelect,
  Pagination,
  SearchField,
} from '@/features/broadcast/BroadcastListParts'
import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
} from '@/features/open-data/useOpenData'

import {
  AMATEUR_ALLSTAR_ATTRIBUTION,
  AMATEUR_BRANDMEISTER_ATTRIBUTION,
  AMATEUR_DVREF_PENDING,
  AMATEUR_M17_ATTRIBUTION,
  AMATEUR_PZK_ATTRIBUTION,
  amateurStatusLabel,
  amateurStatusVariant,
  formatAmateurLocation,
  formatAmateurRxHz,
  formatAmateurUpdated,
} from './amateur'
import {
  useAmateurNetworks,
  useAmateurNodes,
  useAmateurReflectors,
  useAmateurTalkgroups,
} from './useAmateur'

const ALL = 'ALL'
export const AMATEUR_COUNTRY_DEFAULT = 'PL'
const COUNTRY_ALL = 'all'

type AmateurSegment = 'talkgroups' | 'nodes' | 'reflectors'

const SEGMENTS: readonly { key: AmateurSegment; label: string }[] = [
  { key: 'talkgroups', label: 'Talkgrupy' },
  { key: 'nodes', label: 'Węzły' },
  { key: 'reflectors', label: 'Reflektory' },
]

const SEGMENT_NETWORKS: Record<AmateurSegment, readonly string[]> = {
  talkgroups: ['BRANDMEISTER'],
  nodes: ['PZK', 'ALLSTAR'],
  reflectors: ['M17'],
}

/** Modes decoded from the PZK mode bitmask and exposed by the summary API. */
export const AMATEUR_MODES = [
  'FM',
  'D-STAR',
  'ATV',
  'DMR',
  'P25',
  'C4FM',
  'TETRA',
  'M17',
  'AllStar',
] as const

export const AMATEUR_STATUSES = [
  'on_air',
  'off_air',
  'unknown',
  'testing',
  'building',
  'planned',
] as const

const COUNTRY_OPTIONS = [
  { value: AMATEUR_COUNTRY_DEFAULT, label: 'Polska' },
  { value: COUNTRY_ALL, label: 'Cały świat' },
] as const

function Attribution({ segment }: { segment: AmateurSegment }) {
  const lines =
    segment === 'talkgroups'
      ? [AMATEUR_BRANDMEISTER_ATTRIBUTION]
      : segment === 'nodes'
        ? [AMATEUR_PZK_ATTRIBUTION, AMATEUR_ALLSTAR_ATTRIBUTION]
        : [AMATEUR_M17_ATTRIBUTION]

  return (
    <div
      data-testid="amateur-attribution"
      className="flex flex-col gap-0.5 text-xs text-muted-foreground"
    >
      {lines.map((line) => (
        <p key={line}>{line}</p>
      ))}
    </div>
  )
}

function NetworkOptions({
  networks,
  allowed,
}: {
  networks: AmateurNetwork[]
  allowed: readonly string[]
}) {
  return (
    <>
      <SelectItem value={ALL}>Wszystkie sieci</SelectItem>
      {networks
        .filter(
          (network) =>
            network.enabled && allowed.includes(network.network_id),
        )
        .map((network) => (
          <SelectItem key={network.network_id} value={network.network_id}>
            {network.name}
          </SelectItem>
        ))}
    </>
  )
}

function StatusOptions() {
  return (
    <>
      <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
      {AMATEUR_STATUSES.map((status) => (
        <SelectItem key={status} value={status}>
          {amateurStatusLabel(status)}
        </SelectItem>
      ))}
    </>
  )
}

function CountryOptions() {
  return (
    <>
      {COUNTRY_OPTIONS.map((option) => (
        <SelectItem key={option.value} value={option.value}>
          {option.label}
        </SelectItem>
      ))}
    </>
  )
}

function PanelFeedback({
  label,
  isPending,
  isError,
  isFetching,
  hasRows,
  hasActiveFilters,
  onRetry,
}: {
  label: string
  isPending: boolean
  isError: boolean
  isFetching: boolean
  hasRows: boolean
  hasActiveFilters: boolean
  onRetry: () => void
}) {
  if (isError) {
    return (
      <div
        role="alert"
        className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
      >
        <p>
          {hasRows
            ? `Nie udało się odświeżyć ${label}. Pokazuję ostatnie znane dane.`
            : `Nie udało się pobrać ${label}.`}
        </p>
        <button
          type="button"
          className="mt-2 min-h-8 underline underline-offset-4"
          onClick={onRetry}
        >
          Spróbuj ponownie
        </button>
      </div>
    )
  }

  if (isPending) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {`Ładowanie ${label}…`}
      </p>
    )
  }

  if (!isFetching && !hasRows) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {hasActiveFilters
          ? 'Brak wyników spełniających wybrane filtry.'
          : 'Brak danych — worker nie uruchomił się jeszcze.'}
      </p>
    )
  }

  return null
}

function TalkgroupsTable({ talkgroups }: { talkgroups: AmateurTalkgroup[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="amateur-talkgroups-table">
        <TableHeader>
          <TableRow>
            <TableHead>Sieć</TableHead>
            <TableHead>TGID</TableHead>
            <TableHead>Nazwa</TableHead>
            <TableHead>Licencja i atrybucja</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {talkgroups.map((talkgroup) => (
            <TableRow key={talkgroup.id} data-testid="amateur-talkgroup-row">
              <TableCell>{talkgroup.network_name}</TableCell>
              <TableCell>
                <code className="font-mono text-sm">{talkgroup.tgid}</code>
              </TableCell>
              <TableCell>
                <div className="flex max-w-96 flex-col gap-0.5 whitespace-normal">
                  <span className="font-medium">{talkgroup.name}</span>
                  {talkgroup.description ? (
                    <span className="text-xs text-muted-foreground">
                      {talkgroup.description}
                    </span>
                  ) : null}
                </div>
              </TableCell>
              <TableCell className="max-w-72 whitespace-normal text-xs text-muted-foreground">
                {`${talkgroup.license ?? EMPTY_VALUE} · ${
                  talkgroup.attribution ?? EMPTY_VALUE
                }`}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function TalkgroupsPanel({ networks }: { networks: AmateurNetwork[] }) {
  const [network, setNetwork] = useState(ALL)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const params = useMemo(
    () => ({
      network: network === ALL ? undefined : network,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [network, offset, query],
  )
  const { data, isPending, isError, isFetching, refetch } =
    useAmateurTalkgroups(params)
  const items = data?.items ?? []
  const hasActiveFilters = network !== ALL || search.trim() !== ''

  function clearFilters() {
    setNetwork(ALL)
    setSearch('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-amateur-talkgroups">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj talkgrup"
          placeholder="nazwa talkgrupy"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Sieć"
          ariaLabel="Filtr sieci amatorskiej"
          value={network}
          onChange={(value) => {
            setOffset(0)
            setNetwork(value)
          }}
        >
          <NetworkOptions networks={networks} allowed={SEGMENT_NETWORKS.talkgroups} />
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label="talkgrup"
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={items.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={() => void refetch()}
      />

      {items.length > 0 ? <TalkgroupsTable talkgroups={items} /> : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

function ModesCell({ modes }: { modes: string[] }) {
  if (modes.length === 0) {
    return <span className="text-muted-foreground">Nieznane</span>
  }

  return (
    <div className="flex flex-wrap gap-1">
      {modes.map((mode) => (
        <Badge key={mode} variant="outline">
          {mode}
        </Badge>
      ))}
    </div>
  )
}

function NodesTable({ nodes }: { nodes: AmateurNode[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="amateur-nodes-table">
        <TableHeader>
          <TableRow>
            <TableHead>Znak wywoławczy</TableHead>
            <TableHead>Sieć</TableHead>
            <TableHead>Tryby</TableHead>
            <TableHead className="text-right">TX</TableHead>
            <TableHead className="text-right">RX</TableHead>
            <TableHead>Lokalizacja</TableHead>
            <TableHead>Status</TableHead>
            <TableHead>Aktualizacja</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {nodes.map((node) => (
            <TableRow key={node.id} data-testid="amateur-node-row">
              <TableCell>
                <div className="flex flex-col gap-0.5">
                  <span className="font-medium">
                    {node.callsign ?? EMPTY_VALUE}
                  </span>
                  {node.name ? (
                    <span className="text-xs text-muted-foreground">
                      {node.name}
                    </span>
                  ) : null}
                </div>
              </TableCell>
              <TableCell>{node.network_name}</TableCell>
              <TableCell>
                <ModesCell modes={node.modes} />
              </TableCell>
              <TableCell className="text-right">
                {formatFrequencyHz(node.freq_hz)}
              </TableCell>
              <TableCell className="text-right">
                {formatAmateurRxHz(node.freq_hz, node.offset_hz)}
              </TableCell>
              <TableCell className="max-w-64 whitespace-normal">
                {formatAmateurLocation(
                  node.location_text,
                  node.lat,
                  node.lon,
                )}
              </TableCell>
              <TableCell>
                {node.status ? (
                  <Badge variant={amateurStatusVariant(node.status)}>
                    {amateurStatusLabel(node.status)}
                  </Badge>
                ) : (
                  EMPTY_VALUE
                )}
              </TableCell>
              <TableCell className="text-muted-foreground">
                {formatAmateurUpdated(node.last_seen_at, node.fetched_at)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function NodesPanel({ networks }: { networks: AmateurNetwork[] }) {
  const [network, setNetwork] = useState(ALL)
  const [mode, setMode] = useState(ALL)
  const [country, setCountry] = useState(AMATEUR_COUNTRY_DEFAULT)
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const params = useMemo(
    () => ({
      network: network === ALL ? undefined : network,
      mode: mode === ALL ? undefined : mode,
      country,
      status: status === ALL ? undefined : status,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [country, mode, network, offset, query, status],
  )
  const { data, isPending, isError, isFetching, refetch } =
    useAmateurNodes(params)
  const items = data?.items ?? []
  const hasActiveFilters =
    network !== ALL ||
    mode !== ALL ||
    country !== AMATEUR_COUNTRY_DEFAULT ||
    status !== ALL ||
    search.trim() !== ''

  function clearFilters() {
    setNetwork(ALL)
    setMode(ALL)
    setCountry(AMATEUR_COUNTRY_DEFAULT)
    setStatus(ALL)
    setSearch('')
    setOffset(0)
  }

  return (
    <div className="flex flex-col gap-4" data-testid="open-data-amateur-nodes">
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj węzłów"
          placeholder="znak, nazwa lub lokalizacja"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Sieć"
          ariaLabel="Filtr sieci amatorskiej"
          value={network}
          onChange={(value) => {
            setOffset(0)
            setNetwork(value)
          }}
        >
          <NetworkOptions networks={networks} allowed={SEGMENT_NETWORKS.nodes} />
        </FilterSelect>
        <FilterSelect
          label="Tryb"
          ariaLabel="Filtr trybu węzła"
          value={mode}
          onChange={(value) => {
            setOffset(0)
            setMode(value)
          }}
        >
          <SelectItem value={ALL}>Wszystkie tryby</SelectItem>
          {AMATEUR_MODES.map((option) => (
            <SelectItem key={option} value={option}>
              {option}
            </SelectItem>
          ))}
        </FilterSelect>
        <FilterSelect
          label="Kraj"
          ariaLabel="Filtr kraju węzłów"
          value={country}
          onChange={(value) => {
            setOffset(0)
            setCountry(value)
          }}
        >
          <CountryOptions />
        </FilterSelect>
        <FilterSelect
          label="Status"
          ariaLabel="Filtr statusu węzła"
          value={status}
          onChange={(value) => {
            setOffset(0)
            setStatus(value)
          }}
        >
          <StatusOptions />
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label="węzłów"
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={items.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={() => void refetch()}
      />

      {items.length > 0 ? <NodesTable nodes={items} /> : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

function ReflectorsTable({
  reflectors,
}: {
  reflectors: AmateurReflector[]
}) {
  return (
    <div className="rounded-lg border border-border">
      <Table data-testid="amateur-reflectors-table">
        <TableHeader>
          <TableRow>
            <TableHead>Designator</TableHead>
            <TableHead>Nazwa</TableHead>
            <TableHead>Moduły</TableHead>
            <TableHead>Kraj</TableHead>
            <TableHead>Sponsor</TableHead>
            <TableHead>Ostatnia weryfikacja</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {reflectors.map((reflector) => (
            <TableRow key={reflector.id} data-testid="amateur-reflector-row">
              <TableCell>
                <code className="font-mono text-sm">
                  {reflector.designator ?? reflector.external_id}
                </code>
              </TableCell>
              <TableCell className="whitespace-normal">
                {reflector.name ?? EMPTY_VALUE}
              </TableCell>
              <TableCell>
                {reflector.modules.length > 0
                  ? reflector.modules.join(', ')
                  : EMPTY_VALUE}
              </TableCell>
              <TableCell>{reflector.country_code ?? EMPTY_VALUE}</TableCell>
              <TableCell>{reflector.sponsor ?? EMPTY_VALUE}</TableCell>
              <TableCell className="text-muted-foreground">
                {formatAmateurUpdated(
                  reflector.last_verified_at,
                  reflector.fetched_at,
                )}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function ReflectorsPanel({ networks }: { networks: AmateurNetwork[] }) {
  const [network, setNetwork] = useState(ALL)
  const [country, setCountry] = useState(AMATEUR_COUNTRY_DEFAULT)
  const [search, setSearch] = useState('')
  const [offset, setOffset] = useState(0)
  const query = useDebouncedValue(search).trim()

  const params = useMemo(
    () => ({
      network: network === ALL ? undefined : network,
      country,
      q: query || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [country, network, offset, query],
  )
  const { data, isPending, isError, isFetching, refetch } =
    useAmateurReflectors(params)
  const items = data?.items ?? []
  const hasActiveFilters =
    network !== ALL ||
    country !== AMATEUR_COUNTRY_DEFAULT ||
    search.trim() !== ''

  function clearFilters() {
    setNetwork(ALL)
    setCountry(AMATEUR_COUNTRY_DEFAULT)
    setSearch('')
    setOffset(0)
  }

  return (
    <div
      className="flex flex-col gap-4"
      data-testid="open-data-amateur-reflectors"
    >
      <div className="flex flex-wrap items-end gap-3">
        <SearchField
          ariaLabel="Szukaj reflektorów"
          placeholder="designator, nazwa lub sponsor"
          value={search}
          onChange={(value) => {
            setOffset(0)
            setSearch(value)
          }}
        />
        <FilterSelect
          label="Sieć"
          ariaLabel="Filtr sieci amatorskiej"
          value={network}
          onChange={(value) => {
            setOffset(0)
            setNetwork(value)
          }}
        >
          <NetworkOptions
            networks={networks}
            allowed={SEGMENT_NETWORKS.reflectors}
          />
        </FilterSelect>
        <FilterSelect
          label="Kraj"
          ariaLabel="Filtr kraju reflektorów"
          value={country}
          onChange={(value) => {
            setOffset(0)
            setCountry(value)
          }}
        >
          <CountryOptions />
        </FilterSelect>
        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <PanelFeedback
        label="reflektorów"
        isPending={isPending}
        isError={isError}
        isFetching={isFetching}
        hasRows={items.length > 0}
        hasActiveFilters={hasActiveFilters}
        onRetry={() => void refetch()}
      />

      {items.length > 0 ? <ReflectorsTable reflectors={items} /> : null}

      <Pagination
        total={data?.total ?? 0}
        offset={offset}
        isFetching={isFetching}
        onOffsetChange={setOffset}
      />
    </div>
  )
}

/**
 * Phase C8a amateur-network tab. Poland-first by default (`country=all` opens
 * the global catalogue). The three source families stay separate: BrandMeister
 * talkgroups, PZK/AllStar nodes, and M17 reflectors; DVRef is a pending network,
 * never a data source. No component writes or fetches a live radio network.
 */
export function AmateurPage() {
  const [segment, setSegment] = useState<AmateurSegment>('talkgroups')
  const networksQuery = useAmateurNetworks({ country: COUNTRY_ALL })
  const networks = networksQuery.data?.items ?? []
  const dvrefPending = networks.some(
    (network) => network.network_id === 'DVREF' && !network.enabled,
  )

  return (
    <div
      data-testid="open-data-amateur"
      className="flex flex-col gap-4"
    >
      <div
        role="group"
        aria-label="Rodzaj danych amatorskich"
        className="grid w-fit grid-cols-3 gap-1 rounded-lg bg-muted p-1"
      >
        {SEGMENTS.map(({ key, label }) => (
          <button
            key={key}
            type="button"
            aria-pressed={segment === key}
            onClick={() => setSegment(key)}
            className={`rounded-md px-3 py-1 text-sm transition-colors max-lg:min-h-11 ${
              segment === key
                ? 'bg-background font-medium text-foreground shadow-sm'
                : 'text-muted-foreground hover:text-foreground'
            }`}
          >
            {label}
          </button>
        ))}
      </div>

      <Attribution segment={segment} />

      {dvrefPending ? (
        <p
          data-testid="amateur-pending-networks"
          className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
        >
          {AMATEUR_DVREF_PENDING}
        </p>
      ) : null}

      {segment === 'talkgroups' ? (
        <TalkgroupsPanel networks={networks} />
      ) : segment === 'nodes' ? (
        <NodesPanel networks={networks} />
      ) : (
        <ReflectorsPanel networks={networks} />
      )}

      {networksQuery.isError ? (
        <p role="status" className="text-xs text-muted-foreground">
          Nie udało się pobrać katalogu sieci amatorskich. Filtry sieci mogą być
          niepełne.
        </p>
      ) : null}
    </div>
  )
}
