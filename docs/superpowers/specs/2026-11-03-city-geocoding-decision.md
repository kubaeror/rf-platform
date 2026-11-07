# City-level geocoding decision

**Status:** reversed 2026-11-07 by the owner's execution instruction (Gate
G4); city centroids from GeoNames CC BY 4.0 are implemented. The original
2026-11-04 decision and rationale are kept below as history.
**Scope:** amateur and other station records whose source exposes a
city/locality but no coordinate.

## Reversal — 2026-11-07 (Gate G4)

The owner approved the previously rejected option: a city centroid may fill a
city-only record with `location_precision = 'CITY'`, using GeoNames under CC BY
4.0 with attribution. The original accuracy, privacy, and maintenance concerns
are addressed by these guardrails:

- The reference data is the pinned GeoNames Poland dump
  `https://download.geonames.org/export/dump/PL.zip` (downloaded 2026-11-07,
  SHA-256 `3ce3f91f4779da6d3ea0c9c60e96d31ae1dd9c1dfbc0b359020c14050718c96b`),
  imported explicitly into `city_centroids` after `0015_city_centroids.sql`
  creates the empty table. No live geocoder is called at ingest or request
  time.
- `scripts/build-geonames-pl.mjs` derives `data/geonames-pl-cities.tsv` from
  populated places with valid coordinates. It considers GeoNames primary names
  and the dump's real `alternatenames`; it invents no aliases. Ambiguous names
  (one normalized name at different coordinates) are omitted by the
  `city_centroid_unique` view.
- Only a station with no coordinate, `location_precision = 'UNKNOWN'`, and a
  non-empty `location_name` is geocoded. Exact and packed-DMS rows are never
  rewritten.
- The station keeps its source city in `location_name`; `CITY` means an
  area-level approximation, not an address. The UI labels it `Centroid
  miejscowości` with `Lokalizacja przybliżona — centroid miejscowości.`
- Each geocoded row gets a `station_sources` row with
  `source_dataset = geonames-pl-cities`, the pinned URL, `CC BY 4.0`, and the
  matched name/version in `raw`. The first ingest changes the row hash and
  records one `MODIFIED` station-history event. The backfill updates only live
  state (and the state-history trigger, not `station_history`); both paths are
  idempotent after the first application.
- `api-server admin backfill-city-centroids [--dry-run] [--batch-size N]`
  applies the same lookup to existing rows without touching a row that already
  has a coordinate. No-match and ambiguous cities stay `NULL`/`UNKNOWN`.
- Residual risk: ambiguous or unmatched cities remain `UNKNOWN`, and a city
  centroid is area-level, not an exact station location.

## Original decision (2026-11-04, superseded)

The following context, options, recommendation, and decision are retained as
the rationale that the reversal above replaces.

## Context

The amateur ingest keeps only callsign, city, and technical fields; applicant
names and street addresses are deliberately dropped for RODO minimisation.
Where a club row carries station `lat`/`lng`, the station is stored with
`location_precision = 'EXACT'`. Individual and device rows without coordinates
keep `location IS NULL` and `location_precision = 'UNKNOWN'`, with the source
city in `location_name`. RRL rows without coordinates follow the same rule. The
Step 3 handoff deferred geocoding until a separate geocoder/data-license
decision.

"City-only" means the source names a Polish city or locality but gives no
station coordinate. A city centroid is an area reference, not the station site.
The schema already allows `location_precision = 'CITY'`, so a future feature
would not need an enum or constraint change.

## Options

| Option | License / attribution | Accuracy | Operational cost | Privacy and reproducibility |
| --- | --- | --- | --- | --- |
| GeoNames | CC BY 4.0; attribution required | City centroid and population data; area-level only | Bulk dump can be loaded locally; no per-request geocoding | No new personal data. A versioned dump gives a stable city→centroid mapping; Polish names and aliases need validation. |
| OpenStreetMap / Nominatim | ODbL; attribution required, share-alike applies to derived databases | Place nodes/centroids; area-level only | Public instance policy forbids bulk or systematic geocoding; self-hosting means an OSM import plus update cycle | No new personal data. ODbL obligations for a derived centroid table need a license review; OSM data changes over time. |
| GUS TERYT / official registry | Official administrative identifiers; reuse terms and coordinate availability need confirmation from GUS | Best identifier stability; a centroid or boundary point may require additional GUGiK/PRNG data | No geocoding API; requires a maintained reference table | No new personal data. Versioned official identifiers are the most reproducible, but locality-to-centroid coverage must be verified. |
| Commercial geocoder (Google/Mapbox) | Vendor terms; per-request cost and storage/derived-data restrictions | City centroid; area-level only | Per-request cost and quotas; network dependency | No new personal data, but results are hard to archive reproducibly and storing derived coordinates may be restricted. |

None of these options turns a city into a station location. Every candidate
produces the same product result: an area-level point whose accuracy is limited
by the source locality, not by the geocoder.

## Recommendation

**Do not geocode. Keep `location NULL` / `UNKNOWN`.**

Reasons:

1. **Accuracy and product honesty.** A centroid on the map reads as a station
   position. It would add false precision to distance and area-based views and
   could be mistaken for an address-level fix that the source does not contain.
   The city is already available in `location_name` for search and display.
2. **License and maintenance cost.** The workable free options require
   attribution plus either a versioned dataset (GeoNames) or an ODbL
   share-alike review and a self-hosted import (Nominatim). Commercial terms
   restrict storing derived coordinates. That is a recurring data-license and
   maintenance burden for marginal analytical value.
3. **Privacy.** Geocoding a city adds no personal data, but a precise-looking
   pin can imply more location detail than the minimised record holds. Keeping
   `NULL`/`UNKNOWN` is the accurate representation.
4. **Reproducibility.** A stable result needs a pinned dataset version and an
   alias/normalisation policy. No product requirement currently justifies that
   machinery.

## If approved later

Any future approval must include all of the following guardrails:

- Store `location_precision = 'CITY'`, never `EXACT` or `PACKED_DMS`, and keep
  the source city in `location_name`.
- Do not imply a street address. Label the point as a city centroid in the UI
  and docs; do not use exact-address wording or pin styling.
- Use a versioned dataset (pinned version and checksum) with its license and
  attribution recorded in `station_sources` and the README data-source table.
- Make the city→centroid mapping stable and deterministic: normalise case and
  diacritics, keep an explicit alias table, and leave unmatched or ambiguous
  cities as `NULL`/`UNKNOWN`. Do not call a live geocoder during requests.
- Ship it as a separate migration/backfill task. Do not rewrite history or
  re-geocode rows that already have a coordinate.
- Add tests for unmatched cities, ambiguous names, the `CITY` precision label,
  and attribution.

## Decision

**Accepted risk.** City-only amateur records stay `location NULL` /
`UNKNOWN`, and no geocoder is integrated. Revisit only when a product
requirement needs city-level map coverage or area analytics *and* a data-license
review approves a specific versioned dataset. That revisit needs a new task;
it is not part of this remediation.
