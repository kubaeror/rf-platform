import { readFileSync } from 'node:fs'
import { resolve } from 'node:path'

import { describe, expect, it } from 'vitest'

const indexHtml = readFileSync(resolve(process.cwd(), 'index.html'), 'utf8')
const themeInit = readFileSync(
  resolve(process.cwd(), 'public/theme-init.js'),
  'utf8',
)
const nginxTemplate = readFileSync(
  resolve(process.cwd(), 'nginx.conf.template'),
  'utf8',
)

describe('pre-paint theme bootstrap', () => {
  it('loads a self-hosted synchronous script from the head before the loader style', () => {
    expect(indexHtml).toContain('<script src="/theme-init.js"></script>')

    const scriptAt = indexHtml.indexOf('<script src="/theme-init.js"></script>')
    const styleAt = indexHtml.indexOf('<style>')
    const bodyAt = indexHtml.indexOf('</head>')

    expect(scriptAt).toBeGreaterThanOrEqual(0)
    expect(scriptAt).toBeLessThan(styleAt)
    expect(styleAt).toBeLessThan(bodyAt)
  })

  it('contains no inline script tags that a strict CSP would block', () => {
    const scriptTags = indexHtml.match(/<script\b[^>]*>/gi) ?? []

    expect(scriptTags.length).toBeGreaterThanOrEqual(2)
    for (const tag of scriptTags) {
      expect(tag, `script tag must have a src: ${tag}`).toMatch(/\bsrc=/)
    }
  })

  it('keeps the ui-theme, color-scheme and meta theme-color behavior', () => {
    expect(themeInit).toContain("getItem('ui-theme')")
    expect(themeInit).toContain("matchMedia('(prefers-color-scheme: dark)')")
    expect(themeInit).toContain("classList.remove('light', 'dark')")
    expect(themeInit).toContain('classList.add(theme)')
    expect(themeInit).toContain('root.style.colorScheme = theme')
    expect(themeInit).toContain('meta[name="theme-color"]')
    expect(themeInit).toContain('oklch(14.5% .008 225)')
    expect(themeInit).toContain('oklch(99% .003 225)')
  })

  it('production CSP allows only same-origin scripts and no inline script', () => {
    const csp = nginxTemplate.match(
      /add_header Content-Security-Policy "([^"]+)"/,
    )?.[1]

    expect(csp).toBeTruthy()
    expect(csp).toContain("script-src 'self'")
    expect(csp).not.toMatch(/script-src[^;]*'unsafe-inline'/)
    expect(csp).not.toMatch(/script-src[^;]*'unsafe-eval'/)
    expect(nginxTemplate).toContain('~^/theme-init\\.js$')
  })
})
