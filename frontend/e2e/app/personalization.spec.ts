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
      '/map?as_of=2026-09-30&lat=52.2&lon=21&z=10&layers=stations&station=station-2&panel_closed=1',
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
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        return [
          params.get('as_of'),
          params.get('station'),
          params.get('panel'),
          params.get('panel_closed'),
          params.get('lat'),
          params.get('lon'),
          params.get('z'),
          params.get('layers'),
        ].join('|')
      })
      .toBe('2026-09-30|station-2||1|52.2|21|10|stations')
    await expect(page.getByTestId('map-date-chip')).toContainText('30.09.2026')
    await expect(page.getByTestId('analysis-panel')).toHaveCount(0)

    const activeLayers = page.getByRole('button', {
      name: /Warstwy \(aktywne: 1\)/,
    })
    await expect(activeLayers).toBeVisible()
    await activeLayers.click()
    const layerManager = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(layerManager).toBeVisible()
    await expect(
      layerManager.getByTestId('layer-manager-active-count'),
    ).toHaveText('Aktywne: 1')
    await expect(
      layerManager.getByRole('checkbox', { name: 'Stacje', exact: true }),
    ).toBeChecked()
    await expect(
      layerManager.getByRole('checkbox', { name: 'Przemienniki', exact: true }),
    ).not.toBeChecked()
    await layerManager.getByRole('button', { name: 'Zamknij' }).click()
    await expect(layerManager).toBeHidden()

    // Zooming in from the restored camera must yield z=11 around the saved
    // centre; a map still at the default zoom 5 would land at z=6.
    await page.getByRole('button', { name: 'Przybliż mapę' }).click()
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        const lat = Number(params.get('lat'))
        const lon = Number(params.get('lon'))
        return `${params.get('z')}:${lat.toFixed(3)}:${lon.toFixed(3)}`
      })
      .toBe('11:52.200:21.000')

    // Reopen the analysis panel without clearing the restored selection and
    // confirm the station detail is for the saved station.
    await page.getByRole('button', { name: 'Skan obszaru' }).click()
    const panel = page.getByTestId('analysis-panel')
    await expect(panel).toBeVisible()
    await panel.getByRole('tab', { name: 'Stacje', exact: true }).click()
    await expect(
      panel.getByRole('heading', { level: 2, name: 'Kraków RRL' }),
    ).toBeVisible()
    await panel.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(panel).toHaveCount(0)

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
  test('saves and restores enriched network query keys including coverageMetric and path params', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const viewName = `E2E sieć Wave 7 ${testInfo.project.name}`

    await gotoFixture(
      page,
      '/map?layers=network-coverage,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=0',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(page.getByTestId('map-path-highlight-status')).toContainText(
      'Ścieżka analityczna — nie plan trasy',
    )

    const trigger = page.getByRole('button', { name: 'Widoki' })
    await trigger.click()
    await page
      .getByRole('menuitem', { name: 'Zapisz bieżący widok' })
      .click()
    const dialog = page.getByRole('dialog', {
      name: 'Zapisz bieżący widok',
    })
    await dialog.getByLabel('Nazwa').fill(viewName)
    await dialog.getByRole('button', { name: 'Zapisz' }).click()
    await expect(dialog).toHaveCount(0)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await trigger.click()
    await page
      .getByRole('menuitem', { name: viewName, exact: true })
      .click()
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        return [
          params.get('layers'),
          params.get('coverageMetric'),
          params.get('pathFrom'),
          params.get('pathTo'),
          params.get('pathMaxHops'),
          params.get('pathIndex'),
        ].join('|')
      })
      .toBe(
        'network-coverage,path-highlight|ftth|1|2|4|0',
      )
    await expect(page.getByTestId('map-path-highlight-status')).toContainText(
      'Ścieżka analityczna — nie plan trasy',
    )
    await expect(
      page.getByRole('button', { name: /Warstwy \(aktywne: 2\)/ }),
    ).toBeVisible()
    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const layers = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(
      layers.getByRole('checkbox', { name: 'Pokrycie krajowe', exact: true }),
    ).toBeChecked()
    await expect(
      layers.getByRole('checkbox', {
        name: 'Podświetlenie ścieżki',
        exact: true,
      }),
    ).toBeChecked()
    await expect(
      layers.getByTestId('network-coverage-legend'),
    ).toContainText('FTTH')
    await page.keyboard.press('Escape')

    // Fixture saved view with new keys also restores canonically.
    await trigger.click()
    await page
      .getByRole('menuitem', { name: 'Sieć — warstwy rozszerzone', exact: true })
      .click()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('coverageMetric'))
      .toBe('ftth')

    // Clean up the created view so shared fixture state does not leak.
    await trigger.click()
    await page
      .getByRole('menuitem', { name: `Usuń widok ${viewName}`, exact: true })
      .click()
    const confirm = page.getByRole('alertdialog', { name: 'Usuń widok' })
    await confirm.getByRole('button', { name: 'Usuń widok' }).click()
    await expect(confirm).toHaveCount(0)
    await expect(
      page.getByRole('menuitem', { name: viewName, exact: true }),
    ).toHaveCount(0)
    await page.keyboard.press('Escape')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

})
