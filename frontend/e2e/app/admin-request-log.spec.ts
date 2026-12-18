import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

async function readDownloadText(
  download: import('@playwright/test').Download,
): Promise<string> {
  const stream = await download.createReadStream()
  const chunks: Buffer[] = []

  for await (const chunk of stream) {
    chunks.push(Buffer.from(chunk))
  }

  return Buffer.concat(chunks).toString('utf8')
}

test.describe('admin request log', () => {
  test('filters entries, opens the safe detail dialog, downloads CSV/JSON exports, and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/request-log')
    await waitForRouteReady(page, { heading: 'Log zapytań' })

    await expect(
      page.getByText(
        'Log zapytań do API (kto, jaki endpoint, status, czas). Nie zapisuje ciał żądań, ciasteczek ani sekretów; retencja 30 dni.',
      ),
    ).toBeVisible()
    await expect(page.getByTestId('request-log-about-link')).toHaveAttribute(
      'href',
      '/about?sekcja=rodo',
    )
    await expect(page.getByTestId('request-log-export-note')).toContainText(
      '50 000',
    )

    const rows = page.getByTestId('request-log-row')
    await expect(rows).toHaveCount(7)
    await expect(page.getByTestId('request-log-table')).toContainText(
      '/api/v1/missing',
    )
    await expect(rows.nth(5)).toContainText('Anonim')
    await expect(rows.nth(5)).toContainText('401')
    await expectNoSeriousAxeViolations(page)
    await expectNoHorizontalOverflow(page)

    await page.getByRole('textbox', { name: 'Użytkownik' }).fill('anna')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('username'))
      .toBe('anna')
    await expect(rows).toHaveCount(5)

    await page.getByRole('textbox', { name: 'Status' }).fill('404')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('status'))
      .toBe('404')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('/api/v1/missing')

    const detailTrigger = rows.first().getByRole('button', {
      name: 'Szczegóły',
    })
    await detailTrigger.click()

    const dialog = page.getByRole('dialog', {
      name: 'Szczegóły zapisu logu',
    })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByTestId('request-log-detail-query')).toHaveText('—')
    await expect(
      dialog.getByTestId('request-log-detail-query-keys'),
    ).toHaveText('—')
    await expect(
      dialog.getByTestId('request-log-detail-user-agent'),
    ).toContainText('fixture-agent/2.0')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(detailTrigger).toBeFocused()

    const csvRequestPromise = page.waitForRequest((request) =>
      request.url().includes('/api/v1/admin/request-log/export'),
    )
    const csvDownloadPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Eksportuj CSV' }).click()
    const [csvDownload, csvRequest] = await Promise.all([
      csvDownloadPromise,
      csvRequestPromise,
    ])
    expect(csvDownload.suggestedFilename()).toBe('rf-request-log-20261214.csv')
    const csvParams = new URL(csvRequest.url()).searchParams
    expect(csvParams.get('format')).toBe('csv')
    expect(csvParams.get('username')).toBe('anna')
    expect(csvParams.get('status')).toBe('404')
    expect(csvParams.get('limit')).toBe('10000')
    const csvContent = await readDownloadText(csvDownload)
    expect(csvContent).toContain(
      'id,created_at,username,method,route,query,query_keys,status,duration_ms,response_bytes,source_ip,user_agent',
    )
    expect(csvContent).toContain('/api/v1/missing')

    const jsonRequestPromise = page.waitForRequest((request) =>
      request.url().includes('/api/v1/admin/request-log/export'),
    )
    const jsonDownloadPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Eksportuj JSON' }).click()
    const [jsonDownload, jsonRequest] = await Promise.all([
      jsonDownloadPromise,
      jsonRequestPromise,
    ])
    expect(jsonDownload.suggestedFilename()).toBe(
      'rf-request-log-20261214.json',
    )
    const jsonParams = new URL(jsonRequest.url()).searchParams
    expect(jsonParams.get('format')).toBe('json')
    expect(jsonParams.get('username')).toBe('anna')
    expect(jsonParams.get('status')).toBe('404')
    expect(jsonParams.get('limit')).toBe('10000')
    const jsonContent = await readDownloadText(jsonDownload)
    expect(JSON.parse(jsonContent)).toMatchObject({
      row_count: 1,
      truncated: false,
      filters: { username: 'anna', status: 404 },
    })

    await expect(page.locator('[data-sonner-toast]')).toHaveCount(0, {
      timeout: 10_000,
    })

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(page).toHaveURL(/\/admin\/request-log$/)
    await expect(rows).toHaveCount(7)

    const searchRow = rows.filter({ hasText: '/api/v1/search' })
    await searchRow.getByRole('button', { name: 'Szczegóły' }).click()
    const secondDialog = page.getByRole('dialog', {
      name: 'Szczegóły zapisu logu',
    })
    await expect(
      secondDialog.getByTestId('request-log-detail-query'),
    ).toContainText('q=Warszawa, "Centrum"')
    await expectNoSeriousAxeViolations(page)
    await secondDialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(secondDialog).toHaveCount(0)

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
    await expectNoSeriousAxeViolations(page)
  })
})
