import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { ExportMenu } from './ExportMenu'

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

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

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

describe('ExportMenu', () => {
  it('offers all four formats and downloads the selected one with current params', async () => {
    let request: Request | null = null
    server.use(
      http.get('/api/v1/export/stations', ({ request: httpRequest }) => {
        request = httpRequest
        return new HttpResponse('{"type":"FeatureCollection","features":[]}', {
          headers: {
            'content-type': 'application/geo+json',
            'content-disposition':
              'attachment; filename="rf-stations-20260930.geojson"',
          },
        })
      }),
    )
    const anchors = captureAnchors()
    const user = userEvent.setup()

    renderWithProviders(
      <ExportMenu
        resource="stations"
        params={{
          q: 'Alpha',
          status: 'ACTIVE',
          kind: 'FB',
          source_type: 'RRL',
          bbox: '14,49,24.2,54.9',
          as_of: '2026-09-30',
        }}
      />,
    )

    const trigger = screen.getByRole('button', { name: 'Eksportuj' })
    await user.click(trigger)

    for (const label of ['GeoJSON', 'CSV', 'KML', 'GPX']) {
      expect(
        await screen.findByRole('menuitem', { name: label }),
      ).toBeInTheDocument()
    }

    await user.click(screen.getByRole('menuitem', { name: 'GeoJSON' }))

    await waitFor(() => {
      expect(toast.success).toHaveBeenCalledWith(
        'Wyeksportowano plik GeoJSON',
      )
    })
    expect(request).not.toBeNull()
    expect(request!.headers.get('accept')).toBe('application/geo+json')
    const url = new URL(request!.url)
    expect(url.pathname).toBe('/api/v1/export/stations')
    expect(url.searchParams.get('format')).toBe('geojson')
    expect(url.searchParams.get('q')).toBe('Alpha')
    expect(url.searchParams.get('status')).toBe('ACTIVE')
    expect(url.searchParams.get('kind')).toBe('FB')
    expect(url.searchParams.get('source_type')).toBe('RRL')
    expect(url.searchParams.get('bbox')).toBe('14,49,24.2,54.9')
    expect(url.searchParams.get('as_of')).toBe('2026-09-30')
    expect(anchors[0]?.download).toBe(
      'rf-stations-20260930.geojson',
    )
    expect(URL.createObjectURL).toHaveBeenCalled()
    expect(URL.revokeObjectURL).toHaveBeenCalled()
  })

  it('shows a disabled loading state while the download is pending', async () => {
    let release = () => {}
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })

    server.use(
      http.get('/api/v1/export/repeaters', async () => {
        await pending
        return new HttpResponse('a,b\n1,2\n', {
          headers: {
            'content-type': 'text/csv',
            'content-disposition':
              'attachment; filename="rf-repeaters-20261214.csv"',
          },
        })
      }),
    )
    captureAnchors()
    const user = userEvent.setup()

    renderWithProviders(
      <ExportMenu
        resource="repeaters"
        params={{ q: 'SP5', status: 'ONLINE' }}
      />,
    )

    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'CSV' }))

    const busyButton = screen.getByRole('button', { name: 'Eksportuj' })
    await waitFor(() => {
      expect(busyButton).toBeDisabled()
      expect(busyButton).toHaveTextContent('Pobieranie…')
      expect(busyButton).toHaveAttribute('aria-busy', 'true')
    })

    release()

    await waitFor(() => {
      expect(busyButton).toBeEnabled()
      expect(busyButton).toHaveTextContent('Eksportuj')
    })
    expect(toast.success).toHaveBeenCalledWith('Wyeksportowano plik CSV')
  })

  it('shows a Polish error toast without raw error text when the download fails', async () => {
    server.use(
      http.get('/api/v1/export/stations', () =>
        HttpResponse.json(
          {
            error: {
              code: 'internal_error',
              message: 'secret backend failure',
            },
          },
          { status: 500 },
        ),
      ),
    )
    captureAnchors()
    const user = userEvent.setup()

    renderWithProviders(
      <ExportMenu resource="stations" params={{ q: 'Alpha' }} />,
    )

    await user.click(screen.getByRole('button', { name: 'Eksportuj' }))
    await user.click(await screen.findByRole('menuitem', { name: 'KML' }))

    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Wystąpił błąd serwera. Spróbuj ponownie później.',
      )
    })
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('secret backend failure'),
    )
    expect(toast.success).not.toHaveBeenCalled()
    expect(URL.createObjectURL).not.toHaveBeenCalled()
    expect(
      screen.getByRole('button', { name: 'Eksportuj' }),
    ).toBeEnabled()
  })

  it('is disabled when the disabled prop is set', () => {
    renderWithProviders(
      <ExportMenu
        resource="stations"
        params={{ q: 'Alpha' }}
        disabled
      />,
    )

    expect(screen.getByRole('button', { name: 'Eksportuj' })).toBeDisabled()
  })
})
