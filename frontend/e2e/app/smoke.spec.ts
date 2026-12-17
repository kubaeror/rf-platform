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
})
