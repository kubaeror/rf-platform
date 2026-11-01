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

  await expect(page.getByText('Znaleziono: 1', { exact: true })).toBeVisible()
  await expect(
    page
      .getByRole('list', { name: 'Przemienniki live' })
      .getByText(LIVE_REPEATER_CALLSIGN),
  ).toBeVisible()

  // Sondes are a separate list, defaulting to the ACTIVE filter.
  const sondesResponse = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      response.request().method() === 'GET' &&
      url.pathname === '/api/v1/live/sondes'
    )
  })
  await page.getByRole('button', { name: 'Sondy', exact: true }).click()
  expect((await sondesResponse).status()).toBe(200)

  await expect(
    page
      .getByRole('list', { name: 'Sondy live' })
      .getByText(LIVE_SONDE_SERIAL),
  ).toBeVisible()

  // WebSDR receivers are the third Live section.
  const webSdrsResponse = page.waitForResponse((response) => {
    const url = new URL(response.url())

    return (
      response.request().method() === 'GET' &&
      url.pathname === '/api/v1/live/web-sdrs'
    )
  })
  await page.getByRole('button', { name: 'WebSDR', exact: true }).click()
  expect((await webSdrsResponse).status()).toBe(200)

  await expect(
    page
      .getByRole('list', { name: 'Odbiorniki WebSDR' })
      .getByText(LIVE_WEBSDR_NAME),
  ).toBeVisible()

  // The layer toggle is on by default; switching it off proves the live map
  // layer is wired to the map filters.
  const repeaterLayerToggle = page.getByRole('checkbox', {
    name: 'Przemienniki',
    exact: true,
  })
  await expect(repeaterLayerToggle).toBeChecked()
  await repeaterLayerToggle.uncheck()
  await expect(repeaterLayerToggle).not.toBeChecked()
})
