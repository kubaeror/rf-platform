import { useMemo, useState } from 'react'

import { Badge } from '@/components/ui/badge'
import { Button } from '@/components/ui/button'
import { Input } from '@/components/ui/input'
import { SelectItem } from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import {
  FilterSelect,
  Pagination,
} from '@/features/broadcast/BroadcastListParts'
import {
  OPEN_DATA_PAGE_SIZE,
  useDebouncedValue,
} from '@/features/open-data/useOpenData'
import { EMPTY_VALUE } from '@/lib/format'
import { useUiStore } from '@/stores/ui'
import type { CellSite, CellSitesParams } from '@/types/api'

import {
  CELLS_APPROXIMATE_NOTE,
  CELLS_ATTRIBUTION,
  CELLS_LAYER_MIN_ZOOM,
  CELLS_LICENSE,
  CELLS_RADIOS,
  CELLS_SCOPE_NOTE,
  CELL_RADIO_COLORS,
  cellRadioLabel,
  cellsBboxOrDefault,
  emptyCellsMessage,
  formatCellCoordinates,
  formatCellNumber,
  type CellRadio,
} from './cells'
import { useCellSites, useCellsOffset } from './useCells'

const ALL = 'ALL'

function CellSitesTable({ cells }: { cells: CellSite[] }) {
  return (
    <div className="rounded-lg border border-border">
      <Table
        data-testid="cells-table"
        aria-label="Stacje bazowe OpenCelliD"
      >
        <TableHeader>
          <TableRow>
            <TableHead>Radio</TableHead>
            <TableHead>MCC</TableHead>
            <TableHead>MNC</TableHead>
            <TableHead>LAC</TableHead>
            <TableHead>CID</TableHead>
            <TableHead>PCI/PSC</TableHead>
            <TableHead className="text-right">Zasięg</TableHead>
            <TableHead className="text-right">Próbki</TableHead>
            <TableHead>Współrzędne (szacowane)</TableHead>
          </TableRow>
        </TableHeader>
        <TableBody>
          {cells.map((cell) => (
            <TableRow key={cell.id} data-testid="cell-site-row">
              <TableCell>
                <Badge
                  variant="outline"
                  style={{
                    borderColor:
                      CELL_RADIO_COLORS[cell.radio as CellRadio] ??
                      CELL_RADIO_COLORS.other,
                  }}
                >
                  {cellRadioLabel(cell.radio)}
                </Badge>
              </TableCell>
              <TableCell>{formatCellNumber(cell.mcc)}</TableCell>
              <TableCell>{formatCellNumber(cell.mnc)}</TableCell>
              <TableCell>{formatCellNumber(cell.lac)}</TableCell>
              <TableCell>
                <code className="font-mono text-sm">
                  {formatCellNumber(cell.cid)}
                </code>
              </TableCell>
              <TableCell>{formatCellNumber(cell.pci_psc)}</TableCell>
              <TableCell className="text-right">
                {formatCellNumber(cell.range_m) === EMPTY_VALUE
                  ? EMPTY_VALUE
                  : `${formatCellNumber(cell.range_m)} m`}
              </TableCell>
              <TableCell className="text-right">
                {formatCellNumber(cell.samples)}
              </TableCell>
              <TableCell>
                {formatCellCoordinates(cell.lat, cell.lon)}
              </TableCell>
            </TableRow>
          ))}
        </TableBody>
      </Table>
    </div>
  )
}

function PanelFeedback({
  isPending,
  isError,
  isFetching,
  hasRows,
  emptyMessage,
  onRetry,
}: {
  isPending: boolean
  isError: boolean
  isFetching: boolean
  hasRows: boolean
  emptyMessage: string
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
            ? 'Nie udało się odświeżyć stacji bazowych. Pokazuję ostatnie znane dane.'
            : 'Nie udało się pobrać stacji bazowych.'}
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
        Ładowanie stacji bazowych…
      </p>
    )
  }

  if (!isFetching && !hasRows) {
    return (
      <p role="status" className="text-sm text-muted-foreground">
        {emptyMessage}
      </p>
    )
  }

  return null
}

/**
 * Phase C14a “Sieć komórkowa” tab. The list requires a bbox, so it is limited
 * to the current map view (or Poland before the map reports a view). OpenCelliD
 * rows without coordinates never reach this list and are never mapped; the
 * panel repeats the estimated-position caveat and the exact CC BY-SA 4.0
 * attribution. There is no raw payload rendering.
 */
export function CellsPage() {
  const mapBbox = useUiStore((state) => state.mapView.bbox)
  const bbox = cellsBboxOrDefault(mapBbox)
  const [radio, setRadio] = useState<CellRadio | typeof ALL>(ALL)
  const [mnc, setMnc] = useState('')
  const trimmedMnc = mnc.trim()
  const parsedMnc = /^\d+$/.test(trimmedMnc) ? Number(trimmedMnc) : null
  const mncError =
    trimmedMnc !== '' && (parsedMnc === null || parsedMnc > 999)
  const mncValid = !mncError
  const debouncedMnc = useDebouncedValue(mnc)
  const debouncedTrimmed = debouncedMnc.trim()
  const debouncedParsed = /^\d+$/.test(debouncedTrimmed)
    ? Number(debouncedTrimmed)
    : null
  const mncFilter =
    mncValid &&
    debouncedParsed !== null &&
    debouncedParsed >= 0 &&
    debouncedParsed <= 999
      ? debouncedParsed
      : undefined

  const filterKey = JSON.stringify({
    bbox,
    radio,
    mnc: mncFilter ?? null,
  })
  const [offset, setOffset] = useCellsOffset(filterKey)

  const params = useMemo<CellSitesParams>(
    () => ({
      bbox,
      radio: radio === ALL ? undefined : radio,
      mnc: mncFilter,
      limit: OPEN_DATA_PAGE_SIZE,
      offset,
    }),
    [bbox, mncFilter, offset, radio],
  )

  const { data, isPending, isError, isFetching, refetch } = useCellSites(
    params,
    { enabled: mncValid },
  )
  const cells = data?.items ?? []
  const hasActiveFilters = radio !== ALL || trimmedMnc !== ''
  const emptyMessage = emptyCellsMessage(hasActiveFilters, bbox)

  function clearFilters() {
    setRadio(ALL)
    setMnc('')
    setOffset(0)
  }

  return (
    <div data-testid="open-data-cells" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end gap-3">
        <FilterSelect
          label="Radio"
          ariaLabel="Filtr radio stacji bazowych"
          value={radio}
          onChange={(value) => {
            setOffset(0)
            setRadio(value as CellRadio | typeof ALL)
          }}
        >
          <SelectItem value={ALL}>Wszystkie radia</SelectItem>
          {CELLS_RADIOS.map((option) => (
            <SelectItem key={option} value={option}>
              {cellRadioLabel(option)}
            </SelectItem>
          ))}
        </FilterSelect>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">MNC</span>
          <Input
            type="text"
            inputMode="numeric"
            pattern="[0-9]*"
            aria-label="Filtr MNC stacji bazowych"
            aria-invalid={mncError}
            aria-describedby={mncError ? 'cells-mnc-error' : undefined}
            placeholder="np. 6"
            value={mnc}
            onChange={(event) => setMnc(event.target.value)}
            className="w-40"
          />
          {mncError ? (
            <span
              id="cells-mnc-error"
              role="alert"
              className="text-xs text-destructive"
            >
              MNC musi być liczbą całkowitą z zakresu 0–999.
            </span>
          ) : null}
        </div>

        {hasActiveFilters ? (
          <Button type="button" variant="ghost" size="sm" onClick={clearFilters}>
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      <div className="flex flex-col gap-1 text-xs text-muted-foreground">
        <p data-testid="cells-bbox">
          {mapBbox.trim()
            ? `Obszar: bieżący widok mapy (${bbox}).`
            : 'Obszar: Polska (domyślny — bieżący widok mapy nie został jeszcze zgłoszony).'}
        </p>
        <p>
          {`Warstwa mapy jest widoczna od poziomu zbliżenia ${CELLS_LAYER_MIN_ZOOM}.`}
        </p>
      </div>

      <div
        data-testid="cells-attribution"
        className="flex flex-col gap-0.5 text-xs text-muted-foreground"
      >
        <p>{`Źródło: OpenCelliD · Licencja: ${CELLS_LICENSE}`}</p>
        <p>{CELLS_ATTRIBUTION}</p>
        <p>
          <a
            href="https://opencellid.org/"
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            OpenCelliD
          </a>
          {' · '}
          <a
            href="https://creativecommons.org/licenses/by-sa/4.0/"
            target="_blank"
            rel="noopener noreferrer"
            className="underline underline-offset-4"
          >
            CC BY-SA 4.0
          </a>
        </p>
      </div>

      <p
        data-testid="cells-scope-note"
        className="rounded-lg border border-border bg-card/60 px-3 py-2 text-xs text-muted-foreground"
      >
        {CELLS_SCOPE_NOTE}
      </p>

      <p
        data-testid="cells-estimated-note"
        className="rounded-lg border border-amber-500/40 bg-amber-500/10 px-3 py-2 text-xs text-amber-200"
      >
        {CELLS_APPROXIMATE_NOTE}
      </p>

      {mncValid ? (
        <PanelFeedback
          isPending={isPending}
          isError={isError}
          isFetching={isFetching}
          hasRows={cells.length > 0}
          emptyMessage={emptyMessage}
          onRetry={() => void refetch()}
        />
      ) : null}

      {mncValid && cells.length > 0 ? (
        <CellSitesTable cells={cells} />
      ) : null}

      {mncValid ? (
        <Pagination
          total={data?.total ?? 0}
          offset={offset}
          isFetching={isFetching}
          onOffsetChange={setOffset}
        />
      ) : null}
    </div>
  )
}
