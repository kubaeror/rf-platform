import { Download, Loader2 } from 'lucide-react'
import {
  useEffect,
  useMemo,
  useRef,
  useState,
  type FormEvent,
} from 'react'
import { useLocation, useNavigate } from 'react-router-dom'
import { toast } from 'sonner'

import { EmptyState } from '@/components/data/empty-state'
import { QueryState } from '@/components/data/query-state'
import { PageHeader } from '@/components/layout/page-header'
import { Button } from '@/components/ui/button'
import {
  Card,
  CardContent,
  CardHeader,
  CardTitle,
} from '@/components/ui/card'
import { Field } from '@/components/ui/field'
import { Input } from '@/components/ui/input'
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select'
import { apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'
import type { ExportParam, ExportResource } from '@/types/api'

import {
  DATASET_FORMAT_ACCEPT,
  formatLabel,
  isDatasetFormat,
  paramDescription,
  paramLabel,
  paramValueLabel,
  resourceDescription,
  validateParamValue,
  type DatasetFormat,
} from './datasetRows'
import { buildExportSearch, parseExportSearch } from './exportSearch'
import { saveBlob } from './download'
import { useExportManifest } from './useExportManifest'

const ANY_ENUM_VALUE = '__any__'
const NO_RESOURCES: ExportResource[] = []
const LIMIT_HINT =
  'Maksymalnie 5000 wierszy — zawęź filtry, jeśli wynik jest większy'
const RODO_NOTE =
  'Zrzut zawiera wyłącznie bezpieczne pola — bez raw i danych osobowych'

function stripQuestion(search: string): string {
  return search.startsWith('?') ? search.slice(1) : search
}

function allowedParams(
  resource: ExportResource,
  params: Record<string, string>,
): Record<string, string> {
  const allowed = new Set(
    resource.params
      .filter((param) => param.name !== 'limit')
      .map((param) => param.name),
  )
  const result: Record<string, string> = {}
  for (const key of Object.keys(params).sort()) {
    if (!allowed.has(key)) {
      continue
    }
    const value = params[key]?.trim()
    if (value) {
      result[key] = value
    }
  }
  return result
}

function parseLimitText(
  raw: string,
  maxRows: number,
): number | undefined {
  const value = raw.trim()
  if (!/^\d+$/.test(value)) {
    return undefined
  }
  const parsed = Number(value)
  if (!Number.isInteger(parsed) || parsed < 1 || parsed > maxRows) {
    return undefined
  }
  return parsed
}

function validateLimit(resource: ExportResource, raw: string): string | null {
  if (parseLimitText(raw, resource.max_rows) === undefined) {
    return `Limit musi być liczbą całkowitą od 1 do ${resource.max_rows}.`
  }
  return null
}

function ParamField({
  resourceKey,
  param,
  value,
  error,
  onChange,
}: {
  resourceKey: string
  param: ExportParam
  value: string
  error?: string
  onChange: (value: string) => void
}) {
  const id = `export-param-${param.name}`
  const label = paramLabel(resourceKey, param)
  const hint = paramDescription(resourceKey, param)

  if (param.kind === 'enum') {
    const selectedValue = value || ANY_ENUM_VALUE
    return (
      <Field id={id} label={label} hint={hint} error={error} required={param.required}>
        {({ id: controlId, ...controlProps }) => (
          <Select
            value={selectedValue}
            onValueChange={(next) => {
              onChange(next === ANY_ENUM_VALUE ? '' : next)
            }}
          >
            <SelectTrigger
              id={controlId}
              {...controlProps}
              aria-label={label}
              className="w-full min-w-0"
            >
              <SelectValue placeholder="Wybierz wartość" />
            </SelectTrigger>
            <SelectContent>
              {!param.required ? (
                <SelectItem value={ANY_ENUM_VALUE}>Wszystkie</SelectItem>
              ) : null}
              {param.values.map((option) => (
                <SelectItem key={option} value={option}>
                  {paramValueLabel(resourceKey, param, option)}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </Field>
    )
  }

  const inputType =
    param.kind === 'date'
      ? 'date'
      : param.kind === 'number'
        ? 'number'
        : 'text'

  return (
    <Field
      id={id}
      label={label}
      hint={
        param.kind === 'bbox'
          ? hint ?? 'Format min_lon,min_lat,max_lon,max_lat.'
          : hint
      }
      error={error}
      required={param.required}
    >
      {(controlProps) => (
        <Input
          {...controlProps}
          type={inputType}
          {...(param.kind === 'number'
            ? { inputMode: 'numeric' as const, step: 1 }
            : {})}
          {...(param.kind === 'bbox'
            ? { placeholder: 'min_lon,min_lat,max_lon,max_lat' }
            : {})}
          value={value}
          onChange={(event) => onChange(event.target.value)}
          className="w-full min-w-0"
        />
      )}
    </Field>
  )
}

export function DataDumpPage() {
  const location = useLocation()
  const navigate = useNavigate()
  const manifestQuery = useExportManifest()
  const parsed = useMemo(
    () => parseExportSearch(location.search),
    [location.search],
  )
  const resources = manifestQuery.data?.resources ?? NO_RESOURCES
  const availableResources = useMemo(
    () =>
      resources.filter(
        (resource) => resource.available && resource.formats.length > 0,
      ),
    [resources],
  )
  const unavailableResources = useMemo(
    () => resources.filter((resource) => !resource.available),
    [resources],
  )
  const selectedResource = useMemo(
    () =>
      availableResources.find(
        (resource) => resource.key === parsed.value.resource,
      ) ?? availableResources[0],
    [availableResources, parsed.value.resource],
  )
  const selectedFormat = useMemo<DatasetFormat | undefined>(() => {
    if (!selectedResource) {
      return undefined
    }
    const requested = parsed.value.format
    if (requested && selectedResource.formats.includes(requested)) {
      return requested
    }
    return (
      selectedResource.formats.find(isDatasetFormat) ?? 'json'
    )
  }, [selectedResource, parsed.value.format])

  const [paramValues, setParamValues] = useState<Record<string, string>>({})
  const [limitValue, setLimitValue] = useState('')
  const [fieldErrors, setFieldErrors] = useState<Record<string, string>>({})
  const [isDownloading, setIsDownloading] = useState(false)
  const lastWrittenSearch = useRef<string | null>(null)

  useEffect(() => {
    if (!manifestQuery.isSuccess || !selectedResource || !selectedFormat) {
      return
    }
    const current = stripQuestion(location.search)
    if (current === lastWrittenSearch.current) {
      return
    }

    const params = allowedParams(selectedResource, parsed.value.params)
    const effectiveLimit =
      parsed.value.limit ?? selectedResource.default_rows
    const canonical = buildExportSearch({
      resource: selectedResource.key,
      format: selectedFormat,
      limit: effectiveLimit,
      params,
    }).toString()
    lastWrittenSearch.current = canonical
    if (canonical !== current || parsed.invalidKeys.length > 0) {
      navigate(
        {
          pathname: location.pathname,
          search: canonical ? `?${canonical}` : '',
          hash: location.hash,
        },
        { replace: true },
      )
    }
    setParamValues(params)
    setLimitValue(String(effectiveLimit))
    setFieldErrors({})
  }, [
    manifestQuery.isSuccess,
    selectedResource,
    selectedFormat,
    location.search,
    location.pathname,
    location.hash,
    navigate,
    parsed,
  ])

  if (!manifestQuery.isSuccess || !selectedResource || !selectedFormat) {
    return (
      <section
        data-testid="data-dump-page"
        aria-label="Zrzut danych"
        className="flex min-w-0 flex-col gap-4"
      >
        <PageHeader
          title="Zrzut danych"
          description="Pobierz bezpieczny zrzut danych z API w formacie JSON, CSV, GeoJSON, KML lub GPX."
        />
        <QueryState
          isPending={manifestQuery.isPending}
          isError={manifestQuery.isError}
          error={manifestQuery.error}
          onRetry={() => manifestQuery.refetch()}
          errorFallback="Nie udało się pobrać listy zasobów eksportu."
          isEmpty={manifestQuery.isSuccess && availableResources.length === 0}
          empty={
            <EmptyState
              title="Brak dostępnych zasobów"
              description="Manifest eksportu nie zawiera obecnie żadnego zasobu gotowego do pobrania."
            />
          }
        >
          {null}
        </QueryState>
      </section>
    )
  }

  const dynamicParams = selectedResource.params.filter(
    (param) => param.name !== 'limit',
  )
  const resolvedFormat: DatasetFormat = selectedFormat

  function persist(
    nextParams: Record<string, string>,
    nextLimitText: string,
    nextFormat: DatasetFormat = selectedFormat!,
  ) {
    if (!selectedResource) {
      return
    }
    const params: Record<string, string> = {}
    for (const param of dynamicParams) {
      const value = nextParams[param.name]?.trim()
      if (value) {
        params[param.name] = value
      }
    }
    const limit = parseLimitText(nextLimitText, selectedResource.max_rows)
    const canonical = buildExportSearch({
      resource: selectedResource.key,
      format: nextFormat,
      ...(limit !== undefined ? { limit } : {}),
      params,
    }).toString()
    lastWrittenSearch.current = canonical
    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }

  function handleParamChange(name: string, value: string) {
    const next = { ...paramValues, [name]: value }
    setParamValues(next)
    if (fieldErrors[name]) {
      const cleared = { ...fieldErrors }
      delete cleared[name]
      setFieldErrors(cleared)
    }
    persist(next, limitValue)
  }

  function handleLimitChange(value: string) {
    setLimitValue(value)
    if (fieldErrors.limit) {
      const cleared = { ...fieldErrors }
      delete cleared.limit
      setFieldErrors(cleared)
    }
    persist(paramValues, value)
  }

  function handleFormatChange(value: string) {
    if (!isDatasetFormat(value)) {
      return
    }
    persist(paramValues, limitValue, value)
  }

  function handleResourceChange(key: string) {
    const nextResource = availableResources.find(
      (resource) => resource.key === key,
    )
    if (!nextResource) {
      return
    }
    const nextFormat = nextResource.formats.includes(selectedFormat!)
      ? selectedFormat!
      : (nextResource.formats.find(isDatasetFormat) ?? 'json')
    const nextLimit = String(nextResource.default_rows)
    setParamValues({})
    setLimitValue(nextLimit)
    setFieldErrors({})
    const canonical = buildExportSearch({
      resource: nextResource.key,
      format: nextFormat,
      limit: nextResource.default_rows,
      params: {},
    }).toString()
    lastWrittenSearch.current = canonical
    navigate(
      {
        pathname: location.pathname,
        search: canonical ? `?${canonical}` : '',
        hash: location.hash,
      },
      { replace: true },
    )
  }

  async function handleSubmit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault()
    if (isDownloading) {
      return
    }
    const errors: Record<string, string> = {}
    for (const param of dynamicParams) {
      const error = validateParamValue(param, paramValues[param.name] ?? '')
      if (error) {
        errors[param.name] = error
      }
    }
    const limitError = validateLimit(selectedResource, limitValue)
    if (limitError) {
      errors.limit = limitError
    }
    if (Object.keys(errors).length > 0) {
      setFieldErrors(errors)
      const firstId =
        errors.limit !== undefined && Object.keys(errors).length === 1
          ? 'export-limit'
          : `export-param-${Object.keys(errors)[0]}`
      document.getElementById(firstId)?.focus()
      return
    }
    setFieldErrors({})

    const queryParams: Record<string, string | number> = {
      resource: selectedResource.key,
      format: resolvedFormat,
      limit: Number(limitValue.trim()),
    }
    for (const param of dynamicParams) {
      const value = (paramValues[param.name] ?? '').trim()
      if (value) {
        queryParams[param.name] = value
      }
    }

    setIsDownloading(true)
    try {
      const { blob, filename } = await apiDownload(
        '/api/v1/export/dataset',
        queryParams,
        { accept: DATASET_FORMAT_ACCEPT[resolvedFormat] },
      )
      saveBlob(blob, filename)
      toast.success('Pobrano zrzut danych.')
    } catch (error) {
      toast.error(
        apiErrorMessage(error, 'Nie udało się pobrać zrzutu danych.'),
      )
    } finally {
      setIsDownloading(false)
    }
  }

  return (
    <section
      data-testid="data-dump-page"
      aria-label="Zrzut danych"
      className="flex min-w-0 flex-col gap-4"
    >
      <PageHeader
        title="Zrzut danych"
        description="Pobierz bezpieczny zrzut danych z API w formacie JSON, CSV, GeoJSON, KML lub GPX."
      />

      <form
        aria-label="Formularz zrzutu danych"
        onSubmit={(event) => {
          void handleSubmit(event)
        }}
        noValidate
        className="grid min-w-0 gap-4 lg:grid-cols-[minmax(0,1fr)_minmax(0,22rem)]"
      >
        <Card className="min-w-0">
          <CardHeader>
            <CardTitle as="h2" className="text-base">
              Parametry zrzutu
            </CardTitle>
          </CardHeader>
          <CardContent className="flex min-w-0 flex-col gap-4">
            <div className="grid min-w-0 gap-4 sm:grid-cols-2">
              <Field
                id="export-resource"
                label="Zasób"
                hint="Wybierz jeden z zasobów allowlisty eksportu."
              >
                {({ id, ...controlProps }) => (
                  <Select
                    value={selectedResource.key}
                    onValueChange={handleResourceChange}
                  >
                    <SelectTrigger
                      id={id}
                      {...controlProps}
                      aria-label="Zasób"
                      className="w-full min-w-0"
                    >
                      <SelectValue placeholder="Wybierz zasób" />
                    </SelectTrigger>
                    <SelectContent>
                      {resources.map((resource) => (
                        <SelectItem
                          key={resource.key}
                          value={resource.key}
                          disabled={
                            !resource.available ||
                            resource.formats.length === 0
                          }
                        >
                          {resource.available
                            ? resource.label
                            : `${resource.label} — niedostępny: ${
                                resource.unavailable_reason ??
                                'brak zgody na eksport'
                              }`}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                )}
              </Field>

              <Field id="export-format" label="Format">
                {({ id, ...controlProps }) => (
                  <Select
                    value={selectedFormat}
                    onValueChange={handleFormatChange}
                  >
                    <SelectTrigger
                      id={id}
                      {...controlProps}
                      aria-label="Format"
                      className="w-full min-w-0"
                    >
                      <SelectValue placeholder="Wybierz format" />
                    </SelectTrigger>
                    <SelectContent>
                      {selectedResource.formats.map((format) => (
                        <SelectItem key={format} value={format}>
                          {formatLabel(format)}
                        </SelectItem>
                      ))}
                    </SelectContent>
                  </Select>
                )}
              </Field>
            </div>

            {unavailableResources.length > 0 ? (
              <div
                data-testid="export-unavailable-note"
                className="rounded-lg border border-border bg-muted/30 p-3 text-xs text-muted-foreground"
              >
                <p className="font-medium text-foreground">
                  Niedostępne zasoby
                </p>
                <ul className="mt-1 list-disc space-y-1 pl-4">
                  {unavailableResources.map((resource) => (
                    <li key={resource.key} className="break-words">
                      <span className="font-medium">{resource.label}</span>
                      {resource.unavailable_reason
                        ? ` — ${resource.unavailable_reason}`
                        : ''}
                    </li>
                  ))}
                </ul>
              </div>
            ) : null}

            {dynamicParams.length > 0 ? (
              <div className="grid min-w-0 gap-4 sm:grid-cols-2">
                {dynamicParams.map((param) => (
                  <ParamField
                    key={param.name}
                    resourceKey={selectedResource.key}
                    param={param}
                    value={paramValues[param.name] ?? ''}
                    error={fieldErrors[param.name]}
                    onChange={(value) => handleParamChange(param.name, value)}
                  />
                ))}
              </div>
            ) : (
              <p className="text-sm text-muted-foreground">
                Ten zasób nie ma dodatkowych filtrów.
              </p>
            )}

            <div className="grid min-w-0 gap-4 sm:max-w-xs">
              <Field
                id="export-limit"
                label="Limit wierszy"
                hint={`Zakres 1–${selectedResource.max_rows}; domyślnie ${selectedResource.default_rows}.`}
                error={fieldErrors.limit}
                required
              >
                {(controlProps) => (
                  <Input
                    {...controlProps}
                    type="number"
                    inputMode="numeric"
                    min={1}
                    max={selectedResource.max_rows}
                    step={1}
                    value={limitValue}
                    onChange={(event) => handleLimitChange(event.target.value)}
                    className="w-full min-w-0"
                  />
                )}
              </Field>
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="submit"
                disabled={isDownloading}
                aria-busy={isDownloading || undefined}
                className="pointer-coarse:min-h-11"
              >
                {isDownloading ? (
                  <Loader2 aria-hidden="true" className="animate-spin" />
                ) : (
                  <Download aria-hidden="true" />
                )}
                {isDownloading ? 'Pobieranie…' : 'Pobierz zrzut'}
              </Button>
            </div>
          </CardContent>
        </Card>

        <Card className="min-w-0 self-start">
          <CardHeader>
            <CardTitle as="h2" className="text-base">
              Informacje o zasobie
            </CardTitle>
          </CardHeader>
          <CardContent className="flex min-w-0 flex-col gap-3 text-sm">
            <div className="min-w-0 space-y-1">
              <p className="font-medium break-words">{selectedResource.label}</p>
              <p
                data-testid="export-resource-description"
                className="break-words text-muted-foreground"
              >
                {resourceDescription(selectedResource)}
              </p>
            </div>

            {selectedResource.license ? (
              <p data-testid="export-license" className="break-words">
                <span className="font-medium">Licencja: </span>
                {selectedResource.license}
              </p>
            ) : null}
            {selectedResource.attribution ? (
              <p data-testid="export-attribution" className="break-words">
                <span className="font-medium">Atrybucja: </span>
                {selectedResource.attribution}
              </p>
            ) : null}

            <p
              data-testid="export-limit-hint"
              className="rounded-lg border border-border bg-muted/30 p-3 text-xs break-words text-muted-foreground"
            >
              {LIMIT_HINT}
            </p>
            <p
              data-testid="export-rodo-note"
              className="text-xs break-words text-muted-foreground"
            >
              {RODO_NOTE}
            </p>
            <p className="text-xs break-words">
              <a
                href="/docs/runbooks/data-export-policy.md"
                target="_blank"
                rel="noreferrer"
                className="pointer-coarse:inline-flex pointer-coarse:min-h-11 pointer-coarse:items-center font-medium text-primary underline underline-offset-4 hover:text-primary/80"
              >
                Polityka eksportu danych
              </a>
            </p>
          </CardContent>
        </Card>
      </form>
    </section>
  )
}
