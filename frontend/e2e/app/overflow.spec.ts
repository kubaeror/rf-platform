import { expect, test } from '@playwright/test'

import {
  APP_ROUTES,
  LOGIN_HEADING,
  LOGIN_PATH,
} from './routes'
import {
  expectHeadingOrder,
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  expectResponsiveNavigation,
  expectSingleH1,
  gotoFixture,
  openComparePanel,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

async function selectOption(
  page: import('@playwright/test').Page,
  comboboxName: string,
  optionName: string,
) {
  await page
    .getByRole('combobox', { name: comboboxName, exact: true })
    .click()
  await page
    .getByRole('option', { name: optionName, exact: true })
    .click()
}

async function openSatelliteDrawer(
  page: import('@playwright/test').Page,
) {
  await gotoFixture(page, '/open-data/satellites?sat=25544')
  const dialog = page.getByRole('dialog', { name: 'ISS' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByTestId('satellite-transponders-table')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)

  await dialog.getByRole('button', { name: 'Oblicz przeloty' }).click()
  await expect(dialog.getByTestId('satellite-passes-table')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)
  return dialog
}


async function openSatelliteReminderDialog(
  page: import('@playwright/test').Page,
) {
  await gotoFixture(page, '/open-data/satellites?sat=25544')
  const drawer = page.getByRole('dialog', { name: 'ISS' })
  await expect(drawer).toBeVisible()
  await drawer.getByRole('button', { name: 'Przypomnij o przelotach' }).click()
  const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByTestId('watchdog-satellite-target')).toHaveText(
    'ISS · NORAD 25544',
  )
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)
  return { drawer, dialog }
}

async function checkAllRoutes(page: import('@playwright/test').Page) {
  for (const route of APP_ROUTES) {
    await gotoFixture(page, route.path)
    await waitForRouteReady(page, route)

    await expect(page.locator('main')).toBeVisible()
    if (route.heading) {
      await expectSingleH1(page, route.heading)
      await expect(page.getByTestId('page-header')).toBeVisible()
    } else {
      await expect(
        page.getByRole('region', { name: route.region, exact: true }),
      ).toBeVisible()
    }

    await expectResponsiveNavigation(page)

    if (route.path === '/about') {
      await gotoFixture(page, '/about?sekcja=zrodla')
      await waitForRouteReady(page, { heading: 'O platformie' })
      await expect(
        page.getByRole('heading', { level: 2, name: 'Źródła i licencje' }),
      ).toBeVisible()
      await expect(page.getByTestId('about-source-RRL')).toBeVisible()
      await expectNoHorizontalOverflow(page)
    }

    if (route.path === '/map') {
      await expect(page.getByTestId('map-date-chip')).toBeVisible()
      await expect(page.getByTestId('time-travel-control')).toBeVisible()
      await expect(
        page.getByRole('button', { name: /Warstwy \(aktywne:/ }),
      ).toBeVisible()
      await expect(
        page.getByRole('button', { name: 'Szukaj i filtruj' }),
      ).toBeVisible()
      await expect(
        page.getByRole('button', { name: 'Widoki' }),
      ).toBeVisible()
    }

    await expectNoHorizontalOverflow(page)
  }
}

async function checkReportRoutes(page: import('@playwright/test').Page) {
  await gotoFixture(page, '/stations/station-1/print')
  await expect(
    page.getByRole('heading', { level: 1, name: 'Raport stacji' }),
  ).toBeVisible()
  await expect(page.locator('main')).toBeVisible()
  await expectSingleH1(page, 'Raport stacji')
  await expectHeadingOrder(page)
  await expect(page.getByText('Warszawa RRL')).toBeVisible()
  await expect(page.getByTestId('report-footer')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)

  await gotoFixture(page, '/bts/uke%3A1111111111111111/print')
  await expect(
    page.getByRole('heading', { level: 1, name: 'Raport BTS' }),
  ).toBeVisible()
  await expect(page.locator('main')).toBeVisible()
  await expectSingleH1(page, 'Raport BTS')
  await expectHeadingOrder(page)
  await expect(page.getByText('PERMIT-ORANGE-LTE')).toBeVisible()
  await expect(page.getByTestId('report-footer')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)
}

async function checkLogin(page: import('@playwright/test').Page) {
  const issues = watchPageIssues(page)

  await gotoFixture(page, LOGIN_PATH)
  await waitForRouteReady(page, { heading: LOGIN_HEADING })
  await expect(page.locator('main')).toBeVisible()
  await expectSingleH1(page, LOGIN_HEADING)
  await expect(
    page.getByRole('form', { name: 'Formularz logowania' }),
  ).toBeVisible()
  await expectNoHorizontalOverflow(page)
  issues.expectClean({ allowAnonymousAuthCheck: true })
  await expectNoSeriousAxeViolations(page)
}

async function checkSearchPalette(page: import('@playwright/test').Page) {
  await gotoFixture(page, '/bts')
  await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
  await page.keyboard.press('Control+k')
  const dialog = page.getByRole('dialog', { name: 'Wyszukiwanie globalne' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByRole('combobox')).toBeFocused()
  await expectNoHorizontalOverflow(page)
  await dialog.getByRole('combobox').fill('Warszawa')
  await expect(dialog.getByRole('option').first()).toBeVisible()
  await expectNoHorizontalOverflow(page)
}

async function checkHelpDialog(page: import('@playwright/test').Page) {
  await gotoFixture(page, '/bts')
  await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

  await page.getByRole('button', { name: 'Szukaj (Ctrl+K)' }).focus()
  await page.keyboard.press('?')

  const dialog = page.getByRole('dialog', { name: 'Pomoc i skróty' })
  await expect(dialog).toBeVisible()
  await expect(
    dialog.getByRole('tab', { name: 'Skróty klawiszowe' }),
  ).toHaveAttribute('aria-selected', 'true')
  await expect(dialog.getByRole('table')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)

  await dialog.getByRole('tab', { name: 'Słowniczek' }).click()
  await expect(
    dialog.getByRole('searchbox', { name: 'Szukaj w słowniczku' }),
  ).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)

  await dialog.getByRole('tab', { name: 'Pomoc' }).click()
  await expect(
    dialog.getByRole('link', { name: 'Polityka eksportu danych' }),
  ).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)

  await dialog.getByRole('button', { name: 'Zamknij' }).click()
  await expect(dialog).toHaveCount(0)
}

async function checkLocalDataDialog(page: import('@playwright/test').Page) {
  await gotoFixture(page, '/bts')
  await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
  await page
    .getByRole('button', { name: 'Menu użytkownika: anna, Administrator' })
    .click()
  await page.getByRole('menuitem', { name: 'Dane lokalne' }).click()
  const dialog = page.getByRole('dialog', { name: 'Dane lokalne' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByTestId('cache-stats')).toBeVisible()
  await expect(dialog.getByTestId('offline-map-note')).toBeVisible()
  await expectNoHorizontalOverflow(page)
  await expectNoSeriousAxeViolations(page)
  await dialog.getByRole('button', { name: 'Zamknij' }).click()
  await expect(dialog).toHaveCount(0)
}

test.describe('hard viewport overflow coverage', () => {
  test('360x800 covers every app route without horizontal overflow', async ({
    page,
  }, testInfo) => {
    test.setTimeout(120_000)
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkAllRoutes(page)
    issues.expectClean()
  })

  test('1024x768 covers every app route without horizontal overflow', async ({
    page,
  }, testInfo) => {
    test.setTimeout(120_000)
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkAllRoutes(page)
    issues.expectClean()
  })

  test('analytics county choropleth and BTS section fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/analytics')
    await waitForRouteReady(page, { heading: 'Pokrycie' })
    await expect(page.getByTestId('bts-analytics-section')).toBeVisible()
    await expectNoHorizontalOverflow(page)

    await page.getByRole('radio', { name: 'Powiaty' }).click()
    await expect(
      page.getByRole('img', { name: /Mapa pokrycia powiatów/ }),
    ).toBeVisible()
    const list = page.getByTestId('choropleth-region-list')
    await list.getByRole('button', { name: /Warszawa/ }).click()
    await expect(page).toHaveURL(/region=1465/)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('BTS mobile cards fit at 360x800 with fields, keyboard actions and axe', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const table = page.getByTestId('bts-table')
    await expect(
      table.locator('[data-slot="data-table"]').first(),
    ).toHaveAttribute('data-mode', 'cards')
    const card = table
      .locator('[data-slot="data-table-card"]')
      .filter({ hasText: 'uke:1111111111111111' })
      .first()
    await expect(card).toBeVisible()
    for (const expected of [
      'Orange',
      'uke:1111111111111111',
      'Połączone',
      'Aktywna',
      '99%',
      'Warszawa',
      'UKE — pozwolenie',
      'OpenCelliD — obserwacja',
    ]) {
      await expect(card).toContainText(expected)
    }
    const details = card.getByRole('button', { name: 'Szczegóły' })
    const showOnMap = card.getByRole('button', { name: 'Pokaż na mapie' })
    await expect(details).toBeVisible()
    await expect(showOnMap).toBeVisible()

    await showOnMap.focus()
    await expect(showOnMap).toBeFocused()
    await details.focus()
    await expect(details).toBeFocused()
    await page.keyboard.press('Enter')
    await expect(page.getByTestId('bts-detail-drawer')).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('station and BTS print reports fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkReportRoutes(page)
    issues.expectClean()
  })

  test('station and BTS print reports fit at 1024x768', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkReportRoutes(page)
    issues.expectClean()
  })

  test('login fits at 360x800', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )

    await prepareFixturePage(page, { auth: false })
    await checkLogin(page)
  })

  test('login fits at 1024x768', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )

    await prepareFixturePage(page, { auth: false })
    await checkLogin(page)
  })

  test('search palette fits at 360x800', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    await checkSearchPalette(page)
  })

  test('search palette fits at 1024x768', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    await checkSearchPalette(page)
  })

  test('help dialog fits at 360x800', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkHelpDialog(page)
    issues.expectClean()
  })

  test('help dialog fits at 1024x768', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkHelpDialog(page)
    issues.expectClean()
  })

  test('local data dialog fits at 360x800', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkLocalDataDialog(page)
    issues.expectClean()
  })

  test('local data dialog fits at 1024x768', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await checkLocalDataDialog(page)
    issues.expectClean()
  })

  test('network city comparison panel fits at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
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
    await rows
      .filter({ hasText: 'Testburg' })
      .getByRole('button', { name: 'Porównaj' })
      .click()
    const compare = page.getByTestId('city-compare')
    await expect(compare).toBeVisible()
    await expect(compare).toContainText('Testowo')
    await expect(compare).toContainText('Testburg')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await compare.getByRole('link', { name: 'Wyczyść porównanie' }).click()
    await expect(compare).toHaveCount(0)
    await expect.poll(() => new URL(page.url()).searchParams.get('compare')).toBeNull()
    issues.expectClean()
  })

  test('network route detail, city comparison and bandwidth filter fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=routes&route=32')
    const panel = page.getByTestId('route-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'TEST-EMODNET-1' }),
    ).toBeVisible()
    await expect(
      panel.getByRole('note').filter({ hasText: 'Trasa przybliżona' }),
    ).toBeVisible()
    await expect(panel).toContainText('Brak danych')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect
      .poll(() => new URL(page.url()).searchParams.get('route'))
      .toBeNull()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('tab'))
      .toBe('routes')

    await gotoFixture(page, '/network?compare=1,2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    const compare = page.getByTestId('city-compare')
    await expect(compare).toBeVisible()
    await expect(compare).toContainText('Połączenia')
    await expect(compare.getByTestId('city-compare-connections-1')).toHaveText(
      '2',
    )
    await expect(compare.getByTestId('city-compare-connections-2')).toHaveText(
      '1',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await compare.getByRole('link', { name: 'Wyczyść porównanie' }).click()
    await expect(compare).toHaveCount(0)
    await expect
      .poll(() => new URL(page.url()).searchParams.get('compare'))
      .toBeNull()

    await gotoFixture(page, '/network?tab=bandwidth')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Przepustowość' }),
    ).toBeVisible()
    await selectOption(
      page,
      'Filtr źródła przepustowości',
      'Speedtest by Ookla',
    )
    await selectOption(page, 'Filtr typu sieci', 'Stacjonarna')
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        return `${params.get('source')}|${params.get('network_kind')}`
      })
      .toBe('OOKLA_OPEN|FIXED')
    await expect(
      page.getByTestId('network-bandwidth-measured-row'),
    ).toHaveCount(1)
    await expect(
      page.getByText('Brak danych dla wybranych filtrów lub źródła'),
    ).toHaveCount(2)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('network routing list, filters and ASN detail fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=routing&asn=64500')
    const panel = page.getByTestId('asn-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'AS64500 — Test AS' }),
    ).toBeVisible()
    await expect(panel).toContainText('198.51.100.0/24')
    await expect(panel).toContainText('2001:db8::/32')
    await expect(panel).toContainText('TEST-IX-A')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect
      .poll(() => new URL(page.url()).searchParams.get('asn'))
      .toBeNull()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('tab'))
      .toBe('routing')

    await expect(
      page.getByRole('heading', { level: 2, name: 'ASN i routing' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-asn-row')).toHaveCount(2)
    await selectOption(page, 'Filtr relacji', 'Peer')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('relationship'))
      .toBe('PEER')
    await expect(
      page.getByTestId('network-routing-peering-row'),
    ).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await page.getByLabel('Prefiks', { exact: true }).fill('198.51.100.0/24')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('prefix'))
      .toBe('198.51.100.0/24')
    await expect(
      page.getByTestId('network-routing-prefix-row'),
    ).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('network outages list, filters, metrics and IXP fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=outages')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Awarie i ruch' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-outage-row')).toHaveCount(3)
    await expect(page.getByTestId('network-metric-row')).toHaveCount(6)
    await expect(page.getByTestId('network-ixp-traffic-row')).toHaveCount(2)
    await expect(
      page.getByRole('img', { name: /^Najnowsza wartość:/ }).first(),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByLabel('Kraj (ISO2)').fill('de')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('outages_country'))
      .toBe('DE')
    await expect(page.getByTestId('network-outage-row')).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('outages_country'))
      .toBeNull()
    const asn = page.getByLabel('ASN', { exact: true })
    await asn.fill('64500')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('outages_asn'))
      .toBe('64500')
    await expect(page.getByTestId('network-outage-row')).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByLabel('Data od').fill('2026-12-01')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('outages_from'))
      .toBe('2026-12-01')
    await page.getByLabel('Data do').fill('2026-12-31')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('outages_to'))
      .toBe('2026-12-31')
    await expect(page.getByTestId('network-outage-row')).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('network coverage packs, filters and tables fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=coverage')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Pokrycie' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-coverage-pack-card')).toHaveCount(4)
    await expect(page.getByTestId('network-coverage-unit-row')).toHaveCount(14)
    await expect(page.getByTestId('network-coverage-country-row')).toHaveCount(4)
    await expect(
      page.getByTestId('network-coverage-technology-row'),
    ).toHaveCount(8)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await selectOption(page, 'Filtr technologii pokrycia', 'Stacjonarna')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('coverage_tech'))
      .toBe('FIXED')
    await selectOption(
      page,
      'Filtr metryki pokrycia',
      'Maksymalna przepustowość pobierania',
    )
    await expect
      .poll(() => new URL(page.url()).searchParams.get('coverage_metric'))
      .toBe('MAX_DOWNLOAD_MBPS')
    await expect(page.getByTestId('network-coverage-unit-row')).toHaveCount(1)
    await expect(page.getByTestId('network-coverage-unit-row').first()).toContainText(
      '940,5 Mbps',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('network facility detail and empty energy panel fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=facilities&facility=100')
    const panel = page.getByTestId('facility-detail-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('heading', { name: 'Test Data Center A' }),
    ).toBeVisible()
    await expect(panel).toContainText('1,4')
    await expect(panel).toContainText('1,2 km')
    await expect(panel).toContainText('8,4 km')
    await expect(panel).toContainText(
      'Odległość do sieci OSM jest przybliżeniem topologicznym, nie gwarancją przyłącza.',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)
    await expect
      .poll(() => new URL(page.url()).searchParams.get('facility'))
      .toBeNull()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('tab'))
      .toBe('facilities')

    await gotoFixture(page, '/network?tab=facilities&facility=101')
    const emptyPanel = page.getByTestId('facility-detail-panel')
    await expect(emptyPanel).toBeVisible()
    await expect(
      emptyPanel.getByRole('heading', { name: 'Test Data Center B' }),
    ).toBeVisible()
    await expect(emptyPanel).toContainText('Brak danych — nie szacujemy.')
    await expect(emptyPanel).toContainText(
      'Brak danych energii/PUE — nie szacujemy.',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('network history charts, changes and watchlist fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=history')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Historia i trendy' }),
    ).toBeVisible()
    await expect(page.locator('figure[data-testid="trend-chart"]')).toHaveCount(5)
    await expect(page.getByTestId('network-history-change-row')).toHaveCount(7)
    await expect(page.getByTestId('network-watchlist-row')).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('radio', { name: '30 dni', exact: true }).click()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('history_range'))
      .toBe('30d')
    await expect(page.getByLabel('Klucz encji trendu')).toBeVisible()
    await expect(page.getByLabel('Klucz encji watchlisty')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('station comparison panel fits at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const dialog = await openComparePanel(page)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('station comparison panel fits at 1024x768', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const dialog = await openComparePanel(page)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('satellite detail drawer fits at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const dialog = await openSatelliteDrawer(page)
    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('satellite detail drawer fits at 1024x768', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const dialog = await openSatelliteDrawer(page)
    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('satellite reminder dialog fits at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const { drawer, dialog } = await openSatelliteReminderDialog(page)
    await dialog.getByRole('button', { name: 'Anuluj' }).click()
    await expect(dialog).toHaveCount(0)
    await drawer.getByRole('button', { name: 'Zamknij' }).click()
    await expect(drawer).toHaveCount(0)
    issues.expectClean()
  })

  test('satellite reminder dialog fits at 1024x768', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop-1024',
      'Runs in the dedicated 1024px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const { drawer, dialog } = await openSatelliteReminderDialog(page)
    await dialog.getByRole('button', { name: 'Anuluj' }).click()
    await expect(dialog).toHaveCount(0)
    await drawer.getByRole('button', { name: 'Zamknij' }).click()
    await expect(drawer).toHaveCount(0)
    issues.expectClean()
  })
  test('network graph paths and resilience panel fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/network?tab=graph&graph_from=1&graph_to=2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Ścieżki i odporność' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-graph-path-card')).toHaveCount(2)
    await expect(page.getByTestId('network-graph-logical-notice')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByLabel('ID miasta').fill('1')
    await page.getByRole('button', { name: 'Symuluj uszkodzenie' }).click()
    await expect(page.getByTestId('network-resilience-result')).toBeVisible()
    await expect(
      page.getByTestId('network-resilience-affected-route-row'),
    ).toHaveCount(2)
    await expect(
      page.getByTestId('network-resilience-isolated-city-row'),
    ).toHaveCount(1)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('enriched map layers and path highlight fit at 360x800', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile-360',
      'Runs in the dedicated 360px project.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(
      page,
      '/map?layers=network-performance,network-coverage,network-asn-presence,network-outage-events,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=1',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-path-highlight-status'),
    ).toContainText('Ścieżka analityczna — nie plan trasy')
    await expect(page.getByTestId('map-export-notice')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByTestId('network-performance-legend'),
    ).toBeVisible()
    await expect(dialog.getByTestId('path-highlight-legend')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

})
