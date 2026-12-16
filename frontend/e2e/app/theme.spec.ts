import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

const LIGHT_META = 'oklch(99% .003 225)'
const DARK_META = 'oklch(14.5% .008 225)'

test.describe('light and dark themes', () => {
  test('login theme toggle updates html class, color-scheme, meta and persists', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: false })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/login')
    await waitForRouteReady(page, { heading: 'Zaloguj się' })

    const html = page.locator('html')
    await expect(html).toHaveClass(/\blight\b/)
    await expect(
      page.locator('meta[name="theme-color"]'),
    ).toHaveAttribute('content', LIGHT_META)

    await page
      .getByRole('button', { name: 'Przełącz na ciemny motyw' })
      .click()

    await expect(html).toHaveClass(/\bdark\b/)
    await expect(
      page.locator('meta[name="theme-color"]'),
    ).toHaveAttribute('content', DARK_META)
    expect(
      await page.evaluate(
        () => window.getComputedStyle(document.documentElement).colorScheme,
      ),
    ).toContain('dark')
    expect(
      await page.evaluate(() => localStorage.getItem('ui-theme')),
    ).toBe('dark')
    await expect(
      page.getByRole('heading', { level: 1, name: 'Zaloguj się' }),
    ).toBeVisible()
    await expectNoSeriousAxeViolations(page)

    await page.reload({ waitUntil: 'networkidle' })
    await expect(html).toHaveClass(/\bdark\b/)

    await page
      .getByRole('button', { name: 'Przełącz na jasny motyw' })
      .click()
    await expect(html).toHaveClass(/\blight\b/)
    await expect(
      page.locator('meta[name="theme-color"]'),
    ).toHaveAttribute('content', LIGHT_META)
    expect(
      await page.evaluate(
        () => window.getComputedStyle(document.documentElement).colorScheme,
      ),
    ).toContain('light')

    await expectNoHorizontalOverflow(page)
    issues.expectClean({ allowAnonymousAuthCheck: true })
  })

  test('authenticated shell toggles theme and renders key routes cleanly in dark mode', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const html = page.locator('html')
    await expect(html).toHaveClass(/\blight\b/)

    await page
      .getByRole('button', { name: 'Przełącz na ciemny motyw' })
      .click()
    await expect(html).toHaveClass(/\bdark\b/)
    await expect(
      page.locator('meta[name="theme-color"]'),
    ).toHaveAttribute('content', DARK_META)
    expect(
      await page.evaluate(() => localStorage.getItem('ui-theme')),
    ).toBe('dark')
    await expect(
      page.getByRole('heading', { level: 1, name: 'BTS — stacje bazowe' }),
    ).toBeVisible()
    await expectNoSeriousAxeViolations(page)

    for (const route of [
      { path: '/map', region: 'Mapa stacji' },
      { path: '/open-data/operators', heading: 'Dane otwarte' },
      { path: '/watchdogs', heading: 'Watchdogi' },
      { path: '/admin/users', heading: 'Użytkownicy' },
    ]) {
      await gotoFixture(page, route.path)
      await expect(html).toHaveClass(/\bdark\b/)
      await waitForRouteReady(page, route)
      await expectNoHorizontalOverflow(page)
      await expectNoSeriousAxeViolations(page)
    }

    await gotoFixture(page, '/bts')
    await page
      .getByRole('button', { name: 'Przełącz na jasny motyw' })
      .click()
    await expect(html).toHaveClass(/\blight\b/)
    await expect(
      page.locator('meta[name="theme-color"]'),
    ).toHaveAttribute('content', LIGHT_META)

    issues.expectClean()
  })
})
