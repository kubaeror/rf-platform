import { expect, test, type Page } from '@playwright/test'

import {
  expectHeadingOrder,
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  expectSingleH1,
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

async function expectPrintControls(page: Page): Promise<void> {
  await expect(page.getByTestId('print-controls')).toBeVisible()
  await page.emulateMedia({ media: 'print' })
  await expect(page.getByTestId('print-controls')).toBeHidden()
  await page.emulateMedia({ media: 'screen' })
  await expect(page.getByTestId('print-controls')).toBeVisible()
}

test.describe('export menus and printable reports', () => {
  test('opens the printable station report from station detail with print styling and axe clean', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?station=station-1&panel=stations')
    await expect(page.getByTestId('map-shell')).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Raport do druku' }),
    ).toBeVisible()

    await page.getByRole('link', { name: 'Raport do druku' }).click()
    await expect(page).toHaveURL(/\/stations\/station-1\/print$/)
    await waitForRouteReady(page, { heading: 'Raport stacji' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Warszawa RRL' }),
    ).toBeVisible()
    await expect(page.getByText('Rejestr RRL (UKE)').first()).toBeVisible()
    await expect(page.getByText(/145,500\s*MHz/).first()).toBeVisible()
    await expect(page.getByText('Pozycja szacowana').first()).toBeVisible()
    await expect(
      page.getByText('Urząd Komunikacji Elektronicznej').first(),
    ).toBeVisible()
    await expect(page.getByTestId('report-footer')).toContainText(
      'Wygenerowano w RF Platform — dane referencyjne',
    )
    await expect(page.getByTestId('app-shell')).toHaveCount(0)
    await expect(page.getByTestId('map-shell')).toHaveCount(0)
    await expectSingleH1(page, 'Raport stacji')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await expectPrintControls(page)

    await page.evaluate(() => {
      const testWindow = window as typeof window & {
        __rfPrintCalled?: boolean
      }
      testWindow.__rfPrintCalled = false
      testWindow.print = () => {
        testWindow.__rfPrintCalled = true
      }
    })
    await page.getByRole('button', { name: 'Drukuj' }).click()
    expect(
      await page.evaluate(
        () =>
          (window as typeof window & { __rfPrintCalled?: boolean })
            .__rfPrintCalled,
      ),
    ).toBe(true)

    await page.getByRole('button', { name: 'Wróć' }).click()
    await expect(page).toHaveURL(/\/map\?.*station=station-1/)
    await expect(page.getByTestId('map-shell')).toBeVisible()
    await expect(
      page.getByRole('link', { name: 'Raport do druku' }),
    ).toBeVisible()
    issues.expectClean()
  })

  test('opens the historical station report without nearby data', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/stations/station-1/print?as_of=2026-09-30')
    await expect(
      page.getByRole('heading', { level: 1, name: 'Raport stacji' }),
    ).toBeVisible()
    await expect(
      page.getByText('Migawka historyczna: 30.09.2026'),
    ).toBeVisible()
    await expect(
      page.getByText(/migawce historycznej nie są wyświetlane/i),
    ).toBeVisible()
    await expect(page.getByTestId('nearby-group-OPENCELLID')).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('opens the printable BTS report from the detail drawer with full attribution and no file export', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts?site=uke%3A1111111111111111')
    const drawer = page.getByTestId('bts-detail-drawer')
    await expect(drawer).toBeVisible()

    await drawer.getByRole('link', { name: 'Raport BTS do druku' }).click()
    expect(decodeURIComponent(new URL(page.url()).pathname)).toBe(
      '/bts/uke:1111111111111111/print',
    )
    await waitForRouteReady(page, { heading: 'Raport BTS' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Orange' }),
    ).toBeVisible()
    await expect(page.getByText('PERMIT-ORANGE-LTE')).toBeVisible()
    await expect(page.getByText('BTS-LTE-ORANGE-3')).toBeVisible()
    await expect(page.getByText('Pozycja szacowana').first()).toBeVisible()
    await expect(page.getByText('UKE: CC BY 4.0')).toBeVisible()
    await expect(page.getByText('OpenCelliD: CC BY-SA 4.0')).toBeVisible()
    await expect(
      page.getByText('Urząd Komunikacji Elektronicznej').first(),
    ).toBeVisible()
    await expect(
      page.getByText(/Cell tower data from OpenCellID/),
    ).toBeVisible()
    await expect(page.getByTestId('report-footer')).toContainText(
      'Brak eksportu plikowego BTS — raport do użytku wewnętrznego',
    )
    await expect(
      page.getByRole('button', { name: /eksportuj|pobierz/i }),
    ).toHaveCount(0)
    await expect(page.locator('[download]')).toHaveCount(0)
    await expectSingleH1(page, 'Raport BTS')
    await expectHeadingOrder(page)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await expectPrintControls(page)

    await page.getByRole('button', { name: 'Wróć' }).click()
    await expect(page).toHaveURL(/\/bts\?.*site=uke%3A1111111111111111/)
    await expect(page.getByTestId('bts-detail-drawer')).toBeVisible()
    issues.expectClean()
  })

  test('downloads the station export from the station list', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?panel=stations')
    await expect(page.getByTestId('map-shell')).toBeVisible()
    await expect(page.getByTestId('station-row').first()).toBeVisible()

    const requestPromise = page.waitForRequest((request) =>
      request.url().includes('/api/v1/export/stations'),
    )
    const downloadPromise = page.waitForEvent('download')

    await page.getByRole('button', { name: 'Eksportuj' }).click()
    await page.getByRole('menuitem', { name: 'CSV' }).click()

    const [download, request] = await Promise.all([
      downloadPromise,
      requestPromise,
    ])
    expect(download.suggestedFilename()).toBe('rf-stations-20261214.csv')
    const params = new URL(request.url()).searchParams
    expect(params.get('format')).toBe('csv')
    expect(params.get('bbox')).not.toBeNull()
    expect(params.has('as_of')).toBe(false)

    const content = await readDownloadText(download)
    expect(content).toContain('station_name')
    expect(content).toContain('Warszawa RRL')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('downloads the repeater export from the live list', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map?panel=live')
    await expect(page.getByTestId('map-shell')).toBeVisible()
    await expect(
      page.getByRole('radio', { name: 'Przemienniki' }),
    ).toBeChecked()
    await expect(
      page.getByRole('button', { name: /SP5E2E/ }),
    ).toBeVisible()

    const requestPromise = page.waitForRequest((request) =>
      request.url().includes('/api/v1/export/repeaters'),
    )
    const downloadPromise = page.waitForEvent('download')

    await page.getByRole('button', { name: 'Eksportuj' }).click()
    await page.getByRole('menuitem', { name: 'GeoJSON' }).click()

    const [download, request] = await Promise.all([
      downloadPromise,
      requestPromise,
    ])
    expect(download.suggestedFilename()).toBe(
      'rf-repeaters-20261214.geojson',
    )
    const params = new URL(request.url()).searchParams
    expect(params.get('format')).toBe('geojson')
    expect(params.has('as_of')).toBe(false)

    const content = await readDownloadText(download)
    expect(content).toContain('FeatureCollection')
    expect(content).toContain('SP5E2E')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('downloads a dataset from the universal /export page with manifest-driven params', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/export')
    await waitForRouteReady(page, { heading: 'Zrzut danych' })
    await expect(
      page.getByRole('form', { name: 'Formularz zrzutu danych' }),
    ).toBeVisible()
    await expect(page.getByTestId('export-rodo-note')).toContainText(
      'bez raw i danych osobowych',
    )
    await expect(page.getByTestId('export-unavailable-note')).toContainText(
      'BTS-D08',
    )

    await page.getByRole('combobox', { name: 'Zasób' }).click()
    await page.getByRole('option', { name: 'Radiofonia DAB+' }).click()
    await expect(page.getByRole('combobox', { name: 'Format' })).toContainText(
      'JSON',
    )
    await page.getByRole('combobox', { name: 'Format' }).click()
    await page.getByRole('option', { name: 'CSV', exact: true }).click()
    await page.getByRole('textbox', { name: 'Szukaj' }).fill('Warszawa')

    const requestPromise = page.waitForRequest((request) =>
      request.url().includes('/api/v1/export/dataset'),
    )
    const downloadPromise = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Pobierz zrzut' }).click()

    const [download, request] = await Promise.all([
      downloadPromise,
      requestPromise,
    ])
    expect(download.suggestedFilename()).toBe('rf-open-data-dab-20261214.csv')
    const params = new URL(request.url()).searchParams
    expect(params.get('resource')).toBe('open-data/dab')
    expect(params.get('format')).toBe('csv')
    expect(params.get('limit')).toBe('1000')
    expect(params.get('q')).toBe('Warszawa')

    const content = await readDownloadText(download)
    expect(content).toContain('id,source_key,external_id,name')
    expect(content).toContain('DAB-42')
    expect(content).toContain('license,attribution')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('opens the in-app export policy from /export with rendered rules and returns', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/export')
    await waitForRouteReady(page, { heading: 'Zrzut danych' })
    await page.getByRole('link', { name: 'Polityka eksportu danych' }).click()
    await expect(page).toHaveURL(/\/export\/policy$/)
    await waitForRouteReady(page, { heading: 'Polityka eksportu danych' })

    await expect(page.getByTestId('policy-scope')).toContainText(
      '/api/v1/export/manifest',
    )
    await expect(page.getByTestId('policy-limits')).toContainText('5000')
    await expect(page.getByTestId('policy-limits')).toContainText('1000')
    await expect(page.getByTestId('policy-bts-d08')).toContainText('BTS-D08')
    await expect(page.getByTestId('policy-bts-d08')).toContainText(
      'export_unavailable',
    )
    await expect(page.getByTestId('policy-pzk')).toContainText('PZK')
    await expect(page.getByTestId('policy-pzk')).toContainText(
      'niekomercyjnego',
    )
    await expect(page.getByTestId('policy-coverage-gate').locator('..')).toContainText(
      'niebramkowany',
    )
    await expect(page.getByTestId('policy-coverage-gate').locator('..')).toContainText(
      '/api/v1/analytics/coverage',
    )
    await expect(page.getByTestId('policy-rodo')).toContainText(
      'bez raw i danych osobowych',
    )
    await expect(page.getByTestId('policy-rodo')).toContainText(
      'komentarze/pogoda/telemetria APRS',
    )

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.getByRole('link', { name: 'Wróć do zrzutu danych' }).click()
    await expect(page).toHaveURL(/\/export\?/)
    await waitForRouteReady(page, { heading: 'Zrzut danych' })
    await expect(
      page.getByRole('form', { name: 'Formularz zrzutu danych' }),
    ).toBeVisible()
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

})
