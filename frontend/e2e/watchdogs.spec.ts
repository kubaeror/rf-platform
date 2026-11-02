import { expect, test } from '@playwright/test'

import { readAdminCredentials } from './credentials'

const WATCHDOG_NAME = 'E2E Watchdog'
const TEST_ALERT_TITLE = 'Testowy alert E2E'

test('admin can inspect watchdogs and a queued test alert', async ({ page }) => {
  test.setTimeout(120_000)

  const credentials = readAdminCredentials()

  await page.goto('/login')
  await expect(page.getByTestId('login-page')).toBeVisible()
  await page.getByLabel('Nazwa użytkownika').fill(credentials.username)
  await page.getByLabel('Hasło', { exact: true }).fill(credentials.password)
  await page.getByRole('button', { name: 'Zaloguj się' }).click()

  await expect(page).toHaveURL(/\/map$/)

  await page.goto('/watchdogs')
  await expect(page.getByTestId('watchdogs-page')).toBeVisible()
  await expect(
    page.getByRole('heading', { name: 'Watchdogi', exact: true }),
  ).toBeVisible()

  const watchdogRow = page
    .getByTestId('watchdog-row')
    .filter({ hasText: WATCHDOG_NAME })

  await expect(watchdogRow).toBeVisible()
  await expect(watchdogRow.getByTestId('watchdog-target')).toHaveText(
    'Widoczny',
  )
  await expect(watchdogRow.getByText('Aktywny', { exact: true })).toBeVisible()
  await expect(watchdogRow).toContainText('Obszar')

  // Open the create dialog and submit a name with no target. Inline validation
  // must reject the empty endpoint before any request is sent.
  await page.getByRole('button', { name: 'Nowy watchdog' }).click()
  const dialog = page.getByRole('dialog')
  await expect(
    dialog.getByRole('heading', { name: 'Nowy watchdog' }),
  ).toBeVisible()

  await dialog.getByLabel('Nazwa', { exact: true }).fill('E2E walidacja')
  await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
  await expect(dialog.getByText('Adres docelowy jest wymagany.')).toBeVisible()

  await dialog.getByRole('button', { name: 'Anuluj' }).click()
  await expect(dialog).not.toBeVisible()

  // The seeded TEST event is in the recent-alerts table with the queued
  // status. The endpoint is never rendered in this table.
  const eventsTable = page.getByTestId('watchdog-events-table')
  await expect(eventsTable).toBeVisible()

  const eventRow = eventsTable
    .getByTestId('watchdog-event-row')
    .filter({ hasText: TEST_ALERT_TITLE })

  await expect(eventRow).toBeVisible()
  await expect(eventRow.getByText('Test', { exact: true })).toBeVisible()
  await expect(eventRow.getByText('Oczekuje', { exact: true })).toBeVisible()
  await expect(eventsTable).not.toContainText('discord.com')
})
