# Phase D Closure Report

**Date:** 2026-12-09
**Schema:** 40 on this release (Phase D itself adds no migration)
**Status:** implemented, reviewed, merged (`ef167d0`) and deployed; no migration, no worker, no new ingest.

Phase D adds two read-only slices on top of the Phase C data: current-state
UKE coverage analytics and a station-to-external “nearby” cross-reference.
Neither slice merges sources, writes UKE tables, adds a source key, or exposes
`raw`, `tags`, `location_text`, contact fields, or IPs.

## Delivered

### D1 — Coverage analytics API

- `GET /api/v1/analytics/coverage` (`backend/crates/api-server/src/routes/analytics.rs`,
  aggregates in `src/db/analytics.rs`).
- Authenticated like every other non-public route.
- Current-state only: active stations (`stations.status = 'ACTIVE'`) and active
  channels (`station_channels.status = 'ACTIVE'`) under an active station.
- Response: `generated_at`, `totals`, `by_source`, `by_band`, `by_operator`,
  `by_region`, `quality`, and `freshness`.
- Bands use the upper-bound rule: `<30 MHz` HF, `<300 MHz` VHF, `<3 GHz` UHF,
  `<30 GHz` SHF, otherwise EHF; values exactly on a boundary go to the upper
  band.
- Regions are a static 16-entry TERYT voivodeship map plus a final
  “Nieprzypisane” row for null or unknown codes. `admin_boundaries` is not
  required.
- `by_source` is UKE `stations.source_type` only and ungated;
  `totals.sources` is its distinct active source-type count. `by_operator` is
  the top 20 by active stations, with “Nieprzypisane” for a null operator.
- `freshness` is limited to enabled, licence-approved sources whose
  `source_freshness.last_attempt_at IS NOT NULL`, i.e. an actual worker writer.
  The seeded core UKE sources have a null attempt time and stay on
  `/admin/data-status`; pending/disabled sources never appear.
- Staleness uses `COALESCE(source_freshness.stale_after_secs,
  source_catalog.stale_after_secs, 2592000)`; no success is stale.
  `quality.stale_sources` counts those same rows.

### D2 — Coverage page

- `/analytics` in the authenticated SPA, navigation label **„Pokrycie”**.
- Cards: active stations, geolocated percentage, channels, operators, UKE
  source types, and stale worker sources.
- CSS-bar/table sections for bands, top operators, regions, and source
  freshness. No chart library and no map chunk growth.
- Empty state is driven by `totals.stations === 0` (not the always-present
  region rows): **„Brak danych do analizy”**. Tables scroll horizontally on
  mobile; the page remains readable in a narrow drawer layout.
- Failed requests show a retryable `Nie udało się pobrać analizy pokrycia`.

### D3 — Nearby cross-reference API

- `GET /api/v1/stations/{id}/nearby?radius_m=5000&limit=50`
  (`src/routes/nearby.rs`, queries in `src/db/nearby.rs`).
- Authenticated and current-only. `radius_m` is bounded to `100..=50_000`,
  `limit` to `1..=100` total items across groups, and any `as_of` is a `400`.
- Unknown station: `404`. Station without a coordinate: explicit `200` with
  `station_location: null` and no groups.
- Groups, in fixed order: CELL_SITES/OPENCELLID, BROADCAST/UKE_DAB,
  BROADCAST/UKE_DVB, AMATEUR/PZK, AVIATION/OURAIRPORTS, OSM/OSM,
  MARITIME/SIPAM, MARITIME/EMODNET_HA.
- Every external query joins `source_catalog` and requires `enabled` plus
  `license_status = 'approved'`. A disabled or pending source contributes no
  group and no count.
- Lifecycle filters: `cell_sites.active`, `external_airports.missing_since IS
  NULL`, `external_maritime_features.retired_at IS NULL`, enabled amateur
  networks, and a `NOT EXISTS` PZK opt-out check. Broadcast sites require a
  current transmitter joined through multiplex/network; DVB additionally
  requires `standard <> '5G_BROADCAST'`. OSM is only
  `external_sites.source = 'OSM'`; REPEATERBOOK and UKE_HOTSPOTS are excluded.
- Maritime geometry uses a latitude-aware `ST_Expand` prefilter:
  longitude expansion is `radius_m / (111_320 * cos(lat))`, latitude is
  `radius_m / 111_320`, and the larger value feeds the symmetric `ST_Expand`.
  Only point/dimension-0 features then take the exact geography
  `ST_DWithin`; there is no unbounded geography cast over all geometries.
- Each per-source query is SQL-capped with `count(*) OVER()` and
  `ORDER BY distance LIMIT $limit`. `count` stays the pre-cap group total,
  `truncated = count > items.len()`, and zero-count groups are omitted.
- OpenCelliD items carry `precision = "estimated"`, `range_m`, and `samples`.
  Licence/attribution use the row value with a `source_catalog` fallback; the
  broadcast tables have no row columns, so the catalog value is mandatory
  there. `source_url` is null unless the table stores a real URL.
- Never selected or returned: `raw`, `tags`, `location_text`, contact fields,
  or IPs.

### D4 — Nearby station panel

- Section **„W pobliżu”** in the station detail drawer for current data.
- Historical mode shows **„Dane bieżące niedostępne dla migawki”** and does
  not issue a nearby request.
- Group headers show the pre-cap count and group licence/attribution; truncated
  groups show “Pokazano X z Y”. Items use the id when the name is null, a
  rounded distance, row/catalog licence and attribution, the OpenCelliD
  estimated-position caveat plus range/samples, and a link only for a safe
  `source_url`.
- Empty radius: **„Brak danych w promieniu …”**. Missing station coordinate:
  **„Stacja nie ma współrzędnych”**. Fetch failure is retryable.

## Review and merge record

- Three plan reviews and one whole-branch implementation review. The final
  review found **no critical defects** and marked the branch ready to merge.
- Review follow-ups are non-blocking: analytics aggregates are seven separate
  queries (no repeatable-read transaction), a few extra edge tests
  (dense-group per-query cap, top-20 tie, UserMenu link), docs wording for the
  SPA redirect, and composite nearby IDs for same-ID rows across sources.
- PR **#100** merged to `ef167d0` on 2026-12-09; CI was green (test, frontend,
  lighthouse, migrations, backup-restore, docker, e2e, audit,
  dependency-review).
- Deployed `rf-api` and `rf-frontend` at
  `sha-ef167d0a76e0e40fd08fceda8ada24728f397bf8`. `/ready` is 200, the
  authenticated `/analytics` route serves the SPA, and
  `/api/v1/analytics/coverage` returns 401 without a session.

## Data and licensing notes

- Phase D adds **no migration** and **no worker**. The current release schema
  is 40 after the C14b `0040_bts_category.sql` migration; the Phase D tables,
  indexes, source gates, and GRANT matrix are unchanged.
- PZK nearby inherits the PZK private/non-commercial exception. The deployment
  must disable PZK (and remove its layer) if it becomes public or commercial,
  until written permission is recorded.
- OpenCelliD remains CC BY-SA 4.0 with the estimated-position caveat and
  ShareAlike on the derived layer. SIPAM/EMODnet remain CC BY 3.0 PL / CC BY
  4.0 with their existing attribution and “not for navigation” bathymetry
  warning elsewhere in the UI.
- `/analytics` and `/nearby` require an authenticated session; both answer
  `401` without one.

## Gates

Run from the repository root with the local PostGIS/Redis services (the
isolated implementation worktree was removed after merge):

```bash
export CARGO_TARGET_DIR=/home/ubuntu/.cache/phase-d-target
export DATABASE_URL=postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform
export REDIS_URL=redis://127.0.0.1:6379

(cd backend && cargo fmt --all --check)
(cd backend && cargo clippy -p api-server --all-targets -- -D warnings)
(cd backend && cargo test -p api-server)
(cd backend && cargo test -p api-server --test analytics -- --ignored)
(cd backend && cargo test -p api-server --test nearby -- --ignored)
(cd backend && cargo test -p api-server --test stations_api -- --ignored)

cd frontend
npm test -- --run
npm run typecheck
npm run lint
npm run build
npm run size
```

Results: backend analytics 4, nearby 7 and stations_api 11 ignored tests;
api-server lib 91; workspace tests and clippy clean. Frontend 44 files / 698
tests, typecheck, lint, build and size pass (760.1/800 KB total; map chunk
295.9/500 KB). The implementation report remains in the SDD ledger for the
merged branch.

## Deployment

Phase D changes only the API and frontend. `rf-api` and `rf-frontend` were
deployed at `sha-ef167d0`; there is no migration job to rerun and no worker to
create or restart. `/ready` returns 200. After login, `/analytics` and a current
station’s “W pobliżu” section are the live checks; the exact post-deploy
commands live in [`deploy/coolify.md`](../deploy/coolify.md#post-deploy-checks).
The production data smoke is still an operator checklist item; CI and local
gates cover the code paths.

## Deferred (not Phase D)

- Saved map views (would need their own migration).
- Ops SLO page.
- Permission-gated sources only after written terms.
