import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { compile } from '@tailwindcss/node'
import { beforeAll, describe, expect, it } from 'vitest'

const CSS_PATH = resolve(
  dirname(fileURLToPath(import.meta.url)),
  '../../../index.css',
)

let compiledCss = ''

beforeAll(async () => {
  const source = readFileSync(CSS_PATH, 'utf8')
  const compiler = await compile(source, {
    base: dirname(CSS_PATH),
    from: CSS_PATH,
    onDependency: () => {},
    shouldRewriteUrls: false,
  })

  compiledCss = compiler.build([
    'min-w-0',
    'min-h-0',
    'pointer-coarse:min-h-11',
    'pointer-coarse:min-w-11',
    'pointer-coarse:inline-flex',
  ])
})

function ruleIndex(selector: string) {
  const index = compiledCss.indexOf(selector)
  expect(index, `missing rule ${selector}`).toBeGreaterThanOrEqual(0)
  return index
}

describe('coarse-pointer touch-target CSS precedence', () => {
  it('emits coarse min-width after base min-width utilities', () => {
    expect(ruleIndex('.pointer-coarse\\:min-w-11')).toBeGreaterThan(
      ruleIndex('.min-w-0'),
    )
  })

  it('emits coarse min-height after base min-height utilities', () => {
    expect(ruleIndex('.pointer-coarse\\:min-h-11')).toBeGreaterThan(
      ruleIndex('.min-h-0'),
    )
  })

  it('emits 44px minimums inside a pointer: coarse media query', () => {
    const mediaIndex = compiledCss.indexOf('@media (pointer: coarse)')
    const minHeightIndex = ruleIndex('.pointer-coarse\\:min-h-11')
    const minWidthIndex = ruleIndex('.pointer-coarse\\:min-w-11')

    expect(mediaIndex).toBeGreaterThanOrEqual(0)
    expect(minHeightIndex).toBeGreaterThan(mediaIndex)
    expect(minWidthIndex).toBeGreaterThan(mediaIndex)
    expect(compiledCss).toContain('min-height: calc(var(--spacing) * 11)')
    expect(compiledCss).toContain('min-width: calc(var(--spacing) * 11)')
  })

  it('emits the coarse inline-flex utility for prose link touch targets', () => {
    const mediaIndex = compiledCss.indexOf('@media (pointer: coarse)')
    const inlineFlexIndex = ruleIndex('.pointer-coarse\\:inline-flex')

    expect(mediaIndex).toBeGreaterThanOrEqual(0)
    expect(inlineFlexIndex).toBeGreaterThan(mediaIndex)
    expect(compiledCss).toContain('display: inline-flex')
  })
})
