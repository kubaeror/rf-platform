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
- Uses the source `name` verbatim. No translated or invented aliases are added;
  the GeoNames primary name is the only name.
- Deduplicates identical `(normalized_name, lat, lon)` rows.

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

For deployment run the same insert against the production `DATABASE_URL`.

Normalization (shared by the TypeScript builder and the Rust geocoder): trim,
collapse whitespace, lowercase, NFD-decompose, strip combining marks, map
Polish `ł`/`Ł` to `l`, and trim trailing ASCII punctuation. No new dependencies
are used; the Rust side maps Polish letters explicitly because standard
normalization would need a crate.

## Known limitation

The GeoNames primary name for Warsaw is the English `Warsaw`, not `Warszawa`;
because aliases are deliberately not invented, a source row that says
`Warszawa` will not match this table. Ambiguous names (the same normalized name
at different coordinates, including several large cities whose dump rows carry
a second populated-place point) are excluded by the `city_centroid_unique`
view and stay `UNKNOWN`.
