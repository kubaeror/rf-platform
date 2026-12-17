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

    await drawer.getByRole('button', { name: 'Zamknij' }).click()
    await expect(page.getByRole('dialog', { name: 'ISS' })).toHaveCount(0)
    await expect(page).not.toHaveURL(/[?&]sat=/)
    await expectNoHorizontalOverflow(page)

    issues.expectClean()
  })
})
