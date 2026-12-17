import { http, HttpResponse } from 'msw'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { server } from '../test/msw'
import { ApiError, apiDownload, apiFetch } from './api'

afterEach(() => {
  document.cookie = 'rf_csrf=; Max-Age=0; path=/'
})

describe('apiFetch', () => {
  it('sends the CSRF token from the rf_csrf cookie on POST', async () => {
    document.cookie = 'rf_csrf=abc'
    let csrfHeader: string | null = null

    server.use(
      http.post('/api/v1/auth/logout', ({ request }) => {
        csrfHeader = request.headers.get('x-csrf-token')
        return new HttpResponse(null, { status: 204 })
      }),
    )

    await apiFetch('/api/v1/auth/logout', { method: 'POST' })

    expect(csrfHeader).toBe('abc')
  })

  it('does not send the CSRF header on GET', async () => {
    document.cookie = 'rf_csrf=abc'
    let csrfHeader: string | null = 'unset'

    server.use(
      http.get('/api/v1/auth/me', ({ request }) => {
        csrfHeader = request.headers.get('x-csrf-token')
        return HttpResponse.json({
          user: { id: 'user-1', username: 'anna', role: 'admin' },
        })
      }),
    )

    await apiFetch('/api/v1/auth/me')

    expect(csrfHeader).toBeNull()
  })

  it('throws ApiError with the status and code from the error envelope', async () => {
    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'session expired' } },
          { status: 401 },
        ),
      ),
    )

    const request = apiFetch('/api/v1/stations')

    await expect(request).rejects.toBeInstanceOf(ApiError)
    await expect(request).rejects.toMatchObject({
      status: 401,
      code: 'unauthorized',
    })
  })

  it('dispatches rf:unauthorized on a 401 response', async () => {
    const listener = vi.fn()
    window.addEventListener('rf:unauthorized', listener)

    server.use(
      http.get('/api/v1/stations', () =>
        HttpResponse.json(
          { error: { code: 'unauthorized', message: 'session expired' } },
          { status: 401 },
        ),
      ),
    )

    await expect(apiFetch('/api/v1/stations')).rejects.toThrow()

    expect(listener).toHaveBeenCalledTimes(1)
    window.removeEventListener('rf:unauthorized', listener)
  })

  it('forwards the abort signal to fetch', async () => {
    const state: { signal: AbortSignal | null } = { signal: null }
    let notifyStarted = () => {}
    const started = new Promise<void>((resolve) => {
      notifyStarted = resolve
    })

    server.use(
      http.get('/api/v1/stations', async ({ request }) => {
        state.signal = request.signal
        notifyStarted()

        await new Promise<never>((_, reject) => {
          request.signal.addEventListener(
            'abort',
            () => reject(new DOMException('Aborted', 'AbortError')),
            { once: true },
          )
        })

        return HttpResponse.json({ items: [] })
      }),
    )

    const controller = new AbortController()
    const request = apiFetch('/api/v1/stations', {
      signal: controller.signal,
    })

    await started
    controller.abort()

    await expect(request).rejects.toMatchObject({ name: 'AbortError' })
    expect(state.signal?.aborted).toBe(true)
  })
})

describe('apiDownload', () => {
  it('returns the blob and the filename from Content-Disposition', async () => {
    server.use(
      http.get('/api/v1/export/chirp', ({ request }) => {
        expect(new URL(request.url).searchParams.get('as_of')).toBe('2026-09-30')

        return new HttpResponse('freq,name\n145.5,Warsaw\n', {
          headers: {
            'Content-Type': 'text/csv; charset=utf-8',
            'Content-Disposition':
              'attachment; filename="rf-chirp-20260930.csv"',
          },
        })
      }),
    )

    const { blob, filename } = await apiDownload('/api/v1/export/chirp', {
      as_of: '2026-09-30',
    })

    expect(filename).toBe('rf-chirp-20260930.csv')
    expect(await blob.text()).toBe('freq,name\n145.5,Warsaw\n')
  })

  it('sends the default Accept header when no accept option is provided', async () => {
    let accept: string | null = null
    server.use(
      http.get('/api/v1/export/chirp', ({ request }) => {
        accept = request.headers.get('accept')
        return new HttpResponse('csv', {
          headers: {
            'Content-Disposition': 'attachment; filename="rf-chirp.csv"',
          },
        })
      }),
    )

    await apiDownload('/api/v1/export/chirp')

    expect(accept).toBe('text/csv, application/octet-stream')
  })

  it('sends an explicit accept option for export formats', async () => {
    let accept: string | null = null
    server.use(
      http.get('/api/v1/export/stations', ({ request }) => {
        accept = request.headers.get('accept')
        expect(new URL(request.url).searchParams.get('format')).toBe('kml')
        return new HttpResponse('<kml/>', {
          headers: {
            'Content-Type': 'application/vnd.google-earth.kml+xml',
            'Content-Disposition':
              'attachment; filename="rf-stations-20261214.kml"',
          },
        })
      }),
    )

    const { blob, filename } = await apiDownload(
      '/api/v1/export/stations',
      { format: 'kml' },
      { accept: 'application/vnd.google-earth.kml+xml' },
    )

    expect(accept).toBe('application/vnd.google-earth.kml+xml')
    expect(filename).toBe('rf-stations-20261214.kml')
    expect(await blob.text()).toBe('<kml/>')
  })
})
