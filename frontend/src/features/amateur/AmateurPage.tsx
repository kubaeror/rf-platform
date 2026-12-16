import { useMemo } from 'react'

import {
  DataTable,
  type DataTableColumn,
} from '@/components/data/data-table'
import { ErrorState } from '@/components/data/error-state'
import { FilterBar } from '@/components/data/filter-bar'
import { LoadingState } from '@/components/data/loading-state'
import { Pagination } from '@/components/data/pagination'
import { QueryState } from '@/components/data/query-state'
import { SearchField } from '@/components/data/search-field'
import { StatusBadge } from '@/components/data/status-badge'
import { Badge } from '@/components/ui/badge'
import { Field } from '@/components/ui/field'
import { SegmentedControl } from '@/components/ui/segmented-control'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { EMPTY_VALUE, formatFrequencyHz } from '@/lib/format'
import type {
  AmateurNetwork,
  AmateurNode,
  AmateurReflector,
  AmateurTalkgroup,
} from '@/types/api'

import {
  OpenDataAttribution,
  OpenDataEmptyState,
  OpenDataNote,
} from '@/features/open-data/OpenDataParts'
import {
  buildAmateurSearch,
  emptyAmateurSearch,
  OPEN_DATA_ALL,
  parseAmateurSearch,
  type AmateurSearch,
} from '@/features/open-data/openDataSearch'
import { OPEN_DATA_PAGE_SIZE } from '@/features/open-data/useOpenData'
import {
  useDebouncedUrlField,
  useSectionSearch,
  type SectionSearchController,
} from '@/features/open-data/useOpenDataSearch'

import {
  AMATEUR_ALLSTAR_ATTRIBUTION,
  AMATEUR_BRANDMEISTER_ATTRIBUTION,
  AMATEUR_COUNTRY_ALL,
  AMATEUR_COUNTRY_DEFAULT,
  AMATEUR_DVREF_PENDING,
  AMATEUR_M17_ATTRIBUTION,
  AMATEUR_MODES,
  AMATEUR_PZK_ATTRIBUTION,
  AMATEUR_SEGMENTS,
  AMATEUR_STATUSES,
  amateurStatusLabel,
  amateurStatusTone,
  formatAmateurLocation,
  formatAmateurRxHz,
  formatAmateurUpdated,
  type AmateurSegment,
} from './amateur'
import {
  useAmateurNetworks,
  useAmateurNodes,
  useAmateurReflectors,
  useAmateurTalkgroups,
} from './useAmateur'

export {
  AMATEUR_COUNTRY_DEFAULT,
  AMATEUR_MODES,
  AMATEUR_STATUSES,
} from './amateur'

const SEGMENT_LABELS: Record<AmateurSegment, string> = {
  talkgroups: 'Talkgrupy',
  nodes: 'Węzły',
  reflectors: 'Reflektory',
}

const SEGMENT_OPTIONS = AMATEUR_SEGMENTS.map((segment) => ({
  value: segment,
  label: SEGMENT_LABELS[segment],
}))

const SEGMENT_NETWORKS: Record<AmateurSegment, readonly string[]> = {
  talkgroups: ['BRANDMEISTER'],
  nodes: ['PZK', 'ALLSTAR'],
  reflectors: ['M17'],
}

function Attribution({ segment }: { segment: AmateurSegment }) {
  const lines =
    segment === 'talkgroups'
      ? [AMATEUR_BRANDMEISTER_ATTRIBUTION]
      : segment === 'nodes'
        ? [AMATEUR_PZK_ATTRIBUTION, AMATEUR_ALLSTAR_ATTRIBUTION]
        : [AMATEUR_M17_ATTRIBUTION]

  return (
    <OpenDataAttribution testId="amateur-attribution">
      {lines.map((line) => (
        <p key={line} className="break-words">
          {line}
        </p>
      ))}
    </OpenDataAttribution>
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
      <SelectItem value={OPEN_DATA_ALL}>Wszystkie sieci</SelectItem>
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
      <SelectItem value={OPEN_DATA_ALL}>Wszystkie statusy</SelectItem>
      {AMATEUR_STATUSES.map((status) => (
        <SelectItem key={status} value={status}>
          {amateurStatusLabel(status)}
        </SelectItem>
      ))}
    </>
  )
}

function CountryField({
  id,
  value,
  ariaLabel,
  onChange,
}: {
  id: string
  value: string
  ariaLabel: string
  onChange: (value: string) => void
}) {
  return (
    <Field id={id} label="Kraj" className="min-w-0 flex-1 basis-full sm:basis-48">
      {({ id: controlId, ...controlProps }) => (
        <Select value={value} onValueChange={onChange}>
          <SelectTrigger
            id={controlId}
            {...controlProps}
            aria-label={ariaLabel}
            className="w-full min-w-0"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value={AMATEUR_COUNTRY_DEFAULT}>Polska</SelectItem>
            <SelectItem value={AMATEUR_COUNTRY_ALL}>Cały świat</SelectItem>
          </SelectContent>
        </Select>
      )}
    </Field>
  )
}

function ModesCell({ modes }: { modes: string[] }) {
  if (modes.length === 0) {
    return <span className="text-muted-foreground">Nieznane</span>
  }

  return (
    <div className="flex min-w-0 flex-wrap gap-1">
      {modes.map((mode) => (
        <Badge key={mode} variant="outline">
          {mode}
        </Badge>
      ))}
    </div>
  )
}

const talkgroupColumns: DataTableColumn<AmateurTalkgroup>[] = [
  {
    id: 'network',
    header: 'Sieć',
    mobile: 'meta',
    cell: (talkgroup) => talkgroup.network_name,
  },
  {
    id: 'tgid',
    header: 'TGID',
    mobile: 'meta',
    cell: (talkgroup) => (
      <code className="font-mono text-sm">{talkgroup.tgid}</code>
    ),
  },
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'title',
    cell: (talkgroup) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">{talkgroup.name}</span>
        {talkgroup.description ? (
          <span className="text-xs break-words text-muted-foreground">
            {talkgroup.description}
          </span>
        ) : null}
      </div>
    ),
  },
  {
    id: 'license',
    header: 'Licencja i atrybucja',
    mobile: 'body',
    cell: (talkgroup) => (
      <span className="text-xs break-words text-muted-foreground">
        {`${talkgroup.license ?? EMPTY_VALUE} · ${
          talkgroup.attribution ?? EMPTY_VALUE
        }`}
      </span>
    ),
  },
]

const nodeColumns: DataTableColumn<AmateurNode>[] = [
  {
    id: 'callsign',
    header: 'Znak wywoławczy',
    mobile: 'title',
    cell: (node) => (
      <div className="flex min-w-0 flex-col gap-0.5 whitespace-normal">
        <span className="font-medium break-words">
          {node.callsign ?? EMPTY_VALUE}
        </span>
        {node.name ? (
          <span className="text-xs break-words text-muted-foreground">
            {node.name}
          </span>
        ) : null}
      </div>
    ),
  },
  {
    id: 'network',
    header: 'Sieć',
    mobile: 'meta',
    cell: (node) => node.network_name,
  },
  {
    id: 'modes',
    header: 'Tryby',
    mobile: 'body',
    cell: (node) => <ModesCell modes={node.modes} />,
  },
  {
    id: 'tx',
    header: 'TX',
    align: 'right',
    mobile: 'meta',
    cell: (node) => formatFrequencyHz(node.freq_hz),
  },
  {
    id: 'rx',
    header: 'RX',
    align: 'right',
    mobile: 'meta',
    cell: (node) => formatAmateurRxHz(node.freq_hz, node.offset_hz),
  },
  {
    id: 'location',
    header: 'Lokalizacja',
    mobile: 'body',
    cell: (node) => (
      <span className="break-words">
        {formatAmateurLocation(node.location_text, node.lat, node.lon)}
      </span>
    ),
  },
  {
    id: 'status',
    header: 'Status',
    mobile: 'meta',
    cell: (node) =>
      node.status ? (
        <StatusBadge tone={amateurStatusTone(node.status)}>
          {amateurStatusLabel(node.status)}
        </StatusBadge>
      ) : (
        EMPTY_VALUE
      ),
  },
  {
    id: 'updated',
    header: 'Aktualizacja',
    mobile: 'body',
    cell: (node) => (
      <span className="text-muted-foreground">
        {formatAmateurUpdated(node.last_seen_at, node.fetched_at)}
      </span>
    ),
  },
]

const reflectorColumns: DataTableColumn<AmateurReflector>[] = [
  {
    id: 'designator',
    header: 'Oznaczenie',
    mobile: 'title',
    cell: (reflector) => (
      <code className="font-mono text-sm break-all">
        {reflector.designator ?? reflector.external_id}
      </code>
    ),
  },
  {
    id: 'name',
    header: 'Nazwa',
    mobile: 'body',
    cell: (reflector) => (
      <span className="break-words">{reflector.name ?? EMPTY_VALUE}</span>
    ),
  },
  {
    id: 'modules',
    header: 'Moduły',
    mobile: 'body',
    cell: (reflector) =>
      reflector.modules.length > 0
        ? reflector.modules.join(', ')
        : EMPTY_VALUE,
  },
  {
    id: 'country',
    header: 'Kraj',
    mobile: 'meta',
    cell: (reflector) => reflector.country_code ?? EMPTY_VALUE,
  },
  {
    id: 'sponsor',
    header: 'Sponsor',
    mobile: 'body',
    cell: (reflector) => reflector.sponsor ?? EMPTY_VALUE,
  },
  {
    id: 'verified',
    header: 'Ostatnia weryfikacja',
    mobile: 'body',
    cell: (reflector) => (
      <span className="text-muted-foreground">
        {formatAmateurUpdated(
          reflector.last_verified_at,
          reflector.fetched_at,
        )}
      </span>
    ),
  },
]

interface PanelProps {
  value: AmateurSearch
  writeSearch: SectionSearchController<AmateurSearch>['writeSearch']
  networks: AmateurNetwork[]
}

function TalkgroupsPanel({ value, writeSearch, networks }: PanelProps) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const params = useMemo(
    () => ({
      network: value.network || undefined,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.network, value.page, value.q],
  )
  const { data, isPending, isError, isFetching, isPlaceholderData, error, refetch } =
    useAmateurTalkgroups(params)
  const items = data?.items ?? []
  const hasActiveFilters =
    value.network !== '' || searchField.value.trim() !== ''

  function clearFilters() {
    searchField.reset('')
    writeSearch({ ...emptyAmateurSearch(), segment: 'talkgroups' })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-amateur-talkgroups"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj talkgrup"
          placeholder="nazwa talkgrupy"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id="open-data-amateur-talkgroups-network"
          label="Sieć"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.network || OPEN_DATA_ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  network: next === OPEN_DATA_ALL ? '' : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr sieci amatorskiej"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <NetworkOptions
                  networks={networks}
                  allowed={SEGMENT_NETWORKS.talkgroups}
                />
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={
          !isError &&
          (isPending || (isPlaceholderData && items.length === 0))
        }
        isError={isError && items.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać talkgrup."
        isEmpty={
          !isError &&
          !(isPending || (isPlaceholderData && items.length === 0)) &&
          items.length === 0
        }
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && items.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć talkgrup. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}
          {items.length > 0 ? (
            <div data-testid="amateur-talkgroups-table" className="min-w-0">
              <DataTable
                rows={items}
                columns={talkgroupColumns}
                rowKey={(item) => item.id}
                rowTestId={() => 'amateur-talkgroup-row'}
                ariaLabel="Talkgrupy BrandMeister"
              />
            </div>
          ) : null}
          {!isError && data && data.total > 0 && items.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / OPEN_DATA_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}

function NodesPanel({ value, writeSearch, networks }: PanelProps) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const params = useMemo(
    () => ({
      network: value.network || undefined,
      mode: value.mode === OPEN_DATA_ALL ? undefined : value.mode,
      country: value.country,
      status: value.status === OPEN_DATA_ALL ? undefined : value.status,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [
      value.country,
      value.mode,
      value.network,
      value.page,
      value.q,
      value.status,
    ],
  )
  const { data, isPending, isError, isFetching, isPlaceholderData, error, refetch } =
    useAmateurNodes(params)
  const items = data?.items ?? []
  const hasActiveFilters =
    value.network !== '' ||
    value.mode !== OPEN_DATA_ALL ||
    value.country !== AMATEUR_COUNTRY_DEFAULT ||
    value.status !== OPEN_DATA_ALL ||
    searchField.value.trim() !== ''

  function clearFilters() {
    searchField.reset('')
    writeSearch({ ...emptyAmateurSearch(), segment: 'nodes' })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-amateur-nodes"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj węzłów"
          placeholder="znak, nazwa lub lokalizacja"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id="open-data-amateur-nodes-network"
          label="Sieć"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.network || OPEN_DATA_ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  network: next === OPEN_DATA_ALL ? '' : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr sieci amatorskiej"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <NetworkOptions
                  networks={networks}
                  allowed={SEGMENT_NETWORKS.nodes}
                />
              </SelectContent>
            </Select>
          )}
        </Field>
        <Field
          id="open-data-amateur-nodes-mode"
          label="Tryb"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.mode}
              onValueChange={(next) =>
                writeSearch({ ...value, mode: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr trybu węzła"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <SelectItem value={OPEN_DATA_ALL}>
                  Wszystkie tryby
                </SelectItem>
                {AMATEUR_MODES.map((option) => (
                  <SelectItem key={option} value={option}>
                    {option}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
          )}
        </Field>
        <CountryField
          id="open-data-amateur-nodes-country"
          value={value.country}
          ariaLabel="Filtr kraju węzłów"
          onChange={(next) =>
            writeSearch({ ...value, country: next, page: 1 })
          }
        />
        <Field
          id="open-data-amateur-nodes-status"
          label="Status"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.status}
              onValueChange={(next) =>
                writeSearch({ ...value, status: next, page: 1 })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr statusu węzła"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <StatusOptions />
              </SelectContent>
            </Select>
          )}
        </Field>
      </FilterBar>

      <QueryState
        isPending={
          !isError &&
          (isPending || (isPlaceholderData && items.length === 0))
        }
        isError={isError && items.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać węzłów."
        isEmpty={
          !isError &&
          !(isPending || (isPlaceholderData && items.length === 0)) &&
          items.length === 0
        }
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && items.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć węzłów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}
          {items.length > 0 ? (
            <div data-testid="amateur-nodes-table" className="min-w-0">
              <DataTable
                rows={items}
                columns={nodeColumns}
                rowKey={(item) => item.id}
                rowTestId={() => 'amateur-node-row'}
                ariaLabel="Węzły sieci amatorskich"
              />
            </div>
          ) : null}
          {!isError && data && data.total > 0 && items.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / OPEN_DATA_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
    </div>
  )
}

function ReflectorsPanel({ value, writeSearch, networks }: PanelProps) {
  const searchField = useDebouncedUrlField({
    urlValue: value.q,
    onCommit: (next) => writeSearch({ ...value, q: next, page: 1 }),
  })
  const params = useMemo(
    () => ({
      network: value.network || undefined,
      country: value.country,
      q: value.q || undefined,
      limit: OPEN_DATA_PAGE_SIZE,
      offset: (value.page - 1) * OPEN_DATA_PAGE_SIZE,
    }),
    [value.country, value.network, value.page, value.q],
  )
  const { data, isPending, isError, isFetching, isPlaceholderData, error, refetch } =
    useAmateurReflectors(params)
  const items = data?.items ?? []
  const hasActiveFilters =
    value.network !== '' ||
    value.country !== AMATEUR_COUNTRY_DEFAULT ||
    searchField.value.trim() !== ''

  function clearFilters() {
    searchField.reset('')
    writeSearch({ ...emptyAmateurSearch(), segment: 'reflectors' })
  }

  return (
    <div
      className="flex min-w-0 flex-col gap-4"
      data-testid="open-data-amateur-reflectors"
    >
      <FilterBar onClear={clearFilters} hasActiveFilters={hasActiveFilters}>
        <SearchField
          label="Szukaj"
          ariaLabel="Szukaj reflektorów"
          placeholder="oznaczenie, nazwa lub sponsor"
          value={searchField.value}
          onChange={searchField.onChange}
          className="min-w-0 flex-1 basis-full sm:basis-64"
        />
        <Field
          id="open-data-amateur-reflectors-network"
          label="Sieć"
          className="min-w-0 flex-1 basis-full sm:basis-48"
        >
          {({ id, ...controlProps }) => (
            <Select
              value={value.network || OPEN_DATA_ALL}
              onValueChange={(next) =>
                writeSearch({
                  ...value,
                  network: next === OPEN_DATA_ALL ? '' : next,
                  page: 1,
                })
              }
            >
              <SelectTrigger
                id={id}
                {...controlProps}
                aria-label="Filtr sieci amatorskiej"
                className="w-full min-w-0"
              >
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                <NetworkOptions
                  networks={networks}
                  allowed={SEGMENT_NETWORKS.reflectors}
                />
              </SelectContent>
            </Select>
          )}
        </Field>
        <CountryField
          id="open-data-amateur-reflectors-country"
          value={value.country}
          ariaLabel="Filtr kraju reflektorów"
          onChange={(next) =>
            writeSearch({ ...value, country: next, page: 1 })
          }
        />
      </FilterBar>

      <QueryState
        isPending={
          !isError &&
          (isPending || (isPlaceholderData && items.length === 0))
        }
        isError={isError && items.length === 0}
        error={error}
        onRetry={() => refetch({ throwOnError: true })}
        errorFallback="Nie udało się pobrać reflektorów."
        isEmpty={
          !isError &&
          !(isPending || (isPlaceholderData && items.length === 0)) &&
          items.length === 0
        }
        loading={<LoadingState variant="table" />}
        empty={<OpenDataEmptyState hasActiveFilters={hasActiveFilters} />}
      >
        <div className="flex min-w-0 flex-col gap-3">
          {isError && items.length > 0 ? (
            <ErrorState
              message="Nie udało się odświeżyć reflektorów. Pokazuję ostatnie znane dane."
              onRetry={() => refetch({ throwOnError: true })}
            />
          ) : null}
          {items.length > 0 ? (
            <div data-testid="amateur-reflectors-table" className="min-w-0">
              <DataTable
                rows={items}
                columns={reflectorColumns}
                rowKey={(item) => item.id}
                rowTestId={() => 'amateur-reflector-row'}
                ariaLabel="Reflektory sieci amatorskich"
              />
            </div>
          ) : null}
          {!isError && data && data.total > 0 && items.length > 0 ? (
            <Pagination
              page={value.page}
              pageCount={Math.max(
                1,
                Math.ceil(data.total / OPEN_DATA_PAGE_SIZE),
              )}
              total={data.total}
              onPageChange={(page) => writeSearch({ ...value, page })}
              disabled={isFetching}
            />
          ) : null}
        </div>
      </QueryState>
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
  const { value, writeSearch } = useSectionSearch({
    parse: parseAmateurSearch,
    build: buildAmateurSearch,
  })
  const networksQuery = useAmateurNetworks({ country: AMATEUR_COUNTRY_ALL })
  const networks = networksQuery.data?.items ?? []
  const dvrefPending = networks.some(
    (network) => network.network_id === 'DVREF' && !network.enabled,
  )

  function changeSegment(next: AmateurSegment) {
    if (next === value.segment) {
      return
    }

    writeSearch({ ...emptyAmateurSearch(), segment: next })
  }

  return (
    <div
      data-testid="open-data-amateur"
      className="flex min-w-0 flex-col gap-4"
    >
      <SegmentedControl
        value={value.segment}
        onValueChange={changeSegment}
        options={SEGMENT_OPTIONS}
        ariaLabel="Rodzaj danych amatorskich"
        className="w-fit max-w-full"
      />

      <Attribution segment={value.segment} />

      {dvrefPending ? (
        <OpenDataNote testId="amateur-pending-networks">
          {AMATEUR_DVREF_PENDING}
        </OpenDataNote>
      ) : null}

      {networksQuery.isPending ? (
        <div data-testid="amateur-networks-loading">
          <LoadingState variant="inline" />
        </div>
      ) : null}
      {networksQuery.isError ? (
        <ErrorState
          message="Nie udało się pobrać katalogu sieci amatorskich. Filtry sieci mogą być niepełne."
          onRetry={() => networksQuery.refetch({ throwOnError: true })}
        />
      ) : null}

      {value.segment === 'talkgroups' ? (
        <TalkgroupsPanel
          value={value}
          writeSearch={writeSearch}
          networks={networks}
        />
      ) : value.segment === 'nodes' ? (
        <NodesPanel
          value={value}
          writeSearch={writeSearch}
          networks={networks}
        />
      ) : (
        <ReflectorsPanel
          value={value}
          writeSearch={writeSearch}
          networks={networks}
        />
      )}
    </div>
  )
}
