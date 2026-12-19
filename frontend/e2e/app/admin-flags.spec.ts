import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  resetFixtureFlags,
  setFixtureFlag,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('admin flags and operational modes', () => {
  test.beforeEach(async ({ request }) => {
    await resetFixtureFlags(request)
  })

  test.afterEach(async ({ request }) => {
    await resetFixtureFlags(request)
  })

  test('lists flags, confirms maintenance and read-only toggles, shows admin banners, and links to audit', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/flags')
    await waitForRouteReady(page, { heading: 'Flagi systemu' })

    await expect(page.getByTestId('flags-audit-link')).toHaveAttribute(
      'href',
      '/admin/audit',
    )
    for (const key of [
      'experimental_map_layers',
      'maintenance_mode',
      'read_only_mode',
    ]) {
      await expect(page.getByTestId(`flag-row-${key}`)).toBeVisible()
    }
    await expect(
      page.getByTestId('flag-row-maintenance_mode'),
    ).toContainText('Tryb konserwacji: zwykli użytkownicy')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const maintenanceToggle = page.getByRole('checkbox', {
      name: 'Tryb konserwacji',
    })
    await expect(maintenanceToggle).not.toBeChecked()
    await maintenanceToggle.click()

    const confirmDialog = page.getByRole('alertdialog', {
      name: 'Włączyć tryb konserwacji?',
    })
    await expect(confirmDialog).toBeVisible()
    await expect(confirmDialog).toContainText(
      'Użytkownicy stracą dostęp do aplikacji i API',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await confirmDialog.getByRole('button', { name: 'Anuluj' }).click()
    await expect(confirmDialog).toHaveCount(0)
    await expect(maintenanceToggle).not.toBeChecked()

    await maintenanceToggle.click()
    await page
      .getByRole('alertdialog', { name: 'Włączyć tryb konserwacji?' })
      .getByRole('button', { name: 'Włącz tryb konserwacji' })
      .click()
    await expect(maintenanceToggle).toBeChecked()
    await expect(page.getByTestId('flag-status-maintenance_mode')).toHaveText(
      'Włączona',
    )
    await expect(
      page.getByTestId('flag-updated-maintenance_mode'),
    ).toContainText('anna')

    const maintenanceBanner = page.getByTestId('maintenance-banner')
    await expect(maintenanceBanner).toBeVisible()
    await expect(maintenanceBanner).toContainText('Tryb konserwacji włączony')
    await expect(
      maintenanceBanner.getByRole('link', { name: 'Flagi systemu' }),
    ).toHaveAttribute('href', '/admin/flags')
    await expectNoHorizontalOverflow(page)
    // Let the success toast auto-dismiss before axe; Sonner richColors toast
    // text is a pre-existing app-wide component, not part of this page check.
    await page.mouse.move(0, 0)
    await expect(page.getByText(/Zapisano flagę/)).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoSeriousAxeViolations(page)

    // Disabling maintenance needs no confirmation and removes the banner.
    await maintenanceToggle.click()
    await expect(maintenanceToggle).not.toBeChecked()
    await expect(maintenanceBanner).toHaveCount(0)

    const readOnlyToggle = page.getByRole('checkbox', {
      name: 'Tryb tylko do odczytu',
    })
    await readOnlyToggle.click()
    const readOnlyDialog = page.getByRole('alertdialog', {
      name: 'Włączyć tryb tylko do odczytu?',
    })
    await expect(readOnlyDialog).toContainText(
      'Użytkownicy stracą dostęp do zapisywania zmian',
    )
    await readOnlyDialog
      .getByRole('button', { name: 'Włącz tryb tylko do odczytu' })
      .click()
    await expect(readOnlyToggle).toBeChecked()
    const readOnlyBanner = page.getByTestId('read-only-banner')
    await expect(readOnlyBanner).toBeVisible()
    await expect(readOnlyBanner).toContainText(
      'Tryb tylko do odczytu włączony',
    )
    await expect(
      readOnlyBanner.getByRole('link', { name: 'Flagi systemu' }),
    ).toHaveAttribute('href', '/admin/flags')
    await expectNoHorizontalOverflow(page)
    await page.mouse.move(0, 0)
    await expect(page.getByText(/Zapisano flagę/)).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoSeriousAxeViolations(page)

    await readOnlyToggle.click()
    await expect(readOnlyToggle).not.toBeChecked()
    await expect(readOnlyBanner).toHaveCount(0)
    issues.expectClean()
  })

  test('shows the maintenance screen to anonymous and regular users while admins keep access', async ({
    page,
    browser,
    request,
  }) => {
    await setFixtureFlag(request, 'maintenance_mode', true)

    await prepareFixturePage(page, { auth: false })
    const anonymousIssues = watchPageIssues(page)
    await gotoFixture(page, '/login')
    await expect(page.getByTestId('maintenance-screen')).toBeVisible()
    await expect(
      page.getByRole('heading', {
        level: 1,
        name: 'Trwają prace konserwacyjne…',
      }),
    ).toBeVisible()
    await expect(page.getByRole('button', { name: 'Odśwież' })).toBeVisible()
    await expect(
      page.getByRole('button', { name: 'Wyloguj się' }),
    ).toHaveCount(0)
    await expect(page.getByTestId('login-page')).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    anonymousIssues.expectClean({ allowAnonymousAuthCheck: true })

    const userContext = await browser.newContext({
      baseURL: process.env.PLAYWRIGHT_BASE_URL ?? 'http://127.0.0.1:4173',
      viewport: page.viewportSize(),
      locale: 'pl-PL',
      timezoneId: 'Europe/Warsaw',
      colorScheme: 'light',
      reducedMotion: 'reduce',
    })
    await userContext.addCookies([
      {
        name: 'rf_fixture_auth',
        value: 'user',
        url: process.env.PLAYWRIGHT_BASE_URL ?? 'http://127.0.0.1:4173',
      },
    ])
    const userPage = await userContext.newPage()
    const userIssues = watchPageIssues(userPage)
    await userPage.goto('/map', { waitUntil: 'networkidle' })
    await expect(userPage.getByTestId('maintenance-screen')).toBeVisible()
    await expect(
      userPage.getByRole('button', { name: 'Wyloguj się' }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(userPage)
    await expectNoSeriousAxeViolations(userPage)
    await userPage.getByRole('button', { name: 'Wyloguj się' }).click()
    await expect(
      userPage.getByRole('button', { name: 'Wyloguj się' }),
    ).toHaveCount(0)
    userIssues.expectClean()
    await userContext.close()

    // Admin bypasses maintenance, sees the banner, and can open /admin/flags.
    await prepareFixturePage(page, { auth: true })
    await gotoFixture(page, '/admin/flags')
    await waitForRouteReady(page, { heading: 'Flagi systemu' })
    await expect(page.getByTestId('maintenance-banner')).toBeVisible()
    await expect(page.getByTestId('maintenance-screen')).toHaveCount(0)
  })

  test('regular users see the read-only banner, and experimental map toggles follow the flag', async ({
    page,
    request,
  }) => {
    await setFixtureFlag(request, 'read_only_mode', true)
    await prepareFixturePage(page, { auth: true, role: 'user' })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/changelog')
    await waitForRouteReady(page, { heading: 'Co nowego' })
    const banner = page.getByTestId('read-only-banner')
    await expect(banner).toContainText(
      'Tryb tylko do odczytu — zmiany są chwilowo wyłączone',
    )
    await expect(
      banner.getByRole('link', { name: 'Flagi systemu' }),
    ).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    // Experimental layers are hidden with the default-off flag.
    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await page
      .getByRole('button', { name: /Warstwy \(aktywne:/ })
      .click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    const search = dialog.getByRole('searchbox', { name: 'Szukaj warstw' })
    await search.fill('Maidenhead')
    await expect(
      dialog.getByRole('checkbox', { name: 'Siatka Maidenhead' }),
    ).toHaveCount(0)
    await expect(dialog.getByText(/Nie znaleziono warstw/)).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    await setFixtureFlag(request, 'experimental_map_layers', true)
    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await page
      .getByRole('button', { name: /Warstwy \(aktywne:/ })
      .click()
    const enabledDialog = page.getByRole('dialog', {
      name: 'Menedżer warstw',
    })
    await enabledDialog.getByRole('searchbox', { name: 'Szukaj warstw' }).fill(
      'Maidenhead',
    )
    await expect(
      enabledDialog.getByRole('checkbox', { name: 'Siatka Maidenhead' }),
    ).toBeVisible()
    await page.keyboard.press('Escape')
    await expect(enabledDialog).toHaveCount(0)
    issues.expectClean()
  })
})
