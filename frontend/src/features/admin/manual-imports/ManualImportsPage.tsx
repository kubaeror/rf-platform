import { useEffect, useMemo, useState } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from '@/components/ui/table'
import { ApiError } from '@/lib/api'
import { formatDateTime } from '@/lib/format'
import type { ManualImportSummary } from '@/types/api'

import { useSources } from '../sources/useSources'
import { UploadImportDialog } from './UploadImportDialog'
import {
  downloadManualImport,
  formatImportBytes,
  ManualImportStatusBadge,
  MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS,
  MANUAL_IMPORT_STATUSES,
  shortSha,
  useDeleteManualImport,
  useManualImports,
  useRetryManualImport,
} from './useManualImports'

const ALL = 'ALL'

export function ManualImportsPage() {
  const [source, setSource] = useState(ALL)
  const [status, setStatus] = useState(ALL)
  const [search, setSearch] = useState('')
  const [debouncedSearch, setDebouncedSearch] = useState('')
  const [uploadOpen, setUploadOpen] = useState(false)
  const [deleteTarget, setDeleteTarget] = useState<ManualImportSummary | null>(
    null,
  )
  const [deleteError, setDeleteError] = useState<string | null>(null)

  useEffect(() => {
    if (search === debouncedSearch) {
      return
    }
    const timer = setTimeout(() => {
      setDebouncedSearch(search)
    }, MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS)
    return () => clearTimeout(timer)
  }, [debouncedSearch, search])

  const query = debouncedSearch.trim()
  const params = useMemo(
    () => ({
      source: source === ALL ? undefined : source,
      status: status === ALL ? undefined : status,
      q: query || undefined,
    }),
    [query, source, status],
  )

  const sources = useSources()
  const imports = useManualImports(params)
  const retry = useRetryManualImport()
  const remove = useDeleteManualImport()

  const manualSources = (sources.data?.sources ?? []).filter(
    (candidate) =>
      candidate.acquisition_mode === 'SEMI_MANUAL' ||
      candidate.acquisition_mode === 'MANUAL_ONLY',
  )

  async function handleRetry(row: ManualImportSummary) {
    try {
      await retry.mutateAsync(row.id)
      toast.success('Import wrócił do kolejki.')
    } catch (caught) {
      toast.error(
        caught instanceof ApiError
          ? caught.message
          : 'Nie udało się ponowić importu.',
      )
    }
  }

  async function handleDelete() {
    if (!deleteTarget) {
      return
    }
    setDeleteError(null)
    try {
      await remove.mutateAsync(deleteTarget.id)
      toast.success('Import usunięty.')
      setDeleteTarget(null)
    } catch (caught) {
      setDeleteError(
        caught instanceof ApiError
          ? caught.message
          : 'Nie udało się usunąć importu.',
      )
    }
  }

  async function handleDownload(row: ManualImportSummary) {
    try {
      const { blob, filename } = await downloadManualImport(row.id)
      const url = URL.createObjectURL(blob)
      const anchor = document.createElement('a')
      anchor.href = url
      anchor.download = filename
      anchor.click()
      URL.revokeObjectURL(url)
    } catch (caught) {
      toast.error(
        caught instanceof ApiError
          ? caught.message
          : 'Nie udało się pobrać importu.',
      )
    }
  }

  return (
    <section
      data-testid="admin-manual-imports-page"
      aria-labelledby="admin-manual-imports-title"
      className="flex h-full flex-col gap-4 overflow-y-auto p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="flex flex-col gap-1">
          <h2 id="admin-manual-imports-title" className="text-lg font-semibold">
            Importy ręczne
          </h2>
          <p className="text-sm text-muted-foreground">
            Pliki oczekujące na przetworzenie przez źródła manualne i archiwalne.
          </p>
        </div>
        <Button type="button" onClick={() => setUploadOpen(true)}>
          Wgraj plik
        </Button>
      </div>

      <div className="flex flex-wrap items-end gap-3">
        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Szukaj</span>
          <Input
            type="search"
            aria-label="Szukaj pliku importu"
            placeholder="np. repeaters"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            className="w-56"
          />
        </div>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Źródło</span>
          <Select value={source} onValueChange={setSource}>
            <SelectTrigger aria-label="Filtr źródła" className="w-56">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>Wszystkie źródła</SelectItem>
              {manualSources.map((candidate) => (
                <SelectItem key={candidate.key} value={candidate.key}>
                  {candidate.key}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        <div className="flex flex-col gap-1">
          <span className="text-xs text-muted-foreground">Status</span>
          <Select value={status} onValueChange={setStatus}>
            <SelectTrigger aria-label="Filtr statusu" className="w-48">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              <SelectItem value={ALL}>Wszystkie statusy</SelectItem>
              {MANUAL_IMPORT_STATUSES.map((candidate) => (
                <SelectItem key={candidate} value={candidate}>
                  {candidate}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        </div>

        {source !== ALL || status !== ALL || query ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setSource(ALL)
              setStatus(ALL)
              setSearch('')
              setDebouncedSearch('')
            }}
          >
            Wyczyść filtry
          </Button>
        ) : null}
      </div>

      {imports.isError ? (
        <div
          role="alert"
          className="rounded-lg border border-destructive/40 p-3 text-sm text-destructive"
        >
          Nie udało się pobrać historii importów.
        </div>
      ) : null}

      {imports.isPending ? (
        <p role="status" className="text-sm text-muted-foreground">
          Ładowanie importów…
        </p>
      ) : null}

      {!imports.isPending && (imports.data?.imports.length ?? 0) === 0 ? (
        <p role="status" className="text-sm text-muted-foreground">
          Brak plików w kolejce. Dodaj pierwszy plik przez „Wgraj plik”.
        </p>
      ) : null}

      {(imports.data?.imports.length ?? 0) > 0 ? (
        <div className="rounded-lg border border-border">
          <Table data-testid="manual-imports-table">
            <TableHeader>
              <TableRow>
                <TableHead>Źródło</TableHead>
                <TableHead>Plik</TableHead>
                <TableHead className="text-right">Rozmiar</TableHead>
                <TableHead>SHA-256</TableHead>
                <TableHead>Wgrane przez</TableHead>
                <TableHead>Data</TableHead>
                <TableHead>Status</TableHead>
                <TableHead className="text-right">Akcje</TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {imports.data?.imports.map((row) => (
                <TableRow key={row.id} data-testid="manual-import-row">
                  <TableCell className="font-medium">{row.source_key}</TableCell>
                  <TableCell className="max-w-64 whitespace-normal">
                    {row.filename}
                  </TableCell>
                  <TableCell className="text-right">
                    {formatImportBytes(row.bytes)}
                  </TableCell>
                  <TableCell>
                    <code className="text-xs">{shortSha(row.content_sha256)}</code>
                  </TableCell>
                  <TableCell>{row.uploaded_by_username}</TableCell>
                  <TableCell className="text-muted-foreground">
                    {formatDateTime(row.uploaded_at)}
                  </TableCell>
                  <TableCell>
                    <ManualImportStatusBadge status={row.status} />
                    {row.error ? (
                      <p className="mt-1 max-w-56 whitespace-normal text-xs text-destructive">
                        {row.error}
                      </p>
                    ) : null}
                  </TableCell>
                  <TableCell className="text-right">
                    <div className="flex justify-end gap-1">
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        aria-label={`Pobierz import ${row.id}`}
                        onClick={() => void handleDownload(row)}
                      >
                        Pobierz
                      </Button>
                      {row.status === 'FAILED' ? (
                        <>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            aria-label={`Ponów import ${row.id}`}
                            disabled={retry.isPending}
                            onClick={() => void handleRetry(row)}
                          >
                            Ponów
                          </Button>
                          <Button
                            type="button"
                            variant="ghost"
                            size="sm"
                            aria-label={`Usuń import ${row.id}`}
                            onClick={() => {
                              setDeleteError(null)
                              setDeleteTarget(row)
                            }}
                          >
                            Usuń
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        </div>
      ) : null}

      <UploadImportDialog
        open={uploadOpen}
        sources={sources.data?.sources ?? []}
        onOpenChange={setUploadOpen}
      />

      <Dialog
        open={deleteTarget !== null}
        onOpenChange={(open) => {
          if (!open) {
            setDeleteTarget(null)
            setDeleteError(null)
          }
        }}
      >
        <DialogContent data-testid="manual-delete-confirm">
          <DialogHeader>
            <DialogTitle>Usunąć import?</DialogTitle>
            <DialogDescription>
              {deleteTarget
                ? `Plik ${deleteTarget.filename} i jego archiwum zostaną trwale usunięte.`
                : ''}
            </DialogDescription>
          </DialogHeader>
          {deleteError ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
            >
              {deleteError}
            </p>
          ) : null}
          <DialogFooter>
            <Button
              type="button"
              variant="outline"
              disabled={remove.isPending}
              onClick={() => setDeleteTarget(null)}
            >
              Anuluj
            </Button>
            <Button
              type="button"
              disabled={remove.isPending}
              onClick={() => void handleDelete()}
            >
              {remove.isPending ? 'Usuwanie…' : 'Usuń import'}
            </Button>
          </DialogFooter>
        </DialogContent>
      </Dialog>
    </section>
  )
}
