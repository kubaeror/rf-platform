import assert from 'node:assert/strict'
import test from 'node:test'
import {
  BUDGETS,
  KB,
  evaluateBudgets,
  formatBudgetTable,
  formatViolation,
  inspectManifestAssets,
  validateManifestAssets,
} from './check-frontend-size.mjs'

const LABELS = {
  entry: 'entry JS',
  map: 'map chunk + worker JS',
  css: 'CSS',
  fonts: 'fonts',
  total: 'total JS + worker',
}

function sizesAtBudget() {
  return {
    entry: BUDGETS.entry,
    map: BUDGETS.map,
    css: BUDGETS.css,
    fonts: BUDGETS.fonts,
    total: BUDGETS.total,
  }
}

test('BUDGETS matches the 2026-12-18 ruling', () => {
  assert.equal(BUDGETS.entry, 220 * KB)
  assert.equal(BUDGETS.map, 700 * KB)
  assert.equal(BUDGETS.css, 90 * KB)
  assert.equal(BUDGETS.fonts, 60 * KB)
  assert.equal(BUDGETS.total, 1600 * KB)
})

test('evaluateBudgets passes values at or below every limit', () => {
  const exact = evaluateBudgets(sizesAtBudget())
  assert.equal(exact.ok, true)
  assert.deepEqual(exact.violations, [])
  assert.deepEqual(
    exact.rows.map((row) => row.label),
    Object.values(LABELS),
  )
  assert.ok(exact.rows.every((row) => row.status === 'PASS' && !row.overBudget))

  const below = evaluateBudgets({
    entry: 0,
    map: 0,
    css: 0,
    fonts: 0,
    total: 0,
  })
  assert.equal(below.ok, true)
  assert.ok(below.rows.every((row) => row.status === 'PASS'))
})

test('evaluateBudgets fails when any individual budget is exceeded', () => {
  for (const key of Object.keys(LABELS)) {
    const sizes = sizesAtBudget()
    sizes[key] += 1
    const result = evaluateBudgets(sizes)
    assert.equal(result.ok, false, `${key} over budget must fail`)
    assert.equal(result.violations.length, 1, `${key} must be the only violation`)
    assert.equal(result.violations[0].label, LABELS[key])
    assert.equal(
      result.rows.find((row) => row.label === LABELS[key]).status,
      'FAIL',
    )
    assert.equal(result.rows.filter((row) => row.status === 'FAIL').length, 1)
  }
})

test('table and violation messages report the new budgets', () => {
  const sizes = sizesAtBudget()
  sizes.entry += KB
  const result = evaluateBudgets(sizes)
  assert.equal(
    formatViolation(result.violations[0]),
    'Budget exceeded: entry JS is 221.0 KB (budget 220.0 KB).',
  )

  const table = formatBudgetTable(evaluateBudgets(sizesAtBudget()).rows)
  for (const label of Object.values(LABELS)) {
    assert.ok(table.includes(label), `table keeps row label ${label}`)
  }
  for (const budget of [
    '220.0 KB',
    '700.0 KB',
    '90.0 KB',
    '60.0 KB',
    '1600.0 KB',
  ]) {
    assert.ok(table.includes(budget), `table shows budget ${budget}`)
  }
})

const validManifest = {
  'index.html': {
    file: 'assets/index.js',
    dynamicImports: ['src/routes/MapPage.tsx'],
  },
  'src/routes/MapPage.tsx': {
    file: 'assets/MapPage.js',
    imports: ['_maplibre-abc.js'],
  },
  '_maplibre-abc.js': { file: 'assets/maplibre-abc.js' },
  '_worker_assets/maplibre-gl-worker-abc.js': {
    file: 'assets/maplibre-gl-worker-abc.js',
  },
}

const validFonts = new Set([
  'assets/nunito-sans-latin-wght-normal-a.woff2',
  'assets/nunito-sans-latin-ext-wght-normal-b.woff2',
])

test('inspectManifestAssets finds the MapLibre chunk and worker', () => {
  const assets = inspectManifestAssets(structuredClone(validManifest), {
    fontFiles: validFonts,
  })
  assert.deepEqual([...assets.mapFiles], ['assets/maplibre-abc.js'])
  assert.deepEqual(
    [...assets.workerFiles],
    ['assets/maplibre-gl-worker-abc.js'],
  )
  assert.deepEqual(validateManifestAssets(assets), [])
})

test('missing maplibre chunk is still rejected', () => {
  const manifest = structuredClone(validManifest)
  delete manifest['_maplibre-abc.js']
  manifest['src/routes/MapPage.tsx'].imports = []
  const assets = inspectManifestAssets(manifest, { fontFiles: validFonts })
  assert.equal(assets.mapFiles.size, 0)
  const errors = validateManifestAssets(assets)
  assert.ok(
    errors.includes(
      'no MapLibre chunk found in the entry dynamic imports; keep the "maplibre" manual chunk.',
    ),
  )
})

test('missing WOFF2 font assets are rejected with the exact error', () => {
  const assets = inspectManifestAssets(structuredClone(validManifest), {
    fontFiles: new Set(),
  })
  assert.equal(assets.fontFiles.size, 0)
  assert.deepEqual(validateManifestAssets(assets), [
    'no WOFF2 font assets found in dist/assets.',
  ])
})

test('missing MapLibre worker and unexpected font subsets are still rejected', () => {
  const manifest = structuredClone(validManifest)
  delete manifest['_worker_assets/maplibre-gl-worker-abc.js']
  const fonts = new Set([
    ...validFonts,
    'assets/nunito-sans-cyrillic-wght-normal-c.woff2',
  ])
  const assets = inspectManifestAssets(manifest, { fontFiles: fonts })
  const errors = validateManifestAssets(assets)
  assert.ok(
    errors.includes(
      'no MapLibre worker asset found in the manifest; keep maplibre-gl-worker emitted by the build.',
    ),
  )
  assert.ok(
    errors.includes(
      'unexpected font subsets emitted (only latin and latin-ext are allowed): assets/nunito-sans-cyrillic-wght-normal-c.woff2',
    ),
  )
})
