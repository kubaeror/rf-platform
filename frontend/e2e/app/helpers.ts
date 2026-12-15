import AxeBuilder from '@axe-core/playwright'
import { expect, type Page } from '@playwright/test'

export const FIXTURE_ORIGIN =
  process.env.PLAYWRIGHT_BASE_URL ?? 'http://127.0.0.1:4173'

export const FIXED_TIME = new Date('2026-12-14T12:00:00Z')

export interface PrepareFixturePageOptions {
  /** Adds the admin fixture session cookie before navigation. */
  auth?: boolean
  /** Seeds the persisted theme before the pre-paint script runs. */
  theme?: 'light' | 'dark'
  /** Freezes Date.now() so date controls and relative timestamps are stable. */
  freezeTime?: boolean
}

/**
 * Prepare a page for deterministic fixture tests: seed theme/auth, freeze the
 * clock, and disable CSS animations/transitions so axe and snapshots inspect
 * the settled UI state rather than an in-flight fade animation.
 */
export async function prepareFixturePage(
  page: Page,
  options: PrepareFixturePageOptions = {},
): Promise<void> {
  const { auth = true, theme, freezeTime = true } = options

  await page.addInitScript(
    ({ seededTheme }) => {
      if (seededTheme) {
        try {
          window.localStorage.setItem('ui-theme', seededTheme)
        } catch {
          // Storage may be unavailable in some contexts; tests do not rely on
          // persistence errors.
        }
      }

      const style = document.createElement('style')
      style.dataset.fixtureStyles = 'true'
      style.textContent =
        '*,*::before,*::after{animation-duration:0.001ms!important;animation-delay:0ms!important;transition-duration:0.001ms!important;transition-delay:0ms!important;scroll-behavior:auto!important}'
      const attach = () => {
        if (!style.isConnected) {
          ;(document.head || document.documentElement).appendChild(style)
        }
      }
      if (document.readyState === 'loading') {
        document.addEventListener('DOMContentLoaded', attach, { once: true })
      } else {
        attach()
      }
    },
    { seededTheme: theme ?? null },
  )

  if (freezeTime) {
    await page.clock.setFixedTime(FIXED_TIME)
  }

  if (auth) {
    await page.context().addCookies([
      {
        name: 'rf_fixture_auth',
        value: 'admin',
        url: FIXTURE_ORIGIN,
      },
    ])
  }
}

export async function gotoFixture(
  page: Page,
  path: string,
  options: { waitUntil?: 'load' | 'domcontentloaded' | 'networkidle' } = {},
): Promise<void> {
  await page.goto(path, {
    waitUntil: options.waitUntil ?? 'networkidle',
  })
}

export async function waitForRouteReady(
  page: Page,
  route: { heading?: string; region?: string; sectionHeading?: string },
): Promise<void> {
  if (route.heading) {
    await expect(
      page.getByRole('heading', {
        level: 1,
        name: route.heading,
        exact: true,
      }),
    ).toBeVisible()
  }

  if (route.sectionHeading) {
    await expect(
      page.getByRole('heading', {
        level: 2,
        name: route.sectionHeading,
        exact: true,
      }),
    ).toBeVisible()
  }

  if (route.region) {
    await expect(
      page.getByRole('region', { name: route.region, exact: true }),
    ).toBeVisible()
    await expect(page.getByTestId('map-loading')).toHaveCount(0, {
      timeout: 15_000,
    })
    await expect(page.getByTestId('map-error')).toHaveCount(0)
  }
}

export function watchPageIssues(page: Page) {
  const pageErrors: string[] = []
  const consoleErrors: string[] = []
  const failedResponses: string[] = []

  page.on('pageerror', (error) => {
    pageErrors.push(error.message)
  })
  page.on('console', (message) => {
    if (message.type() === 'error') {
      consoleErrors.push(message.text())
    }
  })
  page.on('response', (response) => {
    if (response.status() >= 400) {
      failedResponses.push(`${response.status()} ${response.url()}`)
    }
  })

  return {
    expectClean(options: { allowAnonymousAuthCheck?: boolean } = {}) {
      expect(pageErrors, 'uncaught page errors').toEqual([])

      const filteredConsole = consoleErrors.filter((entry) => {
        if (!options.allowAnonymousAuthCheck) {
          return true
        }
        // An anonymous visit logs the expected /auth/me 401 response in the
        // browser console; every other console error still fails the test.
        return !/401/.test(entry)
      })
      expect(filteredConsole, 'console errors').toEqual([])

      const unexpectedResponses = failedResponses.filter((entry) => {
        if (!options.allowAnonymousAuthCheck) {
          return true
        }
        return !(
          entry.startsWith('401 ') && entry.includes('/api/v1/auth/me')
        )
      })
      expect(unexpectedResponses, 'failed HTTP responses').toEqual([])
    },
  }
}

export async function expectNoHorizontalOverflow(page: Page): Promise<void> {
  const metrics = await page.evaluate(() => {
    const viewport = window.innerWidth
    const doc = document.documentElement
    const scrolling = document.scrollingElement
    const main = document.querySelector('main')

    const containerSelectors = [
      'main',
      '[data-testid="app-shell"]',
      '[data-testid="map-shell"]',
      '[data-slot="data-table"]',
      '[data-slot="data-table-card"]',
      '[role="dialog"]',
    ]
    const containers = [
      ...new Set(
        containerSelectors.flatMap((selector) =>
          [...document.querySelectorAll(selector)],
        ),
      ),
    ]

    const overflowing = containers
      .filter((element) => {
        const rect = element.getBoundingClientRect()
        if (rect.width === 0 || rect.height === 0) return false
        const style = window.getComputedStyle(element)
        if (style.visibility === 'hidden' || style.display === 'none') {
          return false
        }
        return rect.left < -1 || rect.right > viewport + 1
      })
      .map((element) => {
        const rect = element.getBoundingClientRect()
        return {
          tag: element.tagName,
          testId: element.getAttribute('data-testid'),
          slot: element.getAttribute('data-slot'),
          left: Math.round(rect.left),
          right: Math.round(rect.right),
        }
      })

    return {
      viewport,
      docScrollWidth: doc.scrollWidth,
      docClientWidth: doc.clientWidth,
      scrollingScrollWidth: scrolling?.scrollWidth ?? doc.scrollWidth,
      scrollingClientWidth: scrolling?.clientWidth ?? doc.clientWidth,
      mainScrollOverflow: main
        ? Math.max(0, main.scrollWidth - main.clientWidth)
        : 0,
      overflowing,
    }
  })

  expect(metrics.docScrollWidth).toBeLessThanOrEqual(metrics.viewport)
  expect(metrics.scrollingScrollWidth).toBeLessThanOrEqual(
    metrics.scrollingClientWidth,
  )
  expect(metrics.mainScrollOverflow).toBeLessThanOrEqual(1)
  expect(metrics.overflowing, 'key containers overflowing viewport').toEqual([])
}

export async function expectNoSeriousAxeViolations(page: Page): Promise<void> {
  const results = await new AxeBuilder({ page }).analyze()
  const serious = results.violations.filter(
    (violation) =>
      violation.impact === 'serious' || violation.impact === 'critical',
  )

  expect(
    serious.map((violation) => ({
      id: violation.id,
      impact: violation.impact,
      help: violation.help,
      targets: violation.nodes.slice(0, 5).map((node) => node.target.join(' ')),
    })),
  ).toEqual([])
}

export async function expectSingleH1(
  page: Page,
  name?: string,
): Promise<void> {
  const headings = page.getByRole('heading', { level: 1 })
  await expect(headings).toHaveCount(1)
  if (name) {
    await expect(headings).toHaveText(name)
  }
}

export function isMobileViewport(page: Page): boolean {
  const viewport = page.viewportSize()
  return (viewport?.width ?? 0) < 768
}

export function isDesktopViewport(page: Page): boolean {
  const viewport = page.viewportSize()
  return (viewport?.width ?? 0) >= 1024
}
