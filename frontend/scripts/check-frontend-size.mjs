#!/usr/bin/env node
/**
 * Enforce the frontend bundle budgets against the Vite build manifest and
 * emitted static assets.
 *
 * Budgets (gzip), raised by the 2026-12-18 decision for the network expansion:
 *   - entry JS             <= 220 KB   (was 180 KB, +40 KB)
 *   - map chunk + worker   <= 700 KB   (was 500 KB, +200 KB)
 *   - CSS                  <=  90 KB   (was  60 KB, +30 KB)
 *   - fonts (woff2)        <=  60 KB   (unchanged)
 *   - total JS + worker    <= 1600 KB  (was 1100 KB, +500 KB)
 *
 * The entry size follows static `imports` only: dynamic imports are separate
 * route chunks. The map measurement is the MapLibre chunk plus its emitted
 * worker asset (`maplibre-gl-worker-*.js`). Total JS deduplicates the worker
 * against the manifest's chunk list so the worker is counted exactly once.
 *
 * Fonts are the two self-hosted Nunito Sans Variable WOFF2 subsets (latin and
 * latin-ext). The script also fails if the build emits any other WOFF2 subset
 * (e.g. cyrillic/vietnamese), since `src/index.css` deliberately loads only
 * those two ranges.
 *
 * Budget rationale: the measured baseline on 2026-12-18 is ~179.6 KB entry,
 * ~452.3 KB MapLibre chunk + worker, ~27.3 KB CSS, ~57.7 KB fonts, and
 * ~1027.5 KB total JS including the worker. The raised budgets reserve room
 * for the planned lazy `/network` views (ASN/routing, coverage, throughput/
 * outages, history, admin), the new map layers (`network-performance`,
 * `network-coverage`, `network-asn-presence`, `network-outage-events`,
 * `path-highlight`), and dependency-free charts/SVG. Fonts stay at 60 KB
 * until a new subset is justified in a separate PR with measurements. The
 * raise does not replace the Lighthouse, axe, or overflow gates; do not add
 * heavy map/chart/UI dependencies or move MapLibre outside lazy `/map`.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

export const KB = 1024
const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const DIST_DIR = join(ROOT, 'dist')
const ASSETS_DIR = join(DIST_DIR, 'assets')
const MANIFEST_PATH = join(DIST_DIR, '.vite', 'manifest.json')

export const BUDGETS = {
  entry: 220 * KB,
  map: 700 * KB,
  css: 90 * KB,
  fonts: 60 * KB,
  total: 1600 * KB,
}

const MEASUREMENTS = [
  ['entry', 'entry JS'],
  ['map', 'map chunk + worker JS'],
  ['css', 'CSS'],
  ['fonts', 'fonts'],
  ['total', 'total JS + worker'],
]

const gzipCache = new Map()

function gzipSize(file) {
  if (!gzipCache.has(file)) {
    gzipCache.set(file, gzipSync(readFileSync(join(DIST_DIR, file))).length)
  }

  return gzipCache.get(file)
}

function formatSize(bytes) {
  return `${(bytes / KB).toFixed(1)} KB`
}

function isJavaScript(file) {
  return typeof file === 'string' && file.endsWith('.js')
}

function isCss(file) {
  return typeof file === 'string' && file.endsWith('.css')
}

function isFont(file) {
  return typeof file === 'string' && file.endsWith('.woff2')
}

function collectStaticChunks(manifest, key, seen = new Set()) {
  const chunk = manifest[key]
  if (!chunk || seen.has(key)) {
    return seen
  }

  seen.add(key)
  for (const imported of chunk.imports ?? []) {
    collectStaticChunks(manifest, imported, seen)
  }

  return seen
}

function collectReachableChunks(manifest, keys, seen = new Set()) {
  for (const key of keys) {
    const chunk = manifest[key]
    if (!chunk || seen.has(key)) {
      continue
    }

    seen.add(key)
    collectReachableChunks(
      manifest,
      [...(chunk.imports ?? []), ...(chunk.dynamicImports ?? [])],
      seen,
    )
  }

  return seen
}

function sumGzip(files) {
  return [...files].reduce((total, file) => total + gzipSize(file), 0)
}

function fail(message) {
  console.error(`Frontend size check failed: ${message}`)
  process.exit(1)
}

/**
 * Evaluate measured gzip sizes (in bytes) against the active budgets.
 * Returns the report rows, the violating rows, and an overall `ok` flag.
 */
export function evaluateBudgets(sizes) {
  const rows = MEASUREMENTS.map(([key, label]) => {
    const bytes = sizes[key]
    const budget = BUDGETS[key]
    const overBudget = bytes > budget

    return {
      key,
      label,
      bytes,
      gzip: formatSize(bytes),
      budget: formatSize(budget),
      status: overBudget ? 'FAIL' : 'PASS',
      overBudget,
    }
  })

  return {
    rows,
    violations: rows.filter((row) => row.overBudget),
    ok: rows.every((row) => !row.overBudget),
  }
}

export function formatViolation(violation) {
  return `Budget exceeded: ${violation.label} is ${violation.gzip} (budget ${violation.budget}).`
}

export function formatBudgetTable(rows) {
  const labelWidth = Math.max(...rows.map((row) => row.label.length), 5)
  const gzipWidth = Math.max(...rows.map((row) => row.gzip.length), 4)
  const budgetWidth = Math.max(...rows.map((row) => row.budget.length), 6)

  return [
    [
      'Chunk'.padEnd(labelWidth),
      'Size'.padEnd(gzipWidth),
      'Budget'.padEnd(budgetWidth),
      'Status',
    ].join('  '),
    ...rows.map((row) =>
      [
        row.label.padEnd(labelWidth),
        row.gzip.padEnd(gzipWidth),
        row.budget.padEnd(budgetWidth),
        row.status,
      ].join('  '),
    ),
  ].join('\n')
}

/**
 * Select the JS/CSS/font assets that count toward each budget from a Vite
 * build manifest. Pure so tests can verify the MapLibre chunk detection
 * without a real build.
 */
export function inspectManifestAssets(
  manifest,
  { entryKey = 'index.html', fontFiles = [] } = {},
) {
  const entry = manifest[entryKey]
  const staticKeys = entry ? collectStaticChunks(manifest, entryKey) : new Set()
  const entryFiles = new Set(
    [...staticKeys]
      .map((key) => manifest[key]?.file)
      .filter(isJavaScript),
  )

  const dynamicKeys = entry
    ? collectReachableChunks(manifest, entry.dynamicImports ?? [])
    : new Set()
  const mapKeys = [...dynamicKeys].filter((key) => {
    const chunk = manifest[key]
    return /maplibre/i.test(`${key} ${chunk?.name ?? ''} ${chunk?.file ?? ''}`)
  })

  const mapFiles = new Set(
    mapKeys.map((key) => manifest[key]?.file).filter(isJavaScript),
  )

  const workerFiles = new Set(
    Object.entries(manifest)
      .filter(([key, chunk]) => {
        if (!isJavaScript(chunk?.file)) {
          return false
        }
        return (
          key.includes('_worker_assets') ||
          /maplibre.*worker/i.test(`${key} ${chunk.name ?? ''} ${chunk.file}`)
        )
      })
      .map(([, chunk]) => chunk.file),
  )

  const allFiles = new Set(
    Object.values(manifest)
      .map((chunk) => chunk.file)
      .filter(isJavaScript),
  )
  const allCssFiles = new Set(
    Object.values(manifest)
      .flatMap((chunk) => chunk.css ?? [])
      .filter(isCss),
  )

  return {
    entryFiles,
    mapFiles,
    workerFiles,
    allFiles,
    allCssFiles,
    fontFiles: new Set(fontFiles),
  }
}

/**
 * Validate required assets and allowed font subsets. Returns human-readable
 * errors in the same order the CLI reports them.
 */
export function validateManifestAssets(assets) {
  const errors = []

  if (assets.mapFiles.size === 0) {
    errors.push(
      'no MapLibre chunk found in the entry dynamic imports; keep the "maplibre" manual chunk.',
    )
  }

  if (assets.workerFiles.size === 0) {
    errors.push(
      'no MapLibre worker asset found in the manifest; keep maplibre-gl-worker emitted by the build.',
    )
  }

  if (assets.fontFiles.size === 0) {
    errors.push('no WOFF2 font assets found in dist/assets.')
  }

  const unexpectedFonts = [...assets.fontFiles].filter((file) => {
    const basename = file.split('/').pop() ?? ''
    return (
      !/-latin-ext-wght-normal-/.test(basename) &&
      !/-latin-wght-normal-/.test(basename)
    )
  })

  if (unexpectedFonts.length > 0) {
    errors.push(
      `unexpected font subsets emitted (only latin and latin-ext are allowed): ${unexpectedFonts.join(', ')}`,
    )
  }

  return errors
}

// Production Nginx sends `script-src 'self'`, so the SPA shell must reference
// only same-origin external scripts and the pre-paint theme bootstrap must be
// emitted at /theme-init.js. Catch any inline classic script regression here
// in the post-build gate, in addition to the source-level Vitest assertion.
function assertNoInlineScripts(html, label) {
  const inlineScripts = html.match(/<script\b(?![^>]*\bsrc=)[^>]*>/gi)

  if (inlineScripts && inlineScripts.length > 0) {
    fail(
      `${label} contains inline script tag(s) blocked by CSP script-src 'self': ${inlineScripts.join(', ')}`,
    )
  }
}

function main() {
  if (!existsSync(MANIFEST_PATH)) {
    fail(
      `missing ${MANIFEST_PATH}. Run "npm run build" first (build.manifest must stay enabled).`,
    )
  }

  const manifest = JSON.parse(readFileSync(MANIFEST_PATH, 'utf8'))
  const entryKey = 'index.html'

  if (!manifest[entryKey]) {
    fail(`manifest has no "${entryKey}" entry`)
  }

  const sourceIndex = readFileSync(join(ROOT, 'index.html'), 'utf8')
  const distIndexPath = join(DIST_DIR, 'index.html')
  const nginxTemplatePath = join(ROOT, 'nginx.conf.template')

  if (!existsSync(distIndexPath)) {
    fail(`missing ${distIndexPath}; run "npm run build" first.`)
  }

  const distIndex = readFileSync(distIndexPath, 'utf8')
  assertNoInlineScripts(sourceIndex, 'index.html')
  assertNoInlineScripts(distIndex, 'dist/index.html')

  if (!distIndex.includes('<script src="/theme-init.js"></script>')) {
    fail('dist/index.html does not reference the self-hosted /theme-init.js script')
  }

  if (!existsSync(join(DIST_DIR, 'theme-init.js'))) {
    fail('dist/theme-init.js is missing; public/theme-init.js must be copied by Vite')
  }

  const nginxTemplate = readFileSync(nginxTemplatePath, 'utf8')
  const csp = nginxTemplate.match(
    /add_header Content-Security-Policy "([^"]+)"/,
  )?.[1]

  if (!csp || !/script-src 'self'(?:;|$)/.test(csp)) {
    fail("nginx.conf.template must keep script-src 'self' in the CSP")
  }

  if (/script-src[^;]*'unsafe-inline'/.test(csp)) {
    fail("nginx.conf.template CSP must not allow 'unsafe-inline' scripts")
  }

  if (!existsSync(ASSETS_DIR)) {
    fail(`missing ${ASSETS_DIR}; run "npm run build" first.`)
  }

  const fontFiles = new Set(
    readdirSync(ASSETS_DIR)
      .filter(isFont)
      .map((file) => `assets/${file}`),
  )
  const assets = inspectManifestAssets(manifest, { entryKey, fontFiles })

  for (const error of validateManifestAssets(assets)) {
    fail(error)
  }

  const mapFilesWithWorker = new Set([
    ...assets.mapFiles,
    ...assets.workerFiles,
  ])
  const totalFiles = new Set([...assets.allFiles, ...assets.workerFiles])

  const result = evaluateBudgets({
    entry: sumGzip(assets.entryFiles),
    map: sumGzip(mapFilesWithWorker),
    css: sumGzip(assets.allCssFiles),
    fonts: sumGzip(assets.fontFiles),
    total: sumGzip(totalFiles),
  })

  console.log('Frontend bundle budgets (gzip)')
  console.log(formatBudgetTable(result.rows))

  if (result.violations.length > 0) {
    console.error('')
    for (const violation of result.violations) {
      console.error(formatViolation(violation))
    }
    process.exit(1)
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main()
}
