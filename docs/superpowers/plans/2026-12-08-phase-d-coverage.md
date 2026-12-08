# Phase D — Coverage Analytics and Nearby Cross-Reference

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the accumulated UKE and external data into read-only coverage analytics and a station-to-external “nearby” view, without merging sources or adding new ingest.

**Architecture:** Two read-only slices. D1 adds aggregate SQL endpoints and an authenticated `/analytics` page for UKE stations/channels by band, operator, region, quality and source freshness. D2 adds a radius query from one UKE station to the existing external point layers and a “W pobliżu” panel in station details. Both reuse existing indexes and source gates; neither writes UKE tables or exposes `raw`.

**Tech Stack:** Rust, SQLx/PostGIS, Axum, React/TypeScript, Vitest/MSW, existing CSS bars (no new chart library).

**Spec:** Phase C closure (`docs/phase-c-closure.md`) and the existing station/channel schemas.

## Global Constraints

- Read-only: no new ingest, no source keys, no changes to `stations`/`network_sites`.
- Every external query joins `source_catalog` and requires `enabled=true` and `license_status='approved'`.
- Never select or return `raw`, contact fields, IPs, owner free text, `external_sites.tags`, or `amateur_nodes.location_text`.
- Radius is bounded (`100..50_000 m`) and the total nearby result is capped (`<=100`).
- Every nearby group requires a non-null point/geometry; rows without a location are excluded, never geocoded.
- No new chart dependency; use CSS bars/tables to keep the 800 KB JS budget.
- No migration for D1/D2. A saved-views slice, if approved later, gets its own migration.
- All routes are authenticated; tests use `#[sqlx::test]` and MSW, never live networks.
- UKE coverage is current-state: active stations (`status='ACTIVE'`) and active channels (`station_channels.status='ACTIVE'`).

## Review Focus

- Empty station location: return an explicit empty nearby result, not a 500.
- Source gate disabled/pending: hide the group, never leak a count.
- Large radius/limit: clamp or reject before SQL; no unbounded `ST_DWithin`.
- Region mapping: a static TERYT map, unknown stays “Nieprzypisane”, never dropped.
- Band boundaries: frequencies exactly on a boundary belong to the upper band.

---

### Task D1: Coverage aggregate API

**Files:**
- Create: `backend/crates/api-server/src/db/analytics.rs`
- Create: `backend/crates/api-server/src/routes/analytics.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs`, `routes/mod.rs`, `lib.rs`
- Test: `backend/crates/api-server/tests/analytics.rs`

**Interfaces:**
- `GET /api/v1/analytics/coverage`
- `CoverageResponse { generated_at, totals, by_source, by_band, by_operator, by_region, quality, freshness }`
- `CoverageTotals { stations, geolocated, channels, operators, sources }` — `sources` is the distinct active UKE `stations.source_type` count.
- `SourceCoverage { source, stations, geolocated, channels }` — UKE `stations.source_type` only, ungated.
- `BandCoverage { band, stations, channels }`
- `OperatorCoverage { operator, stations, channels }` — top 20 by stations; `operator="Nieprzypisane"` when `operator_id` is null.
- `RegionCoverage { teryt_code: Option<String>, name, stations, geolocated }` — 16 static voivodeships plus `teryt_code=null` for “Nieprzypisane”.
- `QualityCoverage { missing_location, missing_operator, unknown_quality, stale_sources }`
- `SourceFreshness { source, data_freshness, last_success_at, stale }` — enabled/approved sources whose `source_freshness.last_attempt_at IS NOT NULL`, i.e. an actual worker writer. Core UKE ingest sources have a seeded row with `last_attempt_at=NULL` and stay on `/admin/data-status`, not in this array.

- [ ] Add SQL aggregates over `stations`, `station_channels`, `operators`, `source_catalog`/`source_freshness`. Do **not** depend on `admin_boundaries` rows; use a static 16-entry TERYT→name map in `analytics.rs`.
- [ ] Bands: `<30 MHz HF`, `<300 MHz VHF`, `<3 GHz UHF`, `<30 GHz SHF`, else EHF; boundary belongs to the upper band. `stations` per band is `count(DISTINCT station_id)`, channels is the channel count.
- [ ] Regions: `left(teryt_code,2)` mapped through the static map; unknown/null → one “Nieprzypisane” row with `teryt_code=null`.
- [ ] `by_source` is UKE-only and ungated; `totals.sources` is its distinct `source_type` count. `freshness` is source-gated and restricted to rows with `source_freshness.last_attempt_at IS NOT NULL`; core UKE sources have a seeded row but a null attempt time and are excluded. `stale` is computed from `last_success_at` against `COALESCE(source_freshness.stale_after_secs, source_catalog.stale_after_secs)`; no success is stale. `stale_sources` counts those rows.
- [ ] Tests: empty UKE tables return zero station/channel counts and `sources=0` (seeded catalog freshness is allowed); mixed fixtures produce exact band/operator/region/source counts; pending source is absent from `freshness`; a core UKE source with a seeded `source_freshness` row but `last_attempt_at=NULL` is absent, while a worker source with an attempt is present; no `raw`; auth required; boundary values 30/300/3,000/30,000 MHz land in the upper band.
- [ ] Run `cargo test -p api-server --test analytics -- --ignored`.
- [ ] Commit.

### Task D2: Coverage page

**Files:**
- Create: `frontend/src/features/analytics/AnalyticsPage.tsx`, `analytics.ts`, `useAnalytics.tsx`, tests
- Create: `frontend/src/routes/AnalyticsPage.tsx` (thin route wrapper)
- Modify: `frontend/src/App.tsx`, shell navigation, `frontend/src/types/api.ts`
- Test: `frontend/src/features/analytics/AnalyticsPage.test.tsx`

**Interfaces:**
- `GET /api/v1/analytics/coverage` with the response above.
- Route `/analytics`; navigation label **„Pokrycie”**.
- Cards: stations, geolocated %, channels, operators, UKE sources (`totals.sources`), stale worker sources (`quality.stale_sources`).
- Tables/bars: bands, top operators, regions, source freshness.
- Empty state: „Brak danych do analizy”.

- [ ] RED tests for cards, band/operator/region/freshness tables, empty and error states, auth route.
- [ ] Implement with CSS bars (no chart library) and `formatCount`.
- [ ] Keep mobile layout readable; tables scroll horizontally.
- [ ] Run focused tests, full frontend suite, typecheck, lint, build, size.
- [ ] Commit.

### Task D3: Nearby cross-reference API

**Files:**
- Create: `backend/crates/api-server/src/db/nearby.rs`
- Create: `backend/crates/api-server/src/routes/nearby.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`
- Test: `backend/crates/api-server/tests/nearby.rs`

**Interfaces:**
- `GET /api/v1/stations/{id}/nearby?radius_m=5000&limit=50`
- `NearbyResponse { station_id, radius_m, station_location: Option<GeoPoint>, groups: Vec<NearbyGroup> }`
- `NearbyGroup { kind, source, count, truncated, items: Vec<NearbyItem> }` — `count` is the pre-cap number in that group; `truncated = count > items.len()`.
- `NearbyItem { id: String, name: Option<String>, distance_m: f64, source_url: Option<String>, license: Option<String>, attribution: Option<String>, precision: Option<String> }` — licence/attribution use `COALESCE(row.license, source_catalog.license)` and the same for attribution; `broadcast_sites` has no row columns, so the catalog value is mandatory there.

- [ ] Validate `radius_m` 100..50_000 and `limit` 1..100; unknown station 404. `limit` is the total item cap across groups.
- [ ] Station without location: 200 with `station_location=null` and no groups.
- [ ] Groups, one per source: `CELL_SITES/OPENCELLID`, `BROADCAST/UKE_DAB`, `BROADCAST/UKE_DVB`, `AMATEUR/PZK`, `AVIATION/OURAIRPORTS`, `OSM/OSM`, `MARITIME/SIPAM`, `MARITIME/EMODNET_HA`.
- [ ] Apply lifecycle filters: `cell_sites.active`, `external_airports.missing_since IS NULL`, `external_maritime_features.retired_at IS NULL`, `amateur_networks.enabled`.
- [ ] Maritime is `geometry(Geometry,4326)`: filter point/dimension-0 features. Bbox prefilter must be latitude-aware: expand longitude by `radius_m / (111_320 * cos(radians(lat)))` and latitude by `radius_m / 111_320` (use the larger value with `ST_Expand`), then exact `ST_DWithin(geom::geography, point::geography, radius_m)`. Do not use an unbounded geography cast.
- [ ] OSM is only `external_sites.source='OSM'`; do not include REPEATERBOOK or UKE_HOTSPOTS. Return `source_url=null` unless the table has a real per-item URL; never derive one from free text.
- [ ] Select no `raw`, `tags`, `location_text`, contact fields or IPs. Carry licence/attribution with the row fallback to `source_catalog`; test UKE_DAB and UKE_DVB where the row has no columns.
- [ ] Sort by distance, cap the total, tests for gates, radius, lifecycle filters, no-location, no-raw, auth and truncation.
- [ ] Run ignored DB tests and clippy.
- [ ] Commit.

### Task D4: Nearby station panel

**Files:**
- Modify: `frontend/src/features/stations/StationDetailPanel.tsx`, `useStationDetail`/types, tests
- Create: `frontend/src/features/stations/nearby.ts`, tests

**Interfaces:**
- Section **„W pobliżu”** in the station detail drawer, only when the detail is current (`asOf` is null). In historical mode show „Dane bieżące niedostępne dla snapshotu”.
- Group headers with pre-cap count and source attribution; items show name fallback (`id` when null), rounded distance, licence/attribution and a safe external link only when `source_url` is present.
- Empty: „Brak danych w promieniu …”; no-location: „Stacja nie ma współrzędnych”.

- [ ] RED tests for loading/empty/no-location/groups/distance formatting/links/error and historical mode.
- [ ] Use the existing panel components and `safeExternalUrl`; no new Sheet wrapper.
- [ ] Run focused station tests, full suite, typecheck, lint, build, size.
- [ ] Commit.

### Task D5: Docs, gates, deploy

**Files:**
- Create: `docs/phase-d-closure.md`
- Modify: `README.md`, `deploy/coolify.md`

- [ ] Document `/analytics`, `/api/v1/analytics/coverage`, `/api/v1/stations/{id}/nearby`, auth, active-only semantics, source gates and nearby truncation.
- [ ] Record that D1/D2 add no migration and no worker.
- [ ] Document the authenticated-session requirement for `/analytics`.
- [ ] Run full backend/frontend gates: `make test`, `make lint`, api DB suites, `npm test -- --run`, typecheck, lint, build, size.
- [ ] Open the PR.
- [ ] Deploy API/frontend only; verify `/ready`, authenticated `/analytics`, and one nearby request.

## Optional follow-ups (not Phase D)

- **Saved map views** (schema 40): user-scoped name + camera + filters; CRUD and a “Zapisz widok” control.
- **Ops SLO page**: reuse the worker fleet summary and source freshness; no schema.
- **Permission-gated sources**: only after written terms.
