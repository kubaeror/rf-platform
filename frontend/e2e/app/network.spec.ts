import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  isMobileViewport,
  prepareFixturePage,
  selectOption,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

function searchParam(page: import('@playwright/test').Page, key: string) {
  return new URL(page.url()).searchParams.get(key)
}

test.describe('network cities and infrastructure', () => {
  test('lists cities, filters by country and query, and opens and closes the city detail panel', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-page')).toBeVisible()
    await expect(
      page.getByRole('heading', { level: 2, name: 'Miasta', exact: true }),
    ).toBeVisible()

    for (const tab of ['Miasta', 'Obiekty', 'IXP', 'Analityka', 'Źródła']) {
      await expect(page.getByRole('tab', { name: tab, exact: true })).toBeVisible()
    }
    await expect(
      page.getByRole('tab', { name: 'Miasta', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')

    const rows = page.getByTestId('network-city-row')
    await expect(rows).toHaveCount(2)
    const testowoRow = rows.filter({ hasText: 'Testowo' })
    const testburgRow = rows.filter({ hasText: 'Testburg' })
    await expect(testowoRow).toContainText('PL')
    await expect(testburgRow).toContainText('DE')
    await expect(page.getByText('140 Gb/s', { exact: true }).first()).toBeVisible()
    await expect(
      page.getByText(/samodzielnie zgłaszana/).first(),
    ).toBeVisible()

    const country = page.getByLabel('Kraj (ISO2)')
    await country.fill('pl')
    await expect
      .poll(() => searchParam(page, 'country'))
      .toBe('PL')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Testowo')
    await expect(page.getByTestId('network-city-row').filter({ hasText: 'Testburg' })).toHaveCount(0)

    await country.fill('')
    await expect
      .poll(() => searchParam(page, 'country'))
      .toBeNull()
    await expect(rows).toHaveCount(2)

    const searchbox = page.getByRole('searchbox', { name: 'Szukaj miasta' })
    await searchbox.fill('Test')
    await expect
      .poll(() => searchParam(page, 'q'))
      .toBe('Test')
    await expect(rows).toHaveCount(2)
    await expect(page.getByTestId('network-city-row').filter({ hasText: 'Testowo' })).toBeVisible()
    await expect(page.getByTestId('network-city-row').filter({ hasText: 'Testburg' })).toBeVisible()

    await searchbox.fill('burg')
    await expect
      .poll(() => searchParam(page, 'q'))
      .toBe('burg')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Testburg')

    await rows.first().getByRole('button', { name: 'Szczegóły' }).click()
    await expect
      .poll(() => searchParam(page, 'city'))
      .toBe('2')
    const panel = page.getByTestId('city-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'Testburg' }),
    ).toBeVisible()
    await expect(panel).toContainText('Kraj')
    await expect(panel).toContainText('DE')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect
      .poll(() => searchParam(page, 'city'))
      .toBeNull()
    await expect
      .poll(() => searchParam(page, 'q'))
      .toBe('burg')
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('opens the city detail panel directly from a city=2 deep link', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?city=2')
    expect(searchParam(page, 'city')).toBe('2')
    const panel = page.getByTestId('city-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'Testburg', exact: true }),
    ).toBeVisible()
    await expect(panel).toContainText('DE')
    const cableLink = panel.getByRole('link', { name: 'TEST-CABLE-1' })
    await expect(cableLink).toHaveAttribute(
      'href',
      '/network?tab=routes&route=31',
    )
    await expect(panel).toContainText('Testowo')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('compares two cities in columns and clearing clears the compare parameter', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    const rows = page.getByTestId('network-city-row')
    await expect(rows).toHaveCount(2)

    await rows
      .filter({ hasText: 'Testowo' })
      .getByRole('button', { name: 'Porównaj' })
      .click()
    await expect
      .poll(() => searchParam(page, 'compare'))
      .toBe('1')
    await rows
      .filter({ hasText: 'Testburg' })
      .getByRole('button', { name: 'Porównaj' })
      .click()
    await expect
      .poll(() => searchParam(page, 'compare'))
      .toBe('1,2')

    const compare = page.getByTestId('city-compare')
    await expect(compare).toBeVisible()
    await expect(
      compare.getByRole('heading', { level: 2, name: 'Porównanie miast' }),
    ).toBeVisible()
    await expect(compare).toContainText('Testowo')
    await expect(compare).toContainText('Testburg')
    await expect(compare).toContainText('Deklarowana pojemność portów IXP (PeeringDB)')
    await expect(compare).toContainText('Porty: 2')
    await expect(compare).toContainText('samodzielnie zgłaszana')

    if (isMobileViewport(page)) {
      const cards = compare.getByTestId('city-compare-cards').locator('article')
      await expect(cards).toHaveCount(2)
      await expect(cards.filter({ hasText: 'Testowo' })).toBeVisible()
      await expect(cards.filter({ hasText: 'Testburg' })).toBeVisible()
    } else {
      const table = compare.getByRole('table', { name: 'Porównanie miast' })
      await expect(table).toBeVisible()
      await expect(
        table.getByRole('columnheader', { name: 'Testowo', exact: true }),
      ).toBeVisible()
      await expect(
        table.getByRole('columnheader', { name: 'Testburg', exact: true }),
      ).toBeVisible()
    }

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await compare
      .getByRole('link', { name: 'Wyczyść porównanie' })
      .click()
    await expect
      .poll(() => searchParam(page, 'compare'))
      .toBeNull()
    await expect(compare).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('renders facilities, IXP capacity, sources and network analytics tabs', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-city-row')).toHaveCount(2)

    await page.getByRole('tab', { name: 'Obiekty', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('facilities')
    await expect(
      page.getByRole('heading', { level: 2, name: 'Obiekty', exact: true }),
    ).toBeVisible()
    const facilityRow = page.getByTestId('network-facility-row')
    await expect(facilityRow).toHaveCount(1)
    await expect(facilityRow).toContainText('Test Data Center A')
    await expect(facilityRow).toContainText('Centrum danych')
    await expect(facilityRow).toContainText('Aktywne')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('tab', { name: 'IXP', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('ixps')
    await expect(
      page.getByRole('heading', { level: 2, name: 'IXP', exact: true }),
    ).toBeVisible()
    const ixpRow = page.getByTestId('network-ixp-row')
    await expect(ixpRow).toHaveCount(1)
    await expect(ixpRow).toContainText('TEST-IX-A')
    await expect(ixpRow).toContainText('Miasto')
    await expect(ixpRow).toContainText('140 Gb/s')
    await expect(ixpRow).toContainText('Porty: 2 (operacyjne: 1)')
    await expect(ixpRow).toContainText('100 Gb/s')
    await expect(ixpRow).toContainText('Peery RS: 1')
    await expect(
      page.getByText(/samodzielnie zgłaszana/).first(),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('tab', { name: 'Źródła', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('sources')
    await expect(
      page.getByRole('heading', { level: 2, name: 'Źródła danych', exact: true }),
    ).toBeVisible()
    const sourceRows = page.getByTestId('network-source-row')
    await expect(sourceRows).toHaveCount(40)
    const peeringRow = sourceRows.filter({ hasText: 'PEERINGDB' })
    await expect(peeringRow).toContainText('Aktywne')
    await expect(peeringRow).toContainText(
      'PeeringDB — AUP, użycie badawcze/niekomercyjne',
    )
    await expect(sourceRows.filter({ hasText: 'EUROSTAT_GISCO' })).toContainText(
      'Aktywne',
    )
    await expect(sourceRows.filter({ hasText: 'EUROSTAT_GISCO' })).toContainText(
      '© EuroGeographics for the administrative boundaries',
    )
    for (const activeKey of [
      'GEONAMES',
      'GHSL_UCDB',
      'OSM',
      'EMODNET_HA',
      'WIKIDATA',
      'WORLD_BANK_BANDWIDTH',
      'ITU_DATAHUB_BANDWIDTH',
      'MLAB_NDT',
      'OOKLA_OPEN',
    ]) {
      await expect(sourceRows.filter({ hasText: activeKey })).toContainText(
        'Aktywne',
      )
    }
    const futureRow = sourceRows.filter({ hasText: 'FUTURE_SOURCE' })
    await expect(futureRow).toContainText('Oczekuje na zgodę')
    await expect(futureRow).toContainText('Brak danych')
    const openFibreRow = sourceRows.filter({ hasText: 'OPEN_FIBRE_DATA' })
    await expect(openFibreRow).toContainText('Oczekuje na zgodę')
    await expect(openFibreRow).toContainText('Brak danych')
    await expect(openFibreRow).toContainText('Rekordy: 0')
    for (const activeOutageKey of [
      'CLOUDFLARE_RADAR',
      'OONI',
      'PCH_IXP_DIRECTORY',
    ]) {
      const row = sourceRows.filter({ hasText: activeOutageKey })
      await expect(row).toContainText('Aktywne')
      await expect(row).toContainText('Dane dostępne')
    }
    for (const pendingOutageKey of [
      'IODA',
      'IXP_TRAFFIC_OPTIONAL',
      'ISOC_PULSE',
    ]) {
      const row = sourceRows.filter({ hasText: pendingOutageKey })
      await expect(row).toContainText('Oczekuje na zgodę')
      await expect(row).toContainText('Brak danych')
      await expect(row).toContainText('Rekordy: 0')
    }
    for (const coverageKey of [
      'ARCEP_COVERAGE',
      'OFCOM_CONNECTED_NATIONS',
      'RTR_BROADBAND_ATLAS',
      'ANACOM_COVERAGE',
    ]) {
      const row = sourceRows.filter({ hasText: coverageKey })
      await expect(row).toContainText('Aktywne')
      await expect(row).toContainText('Dane dostępne')
    }
    const agcomRow = sourceRows.filter({ hasText: 'IT_AGCOM_COVERAGE' })
    await expect(agcomRow).toContainText('Wyłączone')
    await expect(agcomRow).toContainText('Brak danych')
    for (const pendingCoverageKey of [
      'EU_BROADBAND_COVERAGE',
      'EU_DESI_DIGITAL_DECADE',
      'EU_NATIONAL_COVERAGE',
    ]) {
      const row = sourceRows.filter({ hasText: pendingCoverageKey })
      await expect(row).toContainText('Oczekuje na zgodę')
      await expect(row).toContainText('Brak danych')
    }
    await expect(
      page.getByText(
        'Źródło oczekuje na weryfikację licencji — dane nie są wyświetlane.',
      ),
    ).toBeVisible()
    for (const forbidden of [
      'TeleGeography',
      'Infrapedia',
      'Submarine Networks',
      'IX-F',
    ]) {
      await expect(page.locator('body')).not.toContainText(forbidden)
    }
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('tab', { name: 'Analityka', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('analytics')
    await expect(
      page.getByRole('heading', { level: 2, name: 'Analityka sieci', exact: true }),
    ).toBeVisible()
    await expect(page.getByTestId('network-kpi-declared-ixp')).toContainText(
      '140 Gb/s',
    )
    await expect(page.getByTestId('network-kpi-operational-ixp')).toContainText(
      '100 Gb/s',
    )
    await expect(page.getByTestId('network-kpi-declared-ports')).toContainText(
      '2',
    )
    await expect(page.getByTestId('network-kpi-cities')).toContainText('2')
    const trafficClasses = page.getByTestId('network-traffic-classes')
    await expect(trafficClasses).toContainText('1–5 Gb/s')
    await expect(trafficClasses).toContainText('100+ Tb/s')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('deep link to the map enables network city and facility layers without console errors', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?layers=network-cities,network-facilities')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()
    await expect(
      page.getByRole('button', { name: /Warstwy \(aktywne: 2\)/ }),
    ).toBeVisible()

    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByRole('checkbox', { name: 'Miasta — sieć', exact: true }),
    ).toBeChecked()
    await expect(
      dialog.getByRole('checkbox', { name: 'Centra danych i obiekty', exact: true }),
    ).toBeChecked()
    await expect(
      dialog.getByRole('checkbox', {
        name: 'Granice miast / obszary miejskie',
        exact: true,
      }),
    ).not.toBeChecked()
    await expect(
      dialog.getByRole('checkbox', { name: 'Punkty wymiany (IXP)', exact: true }),
    ).not.toBeChecked()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('lists routes, applies every filter, keeps pending source empty and opens exact and approximate details', async ({
    page,
    request,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    const pendingRoutes = await request.get(
      '/api/infra/v1/network/routes?source=OPEN_FIBRE_DATA',
    )
    expect(pendingRoutes.status()).toBe(200)
    const pendingRoutesBody = await pendingRoutes.json()
    expect(pendingRoutesBody.items).toEqual([])
    expect(pendingRoutesBody.total).toBe(0)

    const allRoutes = await request.get('/api/infra/v1/network/routes')
    expect(allRoutes.status()).toBe(200)
    const allRoutesBody = await allRoutes.json()
    expect(allRoutesBody.total).toBe(3)
    expect(
      allRoutesBody.items.every((item: { source_key: string }) =>
        ['OSM', 'EMODNET_HA'].includes(item.source_key),
      ),
    ).toBe(true)

    const asOf = await request.get(
      '/api/infra/v1/network/routes?as_of=2026-01-01',
    )
    expect(asOf.status()).toBe(400)
    expect(
      ((await asOf.json()) as { error?: { message?: string } }).error
        ?.message,
    ).toBe('as_of is not supported for current data')

    await gotoFixture(page, '/network?tab=routes')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Trasy' }),
    ).toBeVisible()

    const rows = page.getByTestId('network-route-row')
    await expect(rows).toHaveCount(3)
    const cableRow = rows.filter({ hasText: 'TEST-CABLE-1' })
    const emodnetRow = rows.filter({ hasText: 'TEST-EMODNET-1' })
    const fiberRow = rows.filter({ hasText: 'Test Fiber A–B' })
    await expect(cableRow).toContainText('Kabel podmorski')
    await expect(cableRow).toContainText('Aktywny')
    await expect(cableRow).toContainText('Test Operator A, TEST-AS64500')
    await expect(emodnetRow).toContainText('W budowie')
    await expect(emodnetRow).toContainText('Przybliżona')
    await expect(emodnetRow).toContainText('Brak danych')
    await expect(fiberRow).toContainText('Światłowód lądowy')
    await expect(fiberRow).toContainText('Planowany')
    await expect(page.getByText(/OpenStreetMap \(ODbL\)/)).toBeVisible()

    await selectOption(page, 'Filtr typu trasy', 'Kabel podmorski')
    await expect
      .poll(() => searchParam(page, 'route_type'))
      .toBe('SUBMARINE_CABLE')
    await expect(rows).toHaveCount(2)
    await expect(fiberRow).toHaveCount(0)
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'route_type'))
      .toBeNull()
    await expect(rows).toHaveCount(3)

    await selectOption(page, 'Filtr statusu trasy', 'W budowie')
    await expect
      .poll(() => searchParam(page, 'route_status'))
      .toBe('UNDER_CONSTRUCTION')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('TEST-EMODNET-1')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'route_status'))
      .toBeNull()
    await expect(rows).toHaveCount(3)

    const country = page.getByLabel('Kraj (ISO2)')
    await country.fill('de')
    await expect.poll(() => searchParam(page, 'country')).toBe('DE')
    await expect(rows).toHaveCount(2)
    await expect(fiberRow).toHaveCount(0)
    await country.fill('')
    await expect.poll(() => searchParam(page, 'country')).toBeNull()
    await expect(rows).toHaveCount(3)

    const owner = page.getByLabel('Właściciel')
    await owner.fill('TEST-AS64500')
    await expect.poll(() => searchParam(page, 'owner')).toBe('TEST-AS64500')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('TEST-CABLE-1')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'owner')).toBeNull()
    await expect(rows).toHaveCount(3)

    const year = page.getByLabel('Rok')
    await year.fill('2024')
    await expect.poll(() => searchParam(page, 'year')).toBe('2024')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('TEST-EMODNET-1')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'year')).toBeNull()
    await expect(rows).toHaveCount(3)

    await selectOption(page, 'Filtr połączeń transgranicznych', 'Nie')
    await expect
      .poll(() => searchParam(page, 'cross_border'))
      .toBe('false')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Test Fiber A–B')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'cross_border'))
      .toBeNull()
    await expect(rows).toHaveCount(3)

    await cableRow.getByRole('button', { name: 'Szczegóły' }).click()
    await expect.poll(() => searchParam(page, 'route')).toBe('31')
    const cablePanel = page.getByTestId('route-detail-panel')
    await expect(cablePanel).toBeVisible()
    await expect(
      cablePanel.getByRole('heading', { name: 'TEST-CABLE-1' }),
    ).toBeVisible()
    await expect(cablePanel).toContainText('123,4 km')
    await expect(cablePanel).toContainText('1,2 Gb/s')
    await expect(cablePanel).toContainText('48')
    await expect(cablePanel).toContainText('Dokładna publiczna')
    await expect(cablePanel).toContainText('Miasto')
    await expect(cablePanel).toContainText('TEST-AS64500')
    await expect(
      cablePanel.getByRole('link', { name: 'Warunki użycia źródła' }),
    ).toHaveAttribute('href', 'https://www.openstreetmap.org/copyright')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await cablePanel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(cablePanel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'route')).toBeNull()
    await expect.poll(() => searchParam(page, 'tab')).toBe('routes')

    await emodnetRow.getByRole('button', { name: 'Szczegóły' }).click()
    await expect.poll(() => searchParam(page, 'route')).toBe('32')
    const approxPanel = page.getByTestId('route-detail-panel')
    await expect(approxPanel).toBeVisible()
    await expect(
      approxPanel.getByRole('heading', { name: 'TEST-EMODNET-1' }),
    ).toBeVisible()
    await expect(
      approxPanel
        .getByRole('note')
        .filter({ hasText: 'Trasa przybliżona' }),
    ).toContainText(
      'Trasa przybliżona — połączenie miasto–miasto, nie dokładny przebieg kabla.',
    )
    expect(
      await approxPanel.getByText('Brak danych', { exact: true }).count(),
    ).toBeGreaterThanOrEqual(3)
    await expect(approxPanel).toContainText(
      'Przybliżenie proste (miasto–miasto)',
    )
    await expect(approxPanel).toContainText('Test Landing B')
    await expect(approxPanel).toContainText('Punkt zewnętrzny — poza Europą')
    await expect(approxPanel).toContainText('United States')
    await expect(approxPanel).toContainText('EMODNET_HA')
    await expect(approxPanel).toContainText('CC BY 4.0')
    await expect(
      approxPanel.getByRole('link', { name: 'Warunki użycia źródła' }),
    ).toHaveAttribute(
      'href',
      'https://emodnet.ec.europa.eu/en/terms-use-emodnet-online-services-data-and-data-products',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await approxPanel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(approxPanel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'route')).toBeNull()
    await expect.poll(() => searchParam(page, 'tab')).toBe('routes')
    for (const forbidden of ['TeleGeography', 'Infrapedia', 'IX-F']) {
      await expect(page.locator('body')).not.toContainText(forbidden)
    }
    issues.expectClean()
  })

  test('landings default to Europe and reveal the external landing in external and all scopes', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=landings')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Punkty lądowania' }),
    ).toBeVisible()

    const rows = page.getByTestId('network-landing-row')
    await expect(rows).toHaveCount(2)
    const landingA = rows.filter({ hasText: 'Test Landing A' })
    const landingB = rows.filter({ hasText: 'Test Landing B' })
    await expect(landingA).toContainText('Dokładna publiczna')
    await expect(landingA).toContainText('Testowo')
    await expect(landingA).toContainText('PL')
    await expect(landingA).toContainText('Aktywny')
    await expect(landingA).toContainText('OSM')
    await expect(landingB).toContainText('Miasto')
    await expect(landingB).toContainText('Testburg')
    await expect(landingB).toContainText('DE')
    await expect(landingB).toContainText('EMODNET_HA')
    await expect(page.locator('body')).not.toContainText('Test External Landing')
    await expect(
      page.getByText(/Lokalizacja punktu lądowania pochodzi ze źródła/),
    ).toBeVisible()
    await expect(
      page.getByText(/Kable transkontynentalne mogą mieć punkty lądowania poza Europą/),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await selectOption(
      page,
      'Filtr zakresu punktów lądowania',
      'Poza Europą',
    )
    await expect(rows).toHaveCount(1)
    const externalRow = rows.filter({ hasText: 'Test External Landing' })
    await expect(externalRow).toContainText('United States')
    await expect(externalRow).toContainText('Punkt zewnętrzny — poza Europą')
    await expect(externalRow).toContainText('Przybliżona')
    await expect(externalRow).toContainText('Planowany')
    await expect(externalRow).toContainText('WIKIDATA')
    await expect(landingA).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await selectOption(
      page,
      'Filtr zakresu punktów lądowania',
      'Wszystkie',
    )
    await expect(rows).toHaveCount(3)
    await expect(landingA).toBeVisible()
    await expect(landingB).toBeVisible()
    await expect(externalRow).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('connectivity tab shows KPIs, tables and active plus pending sources with attribution', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=connectivity')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Łączność' }),
    ).toBeVisible()

    await expect(page.getByTestId('network-backbone-kpi-routes')).toContainText(
      '3',
    )
    await expect(
      page.getByTestId('network-backbone-kpi-active-routes'),
    ).toContainText('1')
    await expect(
      page.getByTestId('network-backbone-kpi-cross-border'),
    ).toContainText('2')
    await expect(
      page.getByTestId('network-backbone-kpi-submarine'),
    ).toContainText('2')
    await expect(
      page.getByTestId('network-backbone-kpi-terrestrial'),
    ).toContainText('1')
    await expect(
      page.getByTestId('network-backbone-kpi-landings'),
    ).toContainText('3')
    await expect(
      page.getByTestId('network-backbone-kpi-segments'),
    ).toContainText('4')
    await expect(
      page.getByTestId('network-backbone-kpi-approximate'),
    ).toContainText('1')
    await expect(
      page.getByText(/Znana długość: 580,1 km/),
    ).toBeVisible()

    await expect(
      page.getByRole('link', { name: 'Zobacz listę tras' }),
    ).toHaveAttribute('href', '/network?tab=routes')
    await expect(
      page.getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute(
      'href',
      '/map?layers=fiber-routes,submarine-cables,submarine-landings',
    )
    await expect(
      page.getByText(/Warstwa łączności działa w zakresie niekomercyjnym\/badawczym/),
    ).toBeVisible()
    await expect(
      page.getByText(/Dane: OpenStreetMap \(ODbL\), EMODnet Human Activities/),
    ).toBeVisible()
    await expect(
      page.getByText(/Źródło oczekuje na weryfikację licencji/),
    ).toBeVisible()

    await expect(page.getByTestId('network-backbone-country-row')).toHaveCount(2)
    await expect(page.getByTestId('network-backbone-status-row')).toHaveCount(3)
    await expect(page.getByTestId('network-backbone-type-row')).toHaveCount(2)
    await expect(page.getByTestId('network-backbone-owner-row')).toHaveCount(4)

    const sourceRows = page.getByTestId('network-backbone-source-row')
    await expect(sourceRows).toHaveCount(4)
    for (const activeName of [
      'OpenStreetMap',
      'EMODnet Human Activities',
      'Wikidata',
    ]) {
      const row = sourceRows.filter({ hasText: activeName })
      await expect(row).toContainText('Aktywne')
      await expect(row).toContainText('Dane dostępne')
    }
    const pendingRow = sourceRows.filter({
      hasText: 'Open Fibre Data Standard',
    })
    await expect(pendingRow).toContainText('Oczekuje na zgodę')
    await expect(pendingRow).toContainText('Brak danych')

    const statusRows = page.getByTestId('network-backbone-status-row')
    await expect(statusRows.filter({ hasText: 'Aktywny' })).toBeVisible()
    await expect(statusRows.filter({ hasText: 'W budowie' })).toBeVisible()
    await expect(statusRows.filter({ hasText: 'Planowany' })).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('rejects as_of with the exact message on routes, landings, connectivity, backbone and bandwidth', async ({
    request,
  }) => {
    for (const path of [
      '/api/infra/v1/network/routes?as_of=2026-01-01',
      '/api/infra/v1/network/routes/31?as_of=2026-01-01',
      '/api/infra/v1/network/landings?as_of=2026-01-01',
      '/api/infra/v1/network/cities/1/connectivity?as_of=2026-01-01',
      '/api/v1/analytics/network/backbone?as_of=2026-01-01',
      '/api/v1/analytics/network/bandwidth?as_of=2026-01-01',
      '/api/v1/analytics/network?as_of=2026-01-01',
    ]) {
      const response = await request.get(path)
      expect(response.status(), path).toBe(400)
      expect(
        ((await response.json()) as { error?: { message?: string } }).error
          ?.message,
        path,
      ).toBe('as_of is not supported for current data')
    }
  })

  test('city detail shows direct connections and two-city comparison shows connection counts', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?city=1')
    const panel = page.getByTestId('city-detail-panel')
    await expect(panel).toBeVisible()
    await expect(panel.getByRole('heading', { name: 'Testowo' })).toBeVisible()
    await expect(
      panel.getByRole('heading', { level: 3, name: 'Połączenia' }),
    ).toBeVisible()
    const cableLink = panel.getByRole('link', { name: 'TEST-CABLE-1' })
    await expect(cableLink).toBeVisible()
    await expect(cableLink).toHaveAttribute(
      'href',
      '/network?tab=routes&route=31',
    )
    await expect(panel).toContainText('Kabel podmorski')
    await expect(panel).toContainText('Testburg')
    await expect(panel.getByText('TEST-EMODNET-1')).toBeVisible()
    await expect(panel).toContainText('Punkt lądowania:')
    await expect(panel).toContainText('Test Landing B')
    await expect(panel).toContainText('Przybliżona')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'city')).toBeNull()

    await gotoFixture(page, '/network?compare=1,2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    const compare = page.getByTestId('city-compare')
    await expect(compare).toBeVisible()
    await expect(
      compare.getByRole('heading', { level: 2, name: 'Porównanie miast' }),
    ).toBeVisible()
    await expect(compare).toContainText('Połączenia')
    await expect(compare.getByTestId('city-compare-connections-1')).toHaveText(
      '2',
    )
    await expect(compare.getByTestId('city-compare-connections-2')).toHaveText(
      '1',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('bandwidth tab renders three separate metric blocks, narrows by source and kind, and restores all sections', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=bandwidth')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Przepustowość' }),
    ).toBeVisible()
    for (const heading of [
      'Deklarowana pojemność portów IXP (PeeringDB)',
      'Międzynarodowa przepustowość krajowa (ITU/World Bank)',
      'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla)',
    ]) {
      await expect(
        page.getByRole('heading', { level: 3, name: heading }),
      ).toBeVisible()
    }

    await expect(
      page.getByTestId('network-bandwidth-declared-total'),
    ).toContainText('140 Gb/s')
    await expect(
      page.getByTestId('network-bandwidth-operational-total'),
    ).toContainText('100 Gb/s')
    await expect(
      page.getByTestId('network-bandwidth-declared-ports'),
    ).toContainText('2')
    await expect(
      page.getByTestId('network-bandwidth-operational-ports'),
    ).toContainText('1')
    await expect(
      page.getByTestId('network-bandwidth-ixp-count'),
    ).toContainText('1')

    const ixpRow = page.getByTestId('network-bandwidth-ixp-row')
    await expect(ixpRow).toHaveCount(1)
    await expect(ixpRow).toContainText('TEST-IX-A')
    await expect(ixpRow).toContainText('Testowo')
    await expect(ixpRow).toContainText('PL')
    await expect(ixpRow).toContainText('140 Gb/s')
    await expect(ixpRow).toContainText('100 Gb/s')
    await expect(ixpRow).toContainText('2 (operacyjne: 1)')

    const countryRows = page.getByTestId('network-bandwidth-country-row')
    await expect(countryRows).toHaveCount(2)
    await expect(countryRows.nth(0)).toContainText('Polska')
    await expect(countryRows.nth(0)).toContainText('2024')
    await expect(countryRows.nth(0)).toContainText(
      'Międzynarodowa przepustowość internetowa',
    )
    await expect(countryRows.nth(0)).toContainText('1234,5')
    await expect(countryRows.nth(0)).toContainText('Mbps')
    await expect(countryRows.nth(1)).toContainText(
      'Przepustowość na użytkownika',
    )
    await expect(countryRows.nth(1)).toContainText('0,42')
    await expect(countryRows.nth(1)).toContainText('bit/s/użytkownika')

    const measuredRows = page.getByTestId('network-bandwidth-measured-row')
    await expect(measuredRows).toHaveCount(2)
    const mlabRow = measuredRows.filter({ hasText: 'M-Lab NDT' })
    await expect(mlabRow).toContainText('Testowo')
    await expect(mlabRow).toContainText('250')
    await expect(mlabRow).toContainText('350,5 Mb/s')
    await expect(mlabRow).toContainText('18,4 ms')
    const ooklaRow = measuredRows.filter({ hasText: 'Speedtest by Ookla' })
    await expect(ooklaRow).toContainText('Testburg')
    await expect(ooklaRow).toContainText('Stacjonarna')
    await expect(ooklaRow).toContainText('250')
    await expect(ooklaRow).toContainText('850 Mb/s')
    await expect(ooklaRow).toContainText('12 ms')

    const declaredNote =
      'Deklarowana pojemność portów IXP (PeeringDB / PCH IXP Directory, samodzielnie zgłaszana) — nie jest zmierzonym ruchem ani pojemnością tras backbone.'
    const countryNote =
      'Międzynarodowa przepustowość internetowa kraju (ITU DataHub / archiwum World Bank) — roczna, krajowa, deklarowana/używana pojemność łączy międzynarodowych; nie jest pomiarem last-mile ani pojedynczej trasy.'
    const measuredNote =
      'Zmierzona przepustowość i opóźnienie (M-Lab/Ookla) — pomiar last-mile/ISP w okresie, nie pojemność tras backbone; metodologie i okresy różnią się między źródłami.'
    const attributionNote =
      'Deklarowana pojemność IXP: PeeringDB (AUP, self-reported) · Międzynarodowa przepustowość: ITU DataHub (CC BY-NC-SA 3.0 IGO) i archiwum World Bank Open Data (CC BY 4.0) · Zmierzona przepustowość: The M-Lab NDT Dataset (CC0 1.0), Speedtest by Ookla (CC BY-NC-SA 4.0)'
    await expect(page.getByText(declaredNote, { exact: true })).toBeVisible()
    await expect(page.getByText(countryNote, { exact: true })).toBeVisible()
    await expect(page.getByText(measuredNote, { exact: true })).toBeVisible()
    await expect(page.getByText(attributionNote, { exact: true })).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Warunki użycia: PeeringDB' }),
    ).toHaveAttribute('href', 'https://www.peeringdb.com/aup')
    await expect(
      page.getByRole('link', {
        name: 'Warunki użycia: World Bank Open Data (ITU)',
      }),
    ).toHaveAttribute(
      'href',
      'https://www.worldbank.org/en/about/legal/terms-of-use-for-datasets',
    )
    await expect(
      page.getByRole('link', { name: 'Warunki użycia: ITU DataHub' }),
    ).toHaveAttribute('href', 'https://datahub.itu.int/about/')
    await expect(
      page.getByRole('link', { name: 'Warunki użycia: M-Lab NDT' }),
    ).toHaveAttribute('href', 'https://www.measurementlab.net/data/ndt/')
    await expect(
      page.getByRole('link', { name: 'Warunki użycia: Speedtest by Ookla' }),
    ).toHaveAttribute('href', 'https://github.com/teamookla/ookla-open-data')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await selectOption(
      page,
      'Filtr źródła przepustowości',
      'Speedtest by Ookla',
    )
    await expect.poll(() => searchParam(page, 'source')).toBe('OOKLA_OPEN')
    await selectOption(page, 'Filtr typu sieci', 'Stacjonarna')
    await expect
      .poll(() => searchParam(page, 'network_kind'))
      .toBe('FIXED')

    await expect(page.getByTestId('network-bandwidth-ixp-row')).toHaveCount(0)
    await expect(
      page.getByTestId('network-bandwidth-country-row'),
    ).toHaveCount(0)
    const narrowedMeasured = page.getByTestId(
      'network-bandwidth-measured-row',
    )
    await expect(narrowedMeasured).toHaveCount(1)
    await expect(narrowedMeasured.first()).toContainText('Speedtest by Ookla')
    await expect(narrowedMeasured.first()).toContainText('Stacjonarna')
    await expect(narrowedMeasured.first()).toContainText('Testburg')
    await expect(
      page.getByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveCount(2)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'source')).toBeNull()
    await expect
      .poll(() => searchParam(page, 'network_kind'))
      .toBeNull()
    await expect(page.getByTestId('network-bandwidth-ixp-row')).toHaveCount(1)
    await expect(
      page.getByTestId('network-bandwidth-country-row'),
    ).toHaveCount(2)
    await expect(
      page.getByTestId('network-bandwidth-measured-row'),
    ).toHaveCount(2)
    await expect(
      page.getByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('tab', { name: 'Źródła', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('sources')
    await expect(
      page.getByRole('heading', { level: 2, name: 'Źródła danych' }),
    ).toBeVisible()
    await expect(
      page
        .getByTestId('network-source-row')
        .filter({ hasText: 'OPEN_FIBRE_DATA' }),
    ).toContainText('Oczekuje na zgodę')
    await expect(
      page.getByText(
        'Źródło oczekuje na weryfikację licencji — dane nie są wyświetlane.',
      ),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('deep link enables fiber route, submarine cable and landing layers without console errors', async ({
    page,
    request,
  }) => {
    const routesTile = await request.get(
      '/api/v1/map/tiles/network_routes/5/17/10.mvt',
    )
    expect(routesTile.status()).toBe(200)
    expect(routesTile.headers()['content-type']).toContain(
      'application/vnd.mapbox-vector-tile',
    )
    expect((await routesTile.body()).length).toBe(0)
    const landingsTile = await request.get(
      '/api/v1/map/tiles/network_landing_points/5/17/10.mvt',
    )
    expect(landingsTile.status()).toBe(200)
    expect(landingsTile.headers()['content-type']).toContain(
      'application/vnd.mapbox-vector-tile',
    )
    expect((await landingsTile.body()).length).toBe(0)

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(
      page,
      '/map?layers=fiber-routes,submarine-cables,submarine-landings',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()
    await expect(
      page.getByRole('button', { name: /Warstwy \(aktywne: 3\)/ }),
    ).toBeVisible()

    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    for (const [label, legendId] of [
      ['Światłowody lądowe', 'fiber-routes-legend'],
      ['Kable podmorskie', 'submarine-cables-legend'],
      ['Punkty lądowania kabli', 'submarine-landings-legend'],
    ] as const) {
      await expect(
        dialog.getByRole('checkbox', { name: label, exact: true }),
      ).toBeChecked()
      await expect(dialog.getByTestId(legendId)).toBeVisible()
    }
    await expect(
      dialog.getByTestId('network-routes-map-legend'),
    ).toContainText('Linia przerywana')
    await expect(
      dialog.getByTestId('network-routes-map-legend'),
    ).toContainText('OPEN_FIBRE_DATA')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })
})

test.describe('network logical ASN routing tab', () => {
  test('shows logical notice, ASN table, filters, detail panel, pending RIPE sources and validates fixture contract', async ({
    page,
    request,
  }) => {
    for (const path of [
      '/api/infra/v1/network/asns?as_of=2026-01-01',
      '/api/infra/v1/network/asns/64500?as_of=2026-01-01',
      '/api/infra/v1/network/prefixes?as_of=2026-01-01',
      '/api/infra/v1/network/peering?as_of=2026-01-01',
      '/api/v1/analytics/network/routing?as_of=2026-01-01',
    ]) {
      const asOf = await request.get(path)
      expect(asOf.status(), path).toBe(400)
      expect(
        ((await asOf.json()) as { error?: { message?: string } }).error
          ?.message,
      ).toBe('as_of is not supported for current data')
    }
    const missingAsn = await request.get(
      '/api/infra/v1/network/asns/999999',
    )
    expect(missingAsn.status()).toBe(404)
    const invalidPrefix = await request.get(
      `/api/infra/v1/network/prefixes?prefix=${encodeURIComponent("198.51.100.0/24' OR 1=1")}`,
    )
    expect(invalidPrefix.status()).toBe(400)

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=routing')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'ASN i routing' }),
    ).toBeVisible()
    await expect(
      page.getByRole('tab', { name: 'ASN i routing', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')

    await expect(
      page.getByText(
        'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
        { exact: true },
      ),
    ).toBeVisible()
    await expect(
      page.getByText(
        'RouteViews (CC BY 4.0, University of Oregon); PeeringDB (AUP, research/non-commercial)',
        { exact: true },
      ),
    ).toBeVisible()
    await expect(
      page.getByText(
        'RIPE RIS / RIPEstat oczekują na weryfikację warunków — dane nie są wyświetlane.',
        { exact: true },
      ),
    ).toBeVisible()
    await expect(page.getByText(/Brak aktywnego źródła RPKI/)).toBeVisible()

    await expect(page.getByTestId('network-routing-kpi-asns')).toContainText(
      '2',
    )
    await expect(
      page.getByTestId('network-routing-kpi-prefixes-v4'),
    ).toContainText('1')
    await expect(
      page.getByTestId('network-routing-kpi-prefixes-v6'),
    ).toContainText('1')
    await expect(page.getByTestId('network-routing-kpi-edges')).toContainText(
      '2',
    )
    await expect(
      page.getByTestId('network-routing-kpi-observations'),
    ).toContainText('2')

    const asnRows = page.getByTestId('network-asn-row')
    await expect(asnRows).toHaveCount(2)
    const as64500Row = asnRows.filter({ hasText: 'AS64500' })
    const as64501Row = asnRows.filter({ hasText: 'AS64501' })
    await expect(as64500Row).toContainText('Test AS')
    await expect(as64500Row).toContainText('PL')
    await expect(as64500Row).toContainText('AS64500 Test Network')
    await expect(as64500Row).toContainText('RouteViews')
    await expect(as64501Row).toContainText('Test Peer')
    await expect(as64501Row).toContainText('DE')
    await expect(as64501Row).toContainText('Brak danych')

    const peeringRows = page.getByTestId('network-routing-peering-row')
    await expect(peeringRows).toHaveCount(3)
    await expect(
      peeringRows.filter({ has: page.getByText('Upstream', { exact: true }) }),
    ).toHaveCount(1)
    await expect(
      peeringRows.filter({
        has: page.getByText('Downstream', { exact: true }),
      }),
    ).toHaveCount(1)
    await expect(
      peeringRows.filter({ has: page.getByText('Peer', { exact: true }) }),
    ).toHaveCount(1)
    await expect(page.locator('body')).not.toContainText('UPSTREAM')

    const prefixRows = page.getByTestId('network-routing-prefix-row')
    await expect(prefixRows).toHaveCount(2)
    await expect(prefixRows.filter({ hasText: '198.51.100.0/24' })).toContainText(
      'IPv4',
    )
    await expect(prefixRows.filter({ hasText: '2001:db8::/32' })).toContainText(
      'IPv6',
    )
    await expect(prefixRows.first()).toContainText('Nieznany')

    const sourceRows = page.getByTestId('network-routing-source-row')
    await expect(sourceRows).toHaveCount(8)
    const routeviewsRow = sourceRows.filter({ hasText: 'RouteViews' })
    await expect(routeviewsRow).toContainText('Aktywne')
    await expect(routeviewsRow).toContainText('Dane dostępne')
    const ripeRisRow = sourceRows.filter({ hasText: 'RIPE NCC Routing Information Service' })
    await expect(ripeRisRow).toContainText('Oczekuje na zgodę')
    await expect(ripeRisRow).toContainText('Brak danych')
    const ripestatRow = sourceRows.filter({ hasText: 'RIPE NCC RIPEstat' })
    await expect(ripestatRow).toContainText('Oczekuje na zgodę')
    await expect(ripestatRow).toContainText('Brak danych')
    for (const forbidden of ['198.51.100.77', 'as_path', 'peer_ip', 'next_hop']) {
      await expect(page.locator('body')).not.toContainText(forbidden)
    }
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await selectOption(page, 'Filtr relacji', 'Peer')
    await expect
      .poll(() => searchParam(page, 'relationship'))
      .toBe('PEER')
    await expect(peeringRows).toHaveCount(1)
    await expect(peeringRows.first()).toContainText('Peer')
    await expect(peeringRows.first()).toContainText('Test Peer')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'relationship'))
      .toBeNull()
    await expect(peeringRows).toHaveCount(3)

    const country = page.getByLabel('Kraj (ISO2)')
    await country.fill('pl')
    await expect.poll(() => searchParam(page, 'routing_country')).toBe('PL')
    await expect(asnRows).toHaveCount(1)
    await expect(asnRows.first()).toContainText('AS64500')
    await expect(page.getByTestId('network-routing-kpi-asns')).toContainText(
      '1',
    )
    await expect(page.getByTestId('network-routing-kpi-edges')).toContainText(
      '2',
    )
    await country.fill('')
    await expect.poll(() => searchParam(page, 'routing_country')).toBeNull()
    await expect(asnRows).toHaveCount(2)

    const searchbox = page.getByRole('searchbox', { name: 'Szukaj ASN' })
    await searchbox.fill('Peer')
    await expect.poll(() => searchParam(page, 'q')).toBe('Peer')
    await expect(asnRows).toHaveCount(1)
    await expect(asnRows.first()).toContainText('AS64501')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'q')).toBeNull()
    await expect(asnRows).toHaveCount(2)

    const prefix = page.getByLabel('Prefiks', { exact: true })
    await prefix.fill('198.51.100.0/24')
    await expect
      .poll(() => searchParam(page, 'prefix'))
      .toBe('198.51.100.0/24')
    await expect(prefixRows).toHaveCount(1)
    await expect(prefixRows.first()).toContainText('198.51.100.0/24')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'prefix')).toBeNull()
    await expect(prefixRows).toHaveCount(2)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await as64500Row.getByRole('link', { name: 'Obecność IXP' }).click()
    await expect.poll(() => searchParam(page, 'asn')).toBe('64500')
    const panel = page.getByTestId('asn-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeVisible()
    await expect(panel).toContainText(
      'Logiczna topologia BGP — nie oznacza fizycznego przebiegu trasy ani pojemności łącza.',
    )
    await expect(panel).toContainText(
      'RouteViews (CC BY 4.0, University of Oregon); PeeringDB (AUP, research/non-commercial)',
    )
    await expect(panel).toContainText('198.51.100.0/24')
    await expect(panel).toContainText('2001:db8::/32')
    await expect(panel).toContainText('IPv4')
    await expect(panel).toContainText('IPv6')
    await expect(panel).toContainText('Nieznany')
    await expect(
      panel.getByRole('heading', { level: 3, name: 'Obecność IXP' }),
    ).toBeVisible()
    await expect(panel).toContainText('TEST-IX-A')
    await expect(panel).toContainText('Testowo')
    await expect(panel).toContainText('Miasto')
    await expect(panel).toContainText('Upstream')
    await expect(panel).toContainText('Test Peer')
    await expect(panel).not.toContainText('as_path')
    await expect(panel).not.toContainText('peer_ip')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'asn')).toBeNull()
    await expect.poll(() => searchParam(page, 'tab')).toBe('routing')

    await page
      .getByTestId('network-asn-row')
      .filter({ hasText: 'AS64501' })
      .getByRole('link', { name: 'Obecność IXP' })
      .click()
    await expect.poll(() => searchParam(page, 'asn')).toBe('64501')
    await expect(
      page.getByTestId('asn-detail-panel').getByRole('heading', {
        name: 'AS64501 — Test Peer',
      }),
    ).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(page.getByTestId('asn-detail-panel')).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'asn')).toBeNull()
    await expect.poll(() => searchParam(page, 'tab')).toBe('routing')
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })
})

test.describe('network outages and traffic tab', () => {
  test('shows outage notices, synthetic events, metric latest markers, IXP notes and filters', async ({
    page,
    request,
  }) => {
    for (const path of [
      '/api/infra/v1/network/outages?as_of=2026-01-01',
      '/api/v1/analytics/network/outages?as_of=2026-01-01',
      '/api/v1/analytics/network/ixp-traffic?as_of=2026-01-01',
    ]) {
      const asOf = await request.get(path)
      expect(asOf.status(), path).toBe(400)
      expect(
        ((await asOf.json()) as { error?: { message?: string } }).error
          ?.message,
      ).toBe('as_of is not supported for current data')
    }
    const invalidCountry = await request.get(
      '/api/v1/analytics/network/outages?country=pl!',
    )
    expect(invalidCountry.status()).toBe(400)
    const invalidRange = await request.get(
      '/api/infra/v1/network/outages?from=2026-12-31&to=2026-12-01',
    )
    expect(invalidRange.status()).toBe(400)

    const sources = await request.get('/api/infra/v1/network/sources')
    expect(sources.status()).toBe(200)
    const sourceBody = (await sources.json()) as {
      sources: Array<{
        key: string
        enabled: boolean
        license_status: string
        consent_required: boolean
        record_count: number
        data_available: boolean
      }>
    }
    expect(sourceBody.sources).toHaveLength(40)
    expect(
      sourceBody.sources.filter((source) =>
        ['ARCEP_COVERAGE', 'OFCOM_CONNECTED_NATIONS', 'RTR_BROADBAND_ATLAS', 'ANACOM_COVERAGE'].includes(source.key),
      ),
    ).toEqual(
      expect.arrayContaining(
        ['ARCEP_COVERAGE', 'OFCOM_CONNECTED_NATIONS', 'RTR_BROADBAND_ATLAS', 'ANACOM_COVERAGE'].map(
          (key) =>
            expect.objectContaining({
              key,
              enabled: true,
              license_status: 'approved',
              data_available: true,
            }),
        ),
      ),
    )
    expect(
      sourceBody.sources.find((source) => source.key === 'IT_AGCOM_COVERAGE'),
    ).toEqual(
      expect.objectContaining({
        enabled: false,
        license_status: 'approved',
        record_count: 0,
        data_available: false,
      }),
    )
    for (const key of [
      'EU_BROADBAND_COVERAGE',
      'EU_DESI_DIGITAL_DECADE',
      'EU_NATIONAL_COVERAGE',
    ]) {
      expect(
        sourceBody.sources.find((source) => source.key === key),
      ).toEqual(
        expect.objectContaining({
          enabled: false,
          license_status: 'pending',
          record_count: 0,
          data_available: false,
        }),
      )
    }
    expect(
      sourceBody.sources.filter((source) =>
        ['CLOUDFLARE_RADAR', 'OONI', 'PCH_IXP_DIRECTORY'].includes(source.key),
      ),
    ).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          key: 'CLOUDFLARE_RADAR',
          enabled: true,
          license_status: 'approved',
          data_available: true,
        }),
        expect.objectContaining({
          key: 'OONI',
          enabled: true,
          license_status: 'approved',
          data_available: true,
        }),
        expect.objectContaining({
          key: 'PCH_IXP_DIRECTORY',
          enabled: true,
          license_status: 'approved',
          data_available: true,
        }),
      ]),
    )
    for (const pendingKey of [
      'IODA',
      'IXP_TRAFFIC_OPTIONAL',
      'ISOC_PULSE',
    ]) {
      expect(
        sourceBody.sources.find((source) => source.key === pendingKey),
      ).toEqual(
        expect.objectContaining({
          enabled: false,
          license_status: 'pending',
          record_count: 0,
          data_available: false,
        }),
      )
    }

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=outages')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Awarie i ruch' }),
    ).toBeVisible()
    await expect(
      page.getByRole('tab', { name: 'Awarie i ruch', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')

    for (const notice of [
      'Dane Cloudflare Radar pochodzą z próbki sieci Cloudflare — nie są pełnym obrazem Internetu; brak zdarzenia nie oznacza braku awarii.',
      'Dane OONI to zagregowane wskaźniki anomalii — nie potwierdzona awaria; CC BY-NC-SA 4.0, tylko niekomercyjnie.',
      'PCH IXP Directory: publiczne statystyki tylko po weryfikacji jednostki/okresu; brak danych = brak wartości.',
      'Statystyki IXP_OPTIONAL: wymagana umowa i pisemna zgoda.',
      'Cloudflare Radar (CC BY-NC 4.0, użycie niekomercyjne/badawcze); OONI (CC BY-NC-SA 4.0, agregaty kraj/ASN, tylko niekomercyjnie); PCH IXP Directory (CC BY-NC-SA 3.0 — dane API, katalog/publiczne statystyki po weryfikacji); IODA (Georgia Tech — tylko po pisemnej zgodzie); IXP_TRAFFIC_OPTIONAL — po umowie',
    ]) {
      await expect(page.getByText(notice, { exact: true })).toBeVisible()
    }
    const pendingNote = page.getByTestId(
      'network-outages-pending-sources-note',
    )
    await expect(pendingNote).toContainText('IODA')
    await expect(pendingNote).toContainText('Statystyki IXP (opcjonalne)')
    await expect(pendingNote).toContainText('Internet Society Pulse')
    await expect(
      page.getByRole('link', { name: 'Warunki użycia: Cloudflare Radar' }),
    ).toHaveAttribute('href', 'https://developers.cloudflare.com/radar/')

    await expect(page.getByTestId('network-outages-kpi-outages')).toContainText(
      '3',
    )
    await expect(
      page.getByTestId('network-outages-kpi-countries'),
    ).toContainText('2')
    await expect(page.getByTestId('network-outages-kpi-asns')).toContainText(
      '1',
    )
    await expect(
      page.getByTestId('network-outages-kpi-metric-points'),
    ).toContainText('14')
    await expect(
      page.getByTestId('network-outages-kpi-ixp-samples'),
    ).toContainText('2')
    const flags = page.getByTestId('network-outages-flags')
    await expect(flags).toContainText('Awarie: dostępne')
    await expect(flags).toContainText('Metryki: dostępne')
    await expect(flags).toContainText('Ruch IXP: dostępne')

    const outageRows = page.getByTestId('network-outage-row')
    await expect(outageRows).toHaveCount(3)
    const as64500Row = outageRows.filter({ hasText: 'AS64500' })
    await expect(as64500Row).toContainText(
      'Testowa awaria sieci AS64500 (dane syntetyczne)',
    )
    await expect(as64500Row).toContainText('PL')
    await expect(as64500Row).toContainText('Średni')
    await expect(as64500Row).toContainText('Cloudflare Radar')
    const sourceLink = outageRows
      .filter({ hasText: 'Testowa awaria sieci w Polsce (dane syntetyczne)' })
      .getByRole('link', { name: /Zobacz źródło/ })
    await expect(sourceLink).toHaveAttribute(
      'href',
      'https://example.test/radar/outages/synthetic-pl-001',
    )

    const metricRows = page.getByTestId('network-metric-row')
    await expect(metricRows).toHaveCount(6)
    for (const label of [
      'Wskaźnik jakości',
      'Wskaźnik ruchu',
      'Opóźnienie',
      'Jitter',
      'Utrata pakietów',
      'Wskaźnik anomalii OONI',
    ]) {
      await expect(metricRows.filter({ hasText: label })).toHaveCount(1)
    }
    const anomalyRow = metricRows.filter({
      hasText: 'Wskaźnik anomalii OONI',
    })
    await expect(anomalyRow).toContainText('12,5%')
    const latestMarker = anomalyRow.getByRole('img', {
      name: 'Najnowsza wartość: Wskaźnik anomalii OONI',
    })
    await expect(latestMarker).toBeVisible()
    await expect(
      latestMarker.locator('line, polyline, path'),
    ).toHaveCount(0)
    await expect(latestMarker.locator('circle')).toHaveCount(1)
    await expect(anomalyRow).toContainText('Brak serii historycznej')
    await expect(
      page.getByRole('img', { name: /^Najnowsza wartość:/ }),
    ).toHaveCount(6)
    await expect(page.locator('body')).not.toContainText('Wykres trendu')
    await expect(page.getByTestId('network-outage-country-row')).toHaveCount(2)

    const ixpRows = page.getByTestId('network-ixp-traffic-row')
    await expect(ixpRows).toHaveCount(2)
    await expect(ixpRows.first()).toContainText('TEST-IX-A')
    await expect(ixpRows.first()).toContainText('Ruch średni')
    await expect(ixpRows.first()).toContainText('120,5 Gb/s')
    await expect(ixpRows.first()).toContainText('PCH IXP Directory')
    await expect(ixpRows.first()).toContainText('Publiczne statystyki')

    for (const forbidden of [
      'CLOUDFLARE_RADAR',
      'PCH_IXP_DIRECTORY',
      'ANOMALY_INDEX',
      'QUALITY_INDEX',
      'PUBLIC_STATS',
      'TRAFFIC_GBPS_AVG',
      'raw',
      'probe_id',
      'measurement_id',
    ]) {
      await expect(page.locator('body')).not.toContainText(forbidden)
    }
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const country = page.getByLabel('Kraj (ISO2)')
    await country.fill('de')
    await expect
      .poll(() => searchParam(page, 'outages_country'))
      .toBe('DE')
    await expect(outageRows).toHaveCount(1)
    await expect(outageRows.first()).toContainText(
      'Testowa awaria sieci w Niemczech (dane syntetyczne)',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'outages_country'))
      .toBeNull()
    await expect(outageRows).toHaveCount(3)

    await country.fill('pl')
    await expect
      .poll(() => searchParam(page, 'outages_country'))
      .toBe('PL')
    await expect(outageRows).toHaveCount(2)
    const asn = page.getByLabel('ASN', { exact: true })
    await asn.fill('64500')
    await expect.poll(() => searchParam(page, 'outages_asn')).toBe('64500')
    await expect(outageRows).toHaveCount(1)
    await expect(outageRows.first()).toContainText('AS64500')
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'outages_asn')).toBeNull()
    await expect.poll(() => searchParam(page, 'outages_country')).toBeNull()
    await expect(outageRows).toHaveCount(3)

    const from = page.getByLabel('Data od')
    await from.fill('2026-12-12')
    await expect.poll(() => searchParam(page, 'outages_from')).toBe('2026-12-12')
    const to = page.getByLabel('Data do')
    await to.fill('2026-12-12')
    await expect.poll(() => searchParam(page, 'outages_to')).toBe('2026-12-12')
    await expect(outageRows).toHaveCount(1)
    await expect(outageRows.first()).toContainText('AS64500')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect.poll(() => searchParam(page, 'outages_from')).toBeNull()
    await expect.poll(() => searchParam(page, 'outages_to')).toBeNull()
    await expect(outageRows).toHaveCount(3)

    await page.getByRole('tab', { name: 'Źródła', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'tab'))
      .toBe('sources')
    const sourceRows = page.getByTestId('network-source-row')
    await expect(sourceRows).toHaveCount(40)
    await expect(
      sourceRows.filter({ hasText: 'PCH_IXP_DIRECTORY' }),
    ).toContainText('Aktywne')
    await expect(sourceRows.filter({ hasText: 'IODA' })).toContainText(
      'Oczekuje na zgodę',
    )
    await expect(
      sourceRows.filter({ hasText: 'IXP_TRAFFIC_OPTIONAL' }),
    ).toContainText('Oczekuje na zgodę')
    await expect(sourceRows.filter({ hasText: 'ISOC_PULSE' })).toContainText(
      'Oczekuje na zgodę',
    )
    await expect(
      sourceRows.filter({ hasText: 'IT_AGCOM_COVERAGE' }),
    ).toContainText('Wyłączone')
    await expect(
      sourceRows.filter({ hasText: 'EU_BROADBAND_COVERAGE' }),
    ).toContainText('Oczekuje na zgodę')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})

test.describe('network country coverage tab', () => {
  test('shows country coverage packs, licence attribution, aggregated units and filters without address data', async ({
    page,
    request,
  }) => {
    const coverageAsOf = await request.get(
      '/api/infra/v1/network/coverage?as_of=2026-01-01',
    )
    expect(coverageAsOf.status()).toBe(400)
    expect(
      ((await coverageAsOf.json()) as { error?: { message?: string } }).error
        ?.message,
    ).toBe('as_of is not supported for current data')
    for (const path of [
      '/api/infra/v1/network/coverage/packs?as_of=2026-01-01',
      '/api/v1/analytics/network/coverage?as_of=2026-01-01',
    ]) {
      const response = await request.get(path)
      expect(response.status(), path).toBe(400)
      expect(
        ((await response.json()) as { error?: { message?: string } }).error
          ?.message,
        path,
      ).toBe('as_of is not supported for current data')
    }
    for (const path of [
      '/api/infra/v1/network/coverage?source=IT_AGCOM_COVERAGE',
      '/api/infra/v1/network/coverage?source=EU_BROADBAND_COVERAGE',
      '/api/infra/v1/network/coverage?limit=201',
      '/api/v1/analytics/network/coverage?technology=NOPE',
    ]) {
      expect((await request.get(path)).status(), path).toBe(400)
    }
    const coverageResponse = await request.get(
      '/api/infra/v1/network/coverage?limit=200',
    )
    expect(coverageResponse.status()).toBe(200)
    const coverageBody = (await coverageResponse.json()) as {
      items: Array<Record<string, unknown>>
    }
    expect(coverageBody.items).toHaveLength(14)
    const serialized = JSON.stringify(coverageBody)
    for (const key of [
      '"address"',
      '"postcode"',
      '"postal_code"',
      '"lat"',
      '"lon"',
      '"geom"',
      '"geometry"',
      '"raw"',
      '"email"',
      '"phone"',
      '"contact"',
      '"consent_reference"',
    ]) {
      expect(serialized).not.toContain(key)
    }
    expect(serialized).not.toContain('Testowo')
    expect(serialized).not.toContain('Test Italia')

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=coverage')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('tab', { name: 'Pokrycie', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')
    await expect(
      page.getByRole('heading', { level: 2, name: 'Pokrycie', exact: true }),
    ).toBeVisible()
    await expect(page.getByTestId('network-coverage-aggregate-note')).toHaveText(
      'Dane zagregowane (LAU/gmina/kraj) — bez adresów, punktów, postcode i danych osobowych; brak pokrycia nie oznacza braku usługi.',
    )
    await expect(page.getByTestId('network-coverage-pending-note')).toContainText(
      'IT AGCOM',
    )
    await expect(page.getByTestId('network-coverage-attribution')).toHaveText(
      'ARCEP (Licence Ouverte) · © Ofcom — Connected Nations (OGL v3.0) · Breitbandatlas © RTR-GmbH/Breitbandbüro (CC BY 3.0 AT) · ANACOM — GEO.ANACOM (CC BY 4.0)',
    )

    await expect(page.getByTestId('network-coverage-kpi-packs')).toContainText(
      '4',
    )
    await expect(
      page.getByTestId('network-coverage-kpi-countries'),
    ).toContainText('4')
    await expect(page.getByTestId('network-coverage-kpi-units')).toContainText(
      '10',
    )
    await expect(
      page.getByTestId('network-coverage-kpi-sources'),
    ).toContainText('4')

    const packCards = page.getByTestId('network-coverage-pack-card')
    await expect(packCards).toHaveCount(4)
    const arcepCard = packCards.filter({ hasText: 'ARCEP_COVERAGE' })
    await expect(arcepCard).toContainText('FR')
    await expect(arcepCard).toContainText(
      'Licence Ouverte / Open Licence (Etalab)',
    )
    await expect(arcepCard).toContainText(
      'ARCEP — Mon réseau mobile / données ouvertes (data.gouv.fr, Licence Ouverte)',
    )
    await expect(arcepCard).toContainText('arcep-2026-q3')
    const ofcomCard = packCards.filter({ hasText: 'OFCOM_CONNECTED_NATIONS' })
    await expect(ofcomCard).toContainText('GB')
    await expect(ofcomCard).toContainText('Open Government Licence v3.0')
    await expect(ofcomCard).toContainText('ofcom-2026-q3')
    const rtrCard = packCards.filter({ hasText: 'RTR_BROADBAND_ATLAS' })
    await expect(rtrCard).toContainText('AT')
    await expect(rtrCard).toContainText('CC BY 3.0 AT')
    await expect(rtrCard).toContainText(
      'Breitbandatlas — © RTR-GmbH / Breitbandbüro (CC BY 3.0 AT)',
    )
    const anacomCard = packCards.filter({ hasText: 'ANACOM_COVERAGE' })
    await expect(anacomCard).toContainText('PT')
    await expect(anacomCard).toContainText('CC BY 4.0')
    await expect(anacomCard).toContainText(
      'ANACOM — Cobertura da Rede Fixa de Comunicações Eletrónicas (GEO.ANACOM, CC BY 4.0)',
    )
    for (const [name, href] of [
      ['Warunki użycia: ARCEP', 'https://www.data.gouv.fr/datasets/mon-reseau-mobile'],
      [
        'Warunki użycia: Ofcom Connected Nations',
        'https://www.ofcom.org.uk/about-ofcom/our-research/opendata',
      ],
      ['Warunki użycia: RTR Breitbandatlas', 'https://www.data.gv.at/breitbandatlas'],
      [
        'Warunki użycia: ANACOM',
        'https://dados.gov.pt/datasets/cobertura-da-rede-fixa-de-comunicacoes-eletronicas',
      ],
    ] as const) {
      const link = page.getByRole('link', { name, exact: true })
      await expect(link).toHaveAttribute('href', href)
      await expect(link).toHaveAttribute('target', '_blank')
      await expect(link).toHaveAttribute('rel', 'noopener noreferrer')
    }

    const unitRows = page.getByTestId('network-coverage-unit-row')
    await expect(unitRows).toHaveCount(14)
    const alphaRow = unitRows
      .filter({ hasText: 'FR-LAU-1' })
      .filter({ hasText: '80%' })
    await expect(alphaRow).toHaveCount(1)
    await expect(alphaRow).toContainText('Testbourg Alpha')
    await expect(alphaRow).toContainText('FR-LAU-1')
    await expect(alphaRow).toContainText('FR')
    await expect(alphaRow).toContainText('Gmina / LAU')
    await expect(alphaRow).toContainText('Światłowód FTTH')
    await expect(alphaRow).toContainText('Zasięg pokrycia')
    await expect(alphaRow).toContainText('30.09.2026')
    await expect(alphaRow).toContainText('Lokalizacje')
    await expect(alphaRow).toContainText('Geometria dostępna')
    await expect(alphaRow).toContainText('ARCEP')
    const betaRow = unitRows.filter({ hasText: 'Testbourg Beta' })
    await expect(betaRow).toContainText('60%')
    await expect(betaRow).toContainText('Brak geometrii')
    const ptRow = unitRows.filter({ hasText: '940,5 Mbps' })
    await expect(ptRow).toContainText('Testópolis')
    await expect(ptRow).toContainText('PT')
    await expect(ptRow).toContainText('Stacjonarna')
    await expect(ptRow).toContainText('Maksymalna przepustowość pobierania')
    await expect(ptRow).toContainText('ANACOM')

    for (const forbidden of [
      'COVERAGE_PCT',
      'MAX_DOWNLOAD_MBPS',
      'MUNICIPALITY',
      'PREMISES',
      'OUTDOOR',
      'ul. Testowa',
      '00-001',
      'raw@example.test',
    ]) {
      await expect(page.locator('body')).not.toContainText(forbidden)
    }
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByLabel('Kraj (ISO2)').fill('gb')
    await expect.poll(() => searchParam(page, 'country')).toBe('GB')
    await expect(unitRows).toHaveCount(3)
    await expect(
      page.getByTestId('network-coverage-kpi-countries'),
    ).toContainText('1')

    await selectOption(page, 'Filtr technologii pokrycia', 'Światłowód FTTH')
    await expect
      .poll(() => searchParam(page, 'coverage_tech'))
      .toBe('FTTH')
    await expect(unitRows).toHaveCount(3)
    await selectOption(page, 'Filtr metryki pokrycia', 'Zasięg pokrycia')
    await expect
      .poll(() => searchParam(page, 'coverage_metric'))
      .toBe('COVERAGE_PCT')
    await expect(unitRows).toHaveCount(3)
    await selectOption(page, 'Filtr poziomu pokrycia', 'Gmina / LAU')
    await expect
      .poll(() => searchParam(page, 'coverage_level'))
      .toBe('LAU')
    await expect(unitRows).toHaveCount(2)
    await page.getByLabel('Okres (data)').fill('2026-09-30')
    await expect
      .poll(() => searchParam(page, 'coverage_period'))
      .toBe('2026-09-30')
    await expect(unitRows).toHaveCount(2)
    const testburgNorth = unitRows.filter({ hasText: 'Testburg North' })
    await expect(testburgNorth).toContainText('85%')
    await expect(testburgNorth).toContainText('Brak geometrii')
    await expect(testburgNorth).toContainText('GB')
    await expect(testburgNorth).toContainText('Gmina / LAU')
    await expect(testburgNorth).toContainText('30.09.2026')
    await expect(testburgNorth).toContainText('Ofcom Connected Nations')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    for (const key of [
      'country',
      'coverage_tech',
      'coverage_metric',
      'coverage_level',
      'coverage_period',
    ]) {
      await expect.poll(() => searchParam(page, key)).toBeNull()
    }
    await expect(unitRows).toHaveCount(14)

    await selectOption(page, 'Filtr technologii pokrycia', 'Stacjonarna')
    await expect
      .poll(() => searchParam(page, 'coverage_tech'))
      .toBe('FIXED')
    await expect(unitRows).toHaveCount(1)
    await selectOption(
      page,
      'Filtr metryki pokrycia',
      'Maksymalna przepustowość pobierania',
    )
    await expect
      .poll(() => searchParam(page, 'coverage_metric'))
      .toBe('MAX_DOWNLOAD_MBPS')
    await expect(unitRows).toHaveCount(1)
    await expect(unitRows.first()).toContainText('Testópolis')
    await expect(unitRows.first()).toContainText('940,5 Mbps')
    await expect(unitRows.first()).toContainText('ANACOM')
    await expect(page.locator('body')).not.toContainText('MAX_DOWNLOAD_MBPS')

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await page.getByRole('tab', { name: 'Źródła', exact: true }).click()
    await expect.poll(() => searchParam(page, 'tab')).toBe('sources')
    const sourceRows = page.getByTestId('network-source-row')
    await expect(sourceRows).toHaveCount(40)
    const agcomRow = sourceRows.filter({ hasText: 'IT_AGCOM_COVERAGE' })
    await expect(agcomRow).toContainText('Wyłączone')
    await expect(agcomRow).toContainText('Brak danych')
    await expect(
      sourceRows.filter({ hasText: 'EU_BROADBAND_COVERAGE' }),
    ).toContainText('Oczekuje na zgodę')
    await expect(
      sourceRows.filter({ hasText: 'ARCEP_COVERAGE' }),
    ).toContainText('Dane dostępne')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})

test.describe('network facility detail and energy context', () => {
  test('opens facility detail with energy/context provenance, notices, attributions and empty energy fixture', async ({
    page,
    request,
  }) => {
    const missing = await request.get(
      '/api/infra/v1/network/facilities/999999',
    )
    expect(missing.status()).toBe(404)
    const invalid = await request.get('/api/infra/v1/network/facilities/0')
    expect(invalid.status()).toBe(400)
    const asOf = await request.get(
      '/api/infra/v1/network/facilities/100?as_of=2026-01-01',
    )
    expect(asOf.status()).toBe(400)
    expect(
      ((await asOf.json()) as { error?: { message?: string } }).error
        ?.message,
    ).toBe('as_of is not supported for current data')

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(
      page,
      '/network?tab=facilities&country=PL&q=Test&operator=Test&type=DATACENTER&status=ACTIVE',
    )
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Obiekty', exact: true }),
    ).toBeVisible()
    const rows = page.getByTestId('network-facility-row')
    await expect(rows).toHaveCount(1)
    await rows.first().getByRole('button', { name: 'Szczegóły' }).click()
    await expect.poll(() => searchParam(page, 'facility')).toBe('100')
    for (const [key, value] of [
      ['tab', 'facilities'],
      ['country', 'PL'],
      ['q', 'Test'],
      ['operator', 'Test'],
      ['type', 'DATACENTER'],
      ['status', 'ACTIVE'],
    ] as const) {
      expect(searchParam(page, key), key).toBe(value)
    }

    const panel = page.getByTestId('facility-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'Test Data Center A' }),
    ).toBeVisible()
    for (const heading of [
      'Energia i woda',
      'Kontekst energetyczny i wodny',
      'Atrybucje',
    ]) {
      await expect(
        panel.getByRole('heading', { level: 3, name: heading }),
      ).toBeVisible()
    }

    await expect(panel).toContainText('Dane źródłowe')
    await expect(panel).toContainText('Samodzielnie zgłoszone')
    await expect(panel).toContainText('Ujawnienie operatora')
    await expect(panel).toContainText('1,4')
    await expect(panel).toContainText('500 kW')
    await expect(panel).toContainText('1,8 L/kWh')
    await expect(panel).toContainText('2024')
    await expect(panel).toContainText('1,2 km')
    await expect(panel).toContainText('8,4 km')
    await expect(panel).toContainText('2021')
    await expect(panel).toContainText('Wartość pochodna')
    await expect(panel).toContainText('2,1')
    await expect(panel).toContainText('3,2 kWh/kWp/dzień')
    await expect(panel).toContainText('420 W/m²')

    const sourceLink = panel.getByRole('link', {
      name: /Zobacz źródło danych: PUE/,
    })
    await expect(sourceLink).toHaveAttribute(
      'href',
      'https://example.test/disclosures/test-facility-pue-2024',
    )
    await expect(sourceLink).toHaveAttribute('target', '_blank')
    await expect(sourceLink).toHaveAttribute('rel', 'noopener noreferrer')

    const gridNote =
      'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.'
    const plantNote =
      'Odległość do najbliższej elektrowni (WRI GPPD v1.3.0, 2021) to kontekst — nie gwarancja przyłącza ani dostępnej mocy.'
    await expect(panel.getByText(gridNote, { exact: true })).toBeVisible()
    await expect(panel.getByText(plantNote, { exact: true })).toBeVisible()

    for (const [name, href] of [
      ['Warunki użycia: OpenStreetMap', 'https://www.openstreetmap.org/copyright'],
      [
        'Warunki użycia: WRI Global Power Plant Database',
        'https://datasets.wri.org/datasets/global-power-plant-database',
      ],
      [
        'Warunki użycia: WRI Aqueduct',
        'https://www.wri.org/aqueduct/faq',
      ],
      [
        'Warunki użycia: Global Solar Atlas',
        'https://globalsolaratlas.info/support/terms-of-use',
      ],
    ] as const) {
      const link = panel.getByRole('link', { name, exact: true })
      await expect(link).toHaveAttribute('href', href)
      await expect(link).toHaveAttribute('target', '_blank')
      await expect(link).toHaveAttribute('rel', 'noopener noreferrer')
    }
    await expect(panel).toContainText('© OpenStreetMap contributors')
    await expect(panel).toContainText('WRI Aqueduct 4.0')
    await expect(panel).toContainText(
      'Global Power Plant Database v1.3.0',
    )

    for (const forbidden of [
      'GRID_PROXIMITY',
      'POWER_PLANT_PROXIMITY',
      'WATER_RISK',
      'SOLAR_PVOUT',
      'WIND_POWER_DENSITY',
      'SELF_REPORTED',
      'OPERATOR_DISCLOSURE',
      'DERIVED',
      '52.23',
      '21.01',
    ]) {
      await expect(panel).not.toContainText(forbidden)
    }
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'facility')).toBeNull()
    for (const [key, value] of [
      ['tab', 'facilities'],
      ['country', 'PL'],
      ['q', 'Test'],
      ['operator', 'Test'],
      ['type', 'DATACENTER'],
      ['status', 'ACTIVE'],
    ] as const) {
      expect(searchParam(page, key), key).toBe(value)
    }

    await gotoFixture(page, '/network?tab=facilities&facility=101')
    const emptyPanel = page.getByTestId('facility-detail-panel')
    await expect(emptyPanel).toBeVisible()
    await expect(
      emptyPanel.getByRole('heading', { name: 'Test Data Center B' }),
    ).toBeVisible()
    await expect(emptyPanel).toContainText('Brak danych — nie szacujemy.')
    await expect(
      emptyPanel.getByText('Brak danych energii/PUE — nie szacujemy.', {
        exact: true,
      }),
    ).toBeVisible()
    await expect(emptyPanel).toContainText(
      'Brak danych kontekstowych — nie szacujemy.',
    )
    await expect(
      emptyPanel.locator('[data-testid="facility-energy-row"]'),
    ).toHaveCount(0)
    await expect(
      emptyPanel.locator('[data-testid="facility-context-row"]'),
    ).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.keyboard.press('Escape')
    await expect(emptyPanel).toHaveCount(0)
    await expect.poll(() => searchParam(page, 'facility')).toBeNull()
    await expect.poll(() => searchParam(page, 'tab')).toBe('facilities')
    issues.expectClean()
  })
})

test.describe('network history, trends and watchlist', () => {
  test('history tab renders capped SVG charts with details table, changes and range-driven requests', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const trendRequests: string[] = []

    page.on('request', (request) => {
      if (request.url().includes('/api/v1/analytics/network/trends')) {
        trendRequests.push(request.url())
      }
    })

    await gotoFixture(page, '/network?tab=history')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })

    await expect(
      page.getByRole('tab', { name: 'Historia i trendy', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')
    await expect(
      page.getByRole('heading', {
        level: 2,
        name: 'Historia i trendy',
        exact: true,
      }),
    ).toBeVisible()
    await expect(page.getByTestId('network-history-notice')).toContainText(
      'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.',
    )
    await expect(
      page.getByTestId('network-history-attribution'),
    ).toContainText('Źródła historii: PeeringDB')

    const charts = page.locator('figure[data-testid="trend-chart"]')
    await expect(charts).toHaveCount(5)
    await expect(page.getByTestId('network-history-more-series')).toContainText(
      'Wyświetlono pierwsze 5 z 11 serii',
    )

    const firstChart = charts.first()
    const chartSvg = firstChart.locator('svg[role="img"]')
    await expect(chartSvg).toBeVisible()
    await expect(chartSvg).toHaveAttribute('aria-label', /—/)
    const details = firstChart.locator('details')
    await details.locator('summary').click()
    await expect(details.getByRole('table')).toBeVisible()
    await expect(details.locator('[data-testid="trend-chart-row"]').first()).toBeVisible()

    const changeRows = page.getByTestId('network-history-change-row')
    await expect(changeRows).toHaveCount(7)
    const updatedRoute = changeRows
      .filter({ hasText: 'Zaktualizowano' })
      .filter({ hasText: 'Trasa' })
      .first()
    await expect(updatedRoute).toContainText('32')
    await expect(updatedRoute).toContainText('capacity_gbps, fiber_pairs')
    await expect(
      changeRows.filter({ hasText: 'Wyłączono' }).first(),
    ).toContainText('32')
    await expect(
      changeRows.filter({ hasText: 'Utworzono' }).first(),
    ).toContainText('Jednostka pokrycia')
    await expect(
      changeRows.filter({ hasText: 'Ponownie aktywowano' }).first(),
    ).toContainText('ASN')

    // Safe before/after summary is disclosed and never leaks raw/PII keys.
    await updatedRoute.getByText('Pokaż szczegóły').click()
    await expect(updatedRoute.locator('details')).toContainText(
      'capacity_gbps: 800',
    )
    await expect(updatedRoute.locator('details')).not.toContainText(
      'raw@example.test',
    )

    await expect
      .poll(
        () =>
          new URL(trendRequests.at(-1) ?? 'http://x').searchParams.get('from'),
      )
      .toBe('2026-09-15')
    expect(searchParam(page, 'history_range')).toBeNull()

    // The 2y preset sends an exact 730-day window and the fixture accepts it.
    await page.getByRole('radio', { name: '2 lata', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'history_range'))
      .toBe('2y')
    await expect
      .poll(
        () =>
          new URL(trendRequests.at(-1) ?? 'http://x').searchParams.get('from'),
      )
      .toBe('2024-12-14')
    await expect
      .poll(
        () => new URL(trendRequests.at(-1) ?? 'http://x').searchParams.get('to'),
      )
      .toBe('2026-12-14')
    await expect(page.getByTestId('network-history-effective-range')).toContainText(
      'Okres: 14.12.2024 – 14.12.2026',
    )
    await expect(charts).toHaveCount(5)
    await expect(page.getByTestId('network-history-more-series')).toContainText(
      'Wyświetlono pierwsze 5 z 13 serii',
    )
    await expect(changeRows).toHaveCount(8)

    await page.getByRole('radio', { name: '30 dni', exact: true }).click()
    await expect
      .poll(() => searchParam(page, 'history_range'))
      .toBe('30d')
    await expect
      .poll(
        () =>
          new URL(trendRequests.at(-1) ?? 'http://x').searchParams.get('from'),
      )
      .toBe('2026-11-14')
    await expect(page.getByTestId('network-history-effective-range')).toContainText(
      'Okres: 14.11.2026 – 14.12.2026',
    )

    await selectOption(
      page,
      'Metryka trendu',
      'Deklarowana prędkość IXP (Gb/s)',
    )
    await expect
      .poll(() => searchParam(page, 'history_metric'))
      .toBe('declared_ixp_speed_mbps')
    await expect
      .poll(
        () =>
          new URL(trendRequests.at(-1) ?? 'http://x').searchParams.get('metric'),
      )
      .toBe('declared_ixp_speed_mbps')
    await expect(charts).toHaveCount(1)
    await expect(
      page.getByRole('img', { name: /Deklarowana prędkość IXP \(Gb\/s\)/ }),
    ).toHaveAttribute('aria-label', /140 Gb\/s/)

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('adds and deletes a network watchlist entry with a synthetic watchdog channel', async ({
    page,
    request,
  }) => {
    await request.post('/__fixtures/network-watchlist/reset')
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=history')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })

    const panel = page.getByTestId('network-watchlist')
    await expect(panel).toBeVisible()
    await expect(panel.getByTestId('network-watchlist-count')).toHaveText(
      'Aktywnych wpisów: 1 / 50',
    )
    const rows = panel.getByTestId('network-watchlist-row')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Watchdog Warszawa (Discord)')
    await expect(rows.first()).toContainText('Kraj')
    await expect(rows.first()).toContainText('PL')
    await expect(rows.first()).toContainText('Dowolna zmiana')

    await selectOption(page, 'Typ encji watchlisty', 'Trasa')
    await expect(panel.getByText(/Identyfikator trasy/)).toBeVisible()
    await page.getByLabel('Klucz encji watchlisty').fill('32')
    await selectOption(page, 'Filtr zmian watchlisty', 'Zmiana trasy')
    await panel.getByRole('button', { name: 'Dodaj do watchlisty' }).click()

    await expect(panel.getByText('Dodano wpis do watchlisty.')).toBeVisible()
    await expect(rows).toHaveCount(2)
    await expect(panel.getByTestId('network-watchlist-count')).toHaveText(
      'Aktywnych wpisów: 2 / 50',
    )
    const addedRow = rows
      .filter({ hasText: 'Trasa' })
      .filter({ hasText: 'Zmiana trasy' })
    await expect(addedRow).toContainText('32')
    await expect(addedRow).toContainText('Watchdog Warszawa (Discord)')

    await addedRow
      .getByRole('button', { name: /Usuń wpis watchlisty: Trasa 32/ })
      .click()
    await expect(panel.getByText('Usunięto wpis z watchlisty.')).toBeVisible()
    await expect(rows).toHaveCount(1)
    await expect(panel.getByTestId('network-watchlist-count')).toHaveText(
      'Aktywnych wpisów: 1 / 50',
    )
    await expect(
      panel.getByRole('button', { name: /Usuń wpis watchlisty: Trasa 32/ }),
    ).toHaveCount(0)

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('shows gated trend state and the exact no-channel message when watchdogs are absent', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await page.route('**/api/v1/analytics/network/trends*', (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          generated_at: '2026-12-14T12:00:00Z',
          from: '2026-09-15',
          to: '2026-12-14',
          metrics: [],
          available: false,
          gated: true,
          notices: [
            'Historia to snapshoty zagregowanych danych źródłowych — brak danych nie oznacza braku zmian; bieżące widoki pozostają current-only.',
          ],
        }),
      }),
    )
    await page.route(/\/api\/v1\/watchdogs(?:\?.*)?$/, (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({ items: [], total: 0, limit: 50, offset: 0 }),
      }),
    )

    await gotoFixture(page, '/network?tab=history')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })

    await expect(page.getByText('Dane historii są niedostępne')).toBeVisible()
    await expect(
      page.getByText(
        'Źródła historii są wyłączone lub oczekują na weryfikację licencji — trendy i zmiany nie są wyświetlane.',
      ),
    ).toBeVisible()
    await expect(page.locator('figure[data-testid="trend-chart"]')).toHaveCount(0)
    await expect(
      page.getByText('Brak kanału powiadomień — dodaj w Watchdogach'),
    ).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Przejdź do Watchdogów' }),
    ).toHaveAttribute('href', '/watchdogs')

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})


test.describe('network paths and resilience graph tab', () => {
  test('chooses cities, max hops and exclusions, shows path cards, warnings and map links', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const pathRequests: URL[] = []
    page.on('request', (request) => {
      if (request.url().includes('/api/infra/v1/network/graph/paths')) {
        pathRequests.push(new URL(request.url()))
      }
    })

    await gotoFixture(page, '/network?tab=graph')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('tab', { name: 'Ścieżki i odporność', exact: true }),
    ).toHaveAttribute('aria-selected', 'true')
    await expect(
      page.getByRole('heading', {
        level: 2,
        name: 'Ścieżki i odporność',
        exact: true,
      }),
    ).toBeVisible()
    await expect(page.getByTestId('network-graph-logical-notice')).toContainText(
      'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.',
    )
    await expect(page.getByTestId('network-graph-attribution')).toContainText(
      'OpenStreetMap',
    )
    await expect(page.getByTestId('network-graph-select-prompt')).toBeVisible()

    await selectOption(page, 'Miasto początkowe', 'Testowo (PL)')
    await selectOption(page, 'Miasto końcowe', 'Testburg (DE)')
    await expect
      .poll(() => searchParam(page, 'graph_from'))
      .toBe('1')
    await expect
      .poll(() => searchParam(page, 'graph_to'))
      .toBe('2')
    const cards = page.getByTestId('network-graph-path-card')
    await expect(cards).toHaveCount(2)
    await expect
      .poll(() => pathRequests.at(-1)?.searchParams.get('max_hops'))
      .toBe('4')

    const firstCard = cards.first()
    await expect(firstCard).toContainText('123,4 km')
    await expect(firstCard).toContainText('1,2 Gb/s')
    await expect(firstCard).toContainText(
      'Bottleneck pojemności wyznaczony z wszystkich odcinków ścieżki — wartość minimalna z deklarowanych pojemności tras.',
    )
    await expect(
      firstCard.getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute(
      'href',
      '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=0',
    )
    const secondCard = cards.nth(1)
    await expect(secondCard).toContainText('Brak danych')
    await expect(
      secondCard.getByTestId('network-graph-approximate-warning'),
    ).toContainText(/przybliż/)
    await expect(secondCard).toContainText(
      'Bottleneck pojemności dostępny tylko, gdy wszystkie odcinki mają znaną pojemność; brak danych nie jest uzupełniany szacunkiem.',
    )
    await expect(secondCard).toContainText('Odcinek przybliżony')
    await expect(
      secondCard.getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute(
      'href',
      '/map?layers=path-highlight&pathFrom=1&pathTo=2&pathMinHops=4&pathIndex=1',
    )

    await selectOption(page, 'Maksymalna liczba przeskoków', '2 przeskoki')
    await expect
      .poll(() => searchParam(page, 'graph_max_hops'))
      .toBe('2')
    await expect
      .poll(() => pathRequests.at(-1)?.searchParams.get('max_hops'))
      .toBe('2')

    await page.getByLabel('Unikane kraje (ISO2)').fill('fr')
    await page.getByLabel('Unikane trasy (ID)').fill('31')
    await page.getByRole('button', { name: 'Zastosuj filtry' }).click()
    await expect
      .poll(() => searchParam(page, 'avoid_countries'))
      .toBe('FR')
    await expect
      .poll(() => searchParam(page, 'avoid_routes'))
      .toBe('31')
    await expect
      .poll(() => pathRequests.at(-1)?.searchParams.get('avoid_country'))
      .toBe('FR')
    await expect
      .poll(() => pathRequests.at(-1)?.searchParams.get('avoid_route_id'))
      .toBe('31')
    await expect(cards).toHaveCount(1)
    await expect(cards.first()).toContainText('TEST-EMODNET-1')

    await page.getByLabel('Unikane kraje (ISO2)').fill('pl')
    await page.getByRole('button', { name: 'Zastosuj filtry' }).click()
    await expect
      .poll(() => pathRequests.at(-1)?.searchParams.get('avoid_country'))
      .toBe('PL')
    await expect(page.getByText('Brak ścieżek')).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('simulates city and route failures with Polish labels, counts, tables and 404 state', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const resilienceRequests: URL[] = []
    page.on('request', (request) => {
      if (request.url().includes('/api/infra/v1/network/graph/resilience')) {
        resilienceRequests.push(new URL(request.url()))
      }
    })

    await gotoFixture(page, '/network?tab=graph&graph_from=1&graph_to=2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByTestId('network-resilience-logical-notice'),
    ).toContainText(
      'To symulacja logiczna, nie przewidywanie rzeczywistej awarii.',
    )
    await expect(page.getByTestId('network-resilience-result')).toHaveCount(0)

    await page.getByLabel('ID miasta').fill('1')
    await page.getByRole('button', { name: 'Symuluj uszkodzenie' }).click()
    await expect
      .poll(() => resilienceRequests.at(-1)?.searchParams.get('fail_city_id'))
      .toBe('1')
    const result = page.getByTestId('network-resilience-result')
    await expect(result).toBeVisible()
    await expect(page.getByTestId('network-resilience-removed')).toContainText(
      'Testowo',
    )
    await expect(
      page.getByTestId('network-resilience-before-connected-pairs'),
    ).toContainText('1')
    await expect(
      page.getByTestId('network-resilience-after-affected-routes'),
    ).toContainText('2')
    const affectedRows = page.getByTestId(
      'network-resilience-affected-route-row',
    )
    await expect(affectedRows).toHaveCount(2)
    await expect(affectedRows.first()).toContainText('TEST-CABLE-1')
    await expect(affectedRows.first()).toContainText('Usunięto miasto')
    const isolatedRows = page.getByTestId(
      'network-resilience-isolated-city-row',
    )
    await expect(isolatedRows).toHaveCount(1)
    await expect(isolatedRows.first()).toContainText('Testburg')
    await expect(isolatedRows.first()).toContainText('DE')
    await expect(result).not.toContainText('CITY_REMOVED')

    await selectOption(page, 'Rodzaj uszkodzenia', 'Trasa')
    await page.getByLabel('ID trasy').fill('31')
    await page.getByRole('button', { name: 'Symuluj uszkodzenie' }).click()
    await expect
      .poll(() => resilienceRequests.at(-1)?.searchParams.get('fail_route_id'))
      .toBe('31')
    await expect(affectedRows).toHaveCount(1)
    await expect(affectedRows.first()).toContainText('Usunięto trasę')
    await expect(page.getByTestId('network-resilience-removed')).toContainText(
      'TEST-CABLE-1',
    )

    await page.getByLabel('ID trasy').fill('999')
    await page.getByRole('button', { name: 'Symuluj uszkodzenie' }).click()
    await expect
      .poll(() => resilienceRequests.at(-1)?.searchParams.get('fail_route_id'))
      .toBe('999')
    await expect(page.getByText(/Nie znaleziono celu symulacji/)).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean({
      allowConsoleErrors: [/Failed to load resource.*404/],
      allowFailedResponses: [/404 .*\/api\/infra\/v1\/network\/graph\/resilience/],
    })
  })

  test('shows the gated empty state for graph paths and resilience', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await page.route('**/api/infra/v1/network/graph/paths*', (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          generated_at: '2026-12-14T12:00:00Z',
          gated: true,
          from_city_id: 1,
          to_city_id: 2,
          max_hops: 4,
          logical_notice:
            'Ścieżka wyznaczona z tras/segmentów źródłowych — nie jest to fizyczny pomiar ani gwarancja routingu BGP.',
          paths: [],
        }),
      }),
    )
    await page.route('**/api/infra/v1/network/graph/resilience*', (route) =>
      route.fulfill({
        status: 200,
        contentType: 'application/json',
        body: JSON.stringify({
          generated_at: '2026-12-14T12:00:00Z',
          gated: true,
          removed: { kind: 'COUNTRY', id_code: 'PL', name: 'Polska' },
          before: { routes: 0, landings: 0, connected_pairs: 0 },
          after: {
            routes: 0,
            landings: 0,
            affected_routes: 0,
            affected_landings: 0,
          },
          affected_routes: [],
          isolated_cities: [],
          logical_notice:
            'To symulacja logiczna, nie przewidywanie rzeczywistej awarii.',
        }),
      }),
    )

    await gotoFixture(page, '/network?tab=graph&graph_from=1&graph_to=2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-graph-gated')).toContainText(
      /wyłączone/,
    )
    await expect(page.getByTestId('network-graph-path-card')).toHaveCount(0)

    await selectOption(page, 'Rodzaj uszkodzenia', 'Kraj')
    await page.getByLabel('Kod kraju (ISO2)').fill('pl')
    await page.getByRole('button', { name: 'Symuluj uszkodzenie' }).click()
    await expect(page.getByTestId('network-resilience-gated')).toBeVisible()
    await expect(page.getByTestId('network-resilience-removed')).toContainText(
      'Polska',
    )
    await expect(page.getByTestId('network-resilience-affected-route-row')).toHaveCount(0)
    await expect(page.getByTestId('network-resilience-isolated-city-row')).toHaveCount(0)

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})

test.describe('network favorites', () => {
  test('toggles a network city favorite, shows it on /favorites with a link, and removes it', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    const cityRow = page
      .getByTestId('network-city-row')
      .filter({ hasText: 'Testowo' })
    await cityRow.getByRole('button', { name: 'Szczegóły' }).click()
    const panel = page.getByTestId('city-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'Testowo' }),
    ).toBeVisible()

    const toggle = panel.getByRole('button', { name: 'Dodaj do ulubionych' })
    await toggle.click()
    await expect(
      panel.getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')

    await gotoFixture(page, '/favorites')
    await waitForRouteReady(page, { heading: 'Ulubione' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Miasta' }),
    ).toBeVisible()
    const row = page.getByTestId('favorite-row').filter({ hasText: 'Testowo' })
    await expect(row).toBeVisible()
    await expect(row.getByRole('link', { name: 'Testowo' })).toHaveAttribute(
      'href',
      '/network?tab=cities&city=1',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await row
      .getByRole('button', { name: 'Usuń z ulubionych: Testowo' })
      .click()
    await expect(row).toHaveCount(0)
    issues.expectClean()
  })

  test('toggles an ASN favorite, opens its ASN number from /favorites, and removes it', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=routing&asn=64500')
    const panel = page.getByTestId('asn-detail-panel')
    await expect(
      panel.getByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeVisible()

    await panel.getByRole('button', { name: 'Dodaj do ulubionych' }).click()
    await expect(
      panel.getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')

    await gotoFixture(page, '/favorites')
    await waitForRouteReady(page, { heading: 'Ulubione' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'ASN' }),
    ).toBeVisible()
    const row = page.getByTestId('favorite-row').filter({ hasText: 'Test AS' })
    const link = row.getByRole('link', { name: 'Test AS' })
    await expect(link).toHaveAttribute(
      'href',
      '/network?tab=routing&asn=64500',
    )
    await link.click()
    await expect.poll(() => searchParam(page, 'asn')).toBe('64500')
    await expect(
      page
        .getByTestId('asn-detail-panel')
        .getByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeVisible()

    await gotoFixture(page, '/favorites')
    await waitForRouteReady(page, { heading: 'Ulubione' })
    const rowAgain = page
      .getByTestId('favorite-row')
      .filter({ hasText: 'Test AS' })
    await expect(rowAgain).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await rowAgain
      .getByRole('button', { name: 'Usuń z ulubionych: Test AS' })
      .click()
    await expect(rowAgain).toHaveCount(0)
    issues.expectClean()
  })
})
