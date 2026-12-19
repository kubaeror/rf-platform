import { fireEvent, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import type { ReactNode } from 'react'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { server } from '@/test/msw'
import { getRenderedMapUi, renderWithProviders } from '@/test/render'
import type { GeoPoint } from '@/types/api'

import { MeasurePanel } from './MeasurePanel'

const WARSAW: GeoPoint = { lat: 52.2297, lon: 21.0122 }
const KRAKOW: GeoPoint = { lat: 50.0647, lon: 19.945 }

let writeText: ReturnType<typeof vi.fn>

function LocationProbe() {
  const location = useLocation()
  return (
    <div data-testid="location-probe">
      {location.pathname + location.search}
    </div>
  )
}

function installClipboard() {
  writeText = vi.fn(async () => undefined)
  Object.defineProperty(navigator, 'clipboard', {
    configurable: true,
    value: { writeText },
  })
}

beforeEach(() => {
  writeText = vi.fn(async () => undefined)
})

afterEach(() => {
  Reflect.deleteProperty(navigator, 'clipboard')
  vi.restoreAllMocks()
})

function renderMeasure(
  state: {
    mapTool?: 'measure' | 'none'
    measure?: {
      mode: 'distance' | 'radius'
      points: GeoPoint[]
      radiusKm: number | null
    } | null
  },
  extra?: ReactNode,
) {
  return renderWithProviders(
    <>
      <MeasurePanel />
      {extra}
    </>,
    {
      route: '/map',
      mapUi: {
        mapTool: state.mapTool ?? 'measure',
        measure:
          state.measure === undefined
            ? { mode: 'distance', points: [], radiusKm: null }
            : state.measure,
      },
    },
  )
}

describe('MeasurePanel', () => {
  it('shows distance, both azimuths, coordinates and Maidenhead locators', async () => {
    renderMeasure({
      measure: {
        mode: 'distance',
        points: [WARSAW, KRAKOW],
        radiusKm: null,
      },
    })

    const panel = screen.getByTestId('measure-panel')
    expect(panel).toBeInTheDocument()
    expect(screen.getByTestId('measure-distance')).toHaveTextContent(/252/)
    expect(screen.getByTestId('measure-distance')).toHaveTextContent(/km/i)
    expect(screen.getByTestId('measure-azimuth-ab')).toHaveTextContent('197,6°')
    expect(screen.getByTestId('measure-azimuth-ba')).toHaveTextContent('16,8°')
    expect(panel).toHaveTextContent('KO02mf')
    expect(panel).toHaveTextContent('JO90xb')
    expect(screen.getByTestId('measure-point-a')).toHaveTextContent(
      '52.22970, 21.01220',
    )
    expect(screen.getByTestId('measure-point-b')).toHaveTextContent(
      '50.06470, 19.94500',
    )
  })

  it('prompts for the next point while measuring', () => {
    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })

    expect(screen.getByTestId('measure-panel')).toHaveTextContent(
      /punkt B/i,
    )
    expect(screen.queryByTestId('measure-distance')).not.toBeInTheDocument()
  })

  it('copies the measured coordinates and clears the measurement on Wyczyść', async () => {
    const user = userEvent.setup()
    installClipboard()
    renderMeasure({
      measure: {
        mode: 'distance',
        points: [WARSAW, KRAKOW],
        radiusKm: null,
      },
    })

    await user.click(
      screen.getByRole('button', { name: 'Skopiuj współrzędne' }),
    )
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledTimes(1)
    })
    const copied = writeText.mock.calls[0]?.[0] as string
    expect(copied).toContain('52.22970')
    expect(copied).toContain('50.06470')
    expect(await screen.findByText('Skopiowano do schowka.')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Wyczyść' }))
    await waitFor(() => {
      expect(getRenderedMapUi().measure).toBeNull()
      expect(getRenderedMapUi().mapTool).toBe('none')
    })
    expect(screen.queryByTestId('measure-panel')).not.toBeInTheDocument()
  })

  it('clears the measurement and disarms the tool on Escape', () => {
    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })

    fireEvent.keyDown(window, { key: 'Escape' })

    expect(getRenderedMapUi().measure).toBeNull()
    expect(getRenderedMapUi().mapTool).toBe('none')
  })

  it('does not clear when Escape closes an open modal sheet or dialog', () => {
    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })

    for (const [slot, state] of [
      ['sheet-content', 'open'],
      ['dialog-content', 'open'],
      ['alert-dialog-content', 'open'],
    ] as const) {
      const modal = document.createElement('div')
      modal.dataset.slot = slot
      modal.dataset.state = state
      document.body.appendChild(modal)
      try {
        fireEvent.keyDown(window, { key: 'Escape' })
        expect(getRenderedMapUi().measure).not.toBeNull()
      } finally {
        modal.remove()
      }
    }

    // A closed modal must not shield the measurement from bare Escape.
    const closed = document.createElement('div')
    closed.dataset.slot = 'dialog-content'
    closed.dataset.state = 'closed'
    document.body.appendChild(closed)
    try {
      fireEvent.keyDown(window, { key: 'Escape' })
      expect(getRenderedMapUi().measure).toBeNull()
    } finally {
      closed.remove()
    }
  })

  it('ignores Escape already handled by another surface', () => {
    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })

    const event = new KeyboardEvent('keydown', {
      key: 'Escape',
      cancelable: true,
    })
    event.preventDefault()
    window.dispatchEvent(event)

    expect(getRenderedMapUi().measure).not.toBeNull()
  })

  it('switches between distance and radius modes', async () => {
    const user = userEvent.setup()
    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })

    await user.click(screen.getByRole('radio', { name: 'Promień' }))

    expect(getRenderedMapUi().measure).toEqual({
      mode: 'radius',
      points: [],
      radiusKm: null,
    })
    expect(screen.getByTestId('measure-panel')).toHaveTextContent(
      /środek okręgu/i,
    )
  })

  it('shows and edits the radius, then feeds the scanner and watchdog flows', async () => {
    const user = userEvent.setup()
    renderMeasure(
      {
        measure: {
          mode: 'radius',
          points: [WARSAW],
          radiusKm: 25,
        },
      },
      <LocationProbe />,
    )

    expect(screen.getByTestId('measure-radius-value')).toHaveTextContent(
      /25[.,]0 km/,
    )

    const radiusInput = screen.getByLabelText('Promień (km)')
    fireEvent.change(radiusInput, { target: { value: '30' } })
    expect(getRenderedMapUi().measure?.radiusKm).toBe(30)

    const slider = screen.getByRole('slider', {
      name: 'Regulacja promienia',
    })
    fireEvent.change(slider, { target: { value: '40' } })
    expect(getRenderedMapUi().measure?.radiusKm).toBe(40)

    await user.click(screen.getByRole('button', { name: 'Nowy watchdog' }))
    expect(screen.getByTestId('location-probe')).toHaveTextContent(
      '/watchdogs?new=1&lat=52.2297&lon=21.0122&radius_m=40000',
    )
  })

  it('shows external context links for the active measurement point', () => {
    const { unmount } = renderMeasure({
      measure: {
        mode: 'distance',
        points: [WARSAW, KRAKOW],
        radiusKm: null,
      },
    })

    const section = screen.getByTestId('context-links')
    expect(
      screen.getByRole('heading', { level: 3, name: 'Linki zewnętrzne' }),
    ).toBeInTheDocument()
    expect(
      within(section).getByRole('link', {
        name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
      }),
    ).toHaveAttribute(
      'href',
      'https://gpsjam.org/?lat=50.06470&lon=19.94500&z=10',
    )
    expect(
      within(section).getAllByRole('link').every((link) => {
        return (
          link.getAttribute('target') === '_blank' &&
          link.getAttribute('rel') === 'noopener noreferrer'
        )
      }),
    ).toBe(true)
    unmount()

    renderMeasure({
      measure: { mode: 'distance', points: [WARSAW], radiusKm: null },
    })
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
    unmount()

    renderMeasure({
      measure: { mode: 'distance', points: [], radiusKm: null },
    })
    expect(screen.queryByTestId('context-links')).not.toBeInTheDocument()
  })

  it('formats measured distance and radius in miles when the preference is mi', async () => {
    server.use(
      http.get('/api/v1/me/preferences', () =>
        HttpResponse.json({
          toast_enabled: true,
          sound_enabled: false,
          default_map_query: null,
          frequency_unit: 'auto',
          distance_unit: 'mi',
          updated_at: '2026-12-14T12:00:00Z',
        }),
      ),
    )

    const { unmount } = renderWithProviders(
      <PreferencesProvider>
        <MeasurePanel />
      </PreferencesProvider>,
      {
        route: '/map',
        mapUi: {
          mapTool: 'measure',
          measure: {
            mode: 'radius',
            points: [WARSAW],
            radiusKm: 25,
          },
        },
      },
    )

    await waitFor(() => {
      expect(screen.getByTestId('measure-radius-value')).toHaveTextContent(
        '15,5 mi',
      )
    })
    unmount()

    renderWithProviders(
      <PreferencesProvider>
        <MeasurePanel />
      </PreferencesProvider>,
      {
        route: '/map',
        mapUi: {
          mapTool: 'measure',
          measure: {
            mode: 'distance',
            points: [WARSAW, KRAKOW],
            radiusKm: null,
          },
        },
      },
    )

    await waitFor(() => {
      expect(screen.getByTestId('measure-distance')).toHaveTextContent(
        /^\d+,\d+ mi$/,
      )
    })
    expect(screen.getByTestId('measure-distance')).not.toHaveTextContent(/km/)
  })

  it('sends the measured area to the scanner', async () => {
    const user = userEvent.setup()
    renderMeasure({
      measure: {
        mode: 'radius',
        points: [WARSAW],
        radiusKm: 25,
      },
    })

    await user.click(screen.getByRole('button', { name: 'Skanuj obszar' }))

    await waitFor(() => {
      const ui = getRenderedMapUi()
      expect(ui.scanPoint).toEqual(WARSAW)
      expect(ui.scanRadiusKm).toBe(25)
      expect(ui.panel).toBe('scanner')
      expect(ui.panelOpen).toBe(true)
      expect(ui.mapTool).toBe('none')
      expect(ui.measure).toBeNull()
    })
  })
})
