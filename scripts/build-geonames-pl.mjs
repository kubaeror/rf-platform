#!/usr/bin/env node
// Builds data/geonames-pl-cities.tsv from the GeoNames Poland dump.
//
// Usage:
//   unzip PL.zip PL.txt
//   node scripts/build-geonames-pl.mjs PL.txt
//
// The dump is pinned by data/geonames-pl-cities.README.md. Only populated
// places with valid coordinates are kept. Each normalized name keeps one
// coordinate chosen by the explicit rank/population policy below; aliases come
// only from the real GeoNames `alternatenames` column, never invented.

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

// Lower rank wins: a capital or administrative seat is preferred over an
// ordinary populated place with the same normalized name.
const FEATURE_RANK = new Map([
  ['PPLC', 0],
  ['PPLA', 1],
  ['PPLA2', 2],
  ['PPLA3', 3],
  ['PPLA4', 4],
  ['PPLS', 5],
  ['PPL', 6],
])

const POPULATION_FLOOR = 10_000
const POPULATION_RATIO = 2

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

function namesForRecord(primaryName, alternateNames) {
  const names = [primaryName]
  for (const alternate of alternateNames.split(',')) {
    const trimmed = alternate.trim()
    if (trimmed) names.push(trimmed)
  }
  return names
}

/**
 * Selects one coordinate for one normalized name.
 *
 * 1. Keep candidates at the best feature-code rank.
 * 2. Deduplicate identical coordinates.
 * 3. If one distinct coordinate remains, use it.
 * 4. If several remain, use the highest-population coordinate only when it has
 *    at least 10,000 people and at least twice the next-highest population.
 */
function selectCoordinate(candidates) {
  const bestRank = Math.min(...candidates.map((candidate) => candidate.rank))
  const atBestRank = candidates.filter(
    (candidate) => candidate.rank === bestRank,
  )

  const byCoordinate = new Map()
  for (const candidate of atBestRank) {
    const key = `${candidate.lat}\t${candidate.lon}`
    const current = byCoordinate.get(key)
    if (
      current === undefined ||
      candidate.population > current.population ||
      (candidate.population === current.population &&
        candidate.primary &&
        !current.primary)
    ) {
      byCoordinate.set(key, candidate)
    }
  }

  const distinct = [...byCoordinate.values()]
  if (distinct.length === 1) return distinct[0]

  distinct.sort(
    (left, right) =>
      right.population - left.population ||
      left.name.localeCompare(right.name),
  )
  const [top, next] = distinct
  if (
    top.population >= POPULATION_FLOOR &&
    top.population >= POPULATION_RATIO * next.population
  ) {
    return top
  }

  return null
}

const candidatesByName = new Map()
let considered = 0

const lines = createInterface({
  input: createReadStream(SOURCE, { encoding: 'utf8' }),
  crlfDelay: Infinity,
})

for await (const line of lines) {
  if (line.length === 0) continue
  const columns = line.split('\t')
  // geonameid, name, asciiname, alternatenames, latitude, longitude,
  // feature class, feature code, country code, ... population is column 14.
  const primaryName = columns[1]
  const alternateNames = columns[3] ?? ''
  const lat = columns[4]
  const lon = columns[5]
  const featureClass = columns[6]
  const featureCode = columns[7]
  const population = Number(columns[14]) || 0

  if (featureClass !== 'P' || !FEATURE_CODES.has(featureCode)) continue
  if (
    !primaryName ||
    !validCoordinate(lat, 90) ||
    !validCoordinate(lon, 180)
  ) {
    continue
  }

  considered += 1
  const rank = FEATURE_RANK.get(featureCode)
  for (const name of namesForRecord(primaryName, alternateNames)) {
    const normalized = normalizeCity(name)
    if (!normalized) continue

    const candidate = {
      name,
      lat: Number(lat),
      lon: Number(lon),
      population,
      rank,
      primary: name === primaryName,
    }
    const existing = candidatesByName.get(normalized)
    if (existing === undefined) {
      candidatesByName.set(normalized, [candidate])
    } else {
      existing.push(candidate)
    }
  }
}

const rows = []
for (const [normalized, candidates] of candidatesByName) {
  const selected = selectCoordinate(candidates)
  if (selected !== null) {
    rows.push([selected.name, normalized, selected.lat, selected.lon])
  }
}

rows.sort((left, right) => left[1].localeCompare(right[1]))

const output = createWriteStream(OUTPUT, { encoding: 'utf8' })
output.write('name\tnormalized_name\tlat\tlon\n')
for (const row of rows) {
  output.write(`${row[0]}\t${row[1]}\t${row[2]}\t${row[3]}\n`)
}
output.end()
output.on('finish', () => {
  console.log(
    `wrote ${rows.length} city centroids from ${considered} populated places to ${OUTPUT.pathname}`,
  )
})
