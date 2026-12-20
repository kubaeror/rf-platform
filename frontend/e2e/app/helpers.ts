import AxeBuilder from '@axe-core/playwright'
import { expect, type APIRequestContext, type Page } from '@playwright/test'

export const FIXTURE_ORIGIN =
  process.env.PLAYWRIGHT_BASE_URL ?? 'http://127.0.0.1:4173'

export const FIXED_TIME = new Date('2026-12-14T12:00:00Z')

export interface PrepareFixturePageOptions {
  /** Adds the fixture session cookie before navigation. */
  auth?: boolean
  /** Fixture role for the session cookie when auth is enabled (default admin). */
  role?: 'admin' | 'user'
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
  const {
    auth = true,
    role = 'admin',
    theme,
    freezeTime = true,
  } = options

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
        value: role,
        url: FIXTURE_ORIGIN,
      },
      {
        name: 'rf_csrf',
        value: 'fixture-csrf',
        url: FIXTURE_ORIGIN,
      },
    ])
  }
}

/** Restore every in-memory fixture feature flag to its default-off seed. */
export async function resetFixtureFlags(
  request: APIRequestContext,
): Promise<void> {
  const response = await request.post('/__fixtures/flags/reset')
  expect(response.ok()).toBeTruthy()
}

/** Toggle an in-memory fixture feature flag via the admin PATCH endpoint. */
export async function setFixtureFlag(
  request: APIRequestContext,
  key: string,
  enabled: boolean,
): Promise<void> {
  const response = await request.patch(`/api/v1/admin/flags/${key}`, {
    data: { enabled },
  })
  expect(response.ok()).toBeTruthy()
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

export async function selectOption(
  page: Page,
  comboboxName: string,
  optionName: string,
): Promise<void> {
  await page
    .getByRole('combobox', { name: comboboxName, exact: true })
    .click()
  await page
    .getByRole('option', { name: optionName, exact: true })
    .click()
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

export interface ExpectCleanOptions {
  allowAnonymousAuthCheck?: boolean
  /** Expected console errors injected by deliberate error-state mocks. */
  allowConsoleErrors?: RegExp[]
  /** Expected failed HTTP responses injected by deliberate error-state mocks. */
  allowFailedResponses?: RegExp[]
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
    expectClean(options: ExpectCleanOptions = {}) {
      expect(pageErrors, 'uncaught page errors').toEqual([])

      const filteredConsole = consoleErrors.filter((entry) => {
        if (options.allowConsoleErrors?.some((pattern) => pattern.test(entry))) {
          return false
        }
        if (!options.allowAnonymousAuthCheck) {
          return true
        }
        // An anonymous visit logs the expected /auth/me 401 response in the
        // browser console; every other console error still fails the test.
        return !/401/.test(entry)
      })
      expect(filteredConsole, 'console errors').toEqual([])

      const unexpectedResponses = failedResponses.filter((entry) => {
        if (
          options.allowFailedResponses?.some((pattern) => pattern.test(entry))
        ) {
          return false
        }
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

/**
 * Asserts that the heading outline starts with the single h1 and never skips a
 * level when descending (for example h1 -> h3). Some error screens render as a
 * nested h2 under a layout h1, while modal headings live in portals and are
 * not part of this page-level check.
 */
export async function expectHeadingOrder(page: Page): Promise<void> {
  const levels = await page.locator('h1,h2,h3,h4,h5,h6').evaluateAll((nodes) =>
    nodes
      .filter((element) => {
        const style = window.getComputedStyle(element)
        const rect = element.getBoundingClientRect()
        return (
          style.display !== 'none' &&
          style.visibility !== 'hidden' &&
          rect.width > 0 &&
          rect.height > 0
        )
      })
      .map((element) => Number(element.tagName.slice(1))),
  )

  expect(levels.length, 'visible page headings').toBeGreaterThan(0)
  expect(levels.filter((level) => level === 1)).toHaveLength(1)
  expect(levels[0], 'first heading level').toBe(1)

  for (let index = 1; index < levels.length; index += 1) {
    const previous = levels[index - 1]
    const current = levels[index]
    expect(
      current - previous,
      `heading level jumps from h${previous} to h${current}`,
    ).toBeLessThanOrEqual(1)
  }
}

/**
 * Checks the responsive shell contract: the desktop sidebar replaces the
 * mobile bottom navigation from the 1024px `lg` breakpoint up.
 */
export async function expectResponsiveNavigation(page: Page): Promise<void> {
  const viewportWidth = page.viewportSize()?.width ?? 0
  const mobileNav = page.locator('nav[aria-label="Nawigacja mobilna"]')
  const sidebar = page.getByRole('complementary', {
    name: 'Nawigacja główna',
  })

  if (viewportWidth >= 1024) {
    await expect(sidebar).toBeVisible()
    await expect(mobileNav).toBeHidden()
    return
  }

  await expect(mobileNav).toBeVisible()
  await expect(sidebar).toBeHidden()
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

/**
 * Adds both fixture stations to the ephemeral comparison and opens the
 * comparison sheet. Returns the visible dialog for further assertions.
 */
export async function openComparePanel(page: Page) {
  await gotoFixture(page, '/map?station=station-1&panel=stations')
  await expect(page.getByTestId('map-shell')).toBeVisible()
  await expect(page.getByTestId('map-loading')).toHaveCount(0, {
    timeout: 15_000,
  })
  await expect(page.getByTestId('map-error')).toHaveCount(0)

  await expect(
    page.getByRole('button', { name: 'Dodaj do porównania' }),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Dodaj do porównania' }).click()
  await expect(
    page.getByRole('button', { name: 'Usuń z porównania' }),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Zamknij panel' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toHaveCount(0)

  await page.keyboard.press('Control+k')
  const palette = page.getByRole('dialog', {
    name: 'Wyszukiwanie globalne',
  })
  await expect(palette).toBeVisible()
  await palette.getByRole('combobox').fill('Kraków')
  const option = palette.getByRole('option', { name: /Kraków RRL/ })
  await expect(option).toBeVisible()
  await option.click()

  await expect(
    page.getByRole('heading', { level: 2, name: 'Kraków RRL' }),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Dodaj do porównania' }).click()
  await expect(
    page.getByRole('button', { name: 'Usuń z porównania' }),
  ).toBeVisible()
  await page.getByRole('button', { name: 'Zamknij panel' }).click()
  await expect(
    page.getByRole('dialog', { name: 'Panel analizy' }),
  ).toHaveCount(0)

  const bar = page.getByTestId('compare-bar')
  await expect(bar).toBeVisible()
  await bar.getByRole('button', { name: 'Porównaj (2)' }).click()

  const dialog = page.getByRole('dialog', { name: 'Porównanie stacji' })
  await expect(dialog).toBeVisible()
  await expect(dialog.getByText('Warszawa RRL')).toBeVisible()
  await expect(dialog.getByText('Kraków RRL')).toBeVisible()
  await expect(dialog.getByText(/145,500 MHz/)).toBeVisible()
  return dialog
}
