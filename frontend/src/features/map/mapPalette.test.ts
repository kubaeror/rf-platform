import { readFileSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

import { describe, expect, it } from 'vitest'

import { getMapPalette, type MapPalette } from './mapPalette'

function relativeLuminance(hex: string): number {
  const value = hex.replace('#', '')
  const channels = [0, 2, 4].map((offset) => {
    const channel = Number.parseInt(value.slice(offset, offset + 2), 16) / 255

    return channel <= 0.03928
      ? channel / 12.92
      : ((channel + 0.055) / 1.055) ** 2.4
  })

  return channels[0]! * 0.2126 + channels[1]! * 0.7152 + channels[2]! * 0.0722
}

function contrastRatio(first: string, second: string): number {
  const lighter = Math.max(relativeLuminance(first), relativeLuminance(second))
  const darker = Math.min(relativeLuminance(first), relativeLuminance(second))

  return (lighter + 0.05) / (darker + 0.05)
}

function paletteHexValues(palette: MapPalette): string[] {
  const values: string[] = []
  const walk = (value: unknown) => {
    if (typeof value === 'string' && /^#[0-9a-f]{6}$/i.test(value)) {
      values.push(value)
    } else if (Array.isArray(value)) {
      value.forEach(walk)
    } else if (value && typeof value === 'object') {
      Object.values(value).forEach(walk)
    }
  }
  walk(palette)

  return values
}

describe('mapPalette', () => {
  it('returns distinct light and dark palettes', () => {
    const light = getMapPalette('light')
    const dark = getMapPalette('dark')

    expect(light.theme).toBe('light')
    expect(dark.theme).toBe('dark')
    expect(light).not.toBe(dark)
    expect(light.background).not.toBe(dark.background)
    expect(light.labelText).not.toBe(dark.labelText)
    expect(light.labelHalo).not.toBe(dark.labelHalo)
    expect(light.markerStroke).not.toBe(dark.markerStroke)
  })

  it('provides accessible label text and halo contrast in both themes', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      expect(
        contrastRatio(palette.labelText, palette.labelHalo),
      ).toBeGreaterThanOrEqual(7)
      expect(contrastRatio(palette.labelHalo, palette.background)).toBeGreaterThanOrEqual(
        1,
      )
    }
  })

  it('provides accessible fiber route, submarine cable and landing tokens', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const tokens = [
        palette.fiberRoute,
        palette.submarineCable,
        palette.landingPoint,
      ]

      expect(new Set(tokens).size).toBe(3)
      for (const token of tokens) {
        expect(token).toMatch(/^#[0-9a-f]{6}$/i)
        expect(contrastRatio(token, palette.background)).toBeGreaterThanOrEqual(
          3,
        )
      }
    }
  })

  it('uses valid hex colours everywhere in both palettes', () => {
    for (const theme of ['light', 'dark'] as const) {
      const values = paletteHexValues(getMapPalette(theme))
      expect(values.length).toBeGreaterThan(60)
      for (const value of values) {
        expect(value).toMatch(/^#[0-9a-f]{6}$/i)
      }
    }
  })

  it('keeps mapLayers free of raw hex colours', () => {
    const path = resolve(
      dirname(fileURLToPath(import.meta.url)),
      'mapLayers.ts',
    )
    const source = readFileSync(path, 'utf8')

    expect(source).not.toMatch(/#[0-9a-f]{3,8}\b/i)
  })
})

describe('Wave 7 enriched map palette tokens', () => {
  it('provides accessible distinct tokens for declared/measured, coverage, ASN, outages, path and external landings', () => {
    for (const theme of ['light', 'dark'] as const) {
      const palette = getMapPalette(theme)
      const tokens = [
        palette.networkPerformanceDeclared,
        palette.networkPerformanceMeasured,
        palette.networkCoverage.missing,
        palette.networkCoverage.tech.gigabit,
        palette.networkCoverage.tech.ftth,
        palette.networkCoverage.tech['5g'],
        palette.networkCoverage.tech.fwa,
        ...palette.networkCoverage.ramp,
        palette.networkAsnPresence,
        palette.networkOutage.critical,
        palette.networkOutage.high,
        palette.networkOutage.medium,
        palette.networkOutage.low,
        palette.networkOutage.unknown,
        palette.pathHighlight.line,
        palette.pathHighlight.approximate,
        palette.pathHighlight.endpoint,
        palette.externalLanding,
      ]
      for (const token of tokens) {
        expect(token, token).toMatch(/^#[0-9a-f]{6}$/i)
        expect(
          contrastRatio(token, palette.background),
          `${theme}:${token}`,
        ).toBeGreaterThanOrEqual(3)
      }
      expect(
        new Set([
          palette.networkPerformanceDeclared,
          palette.networkPerformanceMeasured,
          palette.networkAsnPresence,
          palette.externalLanding,
        ]).size,
      ).toBe(4)
    }
    const light = getMapPalette('light')
    const dark = getMapPalette('dark')
    expect(light.networkPerformanceDeclared).not.toBe(
      dark.networkPerformanceDeclared,
    )
    expect(light.networkPerformanceMeasured).not.toBe(
      dark.networkPerformanceMeasured,
    )
    expect(light.networkCoverage.missing).not.toBe(dark.networkCoverage.missing)
    expect(light.pathHighlight.line).not.toBe(dark.pathHighlight.line)
    expect(light.externalLanding).not.toBe(dark.externalLanding)
  })
})

interface CssRule {
  selector: string
  declarations: string
}

type Specificity = [number, number, number]

function parseCssRules(css: string): CssRule[] {
  const clean = css.replace(/\/\*[\s\S]*?\*\//g, '')
  const rules: CssRule[] = []
  let index = 0

  while (index < clean.length) {
    const open = clean.indexOf('{', index)
    if (open === -1) {
      break
    }

    const prelude = clean.slice(index, open).trim()
    let depth = 1
    let cursor = open + 1
    while (cursor < clean.length && depth > 0) {
      if (clean[cursor] === '{') {
        depth += 1
      } else if (clean[cursor] === '}') {
        depth -= 1
      }
      cursor += 1
    }
    const body = clean.slice(open + 1, cursor - 1)

    if (
      prelude.startsWith('@media') ||
      prelude.startsWith('@supports') ||
      prelude.startsWith('@layer')
    ) {
      rules.push(...parseCssRules(body))
    } else if (!prelude.startsWith('@')) {
      rules.push({ selector: prelude, declarations: body })
    }

    index = cursor
  }

  return rules
}

function splitSelectors(selector: string): string[] {
  const parts: string[] = []
  let depth = 0
  let current = ''

  for (const character of selector) {
    if (character === '(' || character === '[') {
      depth += 1
    } else if (character === ')' || character === ']') {
      depth -= 1
    }

    if (character === ',' && depth === 0) {
      parts.push(current.trim())
      current = ''
    } else {
      current += character
    }
  }

  if (current.trim() !== '') {
    parts.push(current.trim())
  }

  return parts
}

function specificityOf(selector: string): Specificity {
  const ids = (selector.match(/#[\w-]+/g) ?? []).length
  const classes = (selector.match(/\.[\w-]+/g) ?? []).length
  const attributes = (selector.match(/\[[^\]]+\]/g) ?? []).length
  const pseudoElements = (selector.match(/::[\w-]+/g) ?? []).length
  const withoutPseudoElements = selector.replace(/::[\w-]+/g, '')
  const pseudoClasses = (
    withoutPseudoElements.match(/:[a-zA-Z-]+(?:\([^)]*\))?/g) ?? []
  ).length

  return [ids, classes + attributes + pseudoClasses, pseudoElements]
}

function compareSpecificity(
  first: Specificity,
  second: Specificity,
): number {
  for (let index = 0; index < 3; index += 1) {
    if (first[index]! !== second[index]!) {
      return first[index]! - second[index]!
    }
  }

  return 0
}

function decimalSpecificity(specificity: Specificity): number {
  return specificity[0] * 10_000 + specificity[1] * 100 + specificity[2]
}

function maxSpecificity(
  rules: CssRule[],
  selectorMatches: (selector: string) => boolean,
  propertyMatches: RegExp,
): Specificity {
  let maximum: Specificity = [0, 0, 0]

  for (const rule of rules) {
    if (!propertyMatches.test(rule.declarations)) {
      continue
    }

    for (const selector of splitSelectors(rule.selector)) {
      if (!selectorMatches(selector)) {
        continue
      }

      const specificity = specificityOf(selector)
      if (compareSpecificity(specificity, maximum) > 0) {
        maximum = specificity
      }
    }
  }

  return maximum
}

function declarationsContainProperty(
  declarations: string,
  property: string,
): boolean {
  return new RegExp(`(?:^|;)\\s*${property}\\s*:`).test(declarations)
}

describe('MapLibre CSS overrides', () => {
  const mapCss = readFileSync(
    resolve(dirname(fileURLToPath(import.meta.url)), '../../index.css'),
    'utf8',
  )
  const libraryCss = readFileSync(
    resolve(
      dirname(fileURLToPath(import.meta.url)),
      '../../../node_modules/maplibre-gl/dist/maplibre-gl.css',
    ),
    'utf8',
  )
  const mapViewSource = readFileSync(
    resolve(dirname(fileURLToPath(import.meta.url)), 'MapView.tsx'),
    'utf8',
  )
  const mapRules = parseCssRules(mapCss)
  const libraryRules = parseCssRules(libraryCss)

  function overrideBeatsLibrary(
    selectorMatch: (selector: string) => boolean,
    librarySelectorMatch: (selector: string) => boolean,
    property: string,
  ): void {
    const ours = maxSpecificity(
      mapRules,
      selectorMatch,
      new RegExp(`(?:^|;)\\s*${property}\\s*:`),
    )
    const library = maxSpecificity(
      libraryRules,
      librarySelectorMatch,
      new RegExp(`(?:^|;)\\s*${property}\\s*:`),
    )

    expect(decimalSpecificity(ours)).toBeGreaterThan(
      decimalSpecificity(library),
    )
  }

  it('keeps MapLibre CSS lazy-loaded from MapView', () => {
    expect(mapViewSource).toContain(
      "import 'maplibre-gl/dist/maplibre-gl.css'",
    )
  })

  it('overrides popup content background and foreground above library specificity', () => {
    const contentSelector = (selector: string) =>
      selector.includes('.maplibregl-popup-content')
    const librarySelector = (selector: string) =>
      selector.includes('.maplibregl-popup-content')

    for (const property of [
      'background',
      'color',
      'border-radius',
      'padding',
    ]) {
      overrideBeatsLibrary(contentSelector, librarySelector, property)
    }

    const contentRules = mapRules.filter((rule) =>
      splitSelectors(rule.selector).some(contentSelector),
    )
    for (const rule of contentRules) {
      for (const selector of splitSelectors(rule.selector)) {
        expect(selector).toContain('.maplibregl-map')
      }
    }
    expect(
      contentRules.some(
        (rule) =>
          declarationsContainProperty(rule.declarations, 'background') ||
          declarationsContainProperty(rule.declarations, 'background-color'),
      ),
    ).toBe(true)
  })

  it('overrides every anchor-specific popup tip colour above library specificity', () => {
    const properties = [
      'border-bottom-color',
      'border-top-color',
      'border-right-color',
      'border-left-color',
    ]

    for (const property of properties) {
      overrideBeatsLibrary(
        (selector) => selector.includes('.maplibregl-popup-tip'),
        (selector) => selector.includes('.maplibregl-popup-tip'),
        property,
      )
    }

    const tipRules = mapRules.filter((rule) =>
      splitSelectors(rule.selector).some((selector) =>
        selector.includes('.maplibregl-popup-tip'),
      ),
    )
    for (const rule of tipRules) {
      for (const selector of splitSelectors(rule.selector)) {
        expect(selector).toContain('.maplibregl-map')
        expect(selector).toMatch(
          /:is\(|\.maplibregl-popup-anchor-(?:top|bottom|left|right)/,
        )
      }
    }
  })

  it('overrides close-button hover/focus, scale and attribution rules above library specificity', () => {
    overrideBeatsLibrary(
      (selector) => selector.includes('.maplibregl-popup-close-button:hover'),
      (selector) => selector.includes('.maplibregl-popup-close-button:hover'),
      'background-color',
    )
    overrideBeatsLibrary(
      (selector) =>
        selector.includes('.maplibregl-popup-close-button:focus-visible'),
      (selector) => selector.includes('.maplibregl-popup-close-button'),
      'box-shadow',
    )
    overrideBeatsLibrary(
      (selector) => selector.includes('.maplibregl-ctrl-scale'),
      (selector) => selector.includes('.maplibregl-ctrl-scale'),
      'background-color',
    )
    overrideBeatsLibrary(
      (selector) => selector.includes('.maplibregl-ctrl-scale'),
      (selector) => selector.includes('.maplibregl-ctrl-scale'),
      'color',
    )

    const attribSelector = (selector: string) =>
      selector.includes('.maplibregl-ctrl.maplibregl-ctrl-attrib') &&
      !selector.includes(' a')
    const libraryAttribSelector = (selector: string) =>
      selector.includes('.maplibregl-ctrl-attrib') &&
      !selector.includes(' a ')

    for (const property of ['background-color', 'color']) {
      overrideBeatsLibrary(
        attribSelector,
        libraryAttribSelector,
        property,
      )
    }

    const compactRules = mapRules.filter(
      (rule) =>
        declarationsContainProperty(rule.declarations, 'background-color') &&
        splitSelectors(rule.selector).some(
          (selector) =>
            selector.includes('.maplibregl-ctrl-attrib.maplibregl-compact'),
        ),
    )
    expect(compactRules.length).toBeGreaterThan(0)

    overrideBeatsLibrary(
      (selector) => selector.includes('.maplibregl-ctrl-attrib a'),
      (selector) => selector.includes('.maplibregl-ctrl-attrib a'),
      'color',
    )
  })
})
