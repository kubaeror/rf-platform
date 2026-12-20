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
  isDesktopViewport,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('fixture route smoke and axe', () => {
  test('login page renders without errors and passes axe', async ({ page }) => {
    await prepareFixturePage(page, { auth: false })
    const issues = watchPageIssues(page)

    await gotoFixture(page, LOGIN_PATH)
    await waitForRouteReady(page, { heading: LOGIN_HEADING })

    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, LOGIN_HEADING)
    await expect(
      page.getByRole('form', { name: 'Formularz logowania' }),
    ).toBeVisible()
    await expect(page.getByLabel('Nazwa użytkownika')).toBeVisible()
    await expect(page.getByLabel('Hasło', { exact: true })).toBeVisible()

    await expectNoHorizontalOverflow(page)
    issues.expectClean({ allowAnonymousAuthCheck: true })
    await expectNoSeriousAxeViolations(page)
  })

  for (const route of APP_ROUTES) {
    test(`${route.path} renders a landmark, has no overflow, and passes axe`, async ({
      page,
    }) => {
      await prepareFixturePage(page, { auth: true })
      const issues = watchPageIssues(page)

      await gotoFixture(page, route.path)
      await waitForRouteReady(page, route)

      await expect(page.locator('main')).toBeVisible()
      if (route.heading) {
        await expectSingleH1(page, route.heading)
      } else {
        await expect(
          page.getByRole('region', { name: route.region, exact: true }),
        ).toBeVisible()
      }

      if (route.heading) {
        await expect(page.getByTestId('page-header')).toBeVisible()
      }

      await expectResponsiveNavigation(page)
      await expectNoHorizontalOverflow(page)
      issues.expectClean()
      await expectNoSeriousAxeViolations(page)
    })
  }

  test('unknown route renders a Polish 404 with one h1, main landmark, no overflow, and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/nie-istnieje')
    await waitForRouteReady(page, { heading: 'Nie znaleziono strony' })
    await expect(page.getByTestId('not-found')).toBeVisible()
    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, 'Nie znaleziono strony')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
    await expectNoSeriousAxeViolations(page)
  })

  test('global search palette opens with Ctrl+K on /map and /bts, navigates to a result, and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const path of ['/map', '/bts']) {
      await gotoFixture(page, path)
      if (path === '/map') {
        await waitForRouteReady(page, { region: 'Mapa stacji' })
      } else {
        await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
      }

      await expect(
        page.getByRole('button', { name: 'Szukaj (Ctrl+K)' }),
      ).toBeVisible()

      await page.keyboard.press('Control+k')
      const dialog = page.getByRole('dialog', {
        name: 'Wyszukiwanie globalne',
      })
      await expect(dialog).toBeVisible()
      const combobox = dialog.getByRole('combobox', {
        name: 'Szukaj w portalu',
      })
      await expect(combobox).toBeFocused()
      await expectNoHorizontalOverflow(page)

      await combobox.fill('Warszawa')
      await expect(
        dialog.getByRole('option', { name: /Warszawa RRL/ }),
      ).toBeVisible()
      await expect(
        dialog.getByRole('group', { name: 'Stacje' }),
      ).toBeVisible()
      await expect(dialog.getByRole('group', { name: 'BTS' })).toBeVisible()
      await expect(
        dialog.getByRole('group', { name: 'Radiofonia' }),
      ).toBeVisible()
      await expect(
        dialog.getByRole('group', { name: 'Sieci amatorskie' }),
      ).toBeVisible()
      await expectNoSeriousAxeViolations(page)

      await combobox.press('Enter')
      await expect(dialog).toHaveCount(0)
      await expect(page).toHaveURL(
        /\/map\?station=station-1&layers=stations$/,
      )
    }

    issues.expectClean()
  })

  test('changes page is reachable from the Pulpit menu and exercises station diff and BTS filters', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/')
    await waitForRouteReady(page, { heading: 'Pulpit' })

    if (isDesktopViewport(page)) {
      await page
        .getByRole('navigation', { name: 'Menu główne', exact: true })
        .getByRole('link', { name: 'Zmiany', exact: true })
        .click()
    } else {
      await page.getByRole('button', { name: 'Więcej' }).click()
      const sheet = page.getByRole('dialog', { name: 'Więcej' })
      await expect(sheet).toBeVisible()
      await sheet.getByRole('link', { name: 'Zmiany', exact: true }).click()
      await expect(sheet).toHaveCount(0)
    }

    await expect(page).toHaveURL(/\/changes$/)
    await waitForRouteReady(page, { heading: 'Zmiany' })
    await expect(page.getByLabel('Data od')).toHaveValue('2026-11-14')
    await expect(page.getByLabel('Data do')).toHaveValue('2026-12-14')
    await expect(page.getByTestId('station-diff-row-station-1')).toContainText(
      'Warszawa RRL',
    )

    await page.getByLabel('Data od').fill('2026-12-20')
    await expect(page.getByTestId('changes-date-error')).toContainText(
      'Data „Od” nie może być późniejsza niż data „Do”.',
    )
    await expect(page).toHaveURL(/\/changes$/)

    await page.getByLabel('Data do').fill('2026-12-25')
    await expect(page.getByTestId('changes-date-error')).toHaveCount(0)
    await expect
      .poll(() => {
        const url = new URL(page.url())
        return `${url.searchParams.get('from')}|${url.searchParams.get('to')}`
      })
      .toBe('2026-12-20|2026-12-25')
    await expect(page.getByTestId('station-diff-row-station-1')).toBeVisible()

    await page.getByRole('tab', { name: 'BTS', exact: true }).click()
    await expect(page).toHaveURL(/\/changes\?tab=bts$/)
    await expect(page.getByTestId('bts-event-row-5')).toContainText(
      'Zmiana dopasowania BTS',
    )
    await expect(
      page
        .getByTestId('bts-event-row-5')
        .getByRole('link', { name: 'cell:42', exact: true }),
    ).toHaveAttribute('href', '/bts?site=cell%3A42')
    await expect(page.getByTestId('bts-event-row-1')).toContainText(
      'uke:1111111111111111',
    )

    await page
      .getByRole('combobox', { name: 'Typ zdarzenia', exact: true })
      .click()
    await page.getByRole('option', { name: 'Nowy BTS', exact: true }).click()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('eventType'))
      .toBe('BTS_NEW')
    await expect(page.getByTestId('bts-event-row-1')).toBeVisible()
    await expect(page.getByTestId('bts-event-row-5')).toHaveCount(0)

    const siteKeyInput = page.getByLabel('Klucz stacji (site_key)')
    await siteKeyInput.fill('office:12')
    await expect(page.getByRole('alert')).toContainText(
      'Nieprawidłowy format klucza stacji',
    )
    expect(new URL(page.url()).searchParams.get('siteKey')).toBeNull()

    await siteKeyInput.fill('uke:1111111111111111')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('siteKey'))
      .toBe('uke:1111111111111111')
    await expect(page.getByTestId('bts-event-row-1')).toBeVisible()

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('tools page computes Maidenhead locator, link budget, and map link client-side', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/tools')
    await waitForRouteReady(page, { heading: 'Narzędzia' })

    await expect(page.getByTestId('tools-locator-output')).toHaveText(
      'KO02mf',
    )
    await expect(page.getByTestId('tools-coord-dms')).toHaveText(
      `52°13'46.9"N 21°00'43.9"E`,
    )
    await expect(page.getByTestId('tools-link-audibility')).toHaveText(
      'W zasięgu',
    )
    await expect(page.getByTestId('tools-distance')).toContainText(/252/)
    await expect(
      page.getByRole('link', { name: 'Pokaż na mapie' }),
    ).toHaveAttribute('href', '/map?lat=52.2297&lon=21.0122&z=11')

    await page.getByLabel('Lokator Maidenhead').fill('JO90xb')
    await expect(page.getByTestId('tools-locator-center')).toContainText(/50/)

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('map measurement tool measures the distance between two clicks', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    await page.getByRole('button', { name: 'Pomiar' }).click()
    const panel = page.getByTestId('measure-panel')
    await expect(panel).toBeVisible()
    await expect(
      panel.getByRole('radiogroup', { name: 'Tryb pomiaru' }),
    ).toBeVisible()

    const canvas = page.getByTestId('map-canvas')
    const box = await canvas.boundingBox()
    expect(box).not.toBeNull()
    await page.mouse.click(box!.x + box!.width * 0.52, box!.y + box!.height * 0.3)
    await expect(panel).toContainText(/punkt B/i)
    await page.mouse.click(box!.x + box!.width * 0.6, box!.y + box!.height * 0.42)
    await expect(page.getByTestId('measure-distance')).toBeVisible()
    await expect(page.getByTestId('measure-distance')).toContainText(/km|m/i)
    await expect(page.getByTestId('measure-azimuth-ab')).toContainText('°')

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('about sources tab shows licences, statuses, attribution, and safe links', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/about?sekcja=zrodla')
    await waitForRouteReady(page, { heading: 'O platformie' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Źródła i licencje' }),
    ).toBeVisible()

    await expect(page.getByText('Cell tower data from OpenCellID')).toBeVisible()
    await expect(page.getByTestId('about-source-RRL')).toContainText(
      'RRL registry',
    )
    await expect(page.getByTestId('about-source-PEERINGDB')).toContainText(
      'Oczekuje na zgodę',
    )
    await expect(page.getByTestId('about-source-DVREF')).not.toContainText(
      'javascript:',
    )
    await expect(
      page.getByText('Dane referencyjne — nie do nawigacji').first(),
    ).toBeVisible()
    await expect(
      page.getByRole('link', {
        name: 'Regulamin źródła: RRL registry',
      }),
    ).toHaveAttribute('href', 'https://dane.gov.pl/pl/dataset/1070')
    await expect(
      page.getByRole('link', { name: /listę linków zewnętrznych/i }),
    ).toHaveAttribute('href', '/open-data/external')

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('open-data index redirect reaches its default route', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/open-data')
    await expect(page).toHaveURL(/\/open-data\/operators$/)
    await waitForRouteReady(page, {
      heading: 'Dane otwarte',
      sectionHeading: 'Operatorzy',
    })
    await expectNoHorizontalOverflow(page)

    issues.expectClean()
  })

  test('satellite detail drawer opens from ?sat=, computes passes, closes cleanly, and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/open-data/satellites?sat=25544')

    const drawer = page.getByRole('dialog', { name: 'ISS' })
    await expect(drawer).toBeVisible()
    await expect(page).toHaveURL(/\/open-data\/satellites\?sat=25544$/)
    await expect(drawer.getByText(/NORAD 25544/)).toBeVisible()
    await expect(drawer.getByText('Na orbicie')).toBeVisible()
    await expect(drawer.getByTestId('satellite-transponders-table')).toContainText(
      '437,800 MHz',
    )
    await expect(drawer.getByTestId('satellite-prediction-note')).toContainText(
      'SGP4',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await drawer.getByRole('button', { name: 'Oblicz przeloty' }).click()
    await expect(drawer.getByTestId('satellite-passes-table')).toBeVisible()
    await expect(drawer.getByTestId('satellite-passes-table')).toContainText(
      /min/,
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const downloadPromise = page.waitForEvent('download')
    await drawer.getByRole('button', { name: 'Eksportuj .ics' }).click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe(
      'rf-passes-25544-20261214.ics',
    )
    await expect(page.getByText('Wyeksportowano plik .ics.')).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(page.getByText('Wyeksportowano plik .ics.')).toHaveCount(0, {
      timeout: 10_000,
    })

    await drawer.getByRole('button', { name: 'Przypomnij o przelotach' }).click()
    const reminder = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(reminder).toBeVisible()
    await expect(reminder.getByTestId('watchdog-satellite-target')).toHaveText(
      'ISS · NORAD 25544',
    )
    await expect(
      reminder.getByLabel('Szerokość geograficzna obserwatora'),
    ).toHaveValue('52.2297')
    await expect(
      reminder.getByLabel('Długość geograficzna obserwatora'),
    ).toHaveValue('21.0122')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await reminder.getByRole('button', { name: 'Anuluj' }).click()
    await expect(reminder).toHaveCount(0)

    await drawer.getByRole('button', { name: 'Zamknij' }).click()
    await expect(page.getByRole('dialog', { name: 'ISS' })).toHaveCount(0)
    await expect(page).not.toHaveURL(/[?&]sat=/)
    await expectNoHorizontalOverflow(page)

    issues.expectClean()
  })

  test('analytics choropleth selects a region, switches metric, and clears the region', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/analytics')
    await waitForRouteReady(page, { heading: 'Pokrycie' })

    await expect(
      page.getByRole('heading', { level: 2, name: 'Choroplet województw' }),
    ).toBeVisible()
    const map = page.getByRole('img', { name: /Mapa pokrycia województw/ })
    await expect(map).toBeVisible()
    await expect(page.getByTestId('choropleth-region-02')).toBeVisible()
    await expect(page.getByTestId('choropleth-region-14')).toBeVisible()
    await expect(
      page.getByTestId('choropleth-legend').locator('[data-choropleth-class]'),
    ).toHaveCount(5)

    const regionList = page.getByTestId('choropleth-region-list')
    const mazowieckie = regionList.getByRole('button', {
      name: /mazowieckie/,
    })
    await mazowieckie.click()
    await expect(page).toHaveURL(/\/analytics\?region=14$/)
    await expect(mazowieckie).toHaveAttribute('aria-pressed', 'true')
    await expect(
      page.getByTestId('analytics-filter-count'),
    ).toContainText('Wyniki: 7 stacji')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('radio', { name: 'Kanały', exact: true }).click()
    await expect(
      page.getByRole('radio', { name: 'Kanały', exact: true }),
    ).toHaveAttribute('aria-checked', 'true')
    await expect(
      page.getByRole('img', { name: /Mapa pokrycia województw — Kanały/ }),
    ).toBeVisible()

    await page.getByRole('button', { name: 'Wyczyść wybór regionu' }).click()
    await expect(page).toHaveURL(/\/analytics$/)
    await expect(
      page.getByRole('button', { name: 'Wyczyść wybór regionu' }),
    ).toHaveCount(0)
    await expect(
      page.getByTestId('analytics-card-stations'),
    ).toContainText('12')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('analytics page filters coverage, switches trend range, and clears filters', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/analytics')
    await waitForRouteReady(page, { heading: 'Pokrycie' })

    await expect(
      page.getByRole('heading', { level: 2, name: 'Trendy' }),
    ).toBeVisible()
    await expect(
      page.getByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (12 miesięcy)',
      }),
    ).toBeVisible()
    await expect(page.getByTestId('analytics-trend-row-2026-12')).toBeVisible()

    await page.getByRole('combobox', { name: 'Pasmo', exact: true }).click()
    await page.getByRole('option', { name: 'HF', exact: true }).click()
    await expect(page).toHaveURL(/\/analytics\?band=HF$/)
    await expect(
      page.getByText('Pokazano dane dla wybranych filtrów', { exact: true }),
    ).toBeVisible()
    await expect(page.getByTestId('analytics-filter-count')).toContainText(
      'Wyniki: 2 stacji, 3 kanałów',
    )
    await expect(
      page.getByRole('button', { name: 'Wyczyść filtry' }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page
      .getByRole('radio', { name: '24 miesiące', exact: true })
      .click()
    await expect(
      page.getByRole('img', {
        name: 'Trendy pokrycia — stacje i kanały (24 miesiące)',
      }),
    ).toBeVisible()

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(page).toHaveURL(/\/analytics$/)
    await expect(
      page.getByText('Pokazano dane dla wybranych filtrów', { exact: true }),
    ).toHaveCount(0)
    await expect(page.getByTestId('analytics-card-stations')).toContainText(
      '12',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('analytics shows derived BTS analytics and county choropleth toggle/selection', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/analytics')
    await waitForRouteReady(page, { heading: 'Pokrycie' })

    await expect(
      page.getByRole('heading', { level: 2, name: 'BTS (warstwa pochodna)' }),
    ).toBeVisible()
    await expect(page.getByTestId('bts-card-sites')).toContainText('3')
    await expect(page.getByTestId('bts-analytics-attribution')).toContainText(
      'CC BY-SA 4.0',
    )
    await expect(page.getByTestId('bts-analytics-attribution')).toContainText(
      'pochodna',
    )
    await expect(page.getByTestId('bts-analytics-link')).toHaveAttribute(
      'href',
      '/bts',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('radio', { name: 'Powiaty' }).click()
    await expect(page).toHaveURL(/\/analytics\?regionLevel=2$/)
    await expect(
      page.getByRole('heading', { level: 2, name: 'Choroplet powiatów' }),
    ).toBeVisible()
    await expect(
      page.getByRole('img', { name: /Mapa pokrycia powiatów/ }),
    ).toBeVisible()
    await expect(page.getByTestId('choropleth-region-1465')).toBeVisible()
    await expect(
      page.getByTestId('choropleth-region-list'),
    ).toHaveAttribute('aria-label', 'Powiaty na mapie')

    await page
      .getByTestId('choropleth-region-list')
      .getByRole('button', { name: /Warszawa/ })
      .click()
    await expect(page).toHaveURL(/\/analytics\?region=1465&regionLevel=2$/)
    await expect(page.getByTestId('analytics-filter-count')).toContainText(
      'Wyniki: 4 stacji, 8 kanałów',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść wybór regionu' }).click()
    await expect(page).toHaveURL(/\/analytics\?regionLevel=2$/)
    await page.getByRole('radio', { name: 'Województwa' }).click()
    await expect(page).toHaveURL(/\/analytics$/)
    await expect(
      page.getByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeVisible()

    await gotoFixture(page, '/analytics?regionLevel=3')
    await expect(page).toHaveURL(/\/analytics$/)
    await expect(
      page.getByRole('img', { name: /Mapa pokrycia województw/ }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
