import { readFile } from 'node:fs/promises'

import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  isMobileViewport,
  prepareFixturePage,
  resetFixtureFlags,
  setFixtureFlag,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.beforeEach(async ({ request }) => {
  await resetFixtureFlags(request)
})

test.afterEach(async ({ request }) => {
  await resetFixtureFlags(request)
})

test.describe('map 2.0 tools', () => {
  test('enables the Maidenhead grid from the layer manager without errors', async ({
    page,
    request,
  }) => {
    await setFixtureFlag(request, 'experimental_map_layers', true)
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const trigger = page.getByRole('button', {
      name: /Warstwy \(aktywne:/,
    })
    await trigger.click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    const search = dialog.getByRole('searchbox', { name: 'Szukaj warstw' })
    await search.fill('Maidenhead')
    const toggle = dialog.getByRole('checkbox', {
      name: 'Siatka Maidenhead',
    })
    await expect(toggle).toBeVisible()
    await expect(toggle).not.toBeChecked()
    if (isMobileViewport(page)) {
      await toggle.tap()
    } else {
      await toggle.click()
    }
    await expect(toggle).toBeChecked()
    await expect(dialog.getByTestId('layer-manager-active-count')).toHaveText(
      'Aktywne: 14',
    )

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // The grid is data-independent and remains available in historical mode.
    await page.goto('/map?as_of=2026-09-30&layers=stations,links,maidenhead-grid')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByRole('button', { name: /Warstwy \(aktywne: 3\)/ }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    issues.expectClean({
      allowFailedResponses: [],
    })
  })

  test('downloads a non-empty PNG map snapshot with the expected filename', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?lat=52.2297&lon=21.0122&z=11')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect(
      page.getByTestId('map-canvas').locator('canvas'),
    ).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const downloadPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Zapisz mapę jako PNG' }).click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toMatch(
      /^rf-map-\d{8}-\d{4}\.png$/,
    )
    const downloadPath = await download.path()
    expect(downloadPath).not.toBeNull()
    const bytes = await readFile(downloadPath!)
    expect(bytes.subarray(0, 8).toString('hex')).toBe('89504e470d0a1a0a')
    expect(bytes.length).toBeGreaterThan(10 * 1024)
    const width = bytes.readUInt32BE(16)
    const height = bytes.readUInt32BE(20)
    expect(width).toBeGreaterThan(100)
    expect(height).toBeGreaterThan(100)

    await expect(page.getByText('Zapisano mapę jako PNG')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('shows safe context links in the station panel, measure panel and map popup', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?station=station-1&panel=stations')
    await expect(
      page.getByRole('button', { name: 'Dodaj do porównania' }),
    ).toBeVisible()
    const stationLinks = page.getByTestId('context-links').first()
    await expect(
      stationLinks.getByRole('heading', {
        level: 3,
        name: 'Linki zewnętrzne',
      }),
    ).toBeVisible()
    const stationGpsjam = stationLinks.getByRole('link', {
      name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
    })
    await expect(stationGpsjam).toHaveAttribute(
      'href',
      'https://gpsjam.org/?lat=52.22970&lon=21.01220&z=10',
    )
    await expect(stationGpsjam).toHaveAttribute('target', '_blank')
    await expect(stationGpsjam).toHaveAttribute('rel', 'noopener noreferrer')
    await expect(
      stationLinks.getByRole('link', { name: /OpenStreetMap/ }),
    ).toHaveAttribute('href', /^https:\/\//)
    await expectNoSeriousAxeViolations(page)

    // Measure panel links for the clicked point.
    await page.getByRole('button', { name: 'Zamknij panel' }).click()
    await page.getByRole('button', { name: 'Pomiar' }).click()
    const panel = page.getByTestId('measure-panel')
    await expect(panel).toBeVisible()
    const box = await page.getByTestId('map-canvas').boundingBox()
    expect(box).not.toBeNull()
    await page.mouse.click(
      box!.x + box!.width * 0.52,
      box!.y + box!.height * 0.3,
    )
    await expect(panel).toContainText(/punkt B/i)
    await page.mouse.click(
      box!.x + box!.width * 0.6,
      box!.y + box!.height * 0.42,
    )
    await expect(page.getByTestId('measure-distance')).toBeVisible()
    await expect(panel.getByTestId('context-links')).toBeVisible()
    await expect(
      panel.getByRole('link', { name: /GPSJam — zakłócenia GNSS/ }),
    ).toHaveAttribute('href', /^https:\/\/gpsjam\.org\/\?lat=/)
    await panel.getByRole('button', { name: 'Wyczyść' }).click()
    await expect(panel).toHaveCount(0)

    // Generic map popup for the fixture network-site point at map centre.
    const tileResponse = page.waitForResponse(
      (response) =>
        response.url().includes('/api/v1/map/tiles/network_sites/11/1143/674') &&
        response.status() === 200,
      { timeout: 15_000 },
    )
    await gotoFixture(page, '/map?lat=52.2297&lon=21.0122&z=11')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await tileResponse
    const mapBox = await page.getByTestId('map-canvas').boundingBox()
    expect(mapBox).not.toBeNull()
    await page.waitForTimeout(400)
    await page.mouse.click(
      mapBox!.x + mapBox!.width / 2,
      mapBox!.y + mapBox!.height / 2,
    )

    const popup = page.locator('.maplibregl-popup-content')
    await expect(popup).toBeVisible()
    await expect(popup).toContainText('Linki zewnętrzne')
    const popupGpsjam = popup.getByRole('link', {
      name: 'GPSJam — zakłócenia GNSS (otwiera nową kartę)',
    })
    await expect(popupGpsjam).toHaveAttribute(
      'href',
      /^https:\/\/gpsjam\.org\/\?lat=52\.229\d+&lon=21\.012\d+&z=11$/,
    )
    await expect(popupGpsjam).toHaveAttribute('target', '_blank')
    await expect(popupGpsjam).toHaveAttribute('rel', 'noopener noreferrer')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
