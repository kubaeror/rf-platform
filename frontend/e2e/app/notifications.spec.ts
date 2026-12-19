import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('notification center, bell and preferences', () => {
  test.beforeEach(async ({ request }) => {
    await request.post('/__fixtures/notifications/reset')
  })

  test.afterEach(async ({ request }) => {
    await request.post('/__fixtures/notifications/reset')
  })

  test('shows the unread bell in the app and map shells and opens the notification center', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    const appBell = page.getByRole('button', {
      name: 'Powiadomienia: 3 (3 nieprzeczytanych)',
    })
    await expect(appBell).toBeVisible()
    await expect(appBell.getByTestId('notification-badge')).toHaveAttribute('data-count', '3')

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    const mapBell = page.getByRole('button', {
      name: 'Powiadomienia: 3 (3 nieprzeczytanych)',
    })
    await expect(mapBell).toBeVisible()
    await expect(mapBell.getByTestId('notification-badge')).toHaveAttribute('data-count', '3')

    await mapBell.click()
    await expect(page).toHaveURL(/\/notifications$/)
    await waitForRouteReady(page, { heading: 'Powiadomienia' })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('reads, opens, dismisses and marks all notifications read while saving preferences', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/notifications')
    await waitForRouteReady(page, { heading: 'Powiadomienia' })

    await expect(
      page.getByRole('radio', { name: 'Nieprzeczytane' }),
    ).toHaveAttribute('aria-checked', 'true')
    await expect(page.getByText('Nowa stacja: Warszawa RRL')).toBeVisible()
    await expect(page.getByText('Nowy BTS: Orange')).toBeVisible()
    await expect(
      page.getByText('Zmiana stacji: Kraków RRL'),
    ).toBeVisible()
    await expect(page.getByText('Nowa stacja', { exact: true })).toBeVisible()
    await expect(page.getByText('STATION_NEW', { exact: true })).toHaveCount(0)
    await expect(
      page.getByRole('heading', { level: 2, name: 'Preferencje powiadomień' }),
    ).toBeVisible()

    const toastCheckbox = page.getByRole('checkbox', {
      name: 'Pokazuj powiadomienia toast',
    })
    const soundCheckbox = page.getByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    await expect(toastCheckbox).toBeChecked()
    await expect(soundCheckbox).not.toBeChecked()
    await soundCheckbox.click()
    await expect(soundCheckbox).toBeChecked()
    await toastCheckbox.click()
    await expect(toastCheckbox).not.toBeChecked()

    // Preference mutations persist in the fixture server across reloads.
    await page.reload()
    await waitForRouteReady(page, { heading: 'Powiadomienia' })
    await expect(
      page.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).toBeChecked()
    await expect(
      page.getByRole('checkbox', { name: 'Pokazuj powiadomienia toast' }),
    ).not.toBeChecked()

    // Read one notification: it leaves the unread tab and the bell count drops.
    const btsCard = page
      .getByTestId('notification-card')
      .filter({ hasText: 'Nowy BTS: Orange' })
    await btsCard
      .getByRole('button', { name: 'Oznacz jako przeczytane' })
      .click()
    await expect(page.getByText('Nowy BTS: Orange')).toHaveCount(0)
    await expect(
      page.getByRole('button', { name: 'Powiadomienia: 2 (2 nieprzeczytanych)' }),
    ).toBeVisible()

    // Open a notification: it is marked read and deep-links to the map.
    const stationCard = page
      .getByTestId('notification-card')
      .filter({ hasText: 'Nowa stacja: Warszawa RRL' })
    await stationCard.getByRole('button', { name: 'Otwórz' }).click()
    await expect(page).toHaveURL(
      /\/map\?station=station-1&layers=stations$/,
    )
    await expect(
      page.getByRole('button', { name: 'Powiadomienia: 1 (1 nieprzeczytanych)' }),
    ).toBeVisible()

    await gotoFixture(page, '/notifications')
    await waitForRouteReady(page, { heading: 'Powiadomienia' })
    const markAll = page.getByRole('button', {
      name: 'Oznacz wszystkie jako przeczytane',
    })
    await expect(markAll).toBeEnabled()
    await markAll.click()
    await expect(page.getByText('Brak powiadomień')).toBeVisible()
    await expect(markAll).toBeDisabled()

    // All tab excludes dismissed rows; hiding moves one to the dismissed tab.
    await page.getByRole('radio', { name: 'Wszystkie' }).click()
    await expect(page).toHaveURL(/\/notifications\?status=all$/)
    await expect(page.getByText('Nowa stacja: Warszawa RRL')).toBeVisible()
    await expect(page.getByText('Nowy BTS: Orange')).toBeVisible()
    const allStationCard = page
      .getByTestId('notification-card')
      .filter({ hasText: 'Nowa stacja: Warszawa RRL' })
    await allStationCard.getByRole('button', { name: 'Ukryj' }).click()
    await expect(page.getByText('Nowa stacja: Warszawa RRL')).toHaveCount(0)

    await page.getByRole('radio', { name: 'Ukryte' }).click()
    await expect(page).toHaveURL(/\/notifications\?status=dismissed$/)
    await expect(page.getByText('Nowa stacja: Warszawa RRL')).toBeVisible()
    await expect(page.getByText('Przelot satelity ISS')).toBeVisible()
    await expect(
      page.getByText('Przelot satelity', { exact: true }),
    ).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
