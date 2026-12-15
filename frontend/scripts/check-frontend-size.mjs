#!/usr/bin/env node
/**
 * Enforce the frontend bundle budgets against the Vite build manifest and
 * emitted static assets.
 *
 * Budgets (gzip):
 *   - entry JS             <= 180 KB
 *   - map chunk + worker   <= 500 KB
 *   - CSS                  <=  60 KB
 *   - fonts (woff2)        <=  60 KB
 *   - total JS + worker    <= 1100 KB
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
 * Budget rationale: the post-rebuild baseline is ~168 KB entry, ~296 KB
 * MapLibre chunk + ~157 KB worker, ~26 KB CSS, ~58 KB fonts, and ~873 KB total
 * JS including the worker. The 1100 KB total budget leaves modest headroom for
 * small feature additions without allowing a new heavy dependency or route
 * bundle to land unnoticed.
 */
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const KB = 1024
const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const DIST_DIR = join(ROOT, 'dist')
const ASSETS_DIR = join(DIST_DIR, 'assets')
const MANIFEST_PATH = join(DIST_DIR, '.vite', 'manifest.json')

const BUDGETS = {
  entry: 180 * KB,
  map: 500 * KB,
  css: 60 * KB,
  fonts: 60 * KB,
  total: 1100 * KB,
}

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

// Production Nginx sends `script-src 'self'`, so the SPA shell must reference
// only same-origin external scripts and the pre-paint theme bootstrap must be
// emitted at /theme-init.js. Catch any inline classic script regression here
// in the post-build gate, in addition to the source-level Vitest assertion.
function assertNoInlineScripts(html, label) {
  const inlineScripts = html.match(
    /<script\b(?![^>]*\bsrc=)[^>]*>/gi,
  )

  if (inlineScripts && inlineScripts.length > 0) {
    fail(
      `${label} contains inline script tag(s) blocked by CSP script-src 'self': ${inlineScripts.join(', ')}`,
    )
  }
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

const staticKeys = collectStaticChunks(manifest, entryKey)
const entryFiles = new Set(
  [...staticKeys]
    .map((key) => manifest[key]?.file)
    .filter(isJavaScript),
)

const dynamicKeys = collectReachableChunks(
  manifest,
  manifest[entryKey].dynamicImports ?? [],
)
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
  Object.values(manifest).flatMap((chunk) => chunk.css ?? []).filter(isCss),
)

if (!existsSync(ASSETS_DIR)) {
  fail(`missing ${ASSETS_DIR}; run "npm run build" first.`)
}

const fontFiles = new Set(
  readdirSync(ASSETS_DIR)
    .filter(isFont)
    .map((file) => `assets/${file}`),
)

if (mapFiles.size === 0) {
  fail(
    'no MapLibre chunk found in the entry dynamic imports; keep the "maplibre" manual chunk.',
  )
}

if (workerFiles.size === 0) {
  fail(
    'no MapLibre worker asset found in the manifest; keep maplibre-gl-worker emitted by the build.',
  )
}

if (fontFiles.size === 0) {
  fail('no WOFF2 font assets found in dist/assets.')
}

const unexpectedFonts = [...fontFiles].filter((file) => {
  const basename = file.split('/').pop() ?? ''
  return !/-latin-ext-wght-normal-/.test(basename) && !/-latin-wght-normal-/.test(basename)
})

if (unexpectedFonts.length > 0) {
  fail(
    `unexpected font subsets emitted (only latin and latin-ext are allowed): ${unexpectedFonts.join(', ')}`,
  )
}

const mapFilesWithWorker = new Set([...mapFiles, ...workerFiles])
const totalFiles = new Set([...allFiles, ...workerFiles])

const measurements = [
  { label: 'entry JS', bytes: sumGzip(entryFiles), budget: BUDGETS.entry },
  {
    label: 'map chunk + worker JS',
    bytes: sumGzip(mapFilesWithWorker),
    budget: BUDGETS.map,
  },
  { label: 'CSS', bytes: sumGzip(allCssFiles), budget: BUDGETS.css },
  { label: 'fonts', bytes: sumGzip(fontFiles), budget: BUDGETS.fonts },
  {
    label: 'total JS + worker',
    bytes: sumGzip(totalFiles),
    budget: BUDGETS.total,
  },
]

const rows = measurements.map(({ label, bytes, budget }) => ({
  label,
  gzip: formatSize(bytes),
  budget: formatSize(budget),
  status: bytes > budget ? 'FAIL' : 'PASS',
  overBudget: bytes > budget,
}))

const labelWidth = Math.max(...rows.map((row) => row.label.length), 5)
const gzipWidth = Math.max(...rows.map((row) => row.gzip.length), 4)
const budgetWidth = Math.max(...rows.map((row) => row.budget.length), 6)

console.log('Frontend bundle budgets (gzip)')
console.log(
  [
    'Chunk'.padEnd(labelWidth),
    'Size'.padEnd(gzipWidth),
    'Budget'.padEnd(budgetWidth),
    'Status',
  ].join('  '),
)
for (const row of rows) {
  console.log(
    [
      row.label.padEnd(labelWidth),
      row.gzip.padEnd(gzipWidth),
      row.budget.padEnd(budgetWidth),
      row.status,
    ].join('  '),
  )
}

const violations = rows.filter((row) => row.overBudget)

if (violations.length > 0) {
  console.error('')
  for (const violation of violations) {
    console.error(
      `Budget exceeded: ${violation.label} is ${violation.gzip} (budget ${violation.budget}).`,
    )
  }
  process.exit(1)
}
