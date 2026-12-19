import { readFile } from 'node:fs/promises'

import { expect, test, type Page } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

const POLICY_DESCRIPTION =
  'Cache zawiera wyłącznie wybrane dane referencyjne: stacje, BTS, dane otwarte, live, propagację, pokrycie. Nie zapisuje konta, watchdogów, alertów, danych admina ani sesji.'

async function hasCachedPath(page: Page, path: string): Promise<boolean> {
  return page.evaluate(async (expectedPath: string) => {
    if (!('indexedDB' in window)) {
      return false
    }

    return await new Promise<boolean>((resolve) => {
      const request = window.indexedDB.open('rf-platform-offline')
      request.onerror = () => resolve(false)
      request.onsuccess = () => {
        const db = request.result
        if (!db.objectStoreNames.contains('responses')) {
          db.close()
          resolve(false)
          return
        }
        const getAll = db
          .transaction('responses', 'readonly')
          .objectStore('responses')
          .getAll()
        getAll.onerror = () => {
          db.close()
          resolve(false)
        }
        getAll.onsuccess = () => {
          const records = getAll.result as Array<{ path?: string }>
          db.close()
          resolve(records.some((record) => record.path === expectedPath))
        }
      }
    })
  }, path)
}

test.describe('local API cache and Dane lokalne dialog', () => {
  test('shows stats, exports JSON, clears after confirmation, and passes axe/overflow checks', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await expect(page.getByTestId('bts-table')).toContainText('Orange')
    await expect.poll(() => hasCachedPath(page, '/api/v1/bts')).toBe(true)

    const trigger = page.getByRole('button', {
      name: 'Menu użytkownika: anna, Administrator',
    })
    await trigger.click()
    await page.getByRole('menuitem', { name: 'Dane lokalne' }).click()

    const dialog = page.getByRole('dialog', { name: 'Dane lokalne' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByText(POLICY_DESCRIPTION)).toBeVisible()
    await expect(dialog.getByTestId('cache-stats')).toContainText(
      /Liczba wpisów: [1-9]/,
    )
    const offlineNote = dialog.getByTestId('offline-map-note')
    await expect(offlineNote).toBeVisible()
    await expect(offlineNote).toContainText(
      'Mapa offline niedostępna — regulamin OpenFreeMap wymaga m.in. unikalnego User-Agent aplikacji, którego przeglądarka nie pozwala ustawić; kafelki mapy nie są zapisywane offline.',
    )
    await expect(offlineNote.getByRole('button')).toHaveCount(0)
    await expect(offlineNote.getByRole('checkbox')).toHaveCount(0)
    await expect(offlineNote.locator('input, select, textarea')).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const downloadPromise = page.waitForEvent('download')
    await dialog
      .getByRole('button', { name: 'Eksportuj cache do JSON' })
      .click()
    const download = await downloadPromise
    expect(download.suggestedFilename()).toBe('rf-cache-20261214.json')
    await expect(page.getByText('Wyeksportowano cache do JSON')).toBeVisible()
    const downloadPath = await download.path()
    expect(downloadPath).not.toBeNull()
    const exported = JSON.parse(await readFile(downloadPath!, 'utf8')) as {
      exportedAt: string
      entries: Array<{ path: string; key: string; cachedAt: string }>
    }
    expect(new Date(exported.exportedAt).toISOString()).toBe(
      exported.exportedAt,
    )
    expect(
      exported.entries.some((entry) => entry.path === '/api/v1/bts'),
    ).toBe(true)

    await dialog.getByRole('button', { name: 'Wyczyść dane offline' }).click()
    const confirm = page.getByRole('alertdialog', {
      name: 'Wyczyść dane offline',
    })
    await expect(confirm).toBeVisible()
    await confirm.getByRole('button', { name: 'Wyczyść' }).click()
    await expect(confirm).toHaveCount(0)
    await expect(page.getByText('Wyczyszczono dane offline')).toBeVisible()
    await expect(dialog.getByTestId('cache-stats')).toContainText(
      'Liczba wpisów: 0',
    )
    await expect(
      dialog.getByRole('button', { name: 'Eksportuj cache do JSON' }),
    ).toBeDisabled()
    await expectNoHorizontalOverflow(page)

    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()
    issues.expectClean()
  })

  test('falls back to the cached BTS list and shows the offline banner when the API returns 503', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true, freezeTime: false })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await expect(page.getByTestId('bts-table')).toContainText('Orange')
    await expect.poll(() => hasCachedPath(page, '/api/v1/bts')).toBe(true)

    const matcher = (url: URL) => url.pathname === '/api/v1/bts'
    const handler = async (route: import('@playwright/test').Route) => {
      if (route.request().method() === 'GET') {
        await route.fulfill({
          status: 503,
          contentType: 'application/json',
          body: JSON.stringify({
            error: { code: 'unavailable', message: 'service unavailable' },
          }),
        })
        return
      }
      await route.fallback()
    }
    await page.route(matcher, handler)

    await page.reload({ waitUntil: 'domcontentloaded' })
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await expect(page.getByTestId('bts-table')).toContainText('Orange')
    const banner = page.getByTestId('offline-banner')
    await expect(banner).toBeVisible()
    await expect(banner).toContainText(
      /Brak połączenia z API — pokazano dane z lokalnego cache \(ostatnia aktualizacja: /,
    )
    await expectNoHorizontalOverflow(page)

    await page.unroute(matcher, handler)
    await page.reload({ waitUntil: 'domcontentloaded' })
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })
    await expect(page.getByTestId('bts-table')).toContainText('Orange')
    await expect(page.getByTestId('offline-banner')).toHaveCount(0)

    issues.expectClean({
      allowConsoleErrors: [/503 \(Service Unavailable\)/],
      allowFailedResponses: [/503 .*\/api\/v1\/bts/],
    })
  })
})
