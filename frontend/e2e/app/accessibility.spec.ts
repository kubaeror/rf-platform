import { expect, test } from '@playwright/test'

import {
  expectNoHorizontalOverflow,
  expectNoSeriousAxeViolations,
  gotoFixture,
  isDesktopViewport,
  isMobileViewport,
  openComparePanel,
  prepareFixturePage,
  resetFixtureFlags,
  setFixtureFlag,
  waitForRouteReady,
  watchPageIssues,
} from './helpers'

test.beforeEach(async ({ request }) => {
  await resetFixtureFlags(request)
})

test.afterEach(async ({ request }) => {
  await resetFixtureFlags(request)
})

test.describe('keyboard navigation and focus management', () => {
  test('skip link and primary navigation work from the keyboard', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    await page.keyboard.press('Tab')
    const skipLink = page.getByRole('link', {
      name: 'Przejdź do treści',
      exact: true,
    })
    await expect(skipLink).toBeFocused()
    await expect(skipLink).toBeVisible()
    await page.keyboard.press('Enter')
    await expect(page).toHaveURL(/#main-content$/)
    await expect(page.locator('#main-content')).toBeFocused()

    if (isDesktopViewport(page)) {
      const sidebar = page.getByRole('navigation', {
        name: 'Menu główne',
        exact: true,
      })
      await expect(sidebar).toBeVisible()
      await expect(
        sidebar.getByRole('link', { name: 'BTS', exact: true }),
      ).toHaveAttribute('aria-current', 'page')

      const mapLink = sidebar.getByRole('link', { name: 'Mapa', exact: true })
      await mapLink.focus()
      await expect(mapLink).toBeFocused()
      await page.keyboard.press('Enter')
    } else {
      const bottomNav = page.getByRole('navigation', {
        name: 'Nawigacja mobilna',
        exact: true,
      })
      await expect(bottomNav).toBeVisible()
      await expect(
        bottomNav.getByRole('link', { name: 'BTS', exact: true }),
      ).toHaveAttribute('aria-current', 'page')

      const mapLink = bottomNav.getByRole('link', {
        name: 'Mapa',
        exact: true,
      })
      await mapLink.focus()
      await expect(mapLink).toBeFocused()
      await page.keyboard.press('Enter')
    }

    await expect(page).toHaveURL(/\/map$/)
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })

  test('help dialog opens with ? outside inputs, ignores text entry, closes with Escape, and restores focus', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const trigger = page.getByRole('button', { name: 'Szukaj (Ctrl+K)' })
    await trigger.focus()
    await page.keyboard.press('?')

    const dialog = page.getByRole('dialog', { name: 'Pomoc i skróty' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByRole('tab', { name: 'Skróty klawiszowe' }),
    ).toHaveAttribute('aria-selected', 'true')
    await expect(
      dialog.getByRole('table', { name: /Skróty klawiszowe w RF Platform/i }),
    ).toBeVisible()
    await expect(dialog.locator('kbd').first()).toBeVisible()
    await expect(
      dialog.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('tab', { name: 'Słowniczek' }).click()
    const glossarySearch = dialog.getByRole('searchbox', {
      name: 'Szukaj w słowniczku',
    })
    await expect(glossarySearch).toBeVisible()
    await glossarySearch.fill('fresnel')
    await expect(dialog.getByRole('heading', { level: 3, name: 'LOS i strefa Fresnela' })).toBeVisible()
    await glossarySearch.fill('brak takiego pojęcia')
    await expect(dialog.getByRole('status')).toContainText(
      'Brak pojęć dla podanej frazy.',
    )
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await dialog.getByRole('tab', { name: 'Pomoc' }).click()
    await expect(
      dialog.getByRole('link', { name: 'RODO i prywatność' }),
    ).toHaveAttribute('href', '/about?sekcja=rodo')
    await expect(
      dialog.getByRole('link', { name: 'Polityka eksportu danych' }),
    ).toHaveAttribute('href', '/export/policy')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    await gotoFixture(page, '/tools')
    await waitForRouteReady(page, { heading: 'Narzędzia' })
    const latitude = page.getByLabel('Szerokość geograficzna')
    await latitude.fill('')
    await latitude.focus()
    await page.keyboard.type('?')
    await expect(latitude).toHaveValue('?')
    await expect(dialog).toHaveCount(0)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })
    const mapRegion = page.getByRole('region', { name: 'Mapa stacji' })
    await mapRegion.focus()
    await page.keyboard.press('?')
    await expect(dialog).toBeVisible()
    await expect(dialog.getByRole('tab', { name: 'Skróty klawiszowe' })).toHaveAttribute('aria-selected', 'true')
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(mapRegion).toBeFocused()

    issues.expectClean()
  })

  test('map layer manager searches, supports touch, closes with Escape and Polish Zamknij, and restores focus', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const trigger = page.getByRole('button', {
      name: /Warstwy \(aktywne:/,
    })
    await trigger.click()

    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)

    const search = dialog.getByRole('searchbox', { name: 'Szukaj warstw' })
    await expect(search).toBeVisible()
    await search.fill('satelit')

    const toggle = dialog.getByRole('checkbox', {
      name: 'Pozycje satelitów (SGP4)',
    })
    await expect(toggle).toBeVisible()
    if (isMobileViewport(page)) {
      await toggle.tap()
    } else {
      await toggle.click()
    }
    await expect(toggle).toBeChecked()
    await expect(dialog.getByTestId('satellite-positions-legend')).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    await trigger.click()
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Zamknij', exact: true }).click()
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    issues.expectClean()
  })

  test('map enables BTS cluster and heatmap layers from fixture tiles without console errors', async ({
    page,
    request,
  }) => {
    await setFixtureFlag(request, 'experimental_map_layers', true)
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)
    const clusterTileResponses: number[] = []
    page.on('response', (response) => {
      if (response.url().includes('/api/v1/map/tiles/bts_clusters/')) {
        clusterTileResponses.push(response.status())
      }
    })

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const trigger = page.getByRole('button', {
      name: /Warstwy \(aktywne:/,
    })
    await trigger.click()
    const dialog = page.getByRole('dialog', { name: 'Menedżer warstw' })
    const search = dialog.getByRole('searchbox', { name: 'Szukaj warstw' })

    await search.fill('klastry')
    const clusterToggle = dialog.getByRole('checkbox', {
      name: 'BTS — klastry (zoom < 10)',
    })
    await expect(clusterToggle).toBeVisible()
    if (isMobileViewport(page)) {
      await clusterToggle.tap()
    } else {
      await clusterToggle.click()
    }
    await expect(clusterToggle).toBeChecked()
    await expect(
      dialog.getByTestId('bts-clusters-map-legend'),
    ).toBeVisible()

    await search.fill('zagęszczenie')
    const heatmapToggle = dialog.getByRole('checkbox', {
      name: 'BTS — zagęszczenie (heatmapa)',
    })
    await expect(heatmapToggle).toBeVisible()
    if (isMobileViewport(page)) {
      await heatmapToggle.tap()
    } else {
      await heatmapToggle.click()
    }
    await expect(heatmapToggle).toBeChecked()
    await expect(
      dialog.getByTestId('bts-heatmap-map-legend'),
    ).toBeVisible()

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)

    // Zooming to z6 requests both the cluster fixture tile and the BTS
    // heatmap source (minzoom 6) without any browser console errors.
    await page.getByRole('button', { name: 'Przybliż mapę' }).click()
    await expect
      .poll(() => clusterTileResponses.length, { timeout: 15_000 })
      .toBeGreaterThan(0)
    expect(clusterTileResponses.every((status) => status === 200)).toBe(true)
    issues.expectClean()
  })

  test('BTS catalog exposes complete fields and keyboard actions in cards and table', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const table = page.getByTestId('bts-table')
    const container = table.locator('[data-slot="data-table"]').first()
    const mode = await container.getAttribute('data-mode')
    const viewportWidth = page.viewportSize()?.width ?? 0

    if (viewportWidth < 1024) {
      expect(mode).toBe('cards')
      const card = table
        .locator('[data-slot="data-table-card"]')
        .filter({ hasText: 'uke:1111111111111111' })
        .first()
      await expect(card).toBeVisible()
      for (const expected of [
        'Orange',
        'uke:1111111111111111',
        'Połączone',
        'Aktywna',
        '99%',
        'Warszawa',
        'UKE — pozwolenie',
        'OpenCelliD — obserwacja',
      ]) {
        await expect(card).toContainText(expected)
      }

      const details = card.getByRole('button', { name: 'Szczegóły' })
      const showOnMap = card.getByRole('button', { name: 'Pokaż na mapie' })
      await expect(details).toBeVisible()
      await expect(showOnMap).toBeVisible()
      const nestedInteractive = await card.evaluate(
        (element) =>
          element.querySelectorAll(
            'button button, button a, a button, a a, [role="button"] button, [role="link"] a',
          ).length,
      )
      expect(nestedInteractive).toBe(0)

      await details.focus()
      await expect(details).toBeFocused()
      await page.keyboard.press('Enter')
      const drawer = page.getByTestId('bts-detail-drawer')
      await expect(drawer).toBeVisible()
      await expect(
        drawer.getByRole('heading', { name: 'Orange' }),
      ).toBeVisible()
      await page.keyboard.press('Escape')
      await expect(drawer).toHaveCount(0)
    } else {
      expect(mode).toBe('table')
      const row = table.locator('tbody tr').filter({
        hasText: 'uke:1111111111111111',
      })
      await expect(row).toContainText('Orange')
      await expect(row.getByRole('button', { name: 'Szczegóły' })).toBeVisible()
      await expect(
        row.getByRole('button', { name: 'Pokaż na mapie' }),
      ).toBeVisible()
    }

    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    issues.expectClean()
  })

  test('analysis panel opens from the map, exposes Polish close, closes on Escape, and restores focus', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const trigger = page.getByRole('button', { name: 'Szukaj i filtruj' })
    await trigger.click()

    const dialog = page.getByRole('dialog', { name: 'Panel analizy' })
    await expect(dialog).toBeVisible()
    for (const tab of ['Stacje', 'Live', 'Skaner', 'LOS']) {
      await expect(dialog.getByRole('tab', { name: tab })).toBeVisible()
    }
    await expect(
      dialog.getByRole('button', { name: 'Zamknij panel' }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    await trigger.click()
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Zamknij panel' }).click()
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    issues.expectClean()
  })

  test('user menu and change-password dialog close with Escape and restore focus', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const menuTrigger = page.getByRole('button', {
      name: 'Menu użytkownika: anna, Administrator',
    })
    await menuTrigger.click()
    const menu = page.getByRole('menu')
    await expect(menu).toBeVisible()
    await expect(menu.getByText('anna', { exact: true })).toBeVisible()
    await expect(menu.getByText('Administrator', { exact: true })).toBeVisible()
    await expect(
      menu.getByRole('menuitem', { name: 'Zmień hasło' }),
    ).toBeVisible()
    await expect(menu.getByRole('menuitem', { name: 'Wyloguj' })).toBeVisible()
    await expect(
      menu.getByRole('menuitem', { name: 'Pomoc i skróty' }),
    ).toBeVisible()
    await expect(
      menu.getByRole('menuitem', { name: 'Co nowego' }),
    ).toBeVisible()
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(menu).toHaveCount(0)
    await expect(menuTrigger).toBeFocused()

    await menuTrigger.click()
    await menu.getByRole('menuitem', { name: 'Zmień hasło' }).click()
    const dialog = page.getByRole('dialog', { name: 'Zmiana hasła' })
    await expect(dialog).toBeVisible()
    await expect(
      dialog.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(menuTrigger).toBeFocused()

    await menuTrigger.click()
    await menu.getByRole('menuitem', { name: 'Zmień hasło' }).click()
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Zamknij', exact: true }).click()
    await expect(dialog).toHaveCount(0)
    await expect(menuTrigger).toBeFocused()

    issues.expectClean()
  })

  test('mobile More sheet traps focus, exposes Polish Zamknij, closes with Escape, and restores focus', async ({
    page,
  }, testInfo) => {
    test.skip(
      testInfo.project.name === 'app-desktop',
      'Mobile bottom navigation is hidden on desktop.',
    )

    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/bts')
    await waitForRouteReady(page, { heading: 'BTS — stacje bazowe' })

    const trigger = page.getByRole('button', { name: 'Więcej' })
    await trigger.click()

    const sheet = page.getByRole('dialog', { name: 'Więcej' })
    await expect(sheet).toBeVisible()
    await expect(
      sheet.getByRole('navigation', { name: 'Wszystkie strony' }),
    ).toBeVisible()
    await expect(
      sheet.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(sheet).toHaveCount(0)
    await expect(trigger).toBeFocused()

    await trigger.click()
    await expect(sheet).toBeVisible()
    await sheet.getByRole('button', { name: 'Zamknij', exact: true }).click()
    await expect(sheet).toHaveCount(0)
    await expect(trigger).toBeFocused()

    issues.expectClean()
  })

  test('station comparison sheet fits the viewport and passes axe', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    const dialog = await openComparePanel(page)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)
    await expect(
      dialog.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(
      dialog.getByRole('button', { name: 'Wyczyść porównanie' }),
    ).toBeVisible()

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    issues.expectClean()
  })

  test('watchdog dialog uses Polish close, closes with Escape, and restores focus', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/watchdogs')
    await waitForRouteReady(page, { heading: 'Watchdogi' })

    const trigger = page.getByRole('button', { name: 'Nowy watchdog' })
    await trigger.click()

    const dialog = page.getByRole('dialog', { name: 'Nowy watchdog' })
    await expect(dialog).toBeVisible()
    await expect(dialog.getByLabel('Nazwa', { exact: true })).toBeVisible()
    await expect(
      dialog.getByRole('button', { name: 'Zamknij', exact: true }),
    ).toBeVisible()
    await expect(page.getByText('Close', { exact: true })).toHaveCount(0)
    await expectNoHorizontalOverflow(page)
    await expectNoSeriousAxeViolations(page)

    await page.keyboard.press('Escape')
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    await trigger.click()
    await expect(dialog).toBeVisible()
    await dialog.getByRole('button', { name: 'Zamknij', exact: true }).click()
    await expect(dialog).toHaveCount(0)
    await expect(trigger).toBeFocused()

    issues.expectClean()
  })

  test('map region supports keyboard pan/zoom and time travel controls work', async ({
    page,
  }) => {
    await prepareFixturePage(page, { auth: true })
    const issues = watchPageIssues(page)

    await gotoFixture(page, '/map')
    await waitForRouteReady(page, { region: 'Mapa stacji' })

    const mapRegion = page.getByRole('region', { name: 'Mapa stacji' })
    await expect(mapRegion).toHaveAttribute('tabindex', '0')
    await expect(mapRegion).toHaveAttribute(
      'aria-describedby',
      'map-keyboard-instructions',
    )
    await expect(
      page.getByText(/Użyj strzałek, aby przesuwać mapę/),
    ).toBeAttached()

    await mapRegion.focus()
    await expect(mapRegion).toBeFocused()

    const initialUrl = page.url()
    await mapRegion.press('ArrowRight')
    await expect.poll(() => page.url(), { timeout: 5_000 }).not.toBe(initialUrl)

    const afterPanUrl = page.url()
    await mapRegion.press('+')
    await expect
      .poll(() => page.url(), { timeout: 5_000 })
      .not.toBe(afterPanUrl)

    const zoomIn = page.getByRole('button', { name: 'Przybliż mapę' })
    const zoomOut = page.getByRole('button', { name: 'Oddal mapę' })
    const north = page.getByRole('button', { name: 'Ustaw północ' })
    await expect(zoomIn).toBeVisible()
    await expect(zoomOut).toBeVisible()
    await expect(north).toBeVisible()

    const beforeButtonsUrl = page.url()
    await zoomIn.click()
    await expect
      .poll(() => page.url(), { timeout: 5_000 })
      .not.toBe(beforeButtonsUrl)
    await zoomOut.click()
    await north.click()

    const timeTravel = page.getByRole('group', { name: 'Podróż w czasie' })
    await expect(timeTravel).toBeVisible()
    const dateInput = page.getByLabel('Wybierz datę')
    await expect(dateInput).toHaveValue('2026-12-14')
    const badge = page.getByTestId('time-badge')
    await expect(badge).toHaveText('Teraz')
    const nowButton = page.getByRole('button', { name: 'Teraz', exact: true })
    await expect(nowButton).toHaveAttribute('aria-pressed', 'true')
    const stepSelect = page.getByLabel('Krok odtwarzania')
    await expect(stepSelect).toHaveValue('7')
    await expect(stepSelect.locator('option')).toHaveText([
      '1 dzień',
      '7 dni',
      '30 dni',
    ])

    await dateInput.fill('2026-12-10')
    await expect(dateInput).toHaveValue('2026-12-10')
    await expect(badge).not.toHaveText('Teraz')
    await expect(nowButton).toHaveAttribute('aria-pressed', 'false')

    await page.getByRole('button', { name: 'Poprzedni dzień' }).click()
    await expect(dateInput).toHaveValue('2026-12-09')
    await page.getByRole('button', { name: 'Następny dzień' }).click()
    await expect(dateInput).toHaveValue('2026-12-10')

    await nowButton.click()
    await expect(dateInput).toHaveValue('2026-12-14')
    await expect(badge).toHaveText('Teraz')
    await expect(nowButton).toHaveAttribute('aria-pressed', 'true')

    // Reduced motion (the fixture project default) never auto-starts playback
    // but keeps explicit user-initiated playback available with a hint.
    await dateInput.fill('2026-12-10')
    const playButton = page.getByRole('button', { name: 'Odtwórz' })
    await expect(playButton).toBeEnabled()
    const hintId = await playButton.getAttribute('aria-describedby')
    expect(hintId).toBeTruthy()
    await expect(page.locator(`#${hintId}`)).toContainText(
      /ograniczonego ruchu/i,
    )
    await expect(page.locator(`#${hintId}`)).toContainText(/bez animacji/i)
    await expect(page.getByRole('button', { name: 'Zatrzymaj' })).toHaveCount(0)

    // Playback advances the date (and only `as_of` in the URL) on its tick
    // and pauses on Zatrzymaj without further URL updates.
    await dateInput.fill('2026-11-20')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('as_of'))
      .toBe('2026-11-20')
    const beforePlayback = new URL(page.url()).searchParams
    await playButton.click()
    await expect(
      page.getByRole('button', { name: 'Zatrzymaj' }),
    ).toHaveAttribute('aria-pressed', 'true')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('as_of'), {
        timeout: 3_000,
      })
      .not.toBe('2026-11-20')
    await page.getByRole('button', { name: 'Zatrzymaj' }).click()
    await expect(playButton).toHaveAttribute('aria-pressed', 'false')
    const pausedSearch = new URL(page.url()).search
    const pausedAsOf = new URL(page.url()).searchParams.get('as_of')

    expect(pausedAsOf).not.toBeNull()
    expect(pausedAsOf).not.toBe('2026-11-20')
    for (const [key, value] of beforePlayback) {
      if (key !== 'as_of') {
        expect(new URL(page.url()).searchParams.get(key)).toBe(value)
      }
    }
    await expect(dateInput).toHaveValue(pausedAsOf ?? '')
    await expect(badge).not.toHaveText('Teraz')
    await page.waitForTimeout(1_000)
    expect(new URL(page.url()).search).toBe(pausedSearch)

    // Reaching today stops playback, clears `as_of`, and returns to live.
    await stepSelect.selectOption('7')
    await dateInput.fill('2026-12-10')
    await expect
      .poll(() => new URL(page.url()).searchParams.get('as_of'))
      .toBe('2026-12-10')
    await playButton.click()
    await expect(badge).toHaveText('Teraz', { timeout: 3_000 })
    await expect(playButton).toBeDisabled()
    await expect
      .poll(() => new URL(page.url()).searchParams.get('as_of'))
      .toBeNull()
    await page.waitForTimeout(1_000)
    await expect(badge).toHaveText('Teraz')
    expect(new URL(page.url()).searchParams.get('as_of')).toBeNull()
    await expect(nowButton).toHaveAttribute('aria-pressed', 'true')

    await page.emulateMedia({ reducedMotion: 'reduce' })
    await expectNoHorizontalOverflow(page)
    issues.expectClean()
  })
})
