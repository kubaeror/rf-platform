import { expect, test, type Page } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  gotoFixture,
  openComparePanel,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

async function capture(page: Page, name: string): Promise<void> {
  await expect(page.getByTestId('route-loading')).toHaveCount(0)
  await expectNoHorizontalOverflow(page)
  await page.evaluate(async () => {
    await document.fonts.ready
    window.scrollTo(0, 0)
  })
  await expect(page).toHaveScreenshot(`${name}.png`, {
    fullPage: false,
    animations: 'disabled',
    caret: 'hide',
  })
}

test.describe('visual baselines', () => {
  test('login screen baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: false })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/login')
    await waitForRouteReady(page, { heading: 'Zaloguj się' })
    await capture(page, 'login')
    issues.expectClean({ allowAnonymousAuthCheck: true })
  })

  test('dashboard baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/')
    await waitForRouteReady(page, { heading: 'Pulpit' })
    await capture(page, 'dashboard')
    issues.expectClean()
  })

  test('map screen baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()
    await capture(page, 'map')
    issues.expectClean()
  })

  test('BTS catalog baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await capture(page, 'bts')
    issues.expectClean()
  })

  test('network page baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-city-row')).toHaveCount(2)
    await capture(page, 'network')
    issues.expectClean()
  })

  test('network routes tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=routes')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-route-row')).toHaveCount(3)
    await capture(page, 'network-routes')
    issues.expectClean()
  })

  test('network route detail baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=routes&route=32')
    await expect(
      page
        .getByTestId('route-detail-panel')
        .getByRole('heading', { name: 'TEST-EMODNET-1' }),
    ).toBeVisible()
    await capture(page, 'network-route-detail')
    issues.expectClean()
  })

  test('network facility detail baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=facilities&facility=100')
    await expect(
      page
        .getByTestId('facility-detail-panel')
        .getByRole('heading', { name: 'Test Data Center A' }),
    ).toBeVisible()
    await capture(page, 'network-facility-detail')
    issues.expectClean()
  })

  test('network routing tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=routing')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-asn-row')).toHaveCount(2)
    await capture(page, 'network-routing')
    issues.expectClean()
  })

  test('network outages tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=outages')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-outage-row')).toHaveCount(3)
    await expect(page.getByTestId('network-metric-row')).toHaveCount(6)
    await capture(page, 'network-outages')
    issues.expectClean()
  })

  test('network coverage tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=coverage')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-coverage-pack-card')).toHaveCount(4)
    await expect(page.getByTestId('network-coverage-unit-row')).toHaveCount(14)
    await capture(page, 'network-coverage')
    issues.expectClean()
  })

  test('network history tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=history')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.locator('figure[data-testid="trend-chart"]')).toHaveCount(5)
    await expect(page.getByTestId('network-history-change-row')).toHaveCount(7)
    await expect(page.getByTestId('network-watchlist-row')).toHaveCount(1)
    await capture(page, 'network-history')
    issues.expectClean()
  })

  test('map route layers baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(
      page,
      '/map?layers=fiber-routes,submarine-cables,submarine-landings',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()
    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('fiber-routes-legend')).toBeVisible()
    await expect(dialog.getByTestId('submarine-cables-legend')).toBeVisible()
    await expect(
      dialog.getByTestId('submarine-landings-legend'),
    ).toBeVisible()
    await capture(page, 'map-route-layers')
    issues.expectClean()
  })

  test('map enriched network layers baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(
      page,
      '/map?layers=network-performance,network-coverage,network-asn-presence,network-outage-events,path-highlight&coverageMetric=ftth&pathFrom=1&pathTo=2&pathMaxHops=4&pathIndex=1',
    )
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()
    await expect(page.getByTestId('map-path-highlight-status')).toContainText(
      'Ścieżka analityczna — nie plan trasy',
    )
    await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('network-performance-legend')).toBeVisible()
    await expect(dialog.getByTestId('path-highlight-legend')).toBeVisible()
    await capture(page, 'map-enriched-layers')
    issues.expectClean()
  })

  test('open-data operators baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/open-data/operators')
    await waitForRouteReady(page, {
      heading: 'Dane otwarte',
      sectionHeading: 'Operatorzy',
    })
    await capture(page, 'open-data-operators')
    issues.expectClean()
  })

  test('watchdogs baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    await capture(page, 'watchdogs')
    issues.expectClean()
  })

  test('analytics baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/analytics')
    await waitForRouteReady(page, { heading: 'Pokrycie' })
    await capture(page, 'analytics')
    issues.expectClean()
  })

  test('propagation baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/propagation')
    await waitForRouteReady(page, { heading: 'Propagacja' })
    await capture(page, 'propagation')
    issues.expectClean()
  })

  test('admin users baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/admin/users')
    await waitForRouteReady(page, { heading: 'Użytkownicy' })
    await capture(page, 'admin-users')
    issues.expectClean()
  })

  test('admin data status baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/admin/data-status')
    await waitForRouteReady(page, { heading: 'Status danych' })
    await capture(page, 'admin-data-status')
    issues.expectClean()
  })

  test('admin network baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/admin/network')
    await waitForRouteReady(page, { heading: 'Dane sieci' })
    await expect(
      page.getByTestId('network-source-health-GEONAMES'),
    ).toBeVisible()
    await capture(page, 'admin-network')
    issues.expectClean()
  })

  test('open-data external links baseline', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name === 'app-mobile',
      'The external-links inventory is captured on desktop and tablet; mobile is covered by operators and dialogs.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/open-data/external')
    await waitForRouteReady(page, {
      heading: 'Dane otwarte',
      sectionHeading: 'Linki zewnętrzne',
    })
    await capture(page, 'open-data-external')
    issues.expectClean()
  })

  test('layer manager dialog baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await page
      .getByRole('button', { name: /Warstwy \(aktywne:/ })
      .click()
    await expect(
      page.getByRole('dialog', { name: 'Menedżer warstw' }),
    ).toBeVisible()
    await capture(page, 'layer-manager-dialog')
    issues.expectClean()
  })

  test('station detail panel baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/map?station=station-1&panel=stations')
    await expect(page.getByTestId('map-loading')).toHaveCount(0, {
      timeout: 15_000,
    })
    await expect(
      page.getByRole('button', { name: 'Dodaj do porównania' }),
    ).toBeVisible()
    await capture(page, 'station-detail-panel')
    issues.expectClean()
  })

  test('station comparison panel baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await openComparePanel(page)
    await capture(page, 'station-compare-panel')
    issues.expectClean()
  })

  test('mobile More sheet baseline', async ({ page }, testInfo) => {
    test.skip(
      testInfo.project.name === 'app-desktop',
      'The More sheet is only available in the mobile/tablet bottom navigation.',
    )
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await page.getByRole('button', { name: 'Więcej' }).click()
    await expect(page.getByRole('dialog', { name: 'Więcej' })).toBeVisible()
    await capture(page, 'mobile-more-sheet')
    issues.expectClean()
  })
  test('network graph tab baseline', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await gotoFixture(page, '/network?tab=graph&graph_from=1&graph_to=2')
    await waitForRouteReady(page, { heading: 'Sieć i miasta' })
    await expect(page.getByTestId('network-graph-path-card')).toHaveCount(2)
    await capture(page, 'network-graph')
    issues.expectClean()
  })

})
