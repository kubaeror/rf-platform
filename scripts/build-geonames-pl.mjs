#!/usr/bin/env node
// Builds data/geonames-pl-cities.tsv from the GeoNames Poland dump.
//
// Usage:
//   unzip PL.zip PL.txt
//   node scripts/build-geonames-pl.mjs PL.txt
//
// The dump is pinned by data/geonames-pl-cities.README.md. Only populated
// places with valid coordinates are kept; the source `name` column is used
// verbatim so the derived table invents no aliases or translations.

import { createReadStream, createWriteStream } from 'node:fs'
import { createInterface } from 'node:readline'

const SOURCE = process.argv[2]
if (!SOURCE) {
  console.error('usage: node scripts/build-geonames-pl.mjs <PL.txt>')
  process.exit(2)
}

const OUTPUT = new URL('../data/geonames-pl-cities.tsv', import.meta.url)

// Administrative seats, cities, towns, villages, and localities. Sections of
// populated places (PPLX), abandoned/historical/destroyed places (PPLQ, PPLH,
// PPLW), farms (PPLF), and other non-settlement points are excluded so a city
// name cannot resolve to a district or a vanished settlement.
const FEATURE_CODES = new Set([
  'PPL',
  'PPLC',
  'PPLA',
  'PPLA2',
  'PPLA3',
  'PPLA4',
  'PPLS',
])

const TRAILING_PUNCTUATION = /[!-/:-@[-`{-~]+$/

export function normalizeCity(raw) {
  return String(raw)
    .trim()
    .replace(/\s+/gu, ' ')
    .toLowerCase()
    .normalize('NFD')
    .replace(/\p{M}/gu, '')
    .replace(/ł/g, 'l')
    .replace(TRAILING_PUNCTUATION, '')
}

function validCoordinate(value, limit) {
  const number = Number(value)
  return Number.isFinite(number) && Math.abs(number) <= limit
}

const seen = new Set()
let considered = 0
let written = 0

const output = createWriteStream(OUTPUT, { encoding: 'utf8' })
output.write('name\tnormalized_name\tlat\tlon\n')

const lines = createInterface({
  input: createReadStream(SOURCE, { encoding: 'utf8' }),
  crlfDelay: Infinity,
})

for await (const line of lines) {
  if (line.length === 0) continue
  const columns = line.split('\t')
  // geonameid, name, asciiname, alternatenames, latitude, longitude,
  // feature class, feature code, country code, ...
  const name = columns[1]
  const lat = columns[4]
  const lon = columns[5]
  const featureClass = columns[6]
  const featureCode = columns[7]

  if (featureClass !== 'P' || !FEATURE_CODES.has(featureCode)) continue
  if (!name || !validCoordinate(lat, 90) || !validCoordinate(lon, 180)) continue

  considered += 1
  const normalized = normalizeCity(name)
  if (!normalized) continue

  const key = `${normalized}\t${lat}\t${lon}`
  if (seen.has(key)) continue
  seen.add(key)

  output.write(`${name}\t${normalized}\t${lat}\t${lon}\n`)
  written += 1
}

output.end()
output.on('finish', () => {
  console.log(
    `wrote ${written} city centroids from ${considered} populated places to ${OUTPUT.pathname}`,
  )
})
