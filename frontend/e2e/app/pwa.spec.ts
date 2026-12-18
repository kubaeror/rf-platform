import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  prepareFixturePage,
  watchPageIssues,
  waitForRouteReady,
} from './helpers'

test.describe('PWA shell', () => {
  test('serves manifest, icons, offline page, and service worker without registering in fixture mode', async ({
    page,
    request,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })

    await expect(page.locator('link[rel="manifest"]')).toHaveAttribute(
      'href',
      '/manifest.webmanifest',
    )
    await expect(page.locator('link[rel="apple-touch-icon"]')).toHaveAttribute(
      'href',
      '/icons/icon-192.png',
    )

    const manifestResponse = await request.get('/manifest.webmanifest')
    expect(manifestResponse.ok()).toBe(true)
    expect(manifestResponse.headers()['content-type']).toContain(
      'application/manifest+json',
    )
    const manifest = (await manifestResponse.json()) as {
      name: string
      display: string
      lang: string
      icons: Array<{ src: string; sizes: string; purpose?: string }>
    }
    expect(manifest.name).toBe('RF Platform')
    expect(manifest.display).toBe('standalone')
    expect(manifest.lang).toBe('pl')
    expect(manifest.icons).toEqual(
      expect.arrayContaining([
        expect.objectContaining({
          src: '/icons/icon-192.png',
          sizes: '192x192',
        }),
        expect.objectContaining({
          src: '/icons/icon-maskable-512.png',
          sizes: '512x512',
          purpose: 'maskable',
        }),
      ]),
    )

    for (const path of [
      '/icons/icon-192.png',
      '/icons/icon-512.png',
      '/icons/icon-maskable-512.png',
      '/offline.html',
      '/sw.js',
    ]) {
      const response = await request.get(path)
      expect(response.ok(), `${path} must be served`).toBe(true)
    }

    const offline = await (await request.get('/offline.html')).text()
    expect(offline).toContain('Brak połączenia z siecią')
    const serviceWorker = await (await request.get('/sw.js')).text()
    expect(serviceWorker).toContain('CACHE_VERSION')

    const registrations = await page.evaluate(async () => {
      if (!('serviceWorker' in navigator)) {
        return 0
      }
      return (await navigator.serviceWorker.getRegistrations()).length
    })
    expect(registrations).toBe(0)

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })
})
