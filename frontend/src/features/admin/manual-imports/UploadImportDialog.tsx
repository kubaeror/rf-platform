import { useEffect, useMemo, useRef, useState, type FormEvent } from 'react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
import { Checkbox } from '@/components/ui/checkbox'
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from '@/components/ui/dialog'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { SourceStatus } from '@/types/api'

import {
  isKnownSourceIdentifier,
  sourceIdentifierLabel,
} from '../adminLabels'
import {
  formatImportBytes,
  useUploadManualImport,
} from './useManualImports'

export interface UploadImportDialogProps {
  open: boolean
  sources: SourceStatus[]
  onOpenChange: (open: boolean) => void
}

type UploadField = 'source' | 'file' | 'license'
type UploadFieldErrors = Partial<Record<UploadField, string>>

export const UPLOAD_IMPORT_VALIDATION_MESSAGES = {
  sourceRequired: 'Wybierz źródło importu.',
  fileRequired: 'Wybierz plik do importu.',
  licenseRequired: 'Potwierdź prawo do użycia pliku.',
} as const

function manualSources(sources: SourceStatus[]): SourceStatus[] {
  return sources.filter(
    (source) =>
      source.acquisition_mode === 'SEMI_MANUAL' ||
      source.acquisition_mode === 'MANUAL_ONLY',
  )
}

function sourceOptionLabel(source: SourceStatus): string {
  if (isKnownSourceIdentifier(source.key)) {
    return sourceIdentifierLabel(source.key)
  }

  return source.name.trim() || sourceIdentifierLabel(source.key)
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
  const [fieldErrors, setFieldErrors] = useState<UploadFieldErrors>({})
  const [error, setError] = useState<string | null>(null)

  const sourceFieldRef = useRef<HTMLDivElement>(null)
  const fileInputRef = useRef<HTMLInputElement>(null)
  const licenseFieldRef = useRef<HTMLDivElement>(null)
  const errorRef = useRef<HTMLParagraphElement>(null)

  useEffect(() => {
    if (!error) {
      return
    }

    errorRef.current?.focus()
    errorRef.current?.scrollIntoView?.({ block: 'center' })
  }, [error])

  function resetForm() {
    setSourceKey('')
    setFile(null)
    setLicenseConfirmed(false)
    setFieldErrors({})
    setError(null)
  }

  function handleOpenChange(next: boolean) {
    if (!next) {
      resetForm()
    }
    onOpenChange(next)
  }

  function clearFieldError(field: UploadField) {
    setError(null)
    setFieldErrors((previous) => {
      if (!previous[field]) {
        return previous
      }

      const next = { ...previous }
      delete next[field]
      return next
    })
  }

  const selected = useMemo(
    () => options.find((source) => source.key === sourceKey) ?? null,
    [options, sourceKey],
  )

  const allowedTypes =
    selected?.manual_file_types && selected.manual_file_types.length > 0
      ? selected.manual_file_types
      : ['csv', 'json', 'xlsx', 'zip', 'pdf', 'xml']
  const allowed = allowedTypes.join(', ')
  const maxBytes = selected?.manual_max_bytes ?? 64 * 1024 * 1024

  function validateFile(candidate: File | null): string | undefined {
    if (!candidate) {
      return UPLOAD_IMPORT_VALIDATION_MESSAGES.fileRequired
    }

    if (candidate.size > maxBytes) {
      return `Plik jest za duży. Maksymalny rozmiar to ${formatImportBytes(maxBytes)}.`
    }

    const lastDot = candidate.name.lastIndexOf('.')
    const extension =
      lastDot > 0 && lastDot < candidate.name.length - 1
        ? candidate.name.slice(lastDot + 1).toLowerCase()
        : ''

    if (
      !extension ||
      !allowedTypes.some((type) => type.toLowerCase() === extension)
    ) {
      return `Niedozwolony typ pliku. Dozwolone rozszerzenia: ${allowed}.`
    }

    return undefined
  }

  async function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    setError(null)

    const errors: UploadFieldErrors = {}

    if (!sourceKey) {
      errors.source = UPLOAD_IMPORT_VALIDATION_MESSAGES.sourceRequired
    }

    const fileError = validateFile(file)
    if (fileError) {
      errors.file = fileError
    }

    if (!licenseConfirmed) {
      errors.license = UPLOAD_IMPORT_VALIDATION_MESSAGES.licenseRequired
    }

    if (errors.source || errors.file || errors.license) {
      setFieldErrors(errors)

      if (errors.source) {
        sourceFieldRef.current
          ?.querySelector<HTMLElement>('[role="combobox"]')
          ?.focus()
      } else if (errors.file) {
        fileInputRef.current?.focus()
      } else {
        licenseFieldRef.current
          ?.querySelector<HTMLElement>('[role="checkbox"]')
          ?.focus()
      }
      return
    }

    if (!file || !sourceKey) {
      return
    }

    const form = new FormData()
    form.set('file', file)
    form.set('license_confirmed', 'true')

    try {
      await upload.mutateAsync({ source: sourceKey, form })
      toast.success('Plik dodany do kolejki importu.')
      handleOpenChange(false)
    } catch (caught) {
      setError(
        apiErrorMessage(caught, 'Nie udało się dodać pliku importu.'),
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

        <form
          className="flex min-w-0 flex-col gap-4"
          noValidate
          onSubmit={submit}
        >
          {error ? (
            <p
              ref={errorRef}
              tabIndex={-1}
              role="alert"
              className="rounded-lg border border-destructive/40 p-2 text-sm break-words text-destructive outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
            >
              {error}
            </p>
          ) : null}

          <Field
            id="manual-import-source"
            label="Źródło importu"
            error={fieldErrors.source}
          >
            {({ id, ...controlProps }) => (
              <div ref={sourceFieldRef} className="min-w-0">
                <Select
                  value={sourceKey}
                  onValueChange={(next) => {
                    setSourceKey(next)
                    clearFieldError('source')
                  }}
                >
                  <SelectTrigger
                    id={id}
                    {...controlProps}
                    aria-label="Źródło importu"
                    className="w-full min-w-0"
                  >
                    <SelectValue placeholder="Wybierz źródło…" />
                  </SelectTrigger>
                  <SelectContent>
                    {options.map((source) => (
                      <SelectItem key={source.key} value={source.key}>
                        {sourceOptionLabel(source)}
                      </SelectItem>
                    ))}
                  </SelectContent>
                </Select>
              </div>
            )}
          </Field>

          <Field
            id="manual-import-file"
            label="Plik importu"
            hint={`Dozwolone: ${allowed}; maks. ${formatImportBytes(maxBytes)}.`}
            error={fieldErrors.file}
          >
            {({ id, ...controlProps }) => (
              <Input
                ref={fileInputRef}
                {...controlProps}
                id={id}
                type="file"
                aria-label="Plik importu"
                onChange={(event) => {
                  setFile(event.target.files?.[0] ?? null)
                  clearFieldError('file')
                }}
                disabled={upload.isPending}
              />
            )}
          </Field>

          <div ref={licenseFieldRef} className="flex min-w-0 flex-col gap-2">
            <Checkbox
              id="manual-import-license"
              label="Potwierdzam prawo do użycia pliku"
              description="Potwierdzam, że mam prawo do użycia tego pliku na warunkach licencji źródła."
              checked={licenseConfirmed}
              onCheckedChange={(checked) => {
                setLicenseConfirmed(checked)
                clearFieldError('license')
              }}
              disabled={upload.isPending}
              invalid={Boolean(fieldErrors.license)}
              aria-describedby={
                fieldErrors.license
                  ? 'manual-import-license-error'
                  : undefined
              }
            />
            {fieldErrors.license ? (
              <p
                id="manual-import-license-error"
                role="alert"
                className="text-xs text-destructive"
              >
                {fieldErrors.license}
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
            <Button type="submit" disabled={upload.isPending}>
              {upload.isPending ? 'Wgrywanie…' : 'Wgraj'}
            </Button>
          </DialogFooter>
        </form>
      </DialogContent>
    </Dialog>
  )
}
