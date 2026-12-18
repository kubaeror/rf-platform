import { expect, test, type Locator, type Page } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  gotoFixture,
  openComparePanel,
  prepareFixturePage,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

interface Rect {
  x: number
  y: number
  width: number
  height: number
}

interface PopoverTarget {
  name: string
  path: string
  testId: string
  bodyTestId: string
  title: string
  closeName: string
}

const TARGETS: readonly PopoverTarget[] = [
  {
    name: 'BTS',
    path: '/map?bts=uke%3A1111111111111111',
    testId: 'bts-map-popover',
    bodyTestId: 'bts-map-popover-body',
    title: 'Orange',
    closeName: 'Zamknij szczegóły BTS',
  },
  {
    name: 'live',
    path: '/map?live=repeater%3Arepeater-1&panel_closed=1',
    testId: 'live-detail-popover',
    bodyTestId: 'live-detail-popover-body',
    title: 'SP5E2E',
    closeName: 'Zamknij szczegóły',
  },
]

function intersects(a: Rect, b: Rect): boolean {
  return !(
    a.x + a.width <= b.x ||
    b.x + b.width <= a.x ||
    a.y + a.height <= b.y ||
    b.y + b.height <= a.y
  )
}

async function visibleBox(locator: Locator): Promise<Rect | null> {
  if ((await locator.count()) === 0 || !(await locator.isVisible())) {
    return null
  }

  return locator.boundingBox()
}

async function requiredBox(
  locator: Locator,
  label: string,
): Promise<Rect> {
  const box = await visibleBox(locator)
  expect(box, `${label} bounding box`).not.toBeNull()
  return box as Rect
}

async function expectTopmostInsideDialog(locator: Locator): Promise<void> {
  const topmost = await locator.evaluate((element) => {
    const rect = element.getBoundingClientRect()
    const hit = document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    )
    const dialog = element.closest('[role="dialog"]')
    return Boolean(dialog && hit && dialog.contains(hit))
  })

  expect(topmost).toBe(true)
}

async function checkPopover(
  page: Page,
  target: PopoverTarget,
): Promise<void> {
  await gotoFixture(page, target.path)
  await waitForRouteReady(page, { region: 'Mapa stacji' })

  const popover = page.getByTestId(target.testId)
  await expect(popover).toBeVisible({ timeout: 15_000 })
  await expect(
    popover.getByRole('heading', { level: 2, name: target.title }),
  ).toBeVisible()

  const viewport = page.viewportSize()
  expect(viewport).not.toBeNull()
  const box = await popover.boundingBox()
  expect(box).not.toBeNull()
  const popoverBox = box as Rect

  expect(popoverBox.x).toBeGreaterThanOrEqual(-0.5)
  expect(popoverBox.y).toBeGreaterThanOrEqual(-0.5)
  expect(popoverBox.x + popoverBox.width).toBeLessThanOrEqual(
    (viewport?.width ?? 0) + 0.5,
  )
  expect(popoverBox.y + popoverBox.height).toBeLessThanOrEqual(
    (viewport?.height ?? 0) + 0.5,
  )

  const blockers: [string, Locator][] = [
    ['header', page.getByRole('banner')],
    ['top-left controls', page.getByTestId('map-top-left-controls')],
    ['search controls', page.getByTestId('map-search-controls')],
    ['time travel', page.getByTestId('time-travel-control')],
    [
      'bottom nav',
      page.getByRole('navigation', { name: 'Nawigacja mobilna' }),
    ],
  ]

  for (const [name, locator] of blockers) {
    const blockerBox = await visibleBox(locator)
    if (blockerBox) {
      expect(
        intersects(popoverBox, blockerBox),
        `${target.name} popover overlaps ${name}`,
      ).toBe(false)
    }
  }

  const title = popover.getByRole('heading', { level: 2, name: target.title })
  const close = popover.getByRole('button', { name: target.closeName })
  await expect(close).toBeVisible()
  await expectTopmostInsideDialog(title)
  await expectTopmostInsideDialog(close)

  const body = page.getByTestId(target.bodyTestId)
  await expect(body).toBeVisible()
  const bodyMetrics = await body.evaluate((element) => ({
    overflowY: getComputedStyle(element).overflowY,
    scrollHeight: element.scrollHeight,
    clientHeight: element.clientHeight,
  }))
  expect(bodyMetrics.overflowY).toBe('auto')
  expect(bodyMetrics.scrollHeight).toBeGreaterThanOrEqual(
    bodyMetrics.clientHeight,
  )

  if (bodyMetrics.scrollHeight > bodyMetrics.clientHeight) {
    await body.evaluate((element) => {
      element.scrollTop = element.scrollHeight
    })
    await expect(close).toBeVisible()
    await expectTopmostInsideDialog(close)
  }

  await close.click()
  await expect(popover).toHaveCount(0)
}

async function expectElementCenterTopmost(locator: Locator): Promise<void> {
  const topmost = await locator.evaluate((element) => {
    const rect = element.getBoundingClientRect()
    const hit = document.elementFromPoint(
      rect.left + rect.width / 2,
      rect.top + rect.height / 2,
    )
    return Boolean(
      hit && (hit === element || element.contains(hit) || hit.contains(element)),
    )
  })

  expect(topmost).toBe(true)
}

async function checkAttributionPanel(
  page: Page,
  viewportLabel: string,
): Promise<void> {
  await gotoFixture(page, '/map')
  await waitForRouteReady(page, { region: 'Mapa stacji' })

  const trigger = page.getByRole('button', { name: 'Atrybucje' })
  await expect(trigger).toBeVisible()
  await trigger.click()

  const panel = page.getByTestId('map-attributions-panel')
  await expect(panel).toBeVisible()
  const title = panel.getByText('Atrybucje aktywnych warstw', { exact: true })
  await expect(title).toBeVisible()

  const activeAttribution = panel.getByTestId('map-attribution-uke-registry')
  await expect(activeAttribution).toBeVisible()
  await expect(activeAttribution).toContainText('UKE')
  await expect(
    activeAttribution.getByRole('link', { name: 'UKE' }),
  ).toBeVisible()

  const viewport = page.viewportSize()
  expect(viewport).not.toBeNull()
  const panelBox = await panel.boundingBox()
  const triggerBox = await trigger.boundingBox()
  expect(panelBox, `${viewportLabel} panel box`).not.toBeNull()
  expect(triggerBox, `${viewportLabel} trigger box`).not.toBeNull()
  const bounds = panelBox as Rect
  const triggerBounds = triggerBox as Rect

  expect(bounds.x, `${viewportLabel} panel left`).toBeGreaterThanOrEqual(-0.5)
  expect(bounds.y, `${viewportLabel} panel top`).toBeGreaterThanOrEqual(-0.5)
  expect(
    bounds.x + bounds.width,
    `${viewportLabel} panel right`,
  ).toBeLessThanOrEqual((viewport?.width ?? 0) + 0.5)
  expect(
    bounds.y + bounds.height,
    `${viewportLabel} panel bottom`,
  ).toBeLessThanOrEqual((viewport?.height ?? 0) + 0.5)
  expect(bounds.width, `${viewportLabel} panel width`).toBeGreaterThan(0)
  expect(bounds.height, `${viewportLabel} panel height`).toBeGreaterThan(0)

  await expectNoHorizontalOverflow(page)
  expect(
    intersects(bounds, triggerBounds),
    `${viewportLabel} panel overlaps its close/toggle control`,
  ).toBe(false)
  await expectElementCenterTopmost(trigger)
  await expectElementCenterTopmost(title)

  await trigger.click()
  await expect(panel).toHaveCount(0)
  await expect(trigger).toHaveAttribute('aria-expanded', 'false')

  await trigger.click()
  await expect(panel).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(panel).toHaveCount(0)
  await expect(trigger).toHaveAttribute('aria-expanded', 'false')
  await expect(trigger).toBeFocused()
}

test.describe('map attribution panel geometry', () => {
  test('Atrybucje panel fits at 360, 390, 768, 1024 and 1440 viewports', async ({
    page,
  }, testInfo) => {
    const project = testInfo.project.name
    test.skip(
      !['app-mobile', 'app-tablet', 'app-desktop'].includes(project),
      'Runs in the responsive fixture projects.',
    )

    const viewports =
      project === 'app-mobile'
        ? [
            { width: 360, height: 800 },
            { width: 390, height: 844 },
          ]
        : project === 'app-tablet'
          ? [{ width: 768, height: 1024 }]
          : [
              { width: 1024, height: 768 },
              { width: 1440, height: 900 },
            ]

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const viewport of viewports) {
      await page.setViewportSize(viewport)
      await checkAttributionPanel(page, `${viewport.width}x${viewport.height}`)
    }

    issues.expectClean()
  })
})

test.describe('map chrome geometry', () => {
  test('top-left controls stay clear of the header and search pill across viewports', async ({
    page,
  }, testInfo) => {
    const project = testInfo.project.name
    const viewports =
      project === 'app-mobile'
        ? [
            { width: 360, height: 800 },
            { width: 390, height: 844 },
          ]
        : project === 'app-tablet'
          ? [{ width: 768, height: 1024 }]
          : project === 'app-desktop'
            ? [
                { width: 1024, height: 768 },
                { width: 1440, height: 900 },
              ]
            : []
    test.skip(
      viewports.length === 0,
      'Runs in the responsive fixture projects.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const viewport of viewports) {
      await page.setViewportSize(viewport)
      await gotoFixture(page, '/map')
      await waitForRouteReady(page, { region: 'Mapa stacji' })

      const label = `${viewport.width}x${viewport.height}`
      const headerBox = await requiredBox(
        page.getByRole('banner'),
        `${label} header`,
      )
      const topLeftBox = await requiredBox(
        page.getByTestId('map-top-left-controls'),
        `${label} top-left controls`,
      )
      const searchBox = await requiredBox(
        page.getByTestId('map-search-controls'),
        `${label} search controls`,
      )

      expect(
        intersects(topLeftBox, headerBox),
        `${label} top-left controls overlap header`,
      ).toBe(false)
      expect(
        intersects(topLeftBox, searchBox),
        `${label} top-left controls overlap search controls`,
      ).toBe(false)
      expect(
        intersects(headerBox, searchBox),
        `${label} header overlaps search controls`,
      ).toBe(false)

      if (project === 'app-mobile' || project === 'app-tablet') {
        const targets = [
          page.getByTestId('map-top-left-controls').getByRole('button'),
          page.getByRole('banner').getByRole('button'),
          page.getByRole('button', { name: 'Szukaj i filtruj' }),
        ]
        for (const group of targets) {
          const count = await group.count()
          for (let index = 0; index < count; index += 1) {
            const target = group.nth(index)
            if (!(await target.isVisible())) {
              continue
            }
            const box = await requiredBox(
              target,
              `${label} coarse target ${index}`,
            )
            expect(
              box.width,
              `${label} coarse target ${index} width`,
            ).toBeGreaterThanOrEqual(44)
            expect(
              box.height,
              `${label} coarse target ${index} height`,
            ).toBeGreaterThanOrEqual(44)
          }
        }
      }

      await expectNoHorizontalOverflow(page)
    }

    issues.expectClean()
  })
})

test.describe('map popover safe regions', () => {
  test('BTS and live popovers stay clear of map chrome on 390x844 and 390x640', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-mobile',
      'Mobile popover geometry runs in the mobile project.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const viewport of [
      { width: 390, height: 844 },
      { width: 390, height: 640 },
    ]) {
      await page.setViewportSize(viewport)
      for (const target of TARGETS) {
        await checkPopover(page, target)
      }
    }

    issues.expectClean()
  })

  test('BTS and live popovers stay clear of map chrome at 768x1024', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-tablet',
      'Tablet popover geometry runs in the 768px tablet project.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const target of TARGETS) {
      await checkPopover(page, target)
    }

    issues.expectClean()
  })

  test('BTS and live popovers stay clear of map chrome at 1024x768', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name !== 'app-desktop',
      '1024px desktop popover geometry runs in the desktop project.',
    )

    await page.setViewportSize({ width: 1024, height: 768 })
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    for (const target of TARGETS) {
      await checkPopover(page, target)
    }

    issues.expectClean()
  })
})

test.describe('map measure with active compare', () => {
  test('compare bar yields to the measure panel and returns after clearing at 360, 768 and 1024', async ({
    page,
  }, testInfo) => {
    const project = testInfo.project.name
    const viewports: Record<string, { width: number; height: number }> = {
      'app-mobile': { width: 360, height: 800 },
      'app-tablet': { width: 768, height: 1024 },
      'app-desktop': { width: 1024, height: 768 },
    }
    const viewport = viewports[project]
    test.skip(!viewport, 'Runs in the 360, 768 and 1024 fixture projects.')

    await page.setViewportSize(viewport)
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    const dialog = await openComparePanel(page)
    await dialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(dialog).toHaveCount(0)

    const compareBar = page.getByTestId('compare-bar')
    await expect(compareBar).toBeVisible()

    await page.getByRole('button', { name: 'Pomiar' }).click()
    const panel = page.getByTestId('measure-panel')
    await expect(panel).toBeVisible()
    await expect(compareBar).toHaveCount(0)
    await expectNoHorizontalOverflow(page)

    const panelBox = await panel.boundingBox()
    expect(panelBox).not.toBeNull()
    expect(panelBox!.x).toBeGreaterThanOrEqual(-0.5)
    expect(panelBox!.y).toBeGreaterThanOrEqual(-0.5)
    expect(panelBox!.x + panelBox!.width).toBeLessThanOrEqual(
      viewport.width + 0.5,
    )
    expect(panelBox!.y + panelBox!.height).toBeLessThanOrEqual(
      viewport.height + 0.5,
    )

    const blockers: [string, Locator][] = [
      ['header', page.getByRole('banner')],
      ['top-left controls', page.getByTestId('map-top-left-controls')],
      ['search controls', page.getByTestId('map-search-controls')],
      ['time travel', page.getByTestId('time-travel-control')],
      [
        'bottom nav',
        page.getByRole('navigation', { name: 'Nawigacja mobilna' }),
      ],
    ]

    for (const [name, locator] of blockers) {
      const blockerBox = await visibleBox(locator)
      if (blockerBox) {
        expect(
          intersects(panelBox!, blockerBox),
          `measure panel overlaps ${name} at ${viewport.width}x${viewport.height}`,
        ).toBe(false)
      }
    }

    await panel.getByRole('button', { name: 'Wyczyść' }).click()
    await expect(panel).toHaveCount(0)
    await expect(compareBar).toBeVisible()
    await expect(compareBar).toContainText('Warszawa RRL')
    await expectNoHorizontalOverflow(page)

    await compareBar.getByRole('button', { name: 'Porównaj (2)' }).click()
    const compareDialog = page.getByRole('dialog', {
      name: 'Porównanie stacji',
    })
    await expect(compareDialog).toBeVisible()
    await compareDialog.getByRole('button', { name: 'Zamknij' }).click()
    await expect(compareDialog).toHaveCount(0)

    issues.expectClean()
  })
})
