import { act, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { toast } from 'sonner'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { getRenderedMapUi, renderWithProviders } from '@/test/render'
import type { ChannelSummary, StationDetail } from '@/types/api'

import { StationComparePanel } from './StationComparePanel'

vi.mock('sonner', () => ({
  toast: {
    success: vi.fn(),
    error: vi.fn(),
  },
}))

function makeChannel(
  overrides: Partial<ChannelSummary> = {},
): ChannelSummary {
  return {
    channel_key: 'chan-a',
    freq_tx_hz: 145_500_000,
    freq_rx_hz: 145_500_000,
    bandwidth_hz: 12_500,
    emission_code: '16K0F3E',
    modulation: 'FM',
    is_digital: false,
    erp_dbw: 10,
    erp_watts: 10,
    eirp_dbm: 20,
    antenna_height_agl: 30,
    azimuth_deg: 0,
    elevation_deg: 0,
    antenna_gain_db: 3,
    polarization: 'V',
    channel_role: 'TX',
    status: 'ACTIVE',
    valid_from: '2026-01-01',
    valid_to: null,
    ...overrides,
  }
}

function makeDetail(
  overrides: Partial<StationDetail> = {},
): StationDetail {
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
    permit_number: 'RRL/1',
    permit_status: 'Ważne',
    operator_name: 'Operator A',
    teryt_code: '146501',
    coverage_radius_km: 5,
    point_b_location: null,
    link_group_key: null,
    link_length_km: null,
    link_bearing_deg: null,
    first_seen_snapshot: '2026-01-01',
    last_seen_snapshot: '2026-09-30',
    channels: [makeChannel()],
    sources: [],
    ...overrides,
  }
}

function detailHandler(requests?: URL[]) {
  return http.get('/api/v1/stations/:id', ({ request, params }) => {
    const url = new URL(request.url)
    requests?.push(url)
    const id = String(params.id)

    if (id === 'station-1') {
      return HttpResponse.json(
        makeDetail({ id, station_name: 'Alpha FM', operator_name: 'Operator A' }),
      )
    }

    return HttpResponse.json(
      makeDetail({
        id,
        station_name: 'Beta FM',
        operator_name: 'Operator B',
        channels: [],
      }),
    )
  })
}

beforeEach(() => {
  vi.mocked(toast.error).mockClear()
  vi.mocked(toast.success).mockClear()
})

describe('StationComparePanel', () => {
  it('fetches each selected station at the historical snapshot and renders attributes and channels', async () => {
    const requests: URL[] = []
    server.use(detailHandler(requests))

    renderWithProviders(
      <StationComparePanel open onOpenChange={vi.fn()} />,
      {
        mapUi: {
          asOf: '2026-09-30',
          compareStationIds: ['station-1', 'station-2'],
          compareStationLabels: {
            'station-1': 'Alpha FM',
            'station-2': 'Beta FM',
          },
        },
      },
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Porównanie stacji',
    })
    expect(
      await within(dialog).findByText('Tryb historyczny: dane na dzień 30.09.2026.'),
    ).toBeInTheDocument()
    expect(await within(dialog).findByText('Operator A')).toBeInTheDocument()
    expect(within(dialog).getByText('Operator B')).toBeInTheDocument()
    expect(within(dialog).getByText('chan-a')).toBeInTheDocument()
    expect(within(dialog).getByText('145,500 MHz')).toBeInTheDocument()
    expect(within(dialog).getAllByText('Brak kanałów.').length).toBeGreaterThan(
      0,
    )

    await waitFor(() => {
      expect(requests).toHaveLength(2)
      expect(requests.every((url) => url.searchParams.get('as_of') === '2026-09-30')).toBe(
        true,
      )
    })
  })

  it('keeps one failed column independent from the healthy station', async () => {
    server.use(
      http.get('/api/v1/stations/:id', ({ params }) => {
        if (String(params.id) === 'station-1') {
          return HttpResponse.json(
            { error: { code: 'server_error', message: 'boom' } },
            { status: 500 },
          )
        }

        return HttpResponse.json(
          makeDetail({
            id: 'station-2',
            station_name: 'Beta FM',
            operator_name: 'Operator B',
            channels: [],
          }),
        )
      }),
    )

    renderWithProviders(
      <StationComparePanel open onOpenChange={vi.fn()} />,
      {
        mapUi: {
          compareStationIds: ['station-1', 'station-2'],
          compareStationLabels: {
            'station-1': 'Alpha FM',
            'station-2': 'Beta FM',
          },
        },
      },
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Porównanie stacji',
    })
    expect(await within(dialog).findByText('Operator B')).toBeInTheDocument()
    expect(within(dialog).getByRole('alert')).toHaveTextContent(
      'Nie udało się pobrać stacji.',
    )
    expect(
      within(dialog).getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeInTheDocument()
  })

  it('removes a station from the comparison and clears the whole selection', async () => {
    server.use(detailHandler())
    const user = userEvent.setup()

    renderWithProviders(
      <StationComparePanel open onOpenChange={vi.fn()} />,
      {
        mapUi: {
          compareStationIds: ['station-1', 'station-2'],
          compareStationLabels: {
            'station-1': 'Alpha FM',
            'station-2': 'Beta FM',
          },
        },
      },
    )

    const dialog = await screen.findByRole('dialog', {
      name: 'Porównanie stacji',
    })
    await within(dialog).findByText('Operator A')

    await user.click(
      within(dialog).getByRole('button', {
        name: 'Usuń Alpha FM z porównania',
      }),
    )
    await waitFor(() => {
      expect(getRenderedMapUi().compareStationIds).toEqual(['station-2'])
    })
    expect(within(dialog).queryByText('Alpha FM')).not.toBeInTheDocument()
    expect(within(dialog).getByText('Beta FM')).toBeInTheDocument()

    await user.click(
      within(dialog).getByRole('button', { name: 'Wyczyść porównanie' }),
    )
    await waitFor(() => {
      expect(getRenderedMapUi().compareStationIds).toEqual([])
      expect(getRenderedMapUi().compareStationLabels).toEqual({})
    })
    expect(
      within(dialog).getByText('Brak stacji do porównania.'),
    ).toBeInTheDocument()
  })

  it('enforces the three-station comparison limit and reports it to the user', async () => {
    renderWithProviders(
      <StationComparePanel open={false} onOpenChange={vi.fn()} />,
      {
        mapUi: {
          compareStationIds: ['station-1'],
          compareStationLabels: { 'station-1': 'Alpha FM' },
        },
      },
    )

    act(() => {
      getRenderedMapUi().toggleCompareStation('station-2', 'Beta FM')
      getRenderedMapUi().toggleCompareStation('station-3', 'Gamma FM')
    })
    expect(getRenderedMapUi().compareStationIds).toEqual([
      'station-1',
      'station-2',
      'station-3',
    ])

    act(() => {
      getRenderedMapUi().toggleCompareStation('station-4', 'Delta FM')
    })
    expect(getRenderedMapUi().compareStationIds).toEqual([
      'station-1',
      'station-2',
      'station-3',
    ])
    expect(toast.error).toHaveBeenCalledWith(
      'Można porównać maksymalnie 3 stacje.',
    )
  })
})
