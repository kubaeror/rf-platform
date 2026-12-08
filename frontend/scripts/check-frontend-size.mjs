#!/usr/bin/env node
/**
 * Enforce the frontend bundle budgets against the Vite build manifest.
 *
 * Budgets (gzip):
 *   - entry JS      < 180 KB
 *   - map chunk JS  < 500 KB
 *   - CSS           <  60 KB
 *   - total JS      < 800 KB
 *
 * The entry size follows static `imports` only: dynamic imports are separate
 * route chunks. The map chunk is the chunk that ships MapLibre, reached from
 * the entry's dynamic imports.
 */
import { existsSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { gzipSync } from 'node:zlib'

const KB = 1024
const ROOT = join(dirname(fileURLToPath(import.meta.url)), '..')
const DIST_DIR = join(ROOT, 'dist')
const MANIFEST_PATH = join(DIST_DIR, '.vite', 'manifest.json')

const BUDGETS = {
  entry: 180 * KB,
  map: 500 * KB,
  css: 60 * KB,
  total: 800 * KB,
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

const allFiles = new Set(
  Object.values(manifest)
    .map((chunk) => chunk.file)
    .filter(isJavaScript),
)
const allCssFiles = new Set(
  Object.values(manifest).flatMap((chunk) => chunk.css ?? []).filter(isCss),
)

const measurements = [
  { label: 'entry JS', bytes: sumGzip(entryFiles), budget: BUDGETS.entry },
  { label: 'map chunk JS', bytes: sumGzip(mapFiles), budget: BUDGETS.map },
  { label: 'CSS', bytes: sumGzip(allCssFiles), budget: BUDGETS.css },
  { label: 'total JS', bytes: sumGzip(allFiles), budget: BUDGETS.total },
]

if (mapFiles.size === 0) {
  fail(
    'no MapLibre chunk found in the entry dynamic imports; keep the "maplibre" manual chunk.',
  )
}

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
