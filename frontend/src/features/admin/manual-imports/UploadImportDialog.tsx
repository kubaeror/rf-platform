import { useMemo, useState } from 'react'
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
import { Label } from '@/components/ui/label'
import { ApiError } from '@/lib/api'
import type { SourceStatus } from '@/types/api'

import {
  formatImportBytes,
  useUploadManualImport,
} from './useManualImports'

export interface UploadImportDialogProps {
  open: boolean
  sources: SourceStatus[]
  onOpenChange: (open: boolean) => void
}

function manualSources(sources: SourceStatus[]): SourceStatus[] {
  return sources.filter(
    (source) =>
      source.acquisition_mode === 'SEMI_MANUAL' ||
      source.acquisition_mode === 'MANUAL_ONLY',
  )
}

export function UploadImportDialog({
  open,
  sources,
  onOpenChange,
}: UploadImportDialogProps) {
  const upload = useUploadManualImport()
  const options = manualSources(sources)
  const [sourceKey, setSourceKey] = useState('')
  const [file, setFile] = useState<File | null>(null)
  const [licenseConfirmed, setLicenseConfirmed] = useState(false)
  const [error, setError] = useState<string | null>(null)

  function handleOpenChange(next: boolean) {
    if (!next) {
      setSourceKey('')
      setFile(null)
      setLicenseConfirmed(false)
      setError(null)
    }
    onOpenChange(next)
  }

  const selected = useMemo(
    () => options.find((source) => source.key === sourceKey) ?? null,
    [options, sourceKey],
  )

  const allowed = selected?.manual_file_types?.join(', ') ?? 'csv, json, xlsx, zip, pdf, xml'
  const maxBytes = selected?.manual_max_bytes ?? 64 * 1024 * 1024
  const canSubmit =
    sourceKey.length > 0 && file !== null && licenseConfirmed && !upload.isPending

  async function submit() {
    if (!file || !sourceKey) {
      return
    }

    setError(null)
    const form = new FormData()
    form.set('file', file)
    form.set('license_confirmed', 'true')

    try {
      await upload.mutateAsync({ source: sourceKey, form })
      toast.success('Plik dodany do kolejki importu.')
      handleOpenChange(false)
    } catch (caught) {
      setError(
        caught instanceof ApiError
          ? caught.message
          : 'Nie udało się dodać pliku importu.',
      )
    }
  }

  return (
    <Dialog open={open} onOpenChange={handleOpenChange}>
      <DialogContent data-testid="manual-upload-dialog">
        <DialogHeader>
          <DialogTitle>Wgraj plik importu</DialogTitle>
          <DialogDescription>
            Plik zostanie zapisany w archiwum i trafi do kolejki źródła. Nie
            jest jeszcze przetwarzany.
          </DialogDescription>
        </DialogHeader>

        <div className="flex flex-col gap-4">
          <div className="flex flex-col gap-1">
            <Label htmlFor="manual-import-source">Źródło importu</Label>
            <select
              id="manual-import-source"
              aria-label="Źródło importu"
              className="h-9 rounded-lg border border-input bg-transparent px-1.5 text-sm"
              value={sourceKey}
              onChange={(event) => setSourceKey(event.target.value)}
            >
              <option value="">Wybierz źródło…</option>
              {options.map((source) => (
                <option key={source.key} value={source.key}>
                  {source.name}
                </option>
              ))}
            </select>
          </div>

          <div className="flex flex-col gap-1">
            <Label htmlFor="manual-import-file">Plik importu</Label>
            <Input
              id="manual-import-file"
              aria-label="Plik importu"
              type="file"
              onChange={(event) => setFile(event.target.files?.[0] ?? null)}
            />
            <p className="text-xs text-muted-foreground">
              Dozwolone: {allowed}; maks. {formatImportBytes(maxBytes)}.
            </p>
          </div>

          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              aria-label="Potwierdzam prawo do użycia pliku"
              checked={licenseConfirmed}
              onChange={(event) => setLicenseConfirmed(event.target.checked)}
            />
            <span>
              Potwierdzam, że mam prawo do użycia tego pliku na warunkach
              licencji źródła.
            </span>
          </label>

          {error ? (
            <p
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm text-destructive"
            >
              {error}
            </p>
          ) : null}
        </div>

        <DialogFooter>
          <Button
            type="button"
            variant="outline"
            disabled={upload.isPending}
            onClick={() => handleOpenChange(false)}
          >
            Anuluj
          </Button>
          <Button
            type="button"
            disabled={!canSubmit}
            onClick={() => void submit()}
          >
            {upload.isPending ? 'Wgrywanie…' : 'Wgraj'}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  )
}
