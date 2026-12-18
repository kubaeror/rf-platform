import { readFile } from 'node:fs/promises'

import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('user settings, import/export and default map view', () => {
  test.beforeEach(async ({ request }) => {
    await request.post('/__fixtures/notifications/reset')
  })

  test.afterEach(async ({ request }) => {
    await request.post('/__fixtures/notifications/reset')
  })

  test('edits preferences, opens local data, exports and imports JSON with validation', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/settings')
    await waitForRouteReady(page, { heading: 'Ustawienia' })
    await expect(page.getByRole('heading', { level: 1, name: 'Ustawienia' })).toBeVisible()
    await expect(page.getByText('Brak — otwiera mapę domyślną')).toBeVisible()
    for (const heading of [
      'Mapa',
      'Jednostki i format',
      'Powiadomienia',
      'Dane lokalne',
      'Kopia ustawień',
    ]) {
      await expect(
        page.getByRole('heading', { level: 2, name: heading, exact: true }),
      ).toBeVisible()
    }
    await expect(
      page.getByRole('link', { name: 'Ustaw z bieżącego widoku' }),
    ).toHaveAttribute('href', '/map')

    // Unit selects update the examples preview and persist through PATCH.
    await page.getByRole('combobox', { name: 'Jednostka częstotliwości' }).click()
    await page.getByRole('option', { name: 'GHz', exact: true }).click()
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '2,4 GHz',
    )
    await page.getByRole('combobox', { name: 'Jednostka odległości' }).click()
    await page.getByRole('option', { name: 'mi', exact: true }).click()
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '6,2 mi',
    )

    const soundCheckbox = page.getByRole('checkbox', {
      name: 'Dźwięk nowego alertu',
    })
    await expect(soundCheckbox).not.toBeChecked()
    await soundCheckbox.click()
    await expect(soundCheckbox).toBeChecked()

    // Local data dialog opens from the settings section.
    await page.getByRole('button', { name: 'Otwórz dane lokalne' }).click()
    const cacheDialog = page.getByRole('dialog', { name: 'Dane lokalne' })
    await expect(cacheDialog).toBeVisible()
    await expect(cacheDialog.getByTestId('offline-map-note')).toBeVisible()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await cacheDialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(cacheDialog).toHaveCount(0)

    // Export downloads the versioned JSON file with only the five fields.
    const downloadPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Eksportuj ustawienia' }).click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe('rf-settings-20261214.json')
    await expect(page.getByText('Wyeksportowano ustawienia.')).toBeVisible()
    const downloadPath = await download.path()
    expect(downloadPath).not.toBeNull()
    const exported = JSON.parse(await readFile(downloadPath!, 'utf8')) as {
      version: number
      preferences: Record<string, unknown>
    }
    expect(exported).toEqual({
      version: 1,
      preferences: {
        toast_enabled: true,
        sound_enabled: true,
        default_map_query: null,
        frequency_unit: 'ghz',
        distance_unit: 'mi',
      },
    })

    // Reload proves the unit and notification preferences persisted.
    await page.reload({ waitUntil: 'networkidle' })
    await waitForRouteReady(page, { heading: 'Ustawienia' })
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '2,4 GHz',
    )
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '6,2 mi',
    )
    await expect(
      page.getByRole('checkbox', { name: 'Dźwięk nowego alertu' }),
    ).toBeChecked()

    // Valid import PATCHes every preference and updates the UI.
    const fileInput = page.locator('input[type="file"]')
    await fileInput.setInputFiles({
      name: 'settings.json',
      mimeType: 'application/json',
      buffer: Buffer.from(
        JSON.stringify({
          version: 1,
          preferences: {
            toast_enabled: false,
            sound_enabled: true,
            default_map_query: 'lat=52.2&lon=21&z=10&layers=stations',
            frequency_unit: 'mhz',
            distance_unit: 'km',
          },
        }),
      ),
    })
    await expect(page.getByText('Zaimportowano ustawienia.')).toBeVisible()
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '145,850 MHz',
    )
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '10,0 km',
    )
    await expect(
      page.getByTestId('settings-default-map-query'),
    ).toContainText('lat=52.2&lon=21&z=10&layers=stations')
    await expect(
      page.getByRole('checkbox', { name: 'Pokazuj powiadomienia toast' }),
    ).not.toBeChecked()

    // Invalid import is rejected with a Polish alert and changes nothing.
    await fileInput.setInputFiles({
      name: 'invalid.json',
      mimeType: 'application/json',
      buffer: Buffer.from(
        JSON.stringify({
          version: 2,
          preferences: {
            toast_enabled: true,
            sound_enabled: false,
            default_map_query: null,
            frequency_unit: 'auto',
            distance_unit: 'km',
          },
        }),
      ),
    })
    await expect(page.getByTestId('settings-import-error')).toContainText(
      'Nieprawidłowy plik ustawień',
    )
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '145,850 MHz',
    )
    await expect(page.getByTestId('settings-units-preview')).toContainText(
      '10,0 km',
    )

    // Let the success toast auto-dismiss so axe inspects the settled page.
    await page.mouse.move(0, 0)
    await expect(page.getByText('Zaimportowano ustawienia.')).toHaveCount(0, {
      timeout: 10_000,
    })
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('opens /map with the imported default view while explicit deep links stay untouched', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/settings')
    await waitForRouteReady(page, { heading: 'Ustawienia' })
    await page.evaluate(async () => {
      const response = await fetch('/api/v1/me/preferences', {
        method: 'PATCH',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          default_map_query: 'lat=52.2&lon=21&z=10&layers=stations',
        }),
      })
      if (!response.ok) {
        throw new Error(`preferences PATCH failed: ${response.status}`)
      }
    })

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        return [
          params.get('lat'),
          params.get('lon'),
          params.get('z'),
          params.get('layers'),
        ].join('|')
      })
      .toBe('52.2|21|10|stations')

    await gotoFixture(page, '/map?station=station-1')
    await waitForRouteReady(page, { region: 'Mapa' })
    await expect
      .poll(() => new URL(page.url()).searchParams.get('station'))
      .toBe('station-1')
    expect(new URL(page.url()).searchParams.get('lat')).not.toBe('52.2')
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })
})
