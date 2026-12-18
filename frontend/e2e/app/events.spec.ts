import { expect, test } from '@playwright/test'

import {
  gotoFixture,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.describe('real-time alert stream fixture mode', () => {
  test('does not request the SSE stream and renders without console errors', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const streamRequests: string[] = []

    page.on('request', (request) => {
      if (new URL(request.url()).pathname === '/api/v1/events/stream') {
        streamRequests.push(request.url())
      }
    })

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })
    await expect(page.getByTestId('watchdog-row').first()).toBeVisible()

    expect(streamRequests).toEqual([])
    issues.expectClean()
  })
})
