import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('admin audit log', () => {
  test('filters audit entries, opens the safe detail dialog, and clears filters', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/audit')
    await waitForRouteReady(page, { heading: 'Dziennik audytu' })

    const rows = page.getByTestId('audit-entry-row')
    await expect(rows).toHaveCount(6)
    await expect(page.getByTestId('audit-log-table')).toContainText(
      'POST /api/v1/admin/users',
    )
    await expectNoSeriousAxeViolations(page)
    await expectNoHorizontalOverflow(page)

    await page.getByLabel('Akcja').fill('PATCH /api/v1/admin/users/:id')
    await expect
      .poll(
        () => new URL(page.url()).searchParams.get('action'),
      )
      .toBe('PATCH /api/v1/admin/users/:id')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('PATCH /api/v1/admin/users/:id')
    await expect(rows.first()).toContainText(
      '550e8400-e29b-41d4-a716-446655440000',
    )
    await expect(rows.first()).toContainText('Sukces')

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(page).toHaveURL(/\/admin\/audit$/)
    await expect(rows).toHaveCount(6)

    await page.getByLabel('Aktor').fill('marek')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('actor'))
      .toBe('marek')
    await expect(rows).toHaveCount(1)
    await expect(rows.first()).toContainText('Odmowa')
    await expect(rows.first()).toContainText('198.51.100.24')

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(page).toHaveURL(/\/admin\/audit$/)
    await expect(rows).toHaveCount(6)

    await page.getByLabel('Data od').fill('2026-12-14')
    await page.getByLabel('Data do').fill('2026-12-14')
    await expect
      .poll(() => {
        const params = new URL(page.url()).searchParams
        return `${params.get('from')}|${params.get('to')}`
      })
      .toBe('2026-12-14|2026-12-14')
    await expect(rows).toHaveCount(2)

    await page.getByRole('button', { name: 'Wyczyść filtry' }).click()
    await expect(page).toHaveURL(/\/admin\/audit$/)
    await expect(rows).toHaveCount(6)

    const firstRow = rows.first()
    const detailTrigger = firstRow.getByRole('button', { name: 'Szczegóły' })
    await detailTrigger.click()

    const dialog = page.getByRole('dialog', {
      name: 'Szczegóły wpisu audytu',
    })
    await expect(dialog).toBeVisible()
    const detailJson = dialog.getByTestId('audit-detail-json')
    await expect(detailJson).toContainText('"method": "POST"')
    await expect(detailJson).toContainText('"path": "/api/v1/admin/users"')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(detailTrigger).toBeFocused()
    await expectNoHorizontalOverflow(page)

    issues.expectClean()
    await expectNoSeriousAxeViolations(page)
  })
})
