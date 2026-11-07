# GeoNames Poland city centroids

Derived reference table used to fill a `CITY`-precision location for stations
that expose a city/locality but no coordinate.

## Source

| Field | Value |
| --- | --- |
| Dataset | GeoNames country dump, Poland (`PL.zip`) |
| Source URL | https://download.geonames.org/export/dump/PL.zip |
| File inside the archive | `PL.txt` (tab-separated, UTF-8) |
| Downloaded | 2026-11-07 |
| Dump timestamp | 2026-11-07 03:52 (ZIP entry time; the dump carries no separate version string) |
| Version used as `source_version` | `2026-11-07` |
| SHA-256 of `PL.zip` | `3ce3f91f4779da6d3ea0c9c60e96d31ae1dd9c1dfbc0b359020c14050718c96b` |
| Derived rows | 49,118 unique normalized names (one row each) |
| License | CC BY 4.0 — https://creativecommons.org/licenses/by/4.0/ |
| Attribution | GeoNames, CC BY 4.0 — https://www.geonames.org/ |

The 2 MB `PL.zip` is not committed; this repository keeps only the derived TSV.

## Derivation

`scripts/build-geonames-pl.mjs` reads `PL.txt` and writes
`data/geonames-pl-cities.tsv` with columns `name`, `normalized_name`, `lat`,
`lon`.

- Keeps populated places (feature class `P`) whose feature code is `PPL`,
  `PPLC`, `PPLA`, `PPLA2`, `PPLA3`, `PPLA4`, or `PPLS`: administrative seats,
  cities, towns, villages, and localities.
- Drops sections of populated places (`PPLX`), abandoned/historical/destroyed
  places (`PPLQ`, `PPLH`, `PPLW`), farms (`PPLF`), and other non-settlement
  points so a city name cannot resolve to a district or a vanished settlement.
- Keeps only rows with finite coordinates inside the valid latitude/longitude
  range.
- Considers the primary `name` and every entry in the real GeoNames
  `alternatenames` column. No translations are invented; an alternate is used
  only when GeoNames itself lists it. The output `name` is the chosen
  source/alternate name.
- Emits exactly one row per normalized name. The coordinate is chosen with this
  explicit policy:
  1. rank candidates by feature code:
     `PPLC` > `PPLA` > `PPLA2` > `PPLA3` > `PPLA4` > `PPLS` > `PPL`;
  2. keep only candidates at the best rank and deduplicate identical
     coordinates;
  3. if exactly one distinct coordinate remains, choose it;
  4. if several distinct coordinates remain, choose the highest-population
     candidate only when its population is at least 10,000 and at least twice
     the next-highest population; otherwise omit the name as ambiguous.
- Population comes from GeoNames field 15 (1-based), zero-based index 14. The
  policy resolves large seats
  even when the same normalized name also exists as a small village or has a
  duplicate dump row.

Rebuild:

```bash
unzip PL.zip PL.txt
node scripts/build-geonames-pl.mjs PL.txt
```

Import (the TSV carries only the four derived columns; version and attribution
are constants):

```bash
docker cp data/geonames-pl-cities.tsv rf-postgis-test:/tmp/geonames-pl-cities.tsv
docker exec -i rf-postgis-test psql -U rf -d rf_platform -v ON_ERROR_STOP=1 <<'SQL'
BEGIN;
TRUNCATE city_centroids;
CREATE TEMP TABLE city_centroids_staging (
    name text NOT NULL, normalized_name text NOT NULL,
    lat double precision NOT NULL, lon double precision NOT NULL
);
\copy city_centroids_staging (name, normalized_name, lat, lon) \
  FROM '/tmp/geonames-pl-cities.tsv' WITH (FORMAT csv, DELIMITER E'\t', HEADER true)
INSERT INTO city_centroids (name, normalized_name, lat, lon, source_version, attribution)
SELECT name, normalized_name, lat, lon, '2026-11-07', 'GeoNames, CC BY 4.0'
FROM city_centroids_staging;
COMMIT;
SQL
```

The transaction truncates `city_centroids` before loading, so the import is
repeatable and replaces the dataset atomically. For deployment run the same
transaction against the production `DATABASE_URL` with the owner/migration role
(not the runtime `rf_app` role, which has no `TRUNCATE` privilege).

Normalization (shared by the TypeScript builder and the Rust geocoder): trim,
collapse whitespace, lowercase, NFD-decompose, strip combining marks, map
Polish `ł`/`Ł` to `l`, and trim trailing ASCII punctuation. No new dependencies
are used; the Rust side maps Polish letters explicitly because standard
normalization would need a crate.

## Known limitation

The alternate-name policy deliberately prefers an administrative seat over a
small village with the same normalized name. A small village sharing a major
city name can therefore resolve to the larger seat. Names that remain
ambiguous after the rank and population policy are omitted and stay `UNKNOWN`.
The `city_centroid_unique` view keeps its original semantics as a defensive
guard even though the builder now emits at most one row per normalized name.
