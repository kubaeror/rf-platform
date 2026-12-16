import { expect, test } from '@playwright/test'

import { readAdminCredentials } from './credentials'

const LIVE_REPEATER_CALLSIGN = 'SP5E2E'
const LIVE_SONDE_SERIAL = 'E2E-SONDE'
const LIVE_WEBSDR_NAME = 'E2E WebSDR'

test('admin can inspect live feeds and toggle a live layer', async ({
  page,
}) => {
  test.setTimeout(120_000)

  const credentials = readAdminCredentials()

  // Register the listener before login: the map requests live MVT tiles as
  // soon as the authenticated /map route mounts. The first request is a 200
  // because this browser context has no cached tile yet.
  const liveTileResponse = page.waitForResponse(
    (response) =>
      response.request().method() === 'GET' &&
      response.url().includes('/api/v1/map/tiles/live_repeaters/'),
    { timeout: 60_000 },
  )

  await page.goto('/login')
  await expect(page.getByTestId('login-page')).toBeVisible()
  await page.getByLabel('Nazwa użytkownika').fill(credentials.username)
  await page.getByLabel('Hasło', { exact: true }).fill(credentials.password)
  await page.getByRole('button', { name: 'Zaloguj się' }).click()

  await expect(page).toHaveURL(/\/map$/)
  await expect(page.getByTestId('map-canvas')).toBeVisible()

  expect((await liveTileResponse).status()).toBe(200)

  await page.getByRole('button', { name: 'Szukaj i filtruj' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toBeVisible()
  await page.getByRole('tab', { name: 'Live' }).click()
  await expect(page.getByTestId('live-panel')).toBeVisible()

  // Filter to the seeded callsign. The unfiltered first page is ordered by
  // name, so on a populated database the seeded row may not be in the first
  // 50 results. The search proves both the row and the search feature.
  const repeatersResponse = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      response.request().method() === 'GET' &&
      url.pathname === '/api/v1/live/repeaters' &&
      url.searchParams.get('q') === LIVE_REPEATER_CALLSIGN
    )
  })
  await page
    .getByRole('searchbox', { name: 'Szukaj przemienników' })
    .fill(LIVE_REPEATER_CALLSIGN)

  const repeaters = await repeatersResponse
  expect(repeaters.status()).toBe(200)
  const repeaterPayload = (await repeaters.json()) as {
    items: { callsign: string | null }[]
    total: number
  }
  expect(repeaterPayload.total).toBe(1)
  expect(
    repeaterPayload.items.some(
      (item) => item.callsign === LIVE_REPEATER_CALLSIGN,
    ),
  ).toBe(true)

  await expect(page.getByText('Znaleziono: 1', { exact: true })).toBeVisible({
    timeout: 20_000,
  })
  const repeaterRow = page
    .getByRole('list', { name: 'Przemienniki live' })
    .getByRole('button', { name: /SP5E2E/ })
  await expect(repeaterRow).toBeVisible({ timeout: 20_000 })

  // Selecting a row opens the map popover and flies to the repeater. The map
  // centre is used later to prove the layer toggle actually hides the feature.
  await repeaterRow.click()
  await expect(page.getByTestId('live-detail-popover')).toBeVisible({
    timeout: 20_000,
  })
  await page.getByRole('button', { name: 'Zamknij szczegóły' }).click()
  await expect(page.getByTestId('live-detail-popover')).toHaveCount(0)

  // Selecting a row closes the analysis sheet so the map popover is visible.
  // Reopen it from the map search pill and return to the Live tab.
  await page.getByRole('button', { name: 'Szukaj i filtruj' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toBeVisible()
  await page.getByRole('tab', { name: 'Live' }).click()
  await expect(page.getByTestId('live-panel')).toBeVisible()

  // Sondes are a separate list, defaulting to the ACTIVE filter.
  const sondesResponse = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      response.request().method() === 'GET' &&
      url.pathname === '/api/v1/live/sondes'
    )
  })
  await page.getByRole('radio', { name: 'Sondy', exact: true }).click()
  expect((await sondesResponse).status()).toBe(200)

  await expect(
    page
      .getByRole('list', { name: 'Sondy live' })
      .getByText(LIVE_SONDE_SERIAL),
  ).toBeVisible({ timeout: 20_000 })

  // WebSDR receivers are the third Live section.
  const webSdrsResponse = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      response.request().method() === 'GET' &&
      url.pathname === '/api/v1/live/web-sdrs'
    )
  })
  await page.getByRole('radio', { name: 'WebSDR', exact: true }).click()
  expect((await webSdrsResponse).status()).toBe(200)

  await expect(
    page
      .getByRole('list', { name: 'Odbiorniki WebSDR' })
      .getByText(LIVE_WEBSDR_NAME),
  ).toBeVisible({ timeout: 20_000 })

  // Close the modal analysis sheet before interacting with map chrome.
  await page.getByRole('button', { name: 'Zamknij panel' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toHaveCount(0)

  // The layer toggles are on by default. Hide every layer that can share the
  // seeded point, then click the map centre: the live repeater must be gone.
  const layersButton = page.getByRole('button', { name: /Warstwy \(aktywne:/ })
  await layersButton.click()
  const manager = page.getByRole('dialog', { name: 'Menedżer warstw' })
  await expect(manager).toBeVisible()

  const repeaterLayerToggle = manager.getByRole('checkbox', {
    name: 'Przemienniki',
    exact: true,
  })
  await expect(repeaterLayerToggle).toBeChecked({ timeout: 20_000 })

  for (const name of ['Przemienniki', 'Sondy', 'WebSDR', 'Stacje']) {
    await manager
      .getByRole('checkbox', { name, exact: true })
      .uncheck()
  }

  await manager.getByRole('button', { name: 'Zamknij' }).click()
  await expect(manager).toBeHidden()

  await page.waitForTimeout(1_000)

  const canvas = page.getByTestId('map-canvas')
  const box = await canvas.boundingBox()
  expect(box).not.toBeNull()

  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
  }

  await expect(page.getByTestId('live-detail-popover')).toHaveCount(0)

  // Turning the repeater layer back on must make the same map click select the
  // feature and open its popover again.
  await layersButton.click()
  await expect(manager).toBeVisible()
  await manager
    .getByRole('checkbox', { name: 'Przemienniki', exact: true })
    .check()
  await manager.getByRole('button', { name: 'Zamknij' }).click()
  await expect(manager).toBeHidden()
  await page.waitForTimeout(1_000)

  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2)
  }

  await expect(page.getByTestId('live-detail-popover')).toBeVisible({
    timeout: 20_000,
  })
  await expect(page.getByTestId('live-detail-popover')).toContainText(
    LIVE_REPEATER_CALLSIGN,
    { timeout: 20_000 },
  )
})
