import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { http, HttpResponse } from 'msw'
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'

import { PreferencesProvider } from '@/features/preferences/PreferencesProvider'
import { server } from '@/test/msw'

import { ToolsPage, TOOLS_VALIDATION_MESSAGES } from './ToolsPage'
import { renderWithProviders } from '@/test/render'

let writeText: ReturnType<typeof vi.fn>

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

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

function renderTools() {
  return renderWithProviders(<ToolsPage />, { route: '/tools' })
}

async function choosePrecision(
  user: ReturnType<typeof userEvent.setup>,
  label: string,
) {
  await user.click(screen.getByRole('combobox', { name: 'Precyzja' }))
  await user.click(await screen.findByRole('option', { name: label }))
}

describe('ToolsPage', () => {
  it('renders the Polish RF toolbox heading and four client-side sections', async () => {
    renderTools()

    expect(
      await screen.findByRole('heading', { level: 1, name: 'Narzędzia' }),
    ).toBeInTheDocument()
    for (const heading of [
      'Lokator Maidenhead',
      'Współrzędne',
      'Budżet łącza',
      'Odległość i azymut',
    ]) {
      expect(
        screen.getByRole('heading', { level: 2, name: heading }),
      ).toBeInTheDocument()
    }
  })

  it('opens the help glossary from the page header', async () => {
    const user = userEvent.setup()
    renderTools()

    const trigger = await screen.findByRole('button', {
      name: 'Słowniczek pojęć',
    })
    await user.click(trigger)

    const dialog = await screen.findByRole('dialog', {
      name: 'Pomoc i skróty',
    })
    expect(
      within(dialog).getByRole('tab', { name: 'Słowniczek' }),
    ).toHaveAttribute('aria-selected', 'true')
    expect(
      within(dialog).getByRole('searchbox', { name: 'Szukaj w słowniczku' }),
    ).toBeInTheDocument()

    await user.click(within(dialog).getByRole('button', { name: 'Zamknij' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    await waitFor(() => {
      expect(trigger).toHaveFocus()
    })
  })

  it('converts Warsaw coordinates to Maidenhead with precision, copy, and map link', async () => {
    const user = userEvent.setup()
    installClipboard()
    renderTools()

    expect(screen.getByTestId('tools-locator-output')).toHaveTextContent(
      'KO02mf',
    )
    const mapLink = screen.getByRole('link', { name: 'Pokaż na mapie' })
    expect(mapLink).toHaveAttribute(
      'href',
      '/map?lat=52.2297&lon=21.0122&z=11',
    )

    await choosePrecision(user, '4 znaki')
    expect(screen.getByTestId('tools-locator-output')).toHaveTextContent(
      'KO02',
    )
    await choosePrecision(user, '8 znaków')
    expect(screen.getByTestId('tools-locator-output')).toHaveTextContent(
      'KO02mf15',
    )

    await user.click(screen.getByRole('button', { name: 'Kopiuj lokator' }))
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('KO02mf15')
    })
    expect(await screen.findByText('Skopiowano do schowka.')).toBeInTheDocument()

    await user.clear(screen.getByLabelText('Szerokość geograficzna'))
    await user.type(screen.getByLabelText('Szerokość geograficzna'), '95')
    expect(
      screen.getByText(
        TOOLS_VALIDATION_MESSAGES.latitude,
      ),
    ).toBeInTheDocument()
  })

  it('converts a Maidenhead locator back to the centre coordinates', async () => {
    const user = userEvent.setup()
    renderTools()

    const locatorInput = screen.getByLabelText('Lokator Maidenhead')
    await user.clear(locatorInput)
    await user.type(locatorInput, 'JO90xb')

    expect(screen.getByTestId('tools-locator-center')).toHaveTextContent(
      /50[.,]\d+/,
    )

    await user.clear(locatorInput)
    await user.type(locatorInput, 'KO0')
    expect(
      screen.getByText(TOOLS_VALIDATION_MESSAGES.locator),
    ).toBeInTheDocument()
  })

  it('converts between decimal and DMS coordinates and copies results', async () => {
    const user = userEvent.setup()
    installClipboard()
    renderTools()

    expect(screen.getByTestId('tools-coord-decimal')).toHaveTextContent(
      '52.22970, 21.01220',
    )
    expect(screen.getByTestId('tools-coord-dms')).toHaveTextContent(
      `52°13'46.9"N 21°00'43.9"E`,
    )

    await user.click(
      screen.getByRole('button', { name: 'Kopiuj współrzędne' }),
    )
    await waitFor(() => {
      expect(writeText).toHaveBeenCalledWith('52.22970, 21.01220')
    })

    const input = screen.getByLabelText('Współrzędne (dziesiętne lub DMS)')
    await user.clear(input)
    await user.type(input, `52°13'46.9"N 21°00'44.0"E`)
    expect(screen.getByTestId('tools-coord-decimal')).toHaveTextContent(
      '52.22969, 21.01222',
    )
    expect(screen.getByTestId('tools-coord-dms')).toHaveTextContent(
      `52°13'46.9"N 21°00'44.0"E`,
    )

    await user.clear(input)
    await user.type(input, 'to nie są współrzędne')
    expect(
      screen.getByText(TOOLS_VALIDATION_MESSAGES.coordinate),
    ).toBeInTheDocument()
  })

  it('updates the link budget live and classifies audibility', async () => {
    const user = userEvent.setup()
    renderTools()

    expect(screen.getByTestId('tools-link-eirp')).toHaveTextContent('52,15')
    expect(screen.getByTestId('tools-link-fspl')).toHaveTextContent('92,44')
    expect(screen.getByTestId('tools-link-received')).toHaveTextContent(
      '-40,29',
    )
    expect(screen.getByTestId('tools-link-audibility')).toHaveTextContent(
      'W zasięgu',
    )

    const sensitivity = screen.getByLabelText('Czułość (dBm)')
    await user.clear(sensitivity)
    await user.type(sensitivity, '0')
    expect(screen.getByTestId('tools-link-audibility')).toHaveTextContent(
      'Poza zasięgiem',
    )

    const distance = screen.getByLabelText('Odległość (km)')
    await user.clear(distance)
    await user.type(distance, '0')
    expect(
      screen.getByText(TOOLS_VALIDATION_MESSAGES.distance),
    ).toBeInTheDocument()

    await user.clear(distance)
    await user.type(distance, '10')
    await user.click(screen.getByRole('radio', { name: 'EIRP (dBm)' }))
    const power = screen.getByLabelText('EIRP (dBm)')
    await user.clear(power)
    await user.type(power, '52.15')
    expect(screen.getByTestId('tools-link-eirp')).toHaveTextContent('52,15')
  })

  it('computes distance and both azimuths from coordinates or locators', async () => {
    const user = userEvent.setup()
    renderTools()

    expect(screen.getByTestId('tools-distance')).toHaveTextContent(/252/)
    expect(screen.getByTestId('tools-distance')).toHaveTextContent(/km/i)
    expect(screen.getByTestId('tools-azimuth-ab')).toHaveTextContent('197,6°')
    expect(screen.getByTestId('tools-azimuth-ba')).toHaveTextContent('16,8°')
    expect(screen.getByTestId('tools-point-locators')).toHaveTextContent(
      'KO02mf',
    )

    const pointB = screen.getByLabelText('Punkt B')
    await user.clear(pointB)
    await user.type(pointB, 'JO90xb')
    expect(screen.getByTestId('tools-distance')).toHaveTextContent(/km/i)

    await user.clear(pointB)
    await user.type(pointB, 'niepoprawny punkt')
    expect(
      screen.getByText(TOOLS_VALIDATION_MESSAGES.point),
    ).toBeInTheDocument()
  })

  it('shows computed distances in miles when the preference is mi', async () => {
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

    renderWithProviders(
      <PreferencesProvider>
        <ToolsPage />
      </PreferencesProvider>,
      { route: '/tools' },
    )

    await waitFor(() => {
      expect(screen.getByTestId('tools-distance')).toHaveTextContent(
        /^\d+,\d+ mi$/,
      )
    })
    expect(screen.getByTestId('tools-distance')).not.toHaveTextContent(/km/)
  })
})
