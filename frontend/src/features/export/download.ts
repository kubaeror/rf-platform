import { toast } from 'sonner'

import { apiDownload } from '@/lib/api'
import { apiErrorMessage } from '@/lib/apiErrors'

export type ExportResource = 'stations' | 'repeaters'
export type ExportFormat = 'geojson' | 'csv' | 'kml' | 'gpx'

/** Safe filter parameters accepted by the station/repeater export endpoints. */
export interface ExportParams {
  bbox?: string
  q?: string
  kind?: string
  status?: string
  source_type?: string
  freq_min_hz?: number
  freq_max_hz?: number
  as_of?: string
  limit?: number
}

export interface ExportFormatOption {
  value: ExportFormat
  label: string
  accept: string
}

const EXPORT_FORMAT_ORDER: readonly ExportFormat[] = [
  'geojson',
  'csv',
  'kml',
  'gpx',
]

const EXPORT_FORMAT_METADATA: Record<
  ExportFormat,
  { label: string; accept: string }
> = {
  geojson: {
    label: 'GeoJSON',
    accept: 'application/geo+json',
  },
  csv: {
    label: 'CSV',
    accept: 'text/csv',
  },
  kml: {
    label: 'KML',
    accept: 'application/vnd.google-earth.kml+xml',
  },
  gpx: {
    label: 'GPX',
    accept: 'application/gpx+xml',
  },
}

export const EXPORT_FORMATS: readonly ExportFormatOption[] =
  EXPORT_FORMAT_ORDER.map((value) => ({
    value,
    ...EXPORT_FORMAT_METADATA[value],
  }))

export const EXPORT_ACCEPT = Object.fromEntries(
  EXPORT_FORMAT_ORDER.map((format) => [
    format,
    EXPORT_FORMAT_METADATA[format].accept,
  ]),
) as Record<ExportFormat, string>

export const EXPORT_FORMAT_LABELS = Object.fromEntries(
  EXPORT_FORMAT_ORDER.map((format) => [
    format,
    EXPORT_FORMAT_METADATA[format].label,
  ]),
) as Record<ExportFormat, string>

export function exportPath(resource: ExportResource): string {
  return `/api/v1/export/${resource}`
}

/**
 * Hand a downloaded blob to a temporary anchor, using the API filename and
 * releasing the object URL immediately afterwards.
 */
export function saveBlob(blob: Blob, filename: string): void {
  const url = URL.createObjectURL(blob)
  const anchor = document.createElement('a')

  anchor.href = url
  anchor.download = filename
  anchor.rel = 'noopener'
  anchor.style.display = 'none'

  document.body.appendChild(anchor)
  anchor.click()
  anchor.remove()
  URL.revokeObjectURL(url)
}

export interface DownloadExportInput {
  resource: ExportResource
  format: ExportFormat
  params?: ExportParams
}

/**
 * Download a station or repeater export in the requested format.
 *
 * The API supplies the filename through `Content-Disposition`. Failures are
 * mapped to Polish user-facing toasts instead of leaking raw backend or
 * network error text.
 */
export async function downloadExport({
  resource,
  format,
  params = {},
}: DownloadExportInput): Promise<void> {
  try {
    const { blob, filename } = await apiDownload(
      exportPath(resource),
      { ...params, format },
      { accept: EXPORT_ACCEPT[format] },
    )

    saveBlob(blob, filename)
    toast.success(`Wyeksportowano plik ${EXPORT_FORMAT_LABELS[format]}`)
  } catch (error) {
    toast.error(
      apiErrorMessage(error, 'Nie udało się wyeksportować pliku.'),
    )
  }
}
