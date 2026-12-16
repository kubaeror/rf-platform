import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

import { expect, test } from '@playwright/test'

import { gotoFixture, prepareFixturePage, waitForRouteReady } from './helpers'
import { LOGIN_HEADING, LOGIN_PATH } from './routes'

/**
 * Fixture markup mirrors the clickable DataTable card contract in
 * `data-table.tsx`: the full-card trigger is an absolute z-10 overlay, the
 * body carries the pointer-isolation classes, and the actions container is a
 * sibling of the body (not nested inside it) with relative z-20 stacking.
 * The long interactive-descendant class string is read from source so fixture
 * drift cannot hide a missing compiled utility.
 */
function readCardPointerClasses(): string {
  const source = readFileSync(
    fileURLToPath(
      new URL('../../src/components/data/data-table.tsx', import.meta.url),
    ),
    'utf8',
  )
  const match =
    /const CARD_INTERACTIVE_POINTER_CLASSES =\s*(['"`])([\s\S]*?)\1/.exec(
      source,
    )

  if (!match?.[2]) {
    throw new Error(
      'Could not read CARD_INTERACTIVE_POINTER_CLASSES from data-table.tsx',
    )
  }

  return match[2]
}

interface HitInfo {
  fixture: string | null
  slot: string | null
}

interface ElementProbe {
  width: number
  height: number
  pointerEvents: string
  position: string
  zIndex: string
  hitIsSelf: boolean
  hit: HitInfo
}

test.describe('DataTable clickable card pointer isolation', () => {
  test('keeps interactive children above the overlay while the body clicks through', async ({
    page,
  }) => {
    const interactiveClasses = readCardPointerClasses()

    await prepareFixturePage(page, { auth: false })
    await gotoFixture(page, LOGIN_PATH)
    await waitForRouteReady(page, { heading: LOGIN_HEADING })

    const result = await page.evaluate((pointerClasses) => {
      const host = document.createElement('div')
      host.id = 'data-table-pointer-fixture'
      host.style.cssText =
        'position: fixed; inset: 0; z-index: 99999; background: white; padding: 24px; box-sizing: border-box;'
      host.innerHTML = `
        <ul data-slot="data-table-cards" style="margin: 0; padding: 0; list-style: none; width: 340px;">
          <li data-slot="data-table-card" data-clickable="true"
              class="relative min-w-0 rounded-xl border border-border bg-card p-3 text-sm text-card-foreground cursor-pointer hover:bg-muted/50">
            <button type="button" data-slot="data-table-card-trigger"
              class="pointer-coarse:min-h-11 absolute inset-0 z-10 w-full cursor-pointer rounded-xl bg-transparent outline-none hover:bg-muted/20 focus-visible:ring-3 focus-visible:ring-ring/50"
              aria-label="Otwórz szczegóły: fixture">
              <span class="sr-only">Otwórz szczegóły:</span>
            </button>
            <div data-fixture="card-body" class="flex min-w-0 flex-col gap-2 ${pointerClasses}">
              <div data-slot="data-table-card-title" class="min-w-0 font-medium break-words">
                <span>Alpha</span>
                <button type="button" data-fixture="native-button">Przycisk</button>
              </div>
              <a href="#fixture-link" data-fixture="native-link">Link</a>
              <span role="button" tabindex="0" data-fixture="role-button">Rola przycisk</span>
              <span role="link" tabindex="0" data-fixture="role-link">Rola link</span>
              <div role="textbox" aria-label="Notatka" tabindex="0" contenteditable="true" data-fixture="contenteditable">Notatka</div>
              <p data-fixture="body-text" style="margin: 0;">Treść karty</p>
            </div>
            <div data-slot="data-table-card-actions" data-fixture="card-actions"
                 class="relative z-20 mt-3 flex min-w-0 flex-wrap items-center gap-2 border-t border-border pt-3">
              <button type="button" data-fixture="action-button">Otwórz Alpha</button>
            </div>
          </li>
        </ul>
      `
      document.body.appendChild(host)

      const query = (selector: string): HTMLElement => {
        const element = host.querySelector<HTMLElement>(selector)
        if (!element) {
          throw new Error(`Missing fixture element: ${selector}`)
        }
        return element
      }

      const hitAt = (element: HTMLElement): HitInfo => {
        const rect = element.getBoundingClientRect()
        const hit = document.elementFromPoint(
          rect.left + rect.width / 2,
          rect.top + rect.height / 2,
        )
        return {
          fixture:
            hit?.closest('[data-fixture]')?.getAttribute('data-fixture') ??
            null,
          slot: hit?.closest('[data-slot]')?.getAttribute('data-slot') ?? null,
        }
      }

      const probeElement = (name: string): ElementProbe => {
        const element = query(`[data-fixture="${name}"]`)
        const rect = element.getBoundingClientRect()
        const style = window.getComputedStyle(element)
        const hit = hitAt(element)

        return {
          width: rect.width,
          height: rect.height,
          pointerEvents: style.pointerEvents,
          position: style.position,
          zIndex: style.zIndex,
          hitIsSelf: hit.fixture === name,
          hit,
        }
      }

      const bodyInteractiveNames = [
        'native-button',
        'native-link',
        'role-button',
        'role-link',
        'contenteditable',
      ]
      const bodyInteractive: Record<string, ElementProbe> = {}
      for (const name of bodyInteractiveNames) {
        bodyInteractive[name] = probeElement(name)
      }

      const actionButton = probeElement('action-button')
      const actionsElement = query('[data-fixture="card-actions"]')
      const actionsContainer = probeElement('card-actions')
      const bodyText = query('[data-fixture="body-text"]')
      const cardBody = query('[data-fixture="card-body"]')
      const trigger = query('[data-slot="data-table-card-trigger"]')
      const triggerRect = trigger.getBoundingClientRect()
      const triggerStyle = window.getComputedStyle(trigger)

      return {
        bodyInteractive,
        actionButton,
        actionsContainer: {
          ...actionsContainer,
          isSiblingOfCardBody:
            actionsElement.parentElement === cardBody.parentElement &&
            !cardBody.contains(actionsElement),
        },
        body: {
          pointerEvents: window.getComputedStyle(bodyText).pointerEvents,
          cardBodyPointerEvents:
            window.getComputedStyle(cardBody).pointerEvents,
          hit: hitAt(bodyText),
          trigger: {
            pointerEvents: triggerStyle.pointerEvents,
            position: triggerStyle.position,
            zIndex: triggerStyle.zIndex,
            width: triggerRect.width,
            height: triggerRect.height,
          },
        },
      }
    }, interactiveClasses)

    for (const [name, probe] of Object.entries(result.bodyInteractive)) {
      expect(probe.width, name).toBeGreaterThan(0)
      expect(probe.height, name).toBeGreaterThan(0)
      expect(probe.pointerEvents, name).toBe('auto')
      expect(probe.position, name).toBe('relative')
      expect(probe.zIndex, name).toBe('20')
      expect(
        probe.hitIsSelf,
        `${name} hit ${JSON.stringify(probe.hit)}`,
      ).toBe(true)
    }

    // The actions container is a sibling of the body, not nested inside the
    // pointer-isolated body, so its own relative/z-20 stacking must provide
    // isolation above the z-10 overlay trigger.
    expect(result.actionsContainer.isSiblingOfCardBody).toBe(true)
    expect(result.actionsContainer.width).toBeGreaterThan(0)
    expect(result.actionsContainer.height).toBeGreaterThan(0)
    expect(result.actionsContainer.pointerEvents).toBe('auto')
    expect(result.actionsContainer.position).toBe('relative')
    expect(result.actionsContainer.zIndex).toBe('20')

    // The action button does not receive card-body descendant utilities; it
    // relies on its actions container for stacking and stays normally
    // positioned/stacked itself.
    expect(result.actionButton.width).toBeGreaterThan(0)
    expect(result.actionButton.height).toBeGreaterThan(0)
    expect(result.actionButton.pointerEvents).toBe('auto')
    expect(result.actionButton.position).toBe('static')
    expect(result.actionButton.zIndex).toBe('auto')
    expect(
      result.actionButton.hitIsSelf,
      `action-button hit ${JSON.stringify(result.actionButton.hit)}`,
    ).toBe(true)

    expect(result.body.cardBodyPointerEvents).toBe('none')
    expect(result.body.pointerEvents).toBe('none')
    expect(result.body.trigger.pointerEvents).toBe('auto')
    expect(result.body.trigger.position).toBe('absolute')
    expect(result.body.trigger.zIndex).toBe('10')
    expect(result.body.trigger.width).toBeGreaterThan(0)
    expect(result.body.trigger.height).toBeGreaterThan(0)
    expect(result.body.hit.slot).toBe('data-table-card-trigger')
    expect(result.body.hit.fixture).toBeNull()
  })
})
