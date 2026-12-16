import { expect, test, type Page } from '@playwright/test'

import {
  expectHeadingOrder,
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  expectSingleH1,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

async function expectChunkFailure(
  page: Page,
  chunkName: string,
  path: string,
): Promise<void> {
  await page.route(
    new RegExp(`/assets/${chunkName}-[^/]+\\.js$`),
    (route) => route.fulfill({ status: 404, body: '' }),
  )
  await gotoFixture(page, path)
}

test.describe('error states and recovery accessibility', () => {
  test('nested unknown open-data route keeps one h1, valid heading order, and axe clean', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/open-data/nie-ma')
    await expect(
      page.getByRole('heading', { level: 1, name: 'Dane otwarte', exact: true }),
    ).toBeVisible()
    const notFound = page.getByTestId('not-found')
    await expect(notFound).toBeVisible()
    await expect(
      notFound.getByRole('heading', {
        level: 2,
        name: 'Nie znaleziono strony',
        exact: true,
      }),
    ).toBeVisible()
    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, 'Dane otwarte')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)

    issues.expectClean()
    await expectNoSeriousAxeViolations(page)
  })

  test('session check failure renders a Polish auth error with landmarks, heading order, and axe clean', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    await page.route('**/api/v1/auth/me', (route) =>
      route.fulfill({
        status: 500,
        contentType: 'application/json',
        body: JSON.stringify({
          error: { code: 'internal_error', message: 'session unavailable' },
        }),
      }),
    )
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    const errorScreen = page.getByTestId('auth-error')
    await expect(errorScreen).toBeVisible()
    await expect(errorScreen).toHaveAttribute('role', 'alert')
    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, 'Nie udało się sprawdzić sesji')
    await expectHeadingOrder(page)
    await expect(
      errorScreen.getByRole('button', { name: 'Spróbuj ponownie' }),
    ).toBeEnabled()
    await expectNoHorizontalOverflow(page)

    issues.expectClean({
      allowFailedResponses: [/^500 .*\/api\/v1\/auth\/me$/],
      allowConsoleErrors: [/Failed to load resource.*\b500\b/],
    })
    await expectNoSeriousAxeViolations(page)
  })

  test('route chunk failure renders the route error page with one h1 and recovers to the map', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await expectChunkFailure(page, 'BtsPage', '/bts')

    const errorScreen = page.getByTestId('route-error')
    await expect(errorScreen).toBeVisible()
    await expect(errorScreen).toHaveAttribute('role', 'alert')
    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, 'Nie udało się załadować strony')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)

    issues.expectClean({
      allowFailedResponses: [/^404 .*\/assets\/BtsPage-[^/]+\.js$/],
      allowConsoleErrors: [
        /Failed to load resource.*\b404\b/,
        /dynamically imported module/i,
      ],
    })
    await expectNoSeriousAxeViolations(page)

    await errorScreen.getByRole('link', { name: 'Wróć do mapy' }).click()
    await expect(page).toHaveURL(/\/map$/)
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    issues.expectClean({
      allowFailedResponses: [/^404 .*\/assets\/BtsPage-[^/]+\.js$/],
      allowConsoleErrors: [
        /Failed to load resource.*\b404\b/,
        /dynamically imported module/i,
      ],
    })
    await expectNoSeriousAxeViolations(page)
  })

  test('nested open-data route failure renders an h2 error under the layout h1 and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await expectChunkFailure(page, 'OperatorsTab', '/open-data/operators')

    await expect(
      page.getByRole('heading', { level: 1, name: 'Dane otwarte', exact: true }),
    ).toBeVisible()
    const errorScreen = page.getByTestId('route-error')
    await expect(errorScreen).toBeVisible()
    await expect(errorScreen).toHaveAttribute('role', 'alert')
    await expect(
      errorScreen.getByRole('heading', {
        level: 2,
        name: 'Nie udało się załadować strony',
        exact: true,
      }),
    ).toBeVisible()
    await expect(page.locator('main')).toBeVisible()
    await expectSingleH1(page, 'Dane otwarte')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)

    issues.expectClean({
      allowFailedResponses: [/^404 .*\/assets\/OperatorsTab-[^/]+\.js$/],
      allowConsoleErrors: [
        /Failed to load resource.*\b404\b/,
        /dynamically imported module/i,
      ],
    })
    await expectNoSeriousAxeViolations(page)
  })
})
