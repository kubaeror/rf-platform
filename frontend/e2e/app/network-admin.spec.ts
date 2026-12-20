import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

async function resetNetworkAdmin(
  request: import('@playwright/test').APIRequestContext,
): Promise<void> {
  const response = await request.post('/__fixtures/network-admin/reset')
  expect(response.ok()).toBeTruthy()
}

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

test.describe('admin network console', () => {
  test.beforeEach(async ({ request }) => {
    await resetNetworkAdmin(request)
  })

  test.afterEach(async ({ request }) => {
    await resetNetworkAdmin(request)
  })

  test('shows source freshness, filters import runs, and passes axe/overflow', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/network')
    await waitForRouteReady(page, { heading: 'Dane sieci' })

    for (const tab of [
      'Źródła i świeżość',
      'Importy',
      'Konflikty',
      'Reguły',
      'Eksport',
    ]) {
      await expect(page.getByRole('tab', { name: tab })).toBeVisible()
    }
    await expect(
      page.getByRole('tab', { name: 'Źródła i świeżość' }),
    ).toHaveAttribute('aria-selected', 'true')

    const fresh = page.getByTestId('network-source-health-GEONAMES')
    await expect(fresh).toContainText('Świeże')
    await expect(fresh).toContainText('Włączone')
    await expect(fresh).toContainText('Infrastruktura sieciowa')
    await expect(fresh).toContainText('odświeżanie: Tygodniowa')
    await expect(fresh).not.toContainText('NETWORK_INFRA')
    await expect(fresh).not.toContainText('WEEKLY')
    await expect(fresh).toContainText('CC BY 4.0')
    await expect(
      fresh.getByRole('link', { name: 'Warunki użycia: GeoNames' }),
    ).toHaveAttribute('href', 'https://www.geonames.org/')
    await expect(page.getByTestId('network-source-health-OSM')).toContainText(
      'Nieaktualne',
    )
    const unknown = page.getByTestId('network-source-health-OPEN_FIBRE_DATA')
    await expect(unknown).toContainText('Nieznana')
    await expect(unknown).toContainText('Wymagana zgoda')
    await expect(unknown).toContainText('Wyłączone')
    await expect(page.getByTestId('network-admin-conflicts-count')).toHaveText(
      '3',
    )
    await expect(page.getByTestId('network-admin-rules-count')).toHaveText('1')
    await expect(page.getByText(/bez surowych danych/i).first()).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('tab', { name: 'Importy' }).click()
    await expect(page).toHaveURL(/\/admin\/network\?tab=imports$/)
    await expect(
      page.getByRole('heading', { level: 2, name: 'Historia importów' }),
    ).toBeVisible()

    const rows = page.locator('[data-testid^="network-import-run-"]')
    await expect(rows).toHaveCount(4)
    await expect(rows.first()).toContainText('W trakcie')
    await expect(rows.first()).toContainText('Import danych')
    await expect(rows.first()).not.toContainText('INGEST')
    await expect(
      page.locator('[data-testid="network-import-run-103"]'),
    ).toContainText('upstream timeout')

    await page.getByLabel('Źródło').fill('osm')
    await page.getByRole('button', { name: 'Filtruj' }).click()
    await expect(rows).toHaveCount(2)

    await page.getByRole('combobox', { name: 'Status' }).click()
    await page.getByRole('option', { name: 'Nieudany', exact: true }).click()
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Nieudany')
    await expect(rows.first()).toContainText('upstream timeout')
    await expect(rows.first()).toContainText('sanitized')

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(rows).toHaveCount(4)
    issues.expectClean()
  })

  test('suppresses a conflict with confirmation, shows the rule, updates counts, and deactivates it', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/network?tab=conflicts')
    await waitForRouteReady(page, { heading: 'Dane sieci' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Konflikty danych' }),
    ).toBeVisible()
    const candidates = page.getByTestId('conflict-candidate')
    await expect(candidates).toHaveCount(3)

    const cityCandidate = candidates.filter({
      has: page.getByRole('heading', { level: 3, name: 'Miasto', exact: true }),
    })
    await expect(cityCandidate).toContainText(
      'Ta sama nazwa po normalizacji w kraju',
    )
    await expect(cityCandidate).not.toContainText('CITY')
    await expect(cityCandidate).not.toContainText(
      'SAME_COUNTRY_NORMALIZED_NAME',
    )
    await cityCandidate.getByRole('button', { name: 'Ukryj' }).click()

    const dialog = page.getByRole('dialog', { name: 'Ukryj encję' })
    await expect(dialog).toBeVisible()
    await expect(dialog).toContainText('Miasto')
    await expect(dialog).not.toContainText('CITY')
    await expect(dialog).not.toContainText('SAME_COUNTRY_NORMALIZED_NAME')
    await expect(
      dialog.getByTestId('curation-sensitivity-warning'),
    ).toContainText('krytycznej')
    const submit = dialog.getByRole('button', { name: 'Zapisz regułę' })
    await expect(submit).toBeDisabled()

    await dialog
      .getByLabel('Powód')
      .fill('Duplikat miasta w dwóch źródłach (e2e)')
    await expect(submit).toBeDisabled()
    await dialog
      .getByRole('checkbox', {
        name: /Potwierdzam decyzję dla wrażliwej infrastruktury krytycznej/i,
      })
      .click()
    await expect(submit).toBeEnabled()
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await submit.click()
    await expect(dialog).toHaveCount(0)
    await expect(candidates).toHaveCount(2)

    await page.getByRole('tab', { name: 'Źródła i świeżość' }).click()
    await expect(page.getByTestId('network-admin-conflicts-count')).toHaveText(
      '2',
    )
    await expect(page.getByTestId('network-admin-rules-count')).toHaveText('2')

    await page.getByRole('tab', { name: 'Reguły' }).click()
    await expect(
      page.getByRole('heading', { level: 2, name: 'Aktywne reguły korekty' }),
    ).toBeVisible()
    const ruleRows = page.locator('[data-testid^="network-rule-"]')
    await expect(ruleRows).toHaveCount(2)
    const createdRule = ruleRows.filter({
      hasText: 'Duplikat miasta w dwóch źródłach (e2e)',
    })
    await expect(createdRule).toContainText('Ukryj')
    await expect(createdRule).toContainText('Miasto')
    await expect(createdRule).not.toContainText('SUPPRESS')
    await expect(createdRule).not.toContainText('CITY')

    await createdRule.getByRole('button', { name: 'Dezaktywuj' }).click()
    const confirm = page.getByRole('alertdialog', {
      name: 'Dezaktywować regułę?',
    })
    await expect(confirm).toBeVisible()
    await confirm.getByRole('button', { name: 'Dezaktywuj' }).click()
    await expect(confirm).toHaveCount(0)
    await expect(createdRule).toHaveCount(0)
    await expect(ruleRows).toHaveCount(1)

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('downloads CSV and GeoJSON exports with filters and validates the form', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/network?tab=export')
    await waitForRouteReady(page, { heading: 'Dane sieci' })
    await expect(
      page.getByRole('heading', { level: 2, name: 'Eksport danych sieciowych' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-export-policy')).toContainText(
      /krytycznej/i,
    )
    await expect(page.getByTestId('network-export-policy')).toContainText(/PII/)

    await page.getByLabel('Kraj (opcjonalnie, ISO2)').fill('P')
    await page.getByRole('button', { name: 'Pobierz eksport' }).click()
    await expect(
      page.getByText('Kraj musi mieć kod ISO2 (2 litery).'),
    ).toBeVisible()
    await page.getByLabel('Kraj (opcjonalnie, ISO2)').fill('')

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    const csvRequest = page.waitForRequest((request) =>
      request.url().includes('/api/admin/network/export'),
    )
    const csvDownload = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Pobierz eksport' }).click()
    const [csvFile, csvReq] = await Promise.all([csvDownload, csvRequest])
    expect(csvFile.suggestedFilename()).toBe('rf-network-routes-20261214.csv')
    const csvParams = new URL(csvReq.url()).searchParams
    expect(csvParams.get('dataset')).toBe('routes')
    expect(csvParams.get('format')).toBe('csv')
    expect(csvReq.headers()['accept']).toBe('text/csv')
    const csvText = await readDownloadText(csvFile)
    expect(csvText).toContain('dataset,source_key,country_code,name')
    expect(csvText).toContain('routes,GEONAMES,PL')
    expect(csvText).not.toContain('raw')
    await expect(page.getByTestId('network-export-status')).toContainText(
      'rf-network-routes-20261214.csv',
    )

    await page.getByRole('combobox', { name: 'Zbiór danych' }).click()
    await page.getByRole('option', { name: 'Obiekty', exact: true }).click()
    await page.getByRole('combobox', { name: 'Format' }).click()
    await page.getByRole('option', { name: 'GeoJSON', exact: true }).click()
    await page.getByLabel('Źródło (opcjonalnie)').fill('peeringdb')
    await page.getByLabel('Kraj (opcjonalnie, ISO2)').fill('pl')

    const geoRequest = page.waitForRequest((request) =>
      request.url().includes('/api/admin/network/export'),
    )
    const geoDownload = page.waitForEvent('download')
    await page.getByRole('button', { name: 'Pobierz eksport' }).click()
    const [geoFile, geoReq] = await Promise.all([geoDownload, geoRequest])
    expect(geoFile.suggestedFilename()).toBe(
      'rf-network-facilities-20261214.geojson',
    )
    const geoParams = new URL(geoReq.url()).searchParams
    expect(geoParams.get('dataset')).toBe('facilities')
    expect(geoParams.get('format')).toBe('geojson')
    expect(geoParams.get('source')).toBe('PEERINGDB')
    expect(geoParams.get('country')).toBe('PL')
    expect(geoReq.headers()['accept']).toBe('application/geo+json')
    const geoText = await readDownloadText(geoFile)
    const geo = JSON.parse(geoText) as {
      type: string
      metadata: { dataset: string; terms_url: string }
      features: unknown[]
    }
    expect(geo.type).toBe('FeatureCollection')
    expect(geo.metadata.dataset).toBe('facilities')
    expect(geo.metadata.terms_url).toBe(
      'https://example.test/network-export-terms',
    )
    expect(geo.features).toHaveLength(1)
    expect(geoText).not.toContain('"raw"')

    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('regular users are denied access to the admin console', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true, role: 'user' })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/network')
    const denied = page.getByTestId('access-denied')
    await expect(denied).toBeVisible()
    await expect(denied).toContainText('Brak dostępu')
    await expect(
      page.getByRole('heading', { level: 1, name: 'Brak dostępu' }),
    ).toBeVisible()
    await expect(page.getByTestId('network-admin-page')).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
