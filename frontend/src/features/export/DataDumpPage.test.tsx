import { screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { toast } from 'sonner'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import type { ExportManifestResponse } from '@/types/api'

import { DataDumpPage } from './DataDumpPage'
import { AQI_RANGE_ERROR, SINCE_RANGE_ERROR } from './datasetRows'
import { ExportPolicyPage } from './ExportPolicyPage'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

const FORMATS = ['json', 'csv', 'geojson', 'kml', 'gpx']

function manifestFixture(): ExportManifestResponse {
  return {
    generated_at: '2026-12-14T12:00:00Z',
    resources: [
      {
        key: 'stations',
        label: 'Stacje UKE',
        formats: FORMATS,
        max_rows: 5000,
        default_rows: 1000,
        geometry: true,
        license: 'CC BY 4.0',
        attribution:
          'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
        available: true,
        unavailable_reason: null,
        params: [
          { name: 'bbox', kind: 'bbox', required: false, values: [] },
          { name: 'q', kind: 'string', required: false, values: [] },
          { name: 'kind', kind: 'string', required: false, values: [] },
          { name: 'status', kind: 'string', required: false, values: [] },
          { name: 'source_type', kind: 'string', required: false, values: [] },
          { name: 'freq_min_hz', kind: 'number', required: false, values: [] },
          { name: 'freq_max_hz', kind: 'number', required: false, values: [] },
          { name: 'as_of', kind: 'date', required: false, values: [] },
          { name: 'limit', kind: 'number', required: false, values: [] },
        ],
      },
      {
        key: 'open-data/dab',
        label: 'Radiofonia DAB+',
        formats: FORMATS,
        max_rows: 5000,
        default_rows: 1000,
        geometry: true,
        license: 'CC BY 4.0',
        attribution: 'UKE DAB attribution',
        available: true,
        unavailable_reason: null,
        params: [
          { name: 'q', kind: 'string', required: false, values: [] },
          { name: 'bbox', kind: 'bbox', required: false, values: [] },
          { name: 'limit', kind: 'number', required: false, values: [] },
        ],
      },
      {
        key: 'open-data/operators',
        label: 'Operatorzy telekomunikacyjni',
        formats: ['json', 'csv'],
        max_rows: 5000,
        default_rows: 1000,
        geometry: false,
        license: 'CC0 1.0',
        attribution: 'Urząd Komunikacji Elektronicznej',
        available: true,
        unavailable_reason: null,
        params: [
          { name: 'status', kind: 'enum', required: false, values: ['active', 'removed'] },
          { name: 'q', kind: 'string', required: false, values: [] },
          { name: 'limit', kind: 'number', required: false, values: [] },
        ],
      },
      {
        key: 'open-data/air-quality',
        label: 'Jakość powietrza GIOŚ',
        formats: FORMATS,
        max_rows: 5000,
        default_rows: 1000,
        geometry: true,
        license: 'CC BY 4.0',
        attribution: 'Źródło danych: GIOŚ - EKOINFONET',
        available: true,
        unavailable_reason: null,
        params: [
          { name: 'q', kind: 'string', required: false, values: [] },
          { name: 'bbox', kind: 'bbox', required: false, values: [] },
          { name: 'aqi', kind: 'number', required: false, values: [] },
          { name: 'limit', kind: 'number', required: false, values: [] },
        ],
      },
      {
        key: 'live-aprs',
        label: 'APRS (live)',
        formats: FORMATS,
        max_rows: 5000,
        default_rows: 1000,
        geometry: true,
        license: 'Amateur radio / APRS-IS',
        attribution: 'APRS-IS / T2POLAND',
        available: true,
        unavailable_reason: null,
        params: [
          { name: 'bbox', kind: 'bbox', required: false, values: [] },
          { name: 'q', kind: 'string', required: false, values: [] },
          {
            name: 'packet_type',
            kind: 'enum',
            required: false,
            values: ['POSITION', 'WEATHER', 'TELEMETRY', 'STATUS', 'OBJECT', 'ITEM', 'OTHER'],
          },
          { name: 'since', kind: 'number', required: false, values: [] },
          { name: 'limit', kind: 'number', required: false, values: [] },
        ],
      },
      {
        key: 'bts',
        label: 'Stacje bazowe BTS',
        formats: [],
        max_rows: 5000,
        default_rows: 1000,
        geometry: false,
        license: null,
        attribution: null,
        available: false,
        unavailable_reason:
          'Eksport plikowy BTS jest wstrzymany do czasu prawnej decyzji BTS-D08.',
        params: [],
      },
    ],
  }
}

function LocationDisplay() {
  const location = useLocation()
  return (
    <div data-testid="location">{`${location.pathname}${location.search}`}</div>
  )
}

function renderPage(route = '/export') {
  return renderWithProviders(
    <>
      <Routes>
        <Route path="/export" element={<DataDumpPage />} />
        <Route path="/export/policy" element={<ExportPolicyPage />} />
      </Routes>
      <LocationDisplay />
    </>,
    { route },
  )
}

function manifestHandler(build: () => ExportManifestResponse = manifestFixture) {
  return http.get('/api/v1/export/manifest', () =>
    HttpResponse.json(build()),
  )
}

function captureDownloads(): HTMLAnchorElement[] {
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
  server.use(manifestHandler())
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
  Object.defineProperty(URL, 'createObjectURL', {
    configurable: true,
    writable: true,
    value: vi.fn(() => 'blob:dataset'),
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

describe('DataDumpPage', () => {
  it('renders the manifest form, full provenance, hints, policy link, and disabled BTS reason', async () => {
    const user = userEvent.setup()
    renderPage('/export')

    await screen.findByRole('heading', { level: 1, name: 'Zrzut danych' })
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })

    expect(screen.getByRole('combobox', { name: 'Zasób' })).toHaveTextContent(
      'Stacje UKE',
    )
    expect(screen.getByRole('combobox', { name: 'Format' })).toHaveTextContent(
      'JSON',
    )
    expect(screen.getByLabelText('Limit wierszy')).toHaveValue(1000)
    expect(screen.getByLabelText('Szukaj')).toHaveValue('')
    expect(screen.getByLabelText('Obszar (bbox)')).toBeInTheDocument()
    expect(screen.getByLabelText('Data migawki (as_of)')).toBeInTheDocument()
    expect(screen.getByLabelText('Częstotliwość od (Hz)')).toBeInTheDocument()

    expect(screen.getByTestId('export-license')).toHaveTextContent(
      'CC BY 4.0',
    )
    expect(screen.getByTestId('export-attribution')).toHaveTextContent(
      'Źródło danych: Urząd Komunikacji Elektronicznej (UKE), CC BY 4.0; dane przetworzone przez RF Platform.',
    )
    expect(screen.getByTestId('export-limit-hint')).toHaveTextContent(
      'Maksymalnie 5000 wierszy — zawęź filtry, jeśli wynik jest większy',
    )
    expect(screen.getByTestId('export-rodo-note')).toHaveTextContent(
      'Zrzut zawiera wyłącznie bezpieczne pola — bez raw i danych osobowych',
    )
    expect(
      screen.getByRole('link', { name: 'Polityka eksportu danych' }),
    ).toHaveAttribute('href', '/export/policy')
    expect(screen.getByTestId('export-unavailable-note')).toHaveTextContent(
      'BTS-D08',
    )

    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/export?resource=stations&format=json&limit=1000',
      )
    })

    await user.click(screen.getByRole('combobox', { name: 'Zasób' }))
    const btsOption = await screen.findByRole('option', {
      name: /Stacje bazowe BTS/,
    })
    expect(btsOption).toHaveAttribute('aria-disabled', 'true')
    expect(btsOption).toHaveTextContent('BTS-D08')
  })

  it('shows loading, error with retry, and empty manifest states', async () => {
    let attempts = 0
    let resolveFirst: (() => void) | undefined
    const firstGate = new Promise<void>((resolve) => {
      resolveFirst = resolve
    })
    server.use(
      http.get('/api/v1/export/manifest', async () => {
        attempts += 1
        if (attempts === 1) {
          await firstGate
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(manifestFixture())
      }),
    )
    const user = userEvent.setup()
    renderPage('/export')

    expect(await screen.findByRole('status', { name: 'Ładowanie…' })).toBeInTheDocument()
    resolveFirst?.()

    expect(
      await screen.findByText('Wystąpił błąd serwera. Spróbuj ponownie później.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('boom')).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Spróbuj ponownie' }))
    expect(
      await screen.findByRole('form', { name: 'Formularz zrzutu danych' }),
    ).toBeInTheDocument()
    expect(attempts).toBe(2)

    server.use(
      manifestHandler(() => ({
        generated_at: '2026-12-14T12:00:00Z',
        resources: [],
      })),
    )
    renderPage('/export')
    expect(
      await screen.findByText('Brak dostępnych zasobów'),
    ).toBeInTheDocument()
  })

  it('canonicalizes URL state, bounds format options, and switches resources', async () => {
    const user = userEvent.setup()
    renderPage(
      '/export?resource=open-data/dab&format=csv&limit=50&q=Warszawa&bogus=1&format=json',
    )

    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/export?resource=open-data%2Fdab&format=csv&limit=50&q=Warszawa',
      )
    })
    expect(screen.getByLabelText('Szukaj')).toHaveValue('Warszawa')
    expect(screen.getByLabelText('Limit wierszy')).toHaveValue(50)
    expect(screen.getByRole('combobox', { name: 'Format' })).toHaveTextContent(
      'CSV',
    )

    await user.click(screen.getByRole('combobox', { name: 'Format' }))
    const formatOptions = await screen.findAllByRole('option')
    expect(formatOptions.map((option) => option.textContent)).toEqual([
      'JSON',
      'CSV',
      'GeoJSON',
      'KML',
      'GPX',
    ])
    await user.click(screen.getByRole('option', { name: 'GeoJSON' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('format=geojson')
    })

    await user.click(screen.getByRole('combobox', { name: 'Zasób' }))
    await user.click(
      await screen.findByRole('option', {
        name: 'Operatorzy telekomunikacyjni',
      }),
    )
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/export?resource=open-data%2Foperators&format=json&limit=1000',
      )
    })
    expect(screen.getByLabelText('Limit wierszy')).toHaveValue(1000)
    expect(screen.queryByLabelText('Obszar (bbox)')).not.toBeInTheDocument()

    await user.click(screen.getByRole('combobox', { name: 'Format' }))
    const bounded = await screen.findAllByRole('option')
    expect(bounded.map((option) => option.textContent)).toEqual(['JSON', 'CSV'])
    await user.keyboard('{Escape}')

    await user.click(screen.getByRole('combobox', { name: 'Status' }))
    await user.click(await screen.findByRole('option', { name: 'Aktywny' }))
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent('status=active')
    })
  })

  it('validates dynamic fields and limit in Polish before downloading', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/v1/export/dataset', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json({ items: [] })
      }),
    )
    const user = userEvent.setup()
    renderPage('/export')
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })

    await user.type(screen.getByLabelText('Obszar (bbox)'), '1,2,3')
    await user.type(screen.getByLabelText('Data migawki (as_of)'), '2025-12-01')
    await user.type(screen.getByLabelText('Częstotliwość od (Hz)'), '1.5')
    await user.clear(screen.getByLabelText('Limit wierszy'))
    await user.type(screen.getByLabelText('Limit wierszy'), '0')
    await user.click(screen.getByRole('button', { name: 'Pobierz zrzut' }))

    expect(
      await screen.findByText(
        'Podaj bbox w formacie min_lon,min_lat,max_lon,max_lat.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.getByText('Data as_of nie może być wcześniejsza niż 2026-01-01.'),
    ).toBeInTheDocument()
    expect(screen.getByText('Podaj liczbę całkowitą.')).toBeInTheDocument()
    expect(
      screen.getByText('Limit musi być liczbą całkowitą od 1 do 5000.'),
    ).toBeInTheDocument()
    expect(requests).toHaveLength(0)
    expect(toast.error).not.toHaveBeenCalled()
  })

  it('downloads the dataset with filters and format Accept header, and maps export_unavailable to Polish', async () => {
    let request: Request | null = null
    server.use(
      http.get('/api/v1/export/dataset', ({ request: incoming }) => {
        request = incoming
        return new HttpResponse('resource,row\n', {
          headers: {
            'content-type': 'text/csv; charset=utf-8',
            'content-disposition':
              'attachment; filename="rf-stations-20260930.csv"',
          },
        })
      }),
    )
    const anchors = captureDownloads()
    const user = userEvent.setup()
    renderPage('/export')
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })

    await user.type(screen.getByLabelText('Szukaj'), 'Alpha')
    await user.type(screen.getByLabelText('Data migawki (as_of)'), '2026-09-30')
    await user.clear(screen.getByLabelText('Limit wierszy'))
    await user.type(screen.getByLabelText('Limit wierszy'), '25')
    await user.click(screen.getByRole('combobox', { name: 'Format' }))
    await user.click(await screen.findByRole('option', { name: 'CSV' }))
    await user.click(screen.getByRole('button', { name: 'Pobierz zrzut' }))

    await waitFor(() => expect(request).not.toBeNull())
    await waitFor(() => expect(toast.success).toHaveBeenCalled())
    expect(request!.headers.get('accept')).toBe('text/csv')
    const url = new URL(request!.url)
    expect(url.pathname).toBe('/api/v1/export/dataset')
    expect(url.searchParams.get('resource')).toBe('stations')
    expect(url.searchParams.get('format')).toBe('csv')
    expect(url.searchParams.get('limit')).toBe('25')
    expect(url.searchParams.get('q')).toBe('Alpha')
    expect(url.searchParams.get('as_of')).toBe('2026-09-30')
    const downloadAnchor = anchors.find((anchor) => anchor.download)
    expect(downloadAnchor?.download).toBe('rf-stations-20260930.csv')
    expect(toast.success).toHaveBeenCalledWith('Pobrano zrzut danych.')

    server.use(
      http.get('/api/v1/export/dataset', () =>
        HttpResponse.json(
          {
            error: {
              code: 'export_unavailable',
              message: 'Eksport plikowy BTS jest wstrzymany BTS-D08',
            },
          },
          { status: 409 },
        ),
      ),
    )
    await user.click(screen.getByRole('button', { name: 'Pobierz zrzut' }))
    await waitFor(() => {
      expect(toast.error).toHaveBeenCalledWith(
        'Eksport tego zasobu jest chwilowo niedostępny.',
      )
    })
    expect(toast.error).not.toHaveBeenCalledWith(
      expect.stringContaining('BTS-D08'),
    )
  })
  it('navigates from /export to the rendered in-app policy with limits, coverage, BTS-D08, PZK, and RODO rules', async () => {
    const user = userEvent.setup()
    renderPage('/export')
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })

    await user.click(
      screen.getByRole('link', { name: 'Polityka eksportu danych' }),
    )
    expect(
      await screen.findByRole('heading', {
        level: 1,
        name: 'Polityka eksportu danych',
      }),
    ).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/export/policy',
      )
    })

    expect(screen.getByTestId('policy-scope')).toHaveTextContent(
      '/api/v1/export/manifest',
    )
    expect(screen.getByTestId('policy-limits')).toHaveTextContent('5000')
    expect(screen.getByTestId('policy-limits')).toHaveTextContent('1000')
    expect(screen.getByTestId('policy-bts-d08')).toHaveTextContent('BTS-D08')
    expect(screen.getByTestId('policy-bts-d08')).toHaveTextContent(
      'export_unavailable',
    )
    expect(screen.getByTestId('policy-pzk')).toHaveTextContent(
      'niekomercyjnego',
    )
    expect(screen.getByTestId('policy-pzk')).toHaveTextContent(
      'nie jest eksportem publicznym',
    )
    const coverageParagraph = screen.getByTestId('policy-coverage-gate')
    expect(coverageParagraph.closest('p')).toHaveTextContent('niebramkowany')
    expect(coverageParagraph.closest('p')).toHaveTextContent(
      '/api/v1/analytics/coverage',
    )
    expect(screen.getByTestId('policy-rodo')).toHaveTextContent(
      'bez raw i danych osobowych',
    )
    expect(screen.getByTestId('policy-rodo')).toHaveTextContent(
      'komentarze/pogoda/telemetria APRS',
    )

    await user.click(
      screen.getByRole('link', { name: 'Wróć do zrzutu danych' }),
    )
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })
    await waitFor(() => {
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/export?resource=stations',
      )
    })
  })

  it('rejects out-of-range aqi and since values before calling the API', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/v1/export/dataset', ({ request }) => {
        requests.push(new URL(request.url))
        return HttpResponse.json({ items: [] })
      }),
    )
    const user = userEvent.setup()

    const airQuality = renderPage(
      '/export?resource=open-data/air-quality&format=json&limit=1000&aqi=6',
    )
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })
    await waitFor(() => {
      expect(screen.getByLabelText('AQI (0–5)')).toHaveValue(6)
    })
    await user.click(screen.getByRole('button', { name: 'Pobierz zrzut' }))
    expect(await screen.findByText(AQI_RANGE_ERROR)).toBeInTheDocument()
    expect(requests).toHaveLength(0)
    airQuality.unmount()

    renderPage(
      '/export?resource=live-aprs&format=json&limit=1000&since=49',
    )
    await screen.findByRole('form', { name: 'Formularz zrzutu danych' })
    await waitFor(() => {
      expect(screen.getByLabelText('Ostatnie godziny')).toHaveValue(49)
    })
    await user.click(screen.getByRole('button', { name: 'Pobierz zrzut' }))
    expect(await screen.findByText(SINCE_RANGE_ERROR)).toBeInTheDocument()
    expect(requests).toHaveLength(0)
  })

})
