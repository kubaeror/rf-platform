import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  isMobileViewport,
  prepareFixturePage,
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
    await expect(ixpRow).toContainText('RS peer: 1')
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
    await expect(sourceRows).toHaveCount(7)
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
      'WIKIDATA',
    ]) {
      await expect(sourceRows.filter({ hasText: activeKey })).toContainText(
        'Aktywne',
      )
    }
    const futureRow = sourceRows.filter({ hasText: 'FUTURE_SOURCE' })
    await expect(futureRow).toContainText('Oczekuje na zgodę')
    await expect(futureRow).toContainText('Brak danych')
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
})
