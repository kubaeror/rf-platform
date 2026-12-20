import { useState, type FormEvent } from 'react'
import { Download, Loader2 } from 'lucide-react'
import { toast } from 'sonner'

import { Button } from '@/components/ui/button'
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
import type {
  NetworkExportDataset,
  NetworkExportFormat,
} from '@/types/api'

import { downloadNetworkExport } from './useNetworkAdmin'

const DATASET_OPTIONS: readonly { value: NetworkExportDataset; label: string }[] =
  [
    { value: 'routes', label: 'Trasy' },
    { value: 'landings', label: 'Punkty lądowania' },
    { value: 'facilities', label: 'Obiekty' },
    { value: 'ixps', label: 'IXP' },
    { value: 'operators', label: 'Operatorzy' },
    { value: 'coverage', label: 'Pokrycie' },
  ]

const FORMAT_OPTIONS: readonly { value: NetworkExportFormat; label: string }[] =
  [
    { value: 'csv', label: 'CSV' },
    { value: 'geojson', label: 'GeoJSON' },
  ]

interface ExportStatus {
  kind: 'success' | 'error'
  message: string
}

export function ExportPanel() {
  const [dataset, setDataset] = useState<NetworkExportDataset>('routes')
  const [format, setFormat] = useState<NetworkExportFormat>('csv')
  const [source, setSource] = useState('')
  const [country, setCountry] = useState('')
  const [sourceError, setSourceError] = useState<string | null>(null)
  const [countryError, setCountryError] = useState<string | null>(null)
  const [pending, setPending] = useState(false)
  const [status, setStatus] = useState<ExportStatus | null>(null)

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (pending) {
      return
    }
    const normalizedSource = source.trim().toUpperCase()
    const normalizedCountry = country.trim().toUpperCase()
    let invalid = false
    if (
      normalizedSource !== '' &&
      !/^[A-Z0-9_-]{1,64}$/.test(normalizedSource)
    ) {
      setSourceError(
        'Źródło może zawierać maks. 64 znaki: litery, cyfry, _ lub -.',
      )
      invalid = true
    } else {
      setSourceError(null)
    }
    if (
      normalizedCountry !== '' &&
      !/^[A-Z]{2}$/.test(normalizedCountry)
    ) {
      setCountryError('Kraj musi mieć kod ISO2 (2 litery).')
      invalid = true
    } else {
      setCountryError(null)
    }
    if (invalid) {
      return
    }

    setPending(true)
    setStatus(null)
    try {
      const { filename } = await downloadNetworkExport({
        dataset,
        format,
        source: normalizedSource || undefined,
        country: normalizedCountry || undefined,
      })
      const message = `Pobrano plik ${filename}.`
      setStatus({ kind: 'success', message })
      toast.success(message)
    } catch (caught) {
      const message = apiErrorMessage(
        caught,
        'Nie udało się pobrać eksportu danych sieciowych.',
      )
      setStatus({ kind: 'error', message })
      toast.error(message)
    } finally {
      setPending(false)
    }
  }

  return (
    <section
      data-testid="network-admin-export"
      aria-labelledby="network-admin-export-heading"
      className="flex min-w-0 flex-col gap-4"
    >
      <h2
        id="network-admin-export-heading"
        className="text-lg font-semibold tracking-tight text-foreground break-words"
      >
        Eksport danych sieciowych
      </h2>

      <div
        role="note"
        data-testid="network-export-policy"
        className="min-w-0 rounded-lg border border-warning/40 bg-warning/10 px-3 py-2 text-xs break-words text-warning"
      >
        Dane wrażliwe infrastruktury krytycznej: eksport zawiera wyłącznie
        zatwierdzone, zagregowane pola bezpieczne (bez surowych danych,
        kontaktów i PII). Przy każdym eksporcie sprawdź licencję, atrybucję i
        warunki użycia źródła; pliki GeoJSON zawierają metadane licencji i
        atrybucji.
      </div>

      <form
        onSubmit={(event) => {
          void handleSubmit(event)
        }}
        noValidate
        className="flex min-w-0 flex-col gap-4"
      >
        <div className="grid min-w-0 gap-3 sm:grid-cols-2">
          <Field id="network-export-dataset" label="Zbiór danych">
            {({ id, ...controlProps }) => (
              <Select
                value={dataset}
                onValueChange={(next) =>
                  setDataset(next as NetworkExportDataset)
                }
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Zbiór danych"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {DATASET_OPTIONS.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>
          <Field id="network-export-format" label="Format">
            {({ id, ...controlProps }) => (
              <Select
                value={format}
                onValueChange={(next) =>
                  setFormat(next as NetworkExportFormat)
                }
              >
                <SelectTrigger
                  id={id}
                  {...controlProps}
                  aria-label="Format"
                  className="w-full min-w-0"
                >
                  <SelectValue />
                </SelectTrigger>
                <SelectContent>
                  {FORMAT_OPTIONS.map((option) => (
                    <SelectItem key={option.value} value={option.value}>
                      {option.label}
                    </SelectItem>
                  ))}
                </SelectContent>
              </Select>
            )}
          </Field>
          <Field
            id="network-export-source"
            label="Źródło (opcjonalnie)"
            error={sourceError}
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={source}
                placeholder="np. PEERINGDB"
                autoComplete="off"
                onChange={(event) => {
                  setSource(event.target.value)
                  setSourceError(null)
                }}
              />
            )}
          </Field>
          <Field
            id="network-export-country"
            label="Kraj (opcjonalnie, ISO2)"
            error={countryError}
          >
            {({ id, ...controlProps }) => (
              <Input
                id={id}
                {...controlProps}
                value={country}
                placeholder="np. PL"
                autoComplete="off"
                onChange={(event) => {
                  setCountry(event.target.value)
                  setCountryError(null)
                }}
              />
            )}
          </Field>
        </div>

        <div className="flex min-w-0 flex-wrap items-center gap-3">
          <Button type="submit" disabled={pending} aria-busy={pending || undefined}>
            {pending ? (
              <Loader2 aria-hidden="true" className="animate-spin" />
            ) : (
              <Download aria-hidden="true" />
            )}
            Pobierz eksport
          </Button>
          {status ? (
            <p
              role={status.kind === 'error' ? 'alert' : 'status'}
              data-testid="network-export-status"
              className={
                status.kind === 'error'
                  ? 'min-w-0 text-sm break-words text-destructive'
                  : 'min-w-0 text-sm break-words text-muted-foreground'
              }
            >
              {status.message}
            </p>
          ) : null}
        </div>
      </form>
    </section>
  )
}
