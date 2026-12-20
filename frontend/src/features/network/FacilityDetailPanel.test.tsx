import { screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { HttpResponse, http } from 'msw'
import { useLocation } from 'react-router-dom'
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest'

import { server } from '@/test/msw'
import { renderWithProviders } from '@/test/render'

import { FacilityDetailPanel } from './FacilityDetailPanel'
import {
  FACILITY_CONTEXT_EMPTY_NOTE,
  FACILITY_ENERGY_EMPTY_NOTE,
  FACILITY_NO_ENERGY_NOTICE,
  FACILITY_OSM_GRID_NOTICE,
  FACILITY_WRI_POWER_PLANT_NOTICE,
} from './network'
import {
  makeFacility,
  makeFacilityDetail,
  makeFacilityEnergy,
} from './testFixtures'

function LocationProbe() {
  return <output data-testid="facility-location">{useLocation().search}</output>
}

function detailHandler(response: unknown = makeFacilityDetail()) {
  return http.get('/api/infra/v1/network/facilities/:id', () =>
    HttpResponse.json(response as Parameters<typeof HttpResponse.json>[0]),
  )
}

beforeAll(() => {
  Element.prototype.hasPointerCapture = () => false
  Element.prototype.setPointerCapture = () => {}
  Element.prototype.releasePointerCapture = () => {}
  Element.prototype.scrollIntoView = () => {}
})

afterEach(() => {
  vi.restoreAllMocks()
})

describe('FacilityDetailPanel', () => {
  it('renders facility summary, energy/water metrics, context, notices and attributions without raw fields or coordinates', async () => {
    const rawDetail = {
      ...makeFacilityDetail({
        facility: makeFacility({
          id: 100,
          name: 'Test Data Center A',
          lat: 52.987654,
          lon: 21.123456,
        }),
      }),
      raw: { email: 'raw@example.test', contact: '+48 500 000 000' },
      email: 'person@example.test',
      phone: '+48 500 000 001',
      notes: 'secret facility notes',
      contact: 'secret contact',
    }
    server.use(detailHandler(rawDetail))

    renderWithProviders(
      <>
        <FacilityDetailPanel />
        <LocationProbe />
      </>,
      {
        route:
          '/network?tab=facilities&country=PL&type=DATACENTER&facility=100',
      },
    )

    const dialog = await screen.findByRole('dialog')
    expect(
      await within(dialog).findByRole('heading', {
        name: 'Test Data Center A',
      }),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByRole('heading', { level: 3, name: 'Energia i woda' }),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByRole('heading', {
        level: 3,
        name: 'Kontekst energetyczny i wodny',
      }),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByRole('heading', { level: 3, name: 'Atrybucje' }),
    ).toBeInTheDocument()

    expect(within(dialog).getAllByText('Test Operator').length).toBeGreaterThan(
      0,
    )
    expect(within(dialog).getAllByText('Warszawa').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('PL').length).toBeGreaterThan(0)
    expect(within(dialog).getAllByText('Centrum danych').length).toBeGreaterThan(
      0,
    )
    expect(within(dialog).getAllByText('Aktywne').length).toBeGreaterThan(0)
    expect(
      within(dialog).getAllByText('Dokładna publiczna').length,
    ).toBeGreaterThan(0)

    const energyRows = within(dialog).getAllByTestId('facility-energy-row')
    expect(energyRows).toHaveLength(3)
    const pueRow = energyRows.find((row) =>
      row.textContent?.includes('PUE'),
    )
    expect(pueRow).toBeDefined()
    expect(within(pueRow!).getByText('1,4')).toBeInTheDocument()
    expect(
      within(pueRow!).getByText('Jednostka: współczynnik'),
    ).toBeInTheDocument()
    expect(within(pueRow!).getByText('Rok: 2024')).toBeInTheDocument()
    expect(within(pueRow!).getByText('Dane źródłowe')).toBeInTheDocument()
    expect(
      within(pueRow!).getByText('TEST_ENERGY_DISCLOSURE'),
    ).toBeInTheDocument()
    const sourceLink = within(pueRow!).getByRole('link', {
      name: /Zobacz źródło danych: PUE/,
    })
    expect(sourceLink).toHaveAttribute(
      'href',
      'https://example.test/disclosures/test-facility-pue-2024',
    )
    expect(sourceLink).toHaveAttribute('target', '_blank')
    expect(sourceLink).toHaveAttribute('rel', 'noopener noreferrer')
    expect(sourceLink.className).toContain('pointer-coarse:min-h-11')
    expect(sourceLink.className).toContain('pointer-coarse:min-w-11')

    const powerRow = energyRows.find((row) =>
      row.textContent?.includes('Moc IT'),
    )
    expect(powerRow).toBeDefined()
    expect(within(powerRow!).getByText('500 kW')).toBeInTheDocument()
    expect(
      within(powerRow!).getByText('Samodzielnie zgłoszone'),
    ).toBeInTheDocument()
    expect(
      within(powerRow!).queryByRole('link', { name: /Zobacz źródło danych/ }),
    ).not.toBeInTheDocument()

    const wueRow = energyRows.find((row) =>
      row.textContent?.includes('WUE'),
    )
    expect(wueRow).toBeDefined()
    expect(within(wueRow!).getByText('1,8 L/kWh')).toBeInTheDocument()
    expect(
      within(wueRow!).getByText('Ujawnienie operatora'),
    ).toBeInTheDocument()

    const contextRows = within(dialog).getAllByTestId('facility-context-row')
    expect(contextRows).toHaveLength(5)
    const gridRow = contextRows.find((row) =>
      row.textContent?.includes('Odległość do sieci'),
    )
    expect(gridRow).toBeDefined()
    expect(within(gridRow!).getByText('1,2 km')).toBeInTheDocument()
    expect(within(gridRow!).getByText('Rok: 2024')).toBeInTheDocument()
    expect(within(gridRow!).getByText('Wartość pochodna')).toBeInTheDocument()
    expect(within(gridRow!).getByText('OSM')).toBeInTheDocument()

    const plantRow = contextRows.find((row) =>
      row.textContent?.includes('najbliższej elektrowni'),
    )
    expect(plantRow).toBeDefined()
    expect(within(plantRow!).getByText('8,4 km')).toBeInTheDocument()
    expect(within(plantRow!).getByText('Rok: 2021')).toBeInTheDocument()
    expect(
      within(plantRow!).getByText('WRI_POWER_PLANTS'),
    ).toBeInTheDocument()

    const waterRow = contextRows.find((row) =>
      row.textContent?.includes('Ryzyko wodne'),
    )
    expect(waterRow).toBeDefined()
    expect(within(waterRow!).getByText('2,1')).toBeInTheDocument()
    expect(within(waterRow!).getByText('Jednostka: wynik')).toBeInTheDocument()
    expect(within(waterRow!).getByText('Dane źródłowe')).toBeInTheDocument()

    const solarRow = contextRows.find((row) =>
      row.textContent?.includes('fotowoltaiczny'),
    )
    expect(solarRow).toBeDefined()
    expect(
      within(solarRow!).getByText('3,2 kWh/kWp/dzień'),
    ).toBeInTheDocument()

    const windRow = contextRows.find((row) =>
      row.textContent?.includes('wiatru'),
    )
    expect(windRow).toBeDefined()
    expect(within(windRow!).getByText('420 W/m²')).toBeInTheDocument()

    const notices = within(dialog).getAllByTestId('facility-detail-notice')
    expect(notices).toHaveLength(2)
    expect(notices[0]).toHaveAttribute('role', 'note')
    expect(within(dialog).getByText(FACILITY_OSM_GRID_NOTICE)).toBeInTheDocument()
    expect(
      within(dialog).getByText(FACILITY_WRI_POWER_PLANT_NOTICE),
    ).toBeInTheDocument()

    const attributionRows = within(dialog).getAllByTestId(
      'facility-attribution-row',
    )
    expect(attributionRows).toHaveLength(7)
    const osmRow = attributionRows.find((row) =>
      row.textContent?.includes('OpenStreetMap'),
    )
    expect(osmRow).toBeDefined()
    expect(within(osmRow!).getByText('ODbL')).toBeInTheDocument()
    expect(
      within(osmRow!).getByText('© OpenStreetMap contributors'),
    ).toBeInTheDocument()
    const osmTerms = within(osmRow!).getByRole('link', {
      name: 'Warunki użycia: OpenStreetMap',
    })
    expect(osmTerms).toHaveAttribute(
      'href',
      'https://www.openstreetmap.org/copyright',
    )
    expect(osmTerms).toHaveAttribute('target', '_blank')
    expect(osmTerms).toHaveAttribute('rel', 'noopener noreferrer')

    const plantAttribution = attributionRows.find((row) =>
      row.textContent?.includes('WRI Global Power Plant Database'),
    )
    expect(plantAttribution).toBeDefined()
    expect(
      within(plantAttribution!).getByRole('link', {
        name: 'Warunki użycia: WRI Global Power Plant Database',
      }),
    ).toHaveAttribute(
      'href',
      'https://datasets.wri.org/datasets/global-power-plant-database',
    )

    const dialogText = dialog.textContent ?? ''
    const bodyText = document.body.textContent ?? ''
    for (const forbidden of [
      'raw@example.test',
      'person@example.test',
      '+48 500 000 000',
      '+48 500 000 001',
      'secret facility notes',
      'secret contact',
      '52.987654',
      '21.123456',
      'GRID_PROXIMITY',
      'POWER_PLANT_PROXIMITY',
      'WATER_RISK',
      'SOLAR_PVOUT',
      'WIND_POWER_DENSITY',
      'SELF_REPORTED',
      'OPERATOR_DISCLOSURE',
      'DERIVED',
    ]) {
      expect(dialogText).not.toContain(forbidden)
      expect(bodyText).not.toContain(forbidden)
    }
  })

  it('omits unsafe source and terms links and shows safe metadata fallbacks', async () => {
    server.use(
      detailHandler(
        makeFacilityDetail({
          energy: [
            makeFacilityEnergy({
              metric: 'PUE',
              source_url: 'javascript:alert(1)',
            }),
          ],
          context: [],
          attributions: [
            {
              source_key: 'OSM',
              license: null,
              attribution: null,
              terms_url: 'javascript:alert(1)',
            },
          ],
          notices: [],
        }),
      ),
    )

    renderWithProviders(<FacilityDetailPanel facilityId={100} />, {
      route: '/network?tab=facilities&facility=100',
    })

    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('heading', { name: 'Test Data Center A' })
    expect(
      within(dialog).queryByRole('link', { name: /Zobacz źródło danych/ }),
    ).not.toBeInTheDocument()
    expect(
      within(dialog).queryByRole('link', { name: /Warunki użycia/ }),
    ).not.toBeInTheDocument()
    expect(document.querySelector('a[href^="javascript:"]')).toBeNull()
    expect(
      within(dialog).getByText(FACILITY_CONTEXT_EMPTY_NOTE),
    ).toBeInTheDocument()
    const attribution = within(dialog).getByTestId(
      'facility-attribution-row',
    )
    expect(within(attribution).getAllByText('Brak danych').length).toBe(2)
  })

  it('shows Brak danych — nie szacujemy for empty energy and context with the backend notice', async () => {
    server.use(
      detailHandler(
        makeFacilityDetail({
          facility: makeFacility({
            id: 101,
            name: 'Test Data Center B',
            operator_name: null,
            city_id: 2,
            city_name: 'Testburg',
            country_code: 'DE',
            location_precision: 'CITY',
            net_count: null,
            ix_count: null,
            carrier_count: null,
          }),
          energy: [],
          context: [],
          attributions: [
            {
              source_key: 'PEERINGDB',
              license: 'AUP',
              attribution: 'PeeringDB',
              terms_url: 'https://www.peeringdb.com/aup',
            },
          ],
          notices: [FACILITY_NO_ENERGY_NOTICE],
        }),
      ),
    )

    renderWithProviders(<FacilityDetailPanel facilityId={101} />, {
      route: '/network?tab=facilities&facility=101',
    })

    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('heading', { name: 'Test Data Center B' })
    expect(
      within(dialog).getByText(FACILITY_ENERGY_EMPTY_NOTE),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText(FACILITY_NO_ENERGY_NOTICE),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText(FACILITY_CONTEXT_EMPTY_NOTE),
    ).toBeInTheDocument()
    expect(
      within(dialog).queryAllByTestId('facility-energy-row'),
    ).toHaveLength(0)
    expect(
      within(dialog).queryAllByTestId('facility-context-row'),
    ).toHaveLength(0)
    expect(within(dialog).queryByText('1,4')).not.toBeInTheDocument()
    expect(within(dialog).getAllByText('Brak danych').length).toBeGreaterThan(0)
  })

  it('synthesizes the no-energy notice when empty energy is not listed in notices', async () => {
    server.use(
      detailHandler(
        makeFacilityDetail({
          facility: makeFacility({
            id: 101,
            name: 'Test Data Center B',
          }),
          energy: [],
          context: [],
          attributions: [],
          notices: [],
        }),
      ),
    )

    renderWithProviders(<FacilityDetailPanel facilityId={101} />, {
      route: '/network?tab=facilities&facility=101',
    })

    const dialog = await screen.findByRole('dialog')
    await within(dialog).findByRole('heading', { name: 'Test Data Center B' })
    expect(
      within(dialog).getByText(FACILITY_ENERGY_EMPTY_NOTE),
    ).toBeInTheDocument()
    expect(
      within(dialog).getByText(FACILITY_NO_ENERGY_NOTICE),
    ).toBeInTheDocument()
    expect(
      within(dialog).getAllByTestId('facility-detail-notice').map(
        (node) => node.textContent,
      ),
    ).toContain(FACILITY_NO_ENERGY_NOTICE)
  })

  it('closes with the close button, Escape and clears only facility while preserving filters', async () => {
    const user = userEvent.setup()
    const onClose = vi.fn()
    server.use(detailHandler())
    const { unmount } = renderWithProviders(
      <>
        <FacilityDetailPanel onClose={onClose} />
        <LocationProbe />
      </>,
      {
        route:
          '/network?tab=facilities&country=PL&type=DATACENTER&page=2&facility=100',
      },
    )
    await screen.findByRole('heading', { name: 'Test Data Center A' })
    const dialog = screen.getByRole('dialog')
    expect(dialog.contains(document.activeElement)).toBe(true)

    await user.click(
      within(dialog).getByRole('button', { name: 'Zamknij panel' }),
    )
    expect(onClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('facility-location').textContent ?? '',
      )
      expect(params.get('facility')).toBeNull()
      expect(params.get('tab')).toBe('facilities')
      expect(params.get('country')).toBe('PL')
      expect(params.get('type')).toBe('DATACENTER')
      expect(params.get('page')).toBe('2')
    })
    unmount()

    const escapeClose = vi.fn()
    renderWithProviders(
      <>
        <FacilityDetailPanel onClose={escapeClose} />
        <LocationProbe />
      </>,
      {
        route: '/network?tab=facilities&q=Test&facility=100',
      },
    )
    await screen.findByRole('heading', { name: 'Test Data Center A' })
    await user.keyboard('{Escape}')
    expect(escapeClose).toHaveBeenCalledTimes(1)
    await waitFor(() => {
      const params = new URLSearchParams(
        screen.getByTestId('facility-location').textContent ?? '',
      )
      expect(params.get('facility')).toBeNull()
      expect(params.get('tab')).toBe('facilities')
      expect(params.get('q')).toBe('Test')
    })
  })

  it('renders nothing without an id and shows Polish loading, 404 and error/retry states', async () => {
    const user = userEvent.setup()
    const { unmount: unmountEmpty } = renderWithProviders(
      <FacilityDetailPanel />,
      { route: '/network?tab=facilities' },
    )
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    unmountEmpty()

    let release: (() => void) | undefined
    const pending = new Promise<void>((resolve) => {
      release = resolve
    })
    server.use(
      http.get('/api/infra/v1/network/facilities/:id', async () => {
        await pending
        return HttpResponse.json(makeFacilityDetail())
      }),
    )
    const loadingRender = renderWithProviders(
      <FacilityDetailPanel facilityId={100} />,
      { route: '/network?tab=facilities&facility=100' },
    )
    expect(
      await screen.findByRole('dialog'),
    ).toBeInTheDocument()
    await waitFor(() =>
      expect(
        document.querySelector(
          '[data-slot="loading-state"][data-variant="detail"]',
        ),
      ).not.toBeNull(),
    )
    release?.()
    expect(
      await screen.findByRole('heading', { name: 'Test Data Center A' }),
    ).toBeInTheDocument()
    loadingRender.unmount()

    server.use(
      http.get('/api/infra/v1/network/facilities/:id', () =>
        HttpResponse.json(
          { error: { code: 'not_found', message: 'facility row missing' } },
          { status: 404 },
        ),
      ),
    )
    const notFound = renderWithProviders(
      <FacilityDetailPanel facilityId={999} />,
      { route: '/network?tab=facilities&facility=999' },
    )
    expect(
      await screen.findByText('Nie znaleziono obiektu.'),
    ).toBeInTheDocument()
    expect(screen.queryByText('facility row missing')).not.toBeInTheDocument()
    notFound.unmount()

    let calls = 0
    server.use(
      http.get('/api/infra/v1/network/facilities/:id', () => {
        calls += 1
        if (calls === 1) {
          return HttpResponse.json(
            { error: { code: 'internal', message: 'raw facility failure' } },
            { status: 500 },
          )
        }
        return HttpResponse.json(makeFacilityDetail())
      }),
    )
    renderWithProviders(<FacilityDetailPanel facilityId={100} />, {
      route: '/network?tab=facilities&facility=100',
    })
    const alert = await screen.findByRole('alert')
    expect(alert).not.toHaveTextContent('raw facility failure')
    await user.click(
      within(alert).getByRole('button', { name: 'Spróbuj ponownie' }),
    )
    expect(
      await screen.findByRole('heading', { name: 'Test Data Center A' }),
    ).toBeInTheDocument()
  })
})
