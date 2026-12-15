import { expect, test } from '@playwright/test'

import { readAdminCredentials } from './credentials'

const SMOKE_STATION_NAME = 'Smoke Station'
const SMOKE_STATION_LAT = 52.2297
const SMOKE_STATION_LON = 21.0122

test('admin can log in, inspect the map, scan, and export CHIRP', async ({
  page,
}) => {
  test.setTimeout(120_000)

  const credentials = readAdminCredentials()

  // Register the listener before login: the map starts requesting station
  // tiles as soon as the authenticated /map route mounts.
  const tileResponse = page.waitForResponse(
    (response) =>
      response.request().method() === 'GET' &&
      response.url().includes('/api/v1/map/tiles/stations/'),
    { timeout: 60_000 },
  )

  await page.goto('/login')
  await expect(page.getByTestId('login-page')).toBeVisible()
  await page.getByLabel('Nazwa użytkownika').fill(credentials.username)
  await page.getByLabel('Hasło', { exact: true }).fill(credentials.password)
  await page.getByRole('button', { name: 'Zaloguj się' }).click()

  await expect(page).toHaveURL(/\/map$/)
  await expect(page.getByTestId('map-canvas')).toBeVisible()
  await expect(page.getByTestId('map-canvas').locator('canvas')).toBeVisible()

  expect((await tileResponse).status()).toBe(200)

  // The analysis panel is closed by default on the map-first route; open it
  // from the floating search pill before using the station search field.
  await page.getByRole('button', { name: 'Szukaj i filtruj' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toBeVisible()

  // Search by the unique station name, then prove the search request and its
  // single result replaced the initial map-bounds list before opening it.
  const searchResponsePromise = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      url.pathname === '/api/v1/stations' &&
      url.searchParams.get('q') === SMOKE_STATION_NAME
    )
  })
  await page
    .getByRole('searchbox', { name: 'Szukaj stacji' })
    .fill(SMOKE_STATION_NAME)

  await expect(page.getByText('Wyniki wyszukiwania')).toBeVisible()

  const searchResponse = await searchResponsePromise
  expect(searchResponse.status()).toBe(200)
  const searchPayload = (await searchResponse.json()) as { total: number }
  expect(searchPayload.total).toBe(1)

  await expect(
    page.getByText('Znaleziono: 1', { exact: true }),
  ).toBeVisible()
  const stationRows = page.getByTestId('station-row')
  await expect(stationRows).toHaveCount(1)
  await expect(stationRows.first()).toContainText(SMOKE_STATION_NAME)
  await stationRows.first().click()

  await expect(
    page.getByRole('heading', { name: SMOKE_STATION_NAME, exact: true }),
  ).toBeVisible()
  await expect(page.getByText('145,500 MHz')).toBeVisible()

  // Scan from the station itself so the seeded channel is inside the radius.
  await page.getByRole('tab', { name: 'Skaner' }).click()
  await expect(
    page.getByRole('heading', { name: 'Skaner kanałów' }),
  ).toBeVisible()

  await page.locator('#scan-lat').fill(String(SMOKE_STATION_LAT))
  await page.locator('#scan-lon').fill(String(SMOKE_STATION_LON))
  await page.locator('#scan-radius').fill('10')
  await page.getByRole('button', { name: 'Skanuj' }).click()

  const scanRow = page
    .getByTestId('scan-row')
    .filter({ hasText: SMOKE_STATION_NAME })
  await expect(scanRow).toBeVisible({ timeout: 15_000 })

  const downloadPromise = page.waitForEvent('download')
  await page.getByRole('button', { name: 'Eksport CHIRP' }).click()
  const download = await downloadPromise

  expect(download.suggestedFilename()).toMatch(/^rf-chirp-\d{8}\.csv$/)
})

test('open-data shows the static external links inventory', async ({ page }) => {
  const credentials = readAdminCredentials()

  await page.goto('/login')
  await expect(page.getByTestId('login-page')).toBeVisible()
  await page.getByLabel('Nazwa użytkownika').fill(credentials.username)
  await page.getByLabel('Hasło', { exact: true }).fill(credentials.password)
  await page.getByRole('button', { name: 'Zaloguj się' }).click()
  await expect(page).toHaveURL(/\/map$/)

  await page.goto('/open-data/external')

  await expect(
    page.getByRole('heading', { name: 'Linki zewnętrzne' }),
  ).toBeVisible()
  await expect(page.getByTestId('external-source-card')).toHaveCount(11)

  const gpsJam = page.getByRole('link', {
    name: 'Otwórz GPSJam w nowej karcie',
  })
  await expect(gpsJam).toHaveAttribute('href', 'https://gpsjam.org')
  await expect(gpsJam).toHaveAttribute('target', '_blank')
  await expect(gpsJam).toHaveAttribute('rel', 'noopener noreferrer')
})

test('satellite positions layer toggles with CelesTrak attribution', async ({
  page,
}) => {
  const credentials = readAdminCredentials()

  await page.goto('/login')
  await expect(page.getByTestId('login-page')).toBeVisible()
  await page.getByLabel('Nazwa użytkownika').fill(credentials.username)
  await page.getByLabel('Hasło', { exact: true }).fill(credentials.password)
  await page.getByRole('button', { name: 'Zaloguj się' }).click()
  await expect(page).toHaveURL(/\/map$/)
  await expect(page.getByTestId('map-canvas')).toBeVisible()

  await page.getByRole('button', { name: /Warstwy \(aktywne:/ }).click()
  const manager = page.getByRole('dialog', { name: 'Menedżer warstw' })
  await expect(manager).toBeVisible()

  const toggle = manager.getByRole('checkbox', {
    name: 'Pozycje satelitów (SGP4)',
  })
  await expect(toggle).not.toBeChecked()
  await toggle.check()
  await expect(toggle).toBeChecked()

  const legend = manager.getByTestId('satellite-positions-legend')
  await expect(legend).toBeVisible()
  await expect(legend).toContainText('SGP4')
  await expect(legend).toContainText('CelesTrak / Dr. T.S. Kelso')
})
