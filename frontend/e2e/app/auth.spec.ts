import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('fixture authentication flow', () => {
  test('protected route redirects to login and signing in returns to it', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: false })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await expect(page).toHaveURL(/\/login\?returnTo=%2Fbts$/)
    await expect(
      page.getByRole('heading', { level: 1, name: 'Zaloguj się' }),
    ).toBeVisible()

    await page.getByLabel('Nazwa użytkownika').fill('anna')
    await page.getByLabel('Hasło', { exact: true }).fill('fixture')
    await page.getByRole('button', { name: 'Zaloguj się' }).click()

    await expect(page).toHaveURL(/\/bts$/)
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await expect(
      page.getByRole('button', {
        name: 'Menu użytkownika: anna, Administrator',
      }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    issues.expectClean({ allowAnonymousAuthCheck: true })
  })

  test('invalid credentials keep the login form and show a Polish error', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: false })

    await gotoFixture(page, '/login')
    await page.getByLabel('Nazwa użytkownika').fill('anna')
    await page.getByLabel('Hasło', { exact: true }).fill('wrong')
    await page.getByRole('button', { name: 'Zaloguj się' }).click()

    await expect(
      page.getByText('Nieprawidłowa nazwa użytkownika lub hasło'),
    ).toBeVisible()
    await expect(page).toHaveURL(/\/login$/)
  })
})
