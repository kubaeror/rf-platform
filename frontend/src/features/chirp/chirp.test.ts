import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'

import { exportChirp } from './exportChirp'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

const CHIRP_FILTERS = {
  lat: 52.2297,
  lon: 21.0122,
  radius_km: 50,
  freq_min_hz: 430_000_000,
  freq_max_hz: 440_000_000,
  modulation: 'FM',
  status: 'ACTIVE',
  source_type: 'RRL',
  as_of: '2026-09-30',
}

beforeEach(() => {
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:chirp'),
  })
  Object.defineProperty(URL, 'revokeObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(),
  })
  vi.spyOn(HTMLAnchorElement.prototype, 'click').mockImplementation(
    () => {},
  )
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('exportChirp', () => {
  it('sends the scanner filters with limit 5000 and downloads the Content-Disposition filename', async () => {
    let request: URL | null = null
    server.use(
      http.get('/api/v1/export/chirp', ({ request: httpRequest }) => {
        request = new URL(httpRequest.url)
        return new HttpResponse('csv', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition':
              'attachment; filename="rf-chirp-20260930.csv"',
          },
        })
      }),
    )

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

    await exportChirp(CHIRP_FILTERS)

    expect(request).not.toBeNull()

    const params = request!.searchParams
    expect(params.get('lat')).toBe('52.2297')
    expect(params.get('lon')).toBe('21.0122')
    expect(params.get('radius_km')).toBe('50')
    expect(params.get('freq_min_hz')).toBe('430000000')
    expect(params.get('freq_max_hz')).toBe('440000000')
    expect(params.get('modulation')).toBe('FM')
    expect(params.get('status')).toBe('ACTIVE')
    expect(params.get('source_type')).toBe('RRL')
    expect(params.get('as_of')).toBe('2026-09-30')
    expect(params.get('limit')).toBe('5000')

    expect(URL.createObjectURL).toHaveBeenCalled()
    expect(anchors[0]?.download).toBe('rf-chirp-20260930.csv')
    expect(anchors[0]?.href).toBe('blob:chirp')
    expect(URL.revokeObjectURL).toHaveBeenCalledWith('blob:chirp')
    expect(toast.success).toHaveBeenCalled()
  })

  it('maps an ApiError to a Polish error toast without downloading', async () => {
    server.use(
      http.get('/api/v1/export/chirp', () =>
        HttpResponse.json(
          {
            error: {
              code: 'bad_request',
              message: 'lat, lon, and radius_km must be provided together',
            },
          },
          { status: 400 },
        ),
      ),
    )

    await exportChirp({ lat: 52.2297 })

    expect(toast.error).toHaveBeenCalledWith(
      'Nieprawidłowe dane żądania.',
    )
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('lat, lon, and radius_km'),
    )
    expect(URL.createObjectURL).not.toHaveBeenCalled()
  })
})
