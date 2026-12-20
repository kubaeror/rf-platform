import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

const apiDownloadMock = vi.hoisted(() => vi.fn())
vi.mock('@/lib/api', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/lib/api')>()
  return { ...actual, apiDownload: apiDownloadMock }
})
vi.mock('sonner', () => ({
  toast: {
    info: vi.fn(),
    success: vi.fn(),
    error: vi.fn(),
  },
}))

import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'
import { formatDate, formatDateTime } from '@/lib/format'
import type {
  SatelliteDetail,
  SatellitePass,
  SatellitePassesResponse,
  SatelliteTransponder,
} from '@/types/api'

import { SatelliteDetailDrawer } from './SatelliteDetailDrawer'
import {
  SATELLITE_ELEVATION_ERROR,
  SATELLITE_GEOLOCATION_ERROR,
  SATELLITE_HOURS_ERROR,
  SATELLITE_LAT_ERROR,
  SATELLITE_LON_ERROR,
  formatPassDateTime,
  formatPassDuration,
} from '../satelliteSearch'

const NORAD_ID = 25544
const FETCHED_AT = '2026-12-14T10:00:00Z'
const originalGeolocation = Object.getOwnPropertyDescriptor(
  window.navigator,
  'geolocation',
)
const passRequests: URL[] = []
const detailRequests: URL[] = []

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  passRequests.length = 0
  detailRequests.length = 0
  apiDownloadMock.mockReset()
  vi.mocked(toast.success).mockClear()
  vi.mocked(toast.error).mockClear()
})

afterEach(() => {
  if (originalGeolocation) {
    Object.defineProperty(window.navigator, 'geolocation', originalGeolocation)
  } else {
    Reflect.deleteProperty(window.navigator, 'geolocation')
  }
})

function makeTransponder(
  overrides: Partial<SatelliteTransponder> = {},
): SatelliteTransponder {
  return {
    id: '55555555-5555-4555-8555-555555555555',
    description: 'Mode V/A Lin SSB',
    transmitter_type: 'Transponder',
    mode: 'FM',
    mode_id: 1,
    uplink_low_hz: 145_990_000,
    uplink_high_hz: null,
    downlink_low_hz: 437_800_000,
    downlink_high_hz: null,
    baud: null,
    invert: false,
    status: 'active',
    service: null,
    frequency_violation: false,
    unconfirmed: false,
    license: 'CC BY-SA 4.0',
    attribution: 'SatNOGS DB contributors / Libre Space Foundation',
    citation: null,
    updated_at: FETCHED_AT,
    ...overrides,
  }
}

function makeDetail(
  overrides: Partial<SatelliteDetail> = {},
): SatelliteDetail {
  return {
    id: '33333333-3333-4333-8333-333333333333',
    norad_cat_id: NORAD_ID,
    name: 'ISS',
    alt_names: 'ZARYA, RS0ISS',
    status: 'IN_ORBIT',
    categories: ['active', 'amateur'],
    launched: '1998-11-20',
    decayed: null,
    operator: 'NASA',
    countries: 'US,RU',
    website: 'https://example.test/iss',
    tle_epoch: '2026-12-13T14:29:06Z',
    tle_age_hours: 200,
    tle_license: 'USSF GP public data',
    tle_attribution: 'CelesTrak / Dr. T.S. Kelso',
    metadata_license: 'CC BY-SA 4.0',
    metadata_attribution: 'SatNOGS DB contributors / Libre Space Foundation',
    transponders: [
      makeTransponder(),
      makeTransponder({
        id: '66666666-6666-4666-8666-666666666666',
        description: 'APRS digipeater',
        mode: 'AFSK',
        uplink_low_hz: null,
        downlink_low_hz: 145_825_000,
        status: 'inactive',
        unconfirmed: true,
        frequency_violation: true,
      }),
    ],
    ...overrides,
  }
}

function makePass(overrides: Partial<SatellitePass> = {}): SatellitePass {
  return {
    aos_at: '2026-12-14T12:10:00Z',
    los_at: '2026-12-14T12:18:32Z',
    max_elevation_at: '2026-12-14T12:14:15Z',
    max_elevation_deg: 62.4,
    aos_azimuth_deg: 215.1,
    los_azimuth_deg: 41.8,
    max_azimuth_deg: 284.7,
    duration_secs: 512,
    ...overrides,
  }
}

function makePassesResponse(
  passes: SatellitePass[] = [makePass()],
  overrides: Partial<SatellitePassesResponse> = {},
): SatellitePassesResponse {
  return {
    norad_cat_id: NORAD_ID,
    observer: { lat: 52.2297, lon: 21.0122 },
    generated_at: '2026-12-14T12:00:00Z',
    hours: 24,
    min_elevation_deg: 10,
    passes,
    ...overrides,
  }
}

function detailHandler(detail: SatelliteDetail = makeDetail()) {
  return http.get('/api/v1/satellites/:noradId', ({ request }) => {
    detailRequests.push(new URL(request.url))
    return HttpResponse.json(detail)
  })
}

function passesHandler(response: SatellitePassesResponse = makePassesResponse()) {
  return http.get('/api/v1/satellites/:noradId/passes', ({ request }) => {
    passRequests.push(new URL(request.url))
    return HttpResponse.json(response)
  })
}

function renderDrawer(noradId: number | null = NORAD_ID) {
  const onClose = vi.fn()

  return {
    onClose,
    ...renderWithProviders(
      <SatelliteDetailDrawer noradId={noradId} onClose={onClose} />,
      { route: `/open-data/satellites?sat=${noradId ?? ''}` },
    ),
  }
}

describe('SatelliteDetailDrawer', () => {
  it('renders the header, metadata, TLE age warning, and transponders in Polish', async () => {
    server.use(detailHandler(makeDetail()))

    renderDrawer()

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    expect(
      await within(drawer).findByRole('heading', { level: 2, name: 'ISS' }),
    ).toBeInTheDocument()
    expect(within(drawer).getByText(/NORAD 25544/)).toBeInTheDocument()
    expect(within(drawer).getByText('Na orbicie')).toBeInTheDocument()
    expect(within(drawer).getByText('NASA')).toBeInTheDocument()
    expect(within(drawer).getByText('US,RU')).toBeInTheDocument()
    expect(within(drawer).getAllByText('Aktywny').length).toBeGreaterThan(0)
    expect(within(drawer).getByText('Amatorski')).toBeInTheDocument()
    expect(within(drawer).getByText(formatDate('1998-11-20'))).toBeInTheDocument()
    expect(
      within(drawer).getByText(formatDateTime('2026-12-13T14:29:06Z')),
    ).toBeInTheDocument()
    expect(within(drawer).getByText('200 h')).toBeInTheDocument()
    expect(within(drawer).getByTestId('satellite-tle-age-warning')).toHaveTextContent(
      /starsza niż 7 dni/i,
    )

    expect(
      within(drawer).getByRole('link', { name: 'https://example.test/iss' }),
    ).toHaveAttribute('href', 'https://example.test/iss')

    const table = within(drawer).getByTestId('satellite-transponders-table')
    expect(table).toHaveTextContent('FM')
    expect(table).toHaveTextContent('AFSK')
    expect(table).toHaveTextContent('145,990 MHz')
    expect(table).toHaveTextContent('437,800 MHz')
    expect(table).toHaveTextContent('145,825 MHz')
    expect(table).toHaveTextContent('Aktywny')
    expect(table).toHaveTextContent('Nieaktywny')
    expect(table).toHaveTextContent('CC BY-SA 4.0')
    expect(table).toHaveTextContent('SatNOGS DB contributors')
    expect(table).toHaveTextContent('Niepotwierdzony')
    expect(table).toHaveTextContent('Naruszenie częstotliwości')
    expect(within(drawer).getAllByText('CelesTrak / Dr. T.S. Kelso').length).toBeGreaterThan(0)
  })

  it('hides unsafe websites and skips the TLE warning for fresh elements', async () => {
    server.use(
      detailHandler(
        makeDetail({
          website: 'javascript:alert(1)',
          tle_age_hours: 12.5,
          transponders: [],
        }),
      ),
    )

    renderDrawer()

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    expect(await within(drawer).findByRole('heading', { name: 'ISS' })).toBeInTheDocument()
    expect(within(drawer).queryByRole('link')).not.toBeInTheDocument()
    expect(within(drawer).queryByText(/javascript:/i)).not.toBeInTheDocument()
    expect(within(drawer).queryByTestId('satellite-tle-age-warning')).not.toBeInTheDocument()
    expect(
      within(drawer).getByText('Brak transponderów dla tego satelity.'),
    ).toBeInTheDocument()
  })

  it('formats transponder frequencies using the frequency_unit preference', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        HttpResponse.json({
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'ghz',
          distance_unit: 'km',
          updated_at: '2026-12-14T12:00:00Z',
        }),
      ),
      detailHandler(
        makeDetail({
          transponders: [
            makeTransponder({
              uplink_low_hz: 2_400_000_000,
              downlink_low_hz: 2_400_000_000,
            }),
          ],
        }),
      ),
    )

    renderWithProviders(
      <PreferencesProvider>
        <SatelliteDetailDrawer noradId={NORAD_ID} onClose={vi.fn()} />
      </PreferencesProvider>,
      { route: `/open-data/satellites?sat=${NORAD_ID}` },
    )

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    const table = await within(drawer).findByTestId(
      'satellite-transponders-table',
    )
    await waitFor(() => {
      expect(within(table).getAllByText('2,4 GHz').length).toBeGreaterThan(0)
    })
  })

  it('opens the passes panel with Warsaw defaults, validates ranges, and sends the custom observer query', async () => {
    const user = userEvent.setup()
    server.use(detailHandler(), passesHandler())

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    expect(panel).toHaveTextContent(
      'Pozycje i przeloty to predykcje SGP4 na podstawie TLE, nie efemerydy',
    )
    expect(panel).toHaveTextContent(/Warszawa/)

    const lat = screen.getByLabelText('Szerokość geograficzna')
    const lon = screen.getByLabelText('Długość geograficzna')
    const hours = screen.getByLabelText('Liczba godzin')
    const elevation = screen.getByLabelText('Minimalna elewacja (°)')

    expect(lat).toHaveValue(52.2297)
    expect(lon).toHaveValue(21.0122)
    expect(hours).toHaveValue(24)
    expect(elevation).toHaveValue(10)
    expect(passRequests).toHaveLength(0)

    await user.clear(lat)
    await user.type(lat, '91')
    await user.clear(lon)
    await user.type(lon, '-181')
    await user.clear(hours)
    await user.type(hours, '73')
    await user.clear(elevation)
    await user.type(elevation, '91')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    expect(within(panel).getByText(SATELLITE_LAT_ERROR)).toBeInTheDocument()
    expect(within(panel).getByText(SATELLITE_LON_ERROR)).toBeInTheDocument()
    expect(within(panel).getByText(SATELLITE_HOURS_ERROR)).toBeInTheDocument()
    expect(within(panel).getByText(SATELLITE_ELEVATION_ERROR)).toBeInTheDocument()
    expect(passRequests).toHaveLength(0)

    await user.clear(lat)
    await user.type(lat, '50.0614')
    await user.clear(lon)
    await user.type(lon, '19.945')
    await user.clear(hours)
    await user.type(hours, '12')
    await user.clear(elevation)
    await user.type(elevation, '15')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    await waitFor(() => {
      expect(passRequests).toHaveLength(1)
    })
    const request = passRequests[0]
    expect(request?.pathname).toBe('/api/v1/satellites/25544/passes')
    expect(request?.searchParams.get('lat')).toBe('50.0614')
    expect(request?.searchParams.get('lon')).toBe('19.945')
    expect(request?.searchParams.get('hours')).toBe('12')
    expect(request?.searchParams.get('min_elevation_deg')).toBe('15')

    const table = await within(panel).findByTestId('satellite-passes-table')
    expect(table).toHaveTextContent(formatPassDateTime(makePass().aos_at))
    expect(table).toHaveTextContent(formatPassDuration(makePass().duration_secs))
    expect(table).toHaveTextContent(/62,4°/)
    expect(table).toHaveTextContent(/AOS/)
    expect(table).toHaveTextContent(/LOS/)
    expect(table).toHaveTextContent(/215,1°/)
    expect(table).toHaveTextContent(/41,8°/)
  })

  it('sends the default Warsaw observer and renders all pass fields in local time', async () => {
    const user = userEvent.setup()
    const secondPass = makePass({
      aos_at: '2026-12-14T14:02:00Z',
      los_at: '2026-12-14T14:08:00Z',
      max_elevation_deg: 21.8,
      aos_azimuth_deg: 10.5,
      los_azimuth_deg: 95.2,
      duration_secs: 360,
    })
    server.use(detailHandler(), passesHandler(makePassesResponse([makePass(), secondPass])))

    renderDrawer()

    await screen.findByTestId('satellite-passes-panel')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    await waitFor(() => {
      expect(passRequests).toHaveLength(1)
    })
    const request = passRequests[0]
    expect(request?.searchParams.get('lat')).toBe('52.2297')
    expect(request?.searchParams.get('lon')).toBe('21.0122')
    expect(request?.searchParams.get('hours')).toBe('24')
    expect(request?.searchParams.get('min_elevation_deg')).toBe('10')

    const panel = screen.getByTestId('satellite-passes-panel')
    const table = await within(panel).findByTestId('satellite-passes-table')
    expect(table).toHaveTextContent(formatPassDateTime(makePass().aos_at))
    expect(table).toHaveTextContent(formatPassDateTime(makePass().los_at))
    expect(table).toHaveTextContent(formatPassDateTime(secondPass.aos_at))
    expect(table).toHaveTextContent('8 min 32 s')
    expect(table).toHaveTextContent('6 min')
    expect(table).toHaveTextContent('62,4°')
    expect(table).toHaveTextContent('21,8°')
  })

  it('shows the empty state when no passes match the observer window', async () => {
    const user = userEvent.setup()
    server.use(detailHandler(), passesHandler(makePassesResponse([])))

    renderDrawer()

    await screen.findByTestId('satellite-passes-panel')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    expect(
      await screen.findByText('Brak przelotów w wybranym oknie'),
    ).toBeInTheDocument()
    expect(screen.queryByTestId('satellite-passes-table')).not.toBeInTheDocument()
  })

  it('treats other 422 responses as generic validation errors, not no-TLE', async () => {
    const user = userEvent.setup()
    server.use(
      detailHandler(),
      http.get('/api/v1/satellites/:noradId/passes', ({ request }) => {
        passRequests.push(new URL(request.url))
        return HttpResponse.json(
          {
            error: {
              code: 'validation_error',
              message: 'raw observer validation detail',
            },
          },
          { status: 422 },
        )
      }),
    )

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    const alert = await within(panel).findByRole('alert')
    expect(alert).toHaveTextContent(
      'Nieprawidłowe dane. Popraw zaznaczone pola.',
    )
    expect(alert).not.toHaveTextContent('raw observer validation detail')
    expect(
      within(panel).queryByTestId('satellite-passes-no-tle'),
    ).not.toBeInTheDocument()
    expect(
      within(panel).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('shows a clear Polish no-TLE message for 422 without retry', async () => {
    const user = userEvent.setup()
    server.use(
      detailHandler(),
      http.get('/api/v1/satellites/:noradId/passes', ({ request }) => {
        passRequests.push(new URL(request.url))
        return HttpResponse.json(
          { error: { code: 'satellite_has_no_tle', message: 'no TLE' } },
          { status: 422 },
        )
      }),
    )

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    const alert = await within(panel).findByTestId('satellite-passes-no-tle')
    expect(alert).toHaveTextContent(/TLE/)
    expect(alert).toHaveTextContent(/nie można obliczyć przelotów/i)
    expect(
      within(panel).queryByRole('button', { name: 'Spróbuj ponownie' }),
    ).not.toBeInTheDocument()
  })

  it('retries transient pass errors and then renders passes', async () => {
    const user = userEvent.setup()
    let calls = 0
    server.use(
      detailHandler(),
      http.get('/api/v1/satellites/:noradId/passes', ({ request }) => {
        passRequests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makePassesResponse())
      }),
    )

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))

    const alert = await within(panel).findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)

    await user.click(
      within(panel).getByRole('button', { name: 'Spróbuj ponownie' }),
    )

    expect(
      await within(panel).findByTestId('satellite-passes-table'),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('fills observer coordinates from geolocation and reports permission denial', async () => {
    const user = userEvent.setup()
    const getCurrentPosition = vi
      .fn()
      .mockImplementationOnce(
        (
          success: (position: {
            coords: { latitude: number; longitude: number }
          }) => void,
        ) => {
          success({ coords: { latitude: 50.0614, longitude: 19.945 } })
        },
      )
      .mockImplementationOnce(
        (
          _success: unknown,
          error: (positionError: {
            code: number
            PERMISSION_DENIED: number
          }) => void,
        ) => {
          error({ code: 1, PERMISSION_DENIED: 1 })
        },
      )
    Object.defineProperty(window.navigator, 'geolocation', {
      configurable: true,
      value: { getCurrentPosition },
    })
    server.use(detailHandler(), passesHandler())

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    await user.click(
      within(panel).getByRole('button', { name: 'Użyj mojej lokalizacji' }),
    )

    expect(screen.getByLabelText('Szerokość geograficzna')).toHaveValue(50.0614)
    expect(screen.getByLabelText('Długość geograficzna')).toHaveValue(19.945)
    expect(within(panel).getByTestId('satellite-geolocation-message')).toHaveTextContent(
      /Użyto lokalizacji/i,
    )

    await user.click(
      within(panel).getByRole('button', { name: 'Użyj mojej lokalizacji' }),
    )
    const error = await within(panel).findByTestId('satellite-geolocation-error')
    expect(error).toHaveTextContent(/Brak zgody na dostęp do lokalizacji/i)
    expect(error).toHaveAttribute('role', 'alert')
    expect(getCurrentPosition).toHaveBeenCalledTimes(2)
  })

  it('disables geolocation while locating and maps position errors code 2/3 to the generic message', async () => {
    const user = userEvent.setup()
    let reportError:
      | ((positionError: { code: number; PERMISSION_DENIED: number }) => void)
      | null = null
    const getCurrentPosition = vi.fn(
      (
        _success: unknown,
        error: (positionError: {
          code: number
          PERMISSION_DENIED: number
        }) => void,
      ) => {
        reportError = error
      },
    )
    Object.defineProperty(window.navigator, 'geolocation', {
      configurable: true,
      value: { getCurrentPosition },
    })
    server.use(detailHandler())

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    const locationButton = within(panel).getByRole('button', {
      name: 'Użyj mojej lokalizacji',
    })

    await user.click(locationButton)
    expect(locationButton).toBeDisabled()
    expect(locationButton).toHaveAttribute('aria-busy', 'true')

    act(() => {
      reportError?.({ code: 2, PERMISSION_DENIED: 1 })
    })
    expect(
      await within(panel).findByTestId('satellite-geolocation-error'),
    ).toHaveTextContent(SATELLITE_GEOLOCATION_ERROR)
    expect(locationButton).toBeEnabled()

    await user.click(locationButton)
    expect(locationButton).toBeDisabled()
    act(() => {
      reportError?.({ code: 3, PERMISSION_DENIED: 1 })
    })
    expect(
      await within(panel).findByTestId('satellite-geolocation-error'),
    ).toHaveTextContent(SATELLITE_GEOLOCATION_ERROR)
    expect(locationButton).toBeEnabled()
    expect(getCurrentPosition).toHaveBeenCalledTimes(2)
  })

  it('closes the drawer on Escape', async () => {
    const user = userEvent.setup()
    server.use(detailHandler())
    const { onClose } = renderDrawer()

    await screen.findByTestId('satellite-detail-drawer')
    expect(
      await screen.findByRole('heading', { level: 2, name: 'ISS' }),
    ).toBeInTheDocument()

    await user.keyboard('{Escape}')

    await waitFor(() => {
      expect(onClose).toHaveBeenCalledTimes(1)
    })
  })

  it('reports missing browser geolocation support', async () => {
    const user = userEvent.setup()
    Object.defineProperty(window.navigator, 'geolocation', {
      configurable: true,
      value: undefined,
    })
    server.use(detailHandler())

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    await user.click(
      within(panel).getByRole('button', { name: 'Użyj mojej lokalizacji' }),
    )

    expect(
      await within(panel).findByTestId('satellite-geolocation-error'),
    ).toHaveTextContent(/nie jest dostępna/i)
  })

  it('resets the passes panel when a cached satellite is switched while the drawer stays open', async () => {
    const user = userEvent.setup()
    const issDetail = makeDetail()
    const noaaDetail = makeDetail({
      id: '33333333-3333-4333-8333-333333333334',
      norad_cat_id: 43017,
      name: 'NOAA 20',
      alt_names: 'JPSS-1',
    })
    const details: Record<number, SatelliteDetail> = {
      25544: issDetail,
      43017: noaaDetail,
    }
    const noaaPass = makePass({
      aos_at: '2026-12-14T18:00:00Z',
      los_at: '2026-12-14T18:06:00Z',
      duration_secs: 360,
    })
    server.use(
      http.get('/api/v1/satellites/:noradId', ({ request, params }) => {
        detailRequests.push(new URL(request.url))
        const detail = details[Number(params.noradId)]
        if (!detail) {
          return HttpResponse.json(
            { error: { code: 'not_found', message: 'satellite not found' } },
            { status: 404 },
          )
        }
        return HttpResponse.json(detail)
      }),
      http.get('/api/v1/satellites/:noradId/passes', ({ request, params }) => {
        passRequests.push(new URL(request.url))
        const noradId = Number(params.noradId)
        const pass = noradId === 43017 ? noaaPass : makePass()
        return HttpResponse.json(
          makePassesResponse([pass], { norad_cat_id: noradId }),
        )
      }),
    )

    const onClose = vi.fn()
    const { rerender } = renderWithProviders(
      <SatelliteDetailDrawer noradId={25544} onClose={onClose} />,
      { route: '/open-data/satellites?sat=25544' },
    )

    await screen.findByRole('heading', { name: 'ISS' })
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))
    const issTable = await screen.findByTestId('satellite-passes-table')
    expect(issTable).toHaveTextContent(formatPassDateTime(makePass().aos_at))

    // Load the second satellite once, then submit its passes.
    rerender(<SatelliteDetailDrawer noradId={43017} onClose={onClose} />)
    await screen.findByRole('heading', { name: 'NOAA 20' })
    await user.click(screen.getByRole('button', { name: 'Oblicz przeloty' }))
    const noaaTable = await screen.findByTestId('satellite-passes-table')
    expect(noaaTable).toHaveTextContent(formatPassDateTime(noaaPass.aos_at))

    // Switching back to ISS uses the cached detail in place; the previous
    // satellite's submitted passes must not leak into the new panel.
    rerender(<SatelliteDetailDrawer noradId={25544} onClose={onClose} />)
    expect(
      await screen.findByRole('heading', { name: 'ISS' }),
    ).toBeInTheDocument()
    const panel = screen.getByTestId('satellite-passes-panel')
    expect(panel).toHaveTextContent('Wybierz obserwatora')
    expect(panel).not.toHaveTextContent(
      formatPassDateTime(noaaPass.aos_at),
    )
    expect(
      within(panel).queryByTestId('satellite-passes-table'),
    ).not.toBeInTheDocument()
  })

  it('shows a not-found state for an unknown NORAD id and a retry for detail errors', async () => {
    let calls = 0
    server.use(
      http.get('/api/v1/satellites/:noradId', ({ request }) => {
        detailRequests.push(new URL(request.url))
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'boom' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeDetail())
      }),
    )

    renderDrawer()

    const drawer = await screen.findByTestId('satellite-detail-drawer')
    const alert = await within(drawer).findByRole('alert')
    expect(alert).toHaveTextContent(/błąd serwera/i)
    await userEvent.click(
      within(drawer).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await within(drawer).findByRole('heading', { name: 'ISS' }),
    ).toBeInTheDocument()
    expect(calls).toBe(2)
  })

  it('shows a Polish not-found message when the satellite does not exist', async () => {
    server.use(
      http.get('/api/v1/satellites/:noradId', ({ request }) => {
        detailRequests.push(new URL(request.url))
        return HttpResponse.json(
          { error: { code: 'not_found', message: 'satellite not found' } },
          { status: 404 },
        )
      }),
    )

    renderDrawer(99999)

    expect(
      await screen.findByText('Nie znaleziono satelity'),
    ).toBeInTheDocument()
  })

  it('exports the current observer window as an .ics download and reports errors', async () => {
    const user = userEvent.setup()
    server.use(detailHandler(), passesHandler())
    const createObjectURL = vi.fn(() => 'blob:ics')
    const revokeObjectURL = vi.fn()
    Object.defineProperty(URL, 'createObjectURL', {
      configurable: true,
      writable: true,
      value: createObjectURL,
    })
    Object.defineProperty(URL, 'revokeObjectURL', {
      configurable: true,
      writable: true,
      value: revokeObjectURL,
    })
    const clickSpy = vi
      .spyOn(HTMLAnchorElement.prototype, 'click')
      .mockImplementation(() => {})

    renderDrawer()

    const panel = await screen.findByTestId('satellite-passes-panel')
    const lat = screen.getByLabelText('Szerokość geograficzna')
    const lon = screen.getByLabelText('Długość geograficzna')
    const hours = screen.getByLabelText('Liczba godzin')
    const elevation = screen.getByLabelText('Minimalna elewacja (°)')

    await user.clear(lat)
    await user.type(lat, '91')
    await user.click(
      within(panel).getByRole('button', { name: 'Eksportuj .ics' }),
    )
    expect(
      within(panel).getByText(SATELLITE_LAT_ERROR),
    ).toBeInTheDocument()
    expect(apiDownloadMock).not.toHaveBeenCalled()

    await user.clear(lat)
    await user.type(lat, '50.0614')
    await user.clear(lon)
    await user.type(lon, '19.945')
    await user.clear(hours)
    await user.type(hours, '12')
    await user.clear(elevation)
    await user.type(elevation, '15')

    apiDownloadMock.mockResolvedValueOnce({
      blob: new Blob(['BEGIN:VCALENDAR']),
      filename: 'rf-passes-25544-20261214.ics',
    })
    await user.click(
      within(panel).getByRole('button', { name: 'Eksportuj .ics' }),
    )

    await waitFor(() => expect(apiDownloadMock).toHaveBeenCalledTimes(1))
    expect(apiDownloadMock).toHaveBeenCalledWith(
      '/api/v1/satellites/25544/passes.ics',
      { lat: 50.0614, lon: 19.945, hours: 12, min_elevation_deg: 15 },
      { accept: 'text/calendar' },
    )
    await waitFor(() =>
      expect(toast.success).toHaveBeenCalledWith(
        'Wyeksportowano plik .ics.',
      ),
    )
    expect(createObjectURL).toHaveBeenCalledTimes(1)
    expect(clickSpy).toHaveBeenCalledTimes(1)
    expect(revokeObjectURL).toHaveBeenCalledTimes(1)

    apiDownloadMock.mockRejectedValueOnce(
      new Error('raw English failure'),
    )
    await user.click(
      within(panel).getByRole('button', { name: 'Eksportuj .ics' }),
    )
    await waitFor(() =>
      expect(toast.error).toHaveBeenCalledWith(
        'Nie udało się wyeksportować plików .ics.',
      ),
    )
    expect(
      screen.queryByText(/raw English failure/i),
    ).not.toBeInTheDocument()

    clickSpy.mockRestore()
  })

  it('opens the satellite reminder dialog prefilled with the current observer', async () => {
    const user = userEvent.setup()
    server.use(detailHandler(), passesHandler())

    renderDrawer()

    await screen.findByTestId('satellite-passes-panel')
    const lat = screen.getByLabelText('Szerokość geograficzna')
    const lon = screen.getByLabelText('Długość geograficzna')
    await user.clear(lat)
    await user.type(lat, '50.0614')
    await user.clear(lon)
    await user.type(lon, '19.945')

    await user.click(
      screen.getByRole('button', { name: 'Przypomnij o przelotach' }),
    )
    const dialog = await screen.findByRole('dialog', {
      name: 'Nowy watchdog',
    })
    expect(
      within(dialog).getByTestId('watchdog-satellite-target'),
    ).toHaveTextContent('ISS · NORAD 25544')
    expect(
      within(dialog).getByLabelText('Szerokość geograficzna obserwatora'),
    ).toHaveValue('50.0614')
    expect(
      within(dialog).getByLabelText('Długość geograficzna obserwatora'),
    ).toHaveValue('19.945')
    expect(
      within(dialog).queryByRole('checkbox', { name: 'Obszar' }),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).getByRole('combobox', { name: 'Tryb celu' }),
    ).toHaveTextContent('Przelot satelity')

    await user.click(
      within(dialog).getByRole('button', { name: 'Anuluj' }),
    )
    expect(
      screen.queryByRole('dialog', { name: 'Nowy watchdog' }),
    ).not.toBeInTheDocument()
  })
})
