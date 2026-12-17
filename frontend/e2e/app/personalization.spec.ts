import { expect, test, type Locator } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

interface Box {
  x: number
  y: number
  width: number
  height: number
}

function intersects(a: Box, b: Box): boolean {
  return !(
    a.x + a.width <= b.x ||
    b.x + b.width <= a.x ||
    a.y + a.height <= b.y ||
    b.y + b.height <= a.y
  )
}

async function boxOf(locator: Locator) {
  const box = await locator.boundingBox()
  expect(box).not.toBeNull()
  return box as Box
}

test.describe('saved map views and favorites', () => {
  test('saves, lists, applies and deletes a map view and applies a layer preset', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(
      page,
      '/map?as_of=2026-09-30&lat=52.2&lon=21&z=10&layers=stations',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const trigger = page.getByRole('button', { name: 'Widoki' })
    await trigger.click()
    await expect(page.getByRole('menu')).toBeVisible()
    await page
      .getByRole('menuitem', { name: 'Zapisz bieżący widok' })
      .click()

    const dialog = page.getByRole('dialog', {
      name: 'Zapisz bieżący widok',
    })
    await expect(dialog).toBeVisible()
    const nameInput = dialog.getByLabel('Nazwa')
    await expect(nameInput).toBeFocused()
    await nameInput.fill('E2E widok')
    await dialog.getByRole('button', { name: 'Zapisz' }).click()
    await expect(dialog).toHaveCount(0)

    await trigger.click()
    await expect(
      page.getByRole('menuitem', { name: 'E2E widok', exact: true }),
    ).toBeVisible()

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await trigger.click()
    await page.getByRole('menuitem', { name: 'E2E widok', exact: true }).click()
    await expect(page).toHaveURL(/\/map\?as_of=2026-09-30$/)
    await expect(page.getByTestId('map-date-chip')).toContainText('30.09.2026')

    await trigger.click()
    await page.getByRole('menuitem', { name: 'BTS', exact: true }).click()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('layers'))
      .toBe('bts')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('as_of'))
      .toBe('2026-09-30')

    await trigger.click()
    await page
      .getByRole('menuitem', { name: 'Usuń widok E2E widok', exact: true })
      .click()
    const confirm = page.getByRole('alertdialog', { name: 'Usuń widok' })
    await expect(confirm).toBeVisible()
    await confirm.getByRole('button', { name: 'Usuń widok' }).click()
    await expect(confirm).toHaveCount(0)

    await trigger.click()
    await expect(
      page.getByRole('menuitem', { name: 'E2E widok', exact: true }),
    ).toHaveCount(0)
    await page.keyboard.press('Escape')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('adds a favorite from station detail, shows it on /favorites, and removes it', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?station=station-2&panel=stations')
    await waitForRouteReady(page, { region: 'Mapa' })
    await expect(page.getByTestId('map-loading')).toHaveCount(0, {
      timeout: 15_000,
    })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Kraków RRL' }),
    ).toBeVisible()

    await page.getByRole('button', { name: 'Dodaj do ulubionych' }).click()
    await expect(
      page.getByRole('button', { name: 'Usuń z ulubionych' }),
    ).toHaveAttribute('aria-pressed', 'true')

    await gotoFixture(page, '/favorites')
    await waitForRouteReady(page, { heading: 'Ulubione' })

    const row = page
      .getByTestId('favorite-row')
      .filter({ hasText: 'Kraków RRL' })
    await expect(row).toBeVisible()
    await expect(row.getByRole('link', { name: 'Kraków RRL' })).toHaveAttribute(
      'href',
      '/map?station=station-2&layers=stations',
    )
    await expect(
      page.getByRole('heading', { level: 2, name: 'Stacje' }),
    ).toBeVisible()
    await expect(page.getByText('Niedostępne')).toBeVisible()

    await row
      .getByRole('button', { name: 'Usuń z ulubionych: Kraków RRL' })
      .click()
    await expect(row).toHaveCount(0)
    await expect(page.getByText('Warszawa RRL')).toBeVisible()

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('map views menu fits without overlapping controls across supported viewports', async ({
    page,
  }, testInfo) => {
    const project = testInfo.project.name
    const viewports =
      project === 'app-mobile'
        ? [
            { width: 360, height: 800 },
            { width: 390, height: 844 },
          ]
        : project === 'app-tablet'
          ? [{ width: 768, height: 1024 }]
          : project === 'app-desktop'
            ? [
                { width: 1024, height: 768 },
                { width: 1440, height: 900 },
              ]
            : []

    test.skip(
      viewports.length === 0,
      'Runs in the responsive fixture projects.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const viewport of viewports) {
      await page.setViewportSize(viewport)
      await gotoFixture(page, '/map')
      await waitForRouteReady(page, { region: 'Mapa stacji' })

      const layers = page.getByRole('button', {
        name: /Warstwy \(aktywne:/,
      })
      const views = page.getByRole('button', { name: 'Widoki' })
      await expect(layers).toBeVisible()
      await expect(views).toBeVisible()

      const layersBox = await boxOf(layers)
      const viewsBox = await boxOf(views)
      for (const box of [layersBox, viewsBox]) {
        expect(box.x).toBeGreaterThanOrEqual(-0.5)
        expect(box.y).toBeGreaterThanOrEqual(-0.5)
        expect(box.x + box.width).toBeLessThanOrEqual(viewport.width + 0.5)
        expect(box.y + box.height).toBeLessThanOrEqual(viewport.height + 0.5)
      }
      expect(
        intersects(layersBox, viewsBox),
        `Warstwy overlaps Widoki at ${viewport.width}x${viewport.height}`,
      ).toBe(false)

      await views.click()
      const menu = page.getByRole('menu')
      await expect(menu).toBeVisible()
      const menuBox = await boxOf(menu)
      expect(menuBox.width).toBeGreaterThan(0)
      expect(menuBox.height).toBeGreaterThan(0)
      expect(menuBox.x).toBeGreaterThanOrEqual(-0.5)
      expect(menuBox.y).toBeGreaterThanOrEqual(-0.5)
      expect(menuBox.x + menuBox.width).toBeLessThanOrEqual(
        viewport.width + 0.5,
      )
      expect(menuBox.y + menuBox.height).toBeLessThanOrEqual(
        viewport.height + 0.5,
      )
      await expectNoHorizontalOverflow(page)
      await expectNoSeriousAxeViolations(page)

      await page.keyboard.press('Escape')
      await expect(menu).toHaveCount(0)
      await expect(views).toBeFocused()
    }

    issues.expectClean()
  })
})
