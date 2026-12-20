import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

const WEBHOOK =
  'https://discord.com/api/webhooks/123456789012345678/token'
const ORANGE_SITE_KEY = 'uke:1111111111111111'

async function deleteWatchdog(
  page: import('@playwright/test').Page,
  name: string,
) {
  await page.getByRole('button', { name: `Akcje dla ${name}` }).click()
  await page.getByRole('menuitem', { name: 'Usuń' }).click()
  const confirm = page.getByRole('alertdialog', { name: 'Usuń watchdoga' })
  await expect(confirm).toBeVisible()
  await confirm.getByRole('button', { name: 'Usuń watchdoga' }).click()
  await expect(confirm).toHaveCount(0)
}

test.describe('station and BTS watchdogs', () => {
  test('creates a station watchdog from station detail and shows it on /watchdogs', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const name = `E2E stacja ${testInfo.project.name}`

    await gotoFixture(page, '/map?station=station-1&panel=stations')
    await waitForRouteReady(page, { region: 'Mapa' })
    await expect(page.getByTestId('map-loading')).toHaveCount(0, {
      timeout: 15_000,
    })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Warszawa RRL' }),
    ).toBeVisible()

    await page.getByRole('button', { name: 'Obserwuj stację' }).click()
    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('watchdog-station-target')).toHaveText(
      'Warszawa RRL',
    )
    await expect(
      dialog.getByRole('checkbox', { name: 'Nowa stacja' }),
    ).toBeChecked()
    await expect(
      dialog.getByRole('checkbox', { name: 'Nowy BTS' }),
    ).not.toBeChecked()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByLabel('Nazwa', { exact: true }).fill(name)
    await dialog.getByLabel('Adres docelowy').fill(WEBHOOK)
    await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Utworzono watchdog')).toBeVisible()
    await page.getByRole('button', { name: 'Przejdź do watchdogów' }).click()

    await expect(page).toHaveURL(/\/watchdogs$/)
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    const row = page.getByTestId('watchdog-row').filter({ hasText: name })
    await expect(row).toBeVisible()
    await expect(
      row.getByRole('link', { name: 'Stacja: Warszawa RRL' }),
    ).toHaveAttribute('href', '/map?station=station-1')
    await page.mouse.move(0, 0)
    await expect(page.getByText('Utworzono watchdog')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await deleteWatchdog(page, name)
    await expect(row).toHaveCount(0)
    issues.expectClean()
  })

  test('creates a BTS watchdog from BTS detail and shows it on /watchdogs', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const name = `E2E BTS ${testInfo.project.name}`

    await gotoFixture(
      page,
      `/bts?site=${encodeURIComponent(ORANGE_SITE_KEY)}`,
    )
    const drawer = page.getByTestId('bts-detail-drawer')
    await expect(drawer).toBeVisible()
    await expect(
      drawer.getByRole('heading', { name: 'Pozwolenia UKE' }),
    ).toBeVisible()

    await drawer.getByRole('button', { name: 'Obserwuj BTS' }).click()
    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('watchdog-bts-target')).toHaveText(
      'Orange · uke:1111111111111111',
    )
    await expect(
      dialog.getByRole('checkbox', { name: 'Nowy BTS' }),
    ).toBeChecked()
    await expect(
      dialog.getByRole('checkbox', { name: 'Nowa stacja' }),
    ).not.toBeChecked()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByLabel('Nazwa', { exact: true }).fill(name)
    await dialog.getByLabel('Adres docelowy').fill(WEBHOOK)
    await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Utworzono watchdog')).toBeVisible()
    await page.getByRole('button', { name: 'Przejdź do watchdogów' }).click()

    await expect(page).toHaveURL(/\/watchdogs$/)
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    const row = page.getByTestId('watchdog-row').filter({ hasText: name })
    await expect(row).toBeVisible()
    await expect(
      row.getByRole('link', {
        name: 'BTS: Orange · uke:1111111111111111',
      }),
    ).toHaveAttribute('href', '/bts?site=uke%3A1111111111111111')
    await page.mouse.move(0, 0)
    await expect(page.getByText('Utworzono watchdog')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await deleteWatchdog(page, name)
    await expect(row).toHaveCount(0)
    issues.expectClean()
  })

  test('creates a watchdog with quiet hours and a daily digest schedule', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const name = `E2E harmonogram ${testInfo.project.name}`

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    await page.getByRole('button', { name: 'Nowy watchdog' }).click()
    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()

    await dialog.getByLabel('Nazwa', { exact: true }).fill(name)
    await dialog.getByLabel('Adres docelowy').fill(WEBHOOK)
    await dialog.getByRole('checkbox', { name: 'TERYT' }).click()
    await dialog.getByLabel('Kod TERYT').fill('1465')

    await dialog
      .getByRole('checkbox', { name: 'Cisza nocna (Europe/Warsaw)' })
      .click()
    await dialog.getByLabel('Cisza od').fill('22:00')
    await dialog.getByLabel('Cisza do').fill('07:00')
    await dialog.getByRole('checkbox', { name: 'Dzienny digest' }).click()
    await dialog.getByRole('combobox', { name: 'Godzina digestu' }).click()
    await page.getByRole('option', { name: 'o 09:00' }).click()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Utworzono watchdog')).toBeVisible()

    const row = page.getByTestId('watchdog-row').filter({ hasText: name })
    await expect(row).toBeVisible()
    await expect(row).toContainText('Cisza 22:00–07:00')
    await expect(row).toContainText('Digest 09:00')
    // Move the pointer away so Sonner does not pause its timer on hover, then
    // wait for the transient toast so it cannot race the accessibility audit.
    await page.mouse.move(0, 0)
    await expect(page.getByText('Utworzono watchdog')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await deleteWatchdog(page, name)
    await expect(row).toHaveCount(0)
    issues.expectClean()
  })

  test('generates, copies, rotates, and revokes the Atom feed address', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    await page.context().grantPermissions(['clipboard-read', 'clipboard-write'])
    await page.request.delete('/api/v1/watchdogs/feed-token')

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    const card = page.getByTestId('watchdog-feed-card')
    await expect(
      card.getByRole('heading', { level: 2, name: 'Kanał Atom (RSS/Atom)' }),
    ).toBeVisible()

    const generate = card.getByRole('button', {
      name: 'Wygeneruj adres Atom',
    })
    await expect(generate).toBeVisible()
    await generate.click()

    const input = card.getByTestId('watchdog-feed-url')
    await expect(input).toBeVisible()
    const firstUrl = await input.inputValue()
    expect(firstUrl).toMatch(
      /^http:\/\/127\.0\.0\.1:4173\/api\/v1\/feeds\/watchdogs\/rfwf_[A-Za-z0-9_-]{40,100}\.atom$/,
    )
    await expect(input).toHaveAttribute('readonly')
    await expect(
      card.getByText(
        'Adres zawiera sekret — skopiuj go teraz; po zamknięciu nie będzie pokazany ponownie.',
      ),
    ).toBeVisible()
    await card.getByRole('button', { name: 'Kopiuj' }).click()
    await expect(page.getByText('Skopiowano adres Atom.')).toBeVisible()
    expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(
      firstUrl,
    )
    await page.mouse.move(0, 0)
    await expect(page.getByText('Skopiowano adres Atom.')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await card.getByRole('button', { name: 'Obróć adres' }).click()
    let dialog = page.getByRole('alertdialog', { name: 'Obróć adres Atom' })
    await expect(dialog).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await dialog.getByRole('button', { name: 'Obróć adres' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(input).not.toHaveValue(firstUrl)
    const secondUrl = await input.inputValue()
    expect(secondUrl).toMatch(
      /^http:\/\/127\.0\.0\.1:4173\/api\/v1\/feeds\/watchdogs\/rfwf_[A-Za-z0-9_-]{40,100}\.atom$/,
    )
    expect(secondUrl).not.toBe(firstUrl)
    await expect(
      page.getByText('Wygenerowano nowy adres Atom.'),
    ).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(page.getByText('Wygenerowano nowy adres Atom.')).toHaveCount(
      0,
      { timeout: 10_000 },
    )

    await card.getByRole('button', { name: 'Odwołaj' }).click()
    dialog = page.getByRole('alertdialog', { name: 'Odwołaj adres Atom' })
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Odwołaj' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(
      card.getByRole('button', { name: 'Wygeneruj adres Atom' }),
    ).toBeVisible()
    await expect(card.getByTestId('watchdog-feed-url')).toHaveCount(0)
    await expect(page.getByText('Adres Atom został odwołany.')).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(page.getByText('Adres Atom został odwołany.')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('shows the WebPush card and creates a WEBPUSH watchdog without a target endpoint', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const name = `E2E WebPush ${testInfo.project.name}`

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })

    const card = page.getByTestId('push-notifications-card')
    await expect(card).toBeVisible()
    await expect(
      card.getByRole('heading', {
        level: 2,
        name: 'Powiadomienia przeglądarki',
      }),
    ).toBeVisible()
    await expect(
      card.getByText(
        /Powiadomienia WebPush nie są skonfigurowane na serwerze\.|Powiadomienia w przeglądarce wymagają HTTPS i obsługi Web Push w tej przeglądarce\./,
      ),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Nowy watchdog' }).click()
    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await dialog.getByLabel('Nazwa', { exact: true }).fill(name)
    await dialog.getByRole('combobox', { name: 'Kanał' }).click()
    await page
      .getByRole('option', { name: 'Powiadomienie w przeglądarce (WebPush)' })
      .click()

    await expect(
      dialog.getByLabel('Adres docelowy', { exact: true }),
    ).toHaveCount(0)
    await expect(
      dialog.getByText(
        /Powiadomienia WebPush nie są skonfigurowane na serwerze\.|Powiadomienia w przeglądarce wymagają HTTPS i obsługi Web Push w tej przeglądarce\.|Włącz powiadomienia w sekcji «Powiadomienia przeglądarki» powyżej/,
      ),
    ).toBeVisible()
    await dialog.getByRole('checkbox', { name: 'TERYT' }).click()
    await dialog.getByLabel('Kod TERYT').fill('1465')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Utworzono watchdog')).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(page.getByText('Utworzono watchdog')).toHaveCount(0, {
      timeout: 10_000,
    })

    const row = page.getByTestId('watchdog-row').filter({ hasText: name })
    await expect(row).toBeVisible()
    await expect(row).toContainText('Powiadomienie w przeglądarce (WebPush)')

    // Editing the persisted WEBPUSH watchdog must reopen without an endpoint
    // input and keep the server-side PATCH working with an empty endpoint.
    await page.getByRole('button', { name: `Akcje dla ${name}` }).click()
    await page.getByRole('menuitem', { name: 'Edytuj' }).click()
    const editDialog = page.getByRole('dialog', { name: 'Edytuj watchdoga' })
    await expect(editDialog).toBeVisible()
    await expect(
      editDialog.getByLabel('Adres docelowy', { exact: true }),
    ).toHaveCount(0)
    await editDialog.getByLabel('Nazwa', { exact: true }).fill(`${name} 2`)
    await editDialog.getByRole('button', { name: 'Zapisz zmiany' }).click()
    await expect(editDialog).toHaveCount(0)
    await expect(page.getByText('Zmiany zostały zapisane.')).toBeVisible()
    await page.mouse.move(0, 0)
    await expect(page.getByText('Zmiany zostały zapisane.')).toHaveCount(0, {
      timeout: 10_000,
    })

    const updatedRow = page
      .getByTestId('watchdog-row')
      .filter({ hasText: `${name} 2` })
    await expect(updatedRow).toBeVisible()
    await expect(updatedRow).toContainText(
      'Powiadomienie w przeglądarce (WebPush)',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await deleteWatchdog(page, `${name} 2`)
    await expect(updatedRow).toHaveCount(0)
    issues.expectClean()
  })

  test('preserves the map measurement prefill deep link', async ({ page }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(
      page,
      '/watchdogs?new=1&lat=52.2297&lon=21.0122&radius_m=25000&keep=1',
    )

    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByRole('checkbox', { name: 'Obszar' }),
    ).toBeChecked()
    await expect(
      dialog.getByLabel('Szerokość geograficzna'),
    ).toHaveValue('52.2297')
    await expect(
      dialog.getByLabel('Długość geograficzna'),
    ).toHaveValue('21.0122')
    await expect(dialog.getByLabel('Promień (m)')).toHaveValue('25000')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Anuluj' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page).toHaveURL(/\/watchdogs\?keep=1$/)
    issues.expectClean()
  })

  test('creates a satellite watchdog from satellite detail and shows the deep link summary', async ({
    page,
  }, testInfo) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const name = `E2E satelita ${testInfo.project.name}`

    await gotoFixture(page, '/open-data/satellites?sat=25544')
    const drawer = page.getByRole('dialog', { name: 'ISS' })
    await expect(drawer).toBeVisible()
    await drawer.getByRole('button', { name: 'Przypomnij o przelotach' }).click()
    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('watchdog-satellite-target')).toHaveText(
      'ISS · NORAD 25544',
    )
    await expect(
      dialog.getByRole('combobox', { name: 'Tryb celu' }),
    ).toContainText('Przelot satelity')
    await expect(
      dialog.getByRole('checkbox', { name: 'Obszar' }),
    ).toHaveCount(0)

    await dialog.getByLabel('Nazwa', { exact: true }).fill(name)
    await dialog.getByLabel('Adres docelowy').fill(WEBHOOK)
    await dialog.getByLabel('Minimalna elewacja (°)').fill('15')
    await dialog.getByLabel('Powiadom przed przelotem (min)').fill('20')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Utwórz watchdoga' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(page.getByText('Utworzono watchdog')).toBeVisible()
    await page.getByRole('button', { name: 'Przejdź do watchdogów' }).click()

    await expect(page).toHaveURL(/\/watchdogs$/)
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    const row = page.getByTestId('watchdog-row').filter({ hasText: name })
    await expect(row).toBeVisible()
    const link = row.getByRole('link', {
      name: 'Przeloty: ISS (min. 15°, 20 min przed)',
    })
    await expect(link).toHaveAttribute(
      'href',
      '/open-data/satellites?sat=25544',
    )
    await expect(row).toContainText('Przelot satelity')
    await page.mouse.move(0, 0)
    await expect(page.getByText('Utworzono watchdog')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await deleteWatchdog(page, name)
    await expect(row).toHaveCount(0)
    issues.expectClean()
  })
})
