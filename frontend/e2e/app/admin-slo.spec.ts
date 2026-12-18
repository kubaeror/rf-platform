import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('admin SLO dashboard', () => {
  test('shows summary cards, detail states, links, notes, and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/admin/slo')
    await waitForRouteReady(page, { heading: 'SLO i zdrowie' })

    await expect(page.getByTestId('slo-card-sources')).toHaveAttribute(
      'data-tone',
      'danger',
    )
    await expect(page.getByTestId('slo-card-sources-value')).toHaveText(
      '50,0%',
    )
    await expect(page.getByTestId('slo-card-workers')).toHaveAttribute(
      'data-tone',
      'danger',
    )
    await expect(page.getByTestId('slo-card-workers-value')).toHaveText(
      '40,0%',
    )
    await expect(page.getByTestId('slo-card-ingest')).toHaveAttribute(
      'data-tone',
      'danger',
    )
    await expect(page.getByTestId('slo-card-ingest-value')).toHaveText(
      '75,0%',
    )

    const sourceRows = page.getByTestId('slo-source-row')
    await expect(sourceRows).toHaveCount(4)
    await expect(page.locator('[data-source="RRL"]')).toContainText('Świeże')
    await expect(page.locator('[data-source="PWP"]')).toContainText(
      'Nieaktualne',
    )
    await expect(page.locator('[data-source="UKE_NUMBERING"]')).toContainText(
      'Nietestowane',
    )
    await expect(page.getByTestId('slo-sources-note')).toContainText(
      'łącznie z nietestowanymi',
    )

    const workerRows = page.getByTestId('slo-worker-row')
    await expect(workerRows).toHaveCount(5)
    await expect(page.locator('[data-worker="brandmeister"]')).toContainText(
      'Zdrowy',
    )
    await expect(page.locator('[data-worker="sondehub"]')).toContainText(
      'Niesprawny',
    )
    await expect(page.locator('[data-worker="repeaterbook"]')).toContainText(
      'Jeszcze nie uruchomiono',
    )
    await expect(page.locator('[data-worker="legacy-worker"]')).toContainText(
      'Nieznany',
    )

    await expect(page.getByTestId('slo-ingest-summary')).toContainText(
      'Zakończone: 3',
    )
    await expect(page.getByTestId('slo-ingest-summary')).toContainText(
      'Nieudane: 1',
    )
    await expect(page.getByTestId('slo-ingest-summary')).toContainText(
      'W toku: 1',
    )
    await expect(page.getByTestId('slo-ingest-failure-row')).toContainText(
      'download failed',
    )

    await expect(page.getByTestId('slo-sources-link')).toHaveAttribute(
      'href',
      '/admin/data-status',
    )
    await expect(page.getByTestId('slo-workers-link')).toHaveAttribute(
      'href',
      '/admin/workers',
    )
    await expect(page.getByTestId('slo-ingest-link')).toHaveAttribute(
      'href',
      '/admin/ingest-runs',
    )
    for (const testId of [
      'slo-sources-link',
      'slo-workers-link',
      'slo-ingest-link',
    ]) {
      await expect(page.getByTestId(testId)).toHaveText('Zobacz szczegóły')
    }

    await expect(page.getByTestId('slo-backup-note')).toHaveText(
      'Status backupów/Healthchecks i sieci nie jest częścią API — sprawdź runbook i zewnętrzny monitoring.',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
