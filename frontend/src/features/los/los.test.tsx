import { act, fireEvent, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import {
  LOS_BLOCKED_COLOR,
  LOS_CLEAR_COLOR,
  losLineGeoJson,
  losLineLayer,
} from '@/features/map/mapLayers'
import { AnalysisPanel } from '@/features/map/AnalysisPanel'
import { MapPage } from '@/routes/MapPage'
import { server } from '@/test/msw'
import {
  getRenderedMapUi,
  renderWithProviders,
  resetRenderedMapUi,
  seedRenderedMapUi,
} from '@/test/render'
import type {
  ChannelSummary,
  GeoPoint,
  LosResponse,
  Page,
  StationDetail,
  StationSummary,
} from '@/types/api'

import {
  initialLosFormValues,
  LosPanel,
  resolveChannelKey,
  validateLosForm,
} from './LosPanel'

const mapProps = vi.hoisted(() => ({
  current: null as null | {
    losLine: { from: GeoPoint; to: GeoPoint; clear: boolean } | null
    tool: string
    onMapPoint: (point: GeoPoint) => void
  },
}))

vi.mock('@/features/map/MapView', () => ({
  MapView: (props: {
    losLine: { from: GeoPoint; to: GeoPoint; clear: boolean } | null
    tool: string
    onMapPoint: (point: GeoPoint) => void
  }) => {
    mapProps.current = props

    return (
      <button
        type="button"
        data-testid="mock-map-point"
        onClick={() => props.onMapPoint({ lat: 51.5, lon: 20.5 })}
      >
        Mapa
      </button>
    )
  },
}))

const LOS_RESPONSE: LosResponse = {
  station_id: 'station-1',
  channel_id: 1,
  distance_km: 12.34,
  bearing_deg: 45,
  eirp_dbm: 20,
  path_loss_db: 110,
  received_power_dbm: -60,
  audibility: 'AUDIBLE',
  curvature_drop_m: 12.34,
  fresnel_radius_m: 5.4,
  los_clear: true,
}

function makeStation(
  overrides: Partial<StationSummary> = {},
): StationSummary {
  return {
    id: 'station-1',
    station_name: 'Alpha FM',
    callsign: 'SP5ABC',
    station_kind: 'FB',
    network_type: 'FM',
    source_type: 'RRL',
    status: 'ACTIVE',
    location: { lat: 52.2297, lon: 21.0122 },
    location_name: 'Warszawa',
    location_precision: 'EXACT',
    valid_to: '2027-01-01',
    data_quality: 'HIGH',
    ...overrides,
  }
}

function makeChannel(
  overrides: Partial<ChannelSummary> = {},
): ChannelSummary {
  return {
    channel_key: 'chan-a',
    freq_tx_hz: 448_687_500,
    freq_rx_hz: 448_687_500,
    bandwidth_hz: 12_500,
    emission_code: '11K0F3E',
    modulation: 'FM',
    is_digital: false,
    erp_dbw: 10,
    erp_watts: 10,
    eirp_dbm: 20,
    antenna_height_agl: 30,
    azimuth_deg: 90,
    elevation_deg: 0,
    antenna_gain_db: 3,
    polarization: 'V',
    channel_role: 'TX',
    status: 'ACTIVE',
    valid_from: '2026-01-01',
    valid_to: '2027-01-01',
    ...overrides,
  }
}

function makeDetail(
  overrides: Partial<StationDetail> = {},
): StationDetail {
  return {
    ...makeStation(),
    permit_number: null,
    permit_status: null,
    operator_name: null,
    teryt_code: null,
    coverage_radius_km: null,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: null,
    last_seen_snapshot: null,
    channels: [
      makeChannel(),
      makeChannel({
        channel_key: 'chan-rx',
        channel_role: 'RX',
        freq_tx_hz: 0,
      }),
    ],
    sources: [],
    ...overrides,
  }
}

function page<T>(items: T[], overrides: Partial<Page<T>> = {}): Page<T> {
  return {
    items,
    total: items.length,
    limit: 10,
    offset: 0,
    ...overrides,
  }
}

function stationDetailHandler(detail: StationDetail) {
  return http.get('/api/v1/stations/:id', () =>
    HttpResponse.json(detail),
  )
}

function losHandler(
  build: (url: URL) => LosResponse,
  requests?: URL[],
) {
  return http.get('/api/v1/los', ({ request }) => {
    const url = new URL(request.url)
    requests?.push(url)

    return HttpResponse.json(build(url))
  })
}

function losErrorHandler(
  status: number,
  code: string,
  message: string,
) {
  return http.get('/api/v1/los', () =>
    HttpResponse.json({ error: { code, message } }, { status }),
  )
}

function renderPanel() {
  return renderWithProviders(<LosPanel />)
}

async function submitLos() {
  const user = userEvent.setup()
  await user.click(screen.getByRole('button', { name: 'Oblicz LOS' }))
  return user
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

beforeEach(() => {
  resetRenderedMapUi()
  mapProps.current = null
})

describe('validateLosForm', () => {
  const base = initialLosFormValues({ lat: 52, lon: 21 })

  it('requires a station and a channel', () => {
    const { errors, params } = validateLosForm(base)

    expect(errors.stationId).toBe('Wybierz stację.')
    expect(errors.channelKey).toBe('Wybierz kanał.')
    expect(params).toBeNull()
  })

  it('requires a finite target point', () => {
    const { errors } = validateLosForm({
      ...base,
      stationId: 'station-1',
      channelKey: 'chan-a',
      target: { lat: Number.NaN, lon: 21 },
    })

    expect(errors.target).toBe('Wskaż punkt docelowy na mapie.')
  })

  it('rejects a missing, negative or non-numeric target height', () => {
    for (const targetHeightM of ['', '-1', 'abc']) {
      const { errors } = validateLosForm({
        ...base,
        stationId: 'station-1',
        channelKey: 'chan-a',
        targetHeightM,
      })

      expect(errors.targetHeightM).toBe(
        'Wysokość docelowa musi być liczbą nieujemną.',
      )
    }
  })

  it('builds params with the receiver defaults', () => {
    const { errors, params } = validateLosForm({
      ...base,
      stationId: 'station-1',
      channelKey: 'chan-a',
    })

    expect(errors).toEqual({})
    expect(params).toEqual({
      station_id: 'station-1',
      channel_key: 'chan-a',
      lat: 52,
      lon: 21,
      target_height_m: 2,
      sensitivity_dbm: -100,
      gain_dbi: 0,
      loss_db: 0,
    })
  })
})

describe('resolveChannelKey', () => {
  it('validates the current and store keys against a non-empty list', () => {
    expect(resolveChannelKey(['chan-a', 'chan-b'], 'chan-b', 'chan-a')).toBe(
      'chan-b',
    )
    expect(resolveChannelKey(['chan-a', 'chan-b'], 'gone', 'chan-a')).toBe(
      'chan-a',
    )
    expect(
      resolveChannelKey(['chan-a', 'chan-b'], 'gone', 'also-gone'),
    ).toBe('chan-a')
    expect(resolveChannelKey(['chan-a', 'chan-b'], '', null)).toBe('chan-a')
  })

  it('preserves the current or store key while the list is empty', () => {
    expect(resolveChannelKey([], 'chan-a', 'chan-b')).toBe('chan-a')
    expect(resolveChannelKey([], '', 'chan-b')).toBe('chan-b')
    expect(resolveChannelKey([], '', null)).toBe('')
  })
})

describe('LosPanel', () => {
  it('blocks submit until a station and channel are chosen', async () => {
    const requests: URL[] = []
    server.use(losHandler(() => LOS_RESPONSE, requests))

    renderPanel()
    await submitLos()

    expect(await screen.findByText('Wybierz stację.')).toBeInTheDocument()
    expect(screen.getByText('Wybierz kanał.')).toBeInTheDocument()

    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 50))
    })

    expect(requests).toHaveLength(0)
  })

  it('shows no false loading messages initially or after an invalid submit', async () => {
    renderPanel()

    expect(
      screen.getByText('Wybierz stację, kanał i punkt docelowy.'),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('Szukanie stacji…'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByText('Obliczanie LOS…'),
    ).not.toBeInTheDocument()
    expect(screen.queryByRole('status', { name: 'Ładowanie…' })).not.toBeInTheDocument()

    await submitLos()

    expect(await screen.findByText('Wybierz stację.')).toBeInTheDocument()
    expect(
      screen.queryByText('Szukanie stacji…'),
    ).not.toBeInTheDocument()
    expect(
      screen.queryByText('Obliczanie LOS…'),
    ).not.toBeInTheDocument()
  })

  it('submits with Enter and focuses the first invalid field', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE, requests),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    const user = userEvent.setup()
    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    const height = screen.getByLabelText('Wysokość docelowa (m)')
    fireEvent.change(height, { target: { value: '-1' } })
    height.focus()
    await user.keyboard('{Enter}')

    expect(
      await screen.findByText(
        'Wysokość docelowa musi być liczbą nieujemną.',
      ),
    ).toBeInTheDocument()
    expect(height).toHaveFocus()
    expect(height).toHaveAttribute('aria-invalid', 'true')
    expect(requests).toHaveLength(0)
  })

  it('focuses the station search when station is the first invalid field', async () => {
    renderPanel()

    await submitLos()

    expect(screen.getByLabelText('Szukaj stacji')).toHaveFocus()
  })

  it('searches stations and loads the chosen station channels', async () => {
    const requests: URL[] = []
    server.use(
      http.get('/api/v1/stations', ({ request }) => {
        const url = new URL(request.url)
        requests.push(url)

        return HttpResponse.json(page([makeStation()]))
      }),
      stationDetailHandler(makeDetail()),
    )

    const user = userEvent.setup()
    renderPanel()

    await user.type(screen.getByLabelText('Szukaj stacji'), 'Alpha')

    const option = await screen.findByRole(
      'button',
      { name: /Alpha FM/ },
      { timeout: 1500 },
    )

    expect(requests.at(-1)?.searchParams.get('q')).toBe('Alpha')
    expect(requests.at(-1)?.searchParams.get('limit')).toBe('10')

    await user.click(option)

    expect(getRenderedMapUi().losStationId).toBe('station-1')
    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    // Only TX/LINK/BROADCAST channels are offered.
    await user.click(screen.getByLabelText('Kanał'))
    const options = await screen.findAllByRole('option')
    const optionTexts = options.map((item) => item.textContent ?? '')
    expect(optionTexts.some((text) => text.includes('chan-rx'))).toBe(false)
    expect(
      optionTexts.some(
        (text) => text.includes('chan-a') && text.includes('Nadawcza'),
      ),
    ).toBe(true)
    await user.keyboard('{Escape}')
    await waitFor(() => {
      expect(screen.queryByRole('listbox')).not.toBeInTheDocument()
    })
  })

  it('reads the station and channel chosen in the station detail', async () => {
    server.use(stationDetailHandler(makeDetail()))
    seedRenderedMapUi({
      panel: 'los',
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
    })

    renderWithProviders(<AnalysisPanel open onOpenChange={() => {}} />)

    expect(await screen.findByText('Alpha FM')).toBeInTheDocument()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })
  })

  it('sends station, channel, target, height, receiver values and as_of', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE, requests),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
      asOf: '2026-09-30',
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    fireEvent.change(screen.getByLabelText('Wysokość docelowa (m)'), {
      target: { value: '10' },
    })
    fireEvent.change(screen.getByLabelText('Czułość (dBm)'), {
      target: { value: '-95' },
    })
    fireEvent.change(screen.getByLabelText('Zysk (dBi)'), {
      target: { value: '2.5' },
    })
    fireEvent.change(screen.getByLabelText('Straty (dB)'), {
      target: { value: '1.5' },
    })

    await submitLos()

    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })

    const params = requests[0]!.searchParams
    expect(params.get('station_id')).toBe('station-1')
    expect(params.get('channel_key')).toBe('chan-a')
    expect(params.get('lat')).toBe('52.1')
    expect(params.get('lon')).toBe('21.3')
    expect(params.get('target_height_m')).toBe('10')
    expect(params.get('sensitivity_dbm')).toBe('-95')
    expect(params.get('gain_dbi')).toBe('2.5')
    expect(params.get('loss_db')).toBe('1.5')
    expect(params.get('as_of')).toBe('2026-09-30')
  })

  it('renders a clear result with formatted values', async () => {
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await submitLos()

    expect(await screen.findByText('LOS: czysty')).toBeInTheDocument()
    expect(screen.getByText('W zasięgu')).toBeInTheDocument()
    expect(screen.getByText('12,3 km')).toBeInTheDocument()
    expect(screen.getByText('45,0°')).toBeInTheDocument()
    expect(screen.getByText('20,0 dBm')).toBeInTheDocument()
    expect(screen.getByText('110,0 dB')).toBeInTheDocument()
    expect(screen.getByText('-60,0 dBm')).toBeInTheDocument()
    expect(screen.getByText('12,3 m')).toBeInTheDocument()
    expect(screen.getByText('5,4 m')).toBeInTheDocument()
  })

  it('renders a blocked result', async () => {
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => ({ ...LOS_RESPONSE, los_clear: false })),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await submitLos()

    expect(
      await screen.findByText('LOS: zablokowany'),
    ).toBeInTheDocument()
  })

  it('shows a translated error when the station has no location', async () => {
    server.use(
      stationDetailHandler(makeDetail()),
      losErrorHandler(422, 'unprocessable', 'station has no location'),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await submitLos()

    expect(
      await screen.findByText(
        'Nieprawidłowe dane. Popraw zaznaczone pola.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('station has no location'),
    ).not.toBeInTheDocument()
  })

  it('shows a translated error when the channel has no transmit power', async () => {
    server.use(
      stationDetailHandler(makeDetail()),
      losErrorHandler(
        422,
        'unprocessable',
        'channel has no transmit power',
      ),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await submitLos()

    expect(
      await screen.findByText(
        'Nieprawidłowe dane. Popraw zaznaczone pola.',
      ),
    ).toBeInTheDocument()
    expect(
      screen.queryByText('channel has no transmit power'),
    ).not.toBeInTheDocument()
  })

  it('shows a not-found message for an unknown station or channel', async () => {
    server.use(
      stationDetailHandler(makeDetail()),
      losErrorHandler(404, 'not_found', 'station or channel not found'),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 52.1, lon: 21.3 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await submitLos()

    expect(
      await screen.findByText('Nie znaleziono stacji lub kanału.'),
    ).toBeInTheDocument()
  })

  it('accepts keyboard target coordinates as an alternative to map picking', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE, requests),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 50.1, lon: 19.9 },
    })

    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    fireEvent.change(screen.getByLabelText('Szerokość docelowa'), {
      target: { value: '51.25' },
    })
    fireEvent.change(screen.getByLabelText('Długość docelowa'), {
      target: { value: '20.75' },
    })
    expect(screen.getByText('51.2500, 20.7500')).toBeInTheDocument()

    await submitLos()
    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })
    expect(requests[0]!.searchParams.get('lat')).toBe('51.25')
    expect(requests[0]!.searchParams.get('lon')).toBe('20.75')
  })

  it('focuses the latitude field when target coordinates are invalid', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE, requests),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      losTarget: { lat: 50.1, lon: 19.9 },
    })

    const user = userEvent.setup()
    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    const latInput = screen.getByLabelText('Szerokość docelowa')
    fireEvent.change(latInput, { target: { value: '' } })
    latInput.focus()
    await user.keyboard('{Enter}')

    expect(
      await screen.findByText('Wskaż punkt docelowy na mapie.'),
    ).toBeInTheDocument()
    expect(latInput).toHaveFocus()
    expect(latInput).toHaveAttribute('aria-invalid', 'true')
    expect(requests).toHaveLength(0)
  })

  it('arms the LOS tool and submits the point picked on the map', async () => {
    const requests: URL[] = []
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => LOS_RESPONSE, requests),
    )
    seedRenderedMapUi({
      losStationId: 'station-1',
      losChannelKey: 'chan-a',
      mapView: { lat: 50.1, lon: 19.9, zoom: 6, bbox: '' },
    })

    const user = userEvent.setup()
    renderPanel()
    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    expect(screen.getByText('50.1000, 19.9000')).toBeInTheDocument()

    await user.click(
      screen.getByRole('button', { name: 'Wskaż na mapie' }),
    )
    expect(getRenderedMapUi().mapTool).toBe('los')

    act(() => {
      getRenderedMapUi().setLosTarget({ lat: 51.25, lon: 20.75 })
    })

    expect(screen.getByText('51.2500, 20.7500')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Oblicz LOS' }))

    await waitFor(() => {
      expect(requests).toHaveLength(1)
    })

    expect(requests[0]!.searchParams.get('lat')).toBe('51.25')
    expect(requests[0]!.searchParams.get('lon')).toBe('20.75')
  })
})

describe('LOS map overlay', () => {
  it('maps clear to green and blocked to red', () => {
    expect(LOS_CLEAR_COLOR).toBe('#22c55e')
    expect(LOS_BLOCKED_COLOR).toBe('#ef4444')

    const layer = losLineLayer() as {
      paint?: Record<string, unknown>
    }
    expect(layer.paint?.['line-color']).toEqual([
      'case',
      ['get', 'clear'],
      LOS_CLEAR_COLOR,
      LOS_BLOCKED_COLOR,
    ])

    const geo = losLineGeoJson({
      from: { lat: 52.1, lon: 21.1 },
      to: { lat: 52.3, lon: 21.4 },
      clear: false,
    })

    expect(geo.features[0]?.properties).toEqual({ clear: false })
    expect(geo.features[0]?.geometry).toMatchObject({
      type: 'LineString',
      coordinates: [
        [21.1, 52.1],
        [21.4, 52.3],
      ],
    })
    expect(geo.features[1]?.geometry).toMatchObject({
      type: 'Point',
      coordinates: [21.4, 52.3],
    })
  })

  it('draws the clear and blocked results on the map', async () => {
    let clear = true
    server.use(
      stationDetailHandler(makeDetail()),
      losHandler(() => ({ ...LOS_RESPONSE, los_clear: clear })),
    )
    const user = userEvent.setup()
    renderWithProviders(
      <MapPage
        initialState={{
          losStationId: 'station-1',
          losChannelKey: 'chan-a',
          losTarget: { lat: 52.1, lon: 21.3 },
        }}
      />,
      { route: '/map?panel=los' },
    )

    await waitFor(() => {
      expect(screen.getByLabelText('Kanał')).toHaveTextContent('chan-a')
    })

    await user.click(screen.getByRole('button', { name: 'Oblicz LOS' }))

    await waitFor(() => {
      expect(mapProps.current?.losLine).toEqual({
        from: { lat: 52.2297, lon: 21.0122 },
        to: { lat: 52.1, lon: 21.3 },
        clear: true,
      })
    })

    clear = false
    fireEvent.change(screen.getByLabelText('Wysokość docelowa (m)'), {
      target: { value: '3' },
    })

    await user.click(screen.getByRole('button', { name: 'Oblicz LOS' }))

    await waitFor(() => {
      expect(mapProps.current?.losLine).toEqual({
        from: { lat: 52.2297, lon: 21.0122 },
        to: { lat: 52.1, lon: 21.3 },
        clear: false,
      })
    })
  })

  it('sets the LOS target and resets the tool after a map click', async () => {
    const user = userEvent.setup()
    renderWithProviders(<MapPage />)

    await user.click(screen.getByRole('button', { name: 'Linia LOS' }))
    expect(mapProps.current?.tool).toBe('los')

    fireEvent.click(screen.getByTestId('mock-map-point'))

    await waitFor(() => {
      expect(screen.getByLabelText('Szerokość docelowa')).toHaveValue(51.5)
      expect(screen.getByLabelText('Długość docelowa')).toHaveValue(20.5)
    })
    expect(mapProps.current?.tool).toBe('none')
  })
})
