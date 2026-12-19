import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'

import {
  EXPORT_ACCEPT,
  EXPORT_FORMATS,
  EXPORT_FORMAT_LABELS,
  downloadExport,
  type ExportFormat,
} from './download'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

function captureAnchors(): HTMLAnchorElement[] {
  const anchors: HTMLAnchorElement[] = []
  const originalCreateElement = document.createElement.bind(document)

  vi.spyOn(document, 'createElement').mockImplementation(
    ((tagName: string, options?: ElementCreationOptions) => {
      const element = originalCreateElement(tagName, options)
      if (tagName === 'a') {
        anchors.push(element as HTMLAnchorElement)
      }
      return element
    }) as typeof document.createElement,
  )

  return anchors
}

beforeEach(() => {
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:export'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(() => {})
})

afterEach(() => {
  vi.restoreAllMocks()
})

const FORMAT_CASES: readonly {
  format: ExportFormat
  accept: string
  label: string
  extension: string
}[] = [
  {
    format: 'geojson',
    accept: 'application/geo+json',
    label: 'GeoJSON',
    extension: 'geojson',
  },
  {
    format: 'csv',
    accept: 'text/csv',
    label: 'CSV',
    extension: 'csv',
  },
  {
    format: 'kml',
    accept: 'application/vnd.google-earth.kml+xml',
    label: 'KML',
    extension: 'kml',
  },
  {
    format: 'gpx',
    accept: 'application/gpx+xml',
    label: 'GPX',
    extension: 'gpx',
  },
]

describe('downloadExport', () => {
  it('derives labels and Accept headers from the single format metadata source', () => {
    expect(
      EXPORT_FORMATS.map((option) => ({
        value: option.value,
        label: option.label,
        accept: option.accept,
      })),
    ).toEqual(
      FORMAT_CASES.map(({ format, label, accept }) => ({
        value: format,
        label,
        accept,
      })),
    )
    for (const option of EXPORT_FORMATS) {
      expect(EXPORT_FORMAT_LABELS[option.value]).toBe(option.label)
      expect(EXPORT_ACCEPT[option.value]).toBe(option.accept)
    }
  })

  it.each(FORMAT_CASES)(
    'downloads stations as $format with Accept $accept and saves the file',
    async ({ format, accept, label, extension }) => {
      let request: Request | null = null
      server.use(
        http.get('/api/v1/export/stations', ({ request: httpRequest }) => {
          request = httpRequest
          return new HttpResponse('payload', {
            headers: {
              'content-type': accept,
              'content-disposition': `attachment; filename="rf-stations-20260930.${extension}"`,
            },
          })
        }),
      )
      const anchors = captureAnchors()

      await downloadExport({
        resource: 'stations',
        format,
        params: {
          q: 'Alpha',
          kind: 'FB',
          status: 'ACTIVE',
          source_type: 'RRL',
          bbox: '14,49,24.2,54.9',
          as_of: '2026-09-30',
        },
      })

      expect(request).not.toBeNull()
      expect(request!.headers.get('accept')).toBe(accept)
      const url = new URL(request!.url)
      expect(url.pathname).toBe('/api/v1/export/stations')
      expect(url.searchParams.get('format')).toBe(format)
      expect(url.searchParams.get('q')).toBe('Alpha')
      expect(url.searchParams.get('kind')).toBe('FB')
      expect(url.searchParams.get('status')).toBe('ACTIVE')
      expect(url.searchParams.get('source_type')).toBe('RRL')
      expect(url.searchParams.get('bbox')).toBe('14,49,24.2,54.9')
      expect(url.searchParams.get('as_of')).toBe('2026-09-30')

      expect(URL.createObjectURL).toHaveBeenCalledTimes(1)
      const createdBlob = vi.mocked(URL.createObjectURL).mock.calls[0]?.[0]
      expect(createdBlob).toBeInstanceOf(Blob)
      expect(await (createdBlob as Blob).text()).toBe('payload')
      expect(anchors[0]?.download).toBe(
        `rf-stations-20260930.${extension}`,
      )
      expect(anchors[0]?.href).toBe('blob:export')
      expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:export')
      expect(toast.success).toHaveBeenCalledWith(
        `Wyeksportowano plik ${label}`,
      )
      expect(toast.error).not.toHaveBeenCalled()
    },
  )

  it('downloads repeaters without as_of using the repeaters endpoint', async () => {
    let request: Request | null = null
    server.use(
      http.get('/api/v1/export/repeaters', ({ request: httpRequest }) => {
        request = httpRequest
        return new HttpResponse('{"type":"FeatureCollection","features":[]}', {
          headers: {
            'content-type': 'application/geo+json',
            'content-disposition':
              'attachment; filename="rf-repeaters-20261214.geojson"',
          },
        })
      }),
    )
    const anchors = captureAnchors()

    await downloadExport({
      resource: 'repeaters',
      format: 'geojson',
      params: {
        q: 'SP5',
        source_type: 'BRANDMEISTER',
        status: 'ONLINE',
        bbox: '14,49,24.2,54.9',
      },
    })

    expect(request).not.toBeNull()
    expect(request!.headers.get('accept')).toBe(
      EXPORT_ACCEPT.geojson,
    )
    const url = new URL(request!.url)
    expect(url.pathname).toBe('/api/v1/export/repeaters')
    expect(url.searchParams.get('format')).toBe('geojson')
    expect(url.searchParams.get('q')).toBe('SP5')
    expect(url.searchParams.get('source_type')).toBe('BRANDMEISTER')
    expect(url.searchParams.get('status')).toBe('ONLINE')
    expect(url.searchParams.get('bbox')).toBe('14,49,24.2,54.9')
    expect(url.searchParams.has('as_of')).toBe(false)
    expect(anchors[0]?.download).toBe(
      'rf-repeaters-20261214.geojson',
    )
    expect(toast.success).toHaveBeenCalledWith('Wyeksportowano plik GeoJSON')
  })

  it('maps an API error to a Polish toast without downloading or leaking raw text', async () => {
    server.use(
      http.get('/api/v1/export/stations', () =>
        HttpResponse.json(
          {
            error: {
              code: 'bad_request',
              message: 'format must be one of geojson, csv, kml, gpx',
            },
          },
          { status: 400 },
        ),
      ),
    )

    await downloadExport({
      resource: 'stations',
      format: 'csv',
      params: { q: 'Alpha' },
    })

    expect(toast.error).toHaveBeenCalledWith('Nieprawidłowe dane żądania.')
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('format must be one of'),
    )
    expect(toast.success).not.toHaveBeenCalled()
    expect(URL.createObjectURL).not.toHaveBeenCalled()
  })
})
