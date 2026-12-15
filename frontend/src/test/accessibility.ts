import { expect } from 'vitest'

function visibleHeadings(root: ParentNode): HTMLElement[] {
  return Array.from(
    root.querySelectorAll<HTMLElement>('h1, h2, h3, h4, h5, h6'),
  ).filter(
    (heading) =>
      heading.closest('[hidden], [aria-hidden="true"]') === null,
  )
}

/**
 * Lightweight heading-order check mirroring the rule enforced by axe in the
 * Playwright accessibility suite: exactly one h1 and no skipped heading level.
 */
export function expectHeadingHierarchy(root: ParentNode = document.body) {
  const headings = visibleHeadings(root)
  const levels = headings.map((heading) => Number(heading.tagName.slice(1)))

  expect(levels.filter((level) => level === 1)).toHaveLength(1)
  expect(levels[0]).toBe(1)

  for (let index = 1; index < levels.length; index += 1) {
    const previous = levels[index - 1]!
    const current = levels[index]!
    expect(
      current,
      `heading level skipped from h${previous} to h${current} at "${headings[index]?.textContent}"`,
    ).toBeLessThanOrEqual(previous + 1)
  }

  return headings
}
