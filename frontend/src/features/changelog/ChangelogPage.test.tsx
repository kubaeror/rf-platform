import { screen, waitFor, within } from '@testing-library/react'
import { describe, expect, it } from 'vitest'

import { renderApp, renderWithProviders } from '@/test/render'
import { expectHeadingHierarchy } from '@/test/accessibility'
import { formatDate } from '@/lib/format'

import { CHANGELOG_ENTRIES } from './changelog'
import { ChangelogPage } from './ChangelogPage'

describe('changelog data', () => {
  it('lists Polish entries sorted newest first without internal PR numbers', () => {
    expect(CHANGELOG_ENTRIES.length).toBeGreaterThanOrEqual(4)

    const dates = CHANGELOG_ENTRIES.map((entry) => Date.parse(entry.date))
    expect(dates.every((value) => Number.isFinite(value))).toBe(true)
    expect(new Set(CHANGELOG_ENTRIES.map((entry) => entry.date)).size).toBeGreaterThan(1)
    for (let index = 1; index < dates.length; index += 1) {
      expect(dates[index - 1]!).toBeGreaterThanOrEqual(dates[index]!)
    }

    const ids = new Set<string>()
    for (const entry of CHANGELOG_ENTRIES) {
      expect(entry.id.trim().length).toBeGreaterThan(0)
      expect(ids.has(entry.id), entry.id).toBe(false)
      ids.add(entry.id)
      expect(entry.title.trim().length).toBeGreaterThan(0)
      expect(entry.items.length).toBeGreaterThan(0)
      expect(entry.date).toMatch(/^\d{4}-\d{2}-\d{2}$/)

      const text = [entry.title, ...entry.items].join(' ')
      expect(text).not.toMatch(/\bPR\s*#?\d+/i)
      expect(text).not.toMatch(/#\d+/)
      expect(text).not.toMatch(/<[^>]+>/)
      for (const link of entry.links ?? []) {
        expect(link.to.startsWith('/')).toBe(true)
        expect(link.label.trim().length).toBeGreaterThan(0)
      }
    }

    const allText = CHANGELOG_ENTRIES.map((entry) =>
      [entry.title, ...entry.items].join(' '),
    ).join(' ')
    expect(allText).toMatch(/pomoc|skróty|słowniczek/i)
    expect(allText).toContain('w aplikacji i na mapie')
    expect(allText).toMatch(/mapa|maidenhead|BTS/i)
    expect(allText).toMatch(/powiadomien/i)
    expect(allText).toMatch(/wyszukiwan/i)
    expect(allText).toMatch(/tryb historyczny/i)
    expect(allText).not.toContain('as_of')
  })
})

describe('ChangelogPage', () => {
  it('renders the Co nowego heading, accessible entries, dates, bullets, and links', () => {
    renderWithProviders(<ChangelogPage />, { route: '/changelog' })

    expect(
      screen.getByRole('heading', { level: 1, name: 'Co nowego' }),
    ).toBeInTheDocument()
    expectHeadingHierarchy()

    const articles = screen.getAllByRole('article')
    expect(articles).toHaveLength(CHANGELOG_ENTRIES.length)

    CHANGELOG_ENTRIES.forEach((entry, index) => {
      const article = articles[index]!
      expect(article).toHaveAttribute(
        'data-testid',
        `changelog-entry-${entry.id}`,
      )
      expect(
        within(article).getByRole('heading', { level: 2, name: entry.title }),
      ).toBeInTheDocument()
      expect(within(article).getByText(formatDate(entry.date))).toBeInTheDocument()

      const items = within(article).getAllByRole('listitem')
      for (const item of entry.items) {
        expect(within(article).getByText(item)).toBeInTheDocument()
      }
      expect(items.length).toBeGreaterThanOrEqual(entry.items.length)

      for (const link of entry.links ?? []) {
        expect(
          within(article).getByRole('link', { name: link.label }),
        ).toHaveAttribute('href', link.to)
      }
    })

    expect(screen.queryByText(/PR #/)).not.toBeInTheDocument()
  })

  it('renders inside AppShell at /changelog with the route title and heading hierarchy', async () => {
    const { router } = renderApp({
      route: '/changelog',
      user: { id: 'user-1', username: 'anna', role: 'user' },
    })

    expect(await screen.findByTestId('app-shell')).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { level: 1, name: 'Co nowego' }),
    ).toBeInTheDocument()
    expect(router.state.location.pathname).toBe('/changelog')
    await waitFor(() => {
      expect(document.title).toBe('Co nowego — RF Platform')
    })
    expectHeadingHierarchy()
  })
})
