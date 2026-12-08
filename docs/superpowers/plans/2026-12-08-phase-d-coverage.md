# Phase D — Coverage Analytics and Nearby Cross-Reference

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Turn the accumulated UKE and external data into read-only coverage analytics and a station-to-external “nearby” view, without merging sources or adding new ingest.

**Architecture:** Two read-only slices. D1 adds aggregate SQL endpoints and an authenticated `/analytics` page for UKE stations/channels by band, operator, region and quality. D2 adds a radius query from one UKE station to the existing external point layers and a “W pobliżu” panel in station details. Both reuse the existing source gates, indexes and provenance; neither writes UKE tables or exposes `raw`.

**Tech Stack:** Rust, SQLx/PostGIS, Axum, React/TypeScript, Vitest/MSW, MapLibre (link-out only), existing CSS bars (no new chart library).

**Spec:** Phase C closure (`docs/phase-c-closure.md`) and the existing station/channel schemas.

## Global Constraints

- Read-only: no new ingest, no source keys, no changes to `stations`/`network_sites`.
- Every external query joins `source_catalog` and requires `enabled=true` and `license_status='approved'`.
- Never select or return `raw`, contact fields, IPs, or owner free text.
- Radius is bounded (`100..50_000 m`) and result count is capped (`<=100`).
- No new chart dependency; use CSS bars/tables to keep the 800 KB JS budget.
- No migration for D1/D2. A saved-views slice, if approved later, gets its own migration.
- All routes are authenticated; tests use `#[sqlx::test]` and MSW, never live networks.

## Review Focus

- Empty station location: return an explicit empty nearby result, not a 500.
- Source gate disabled/pending: hide the group, never leak a count.
- Large radius/limit: clamp or reject before SQL; no unbounded `ST_DWithin`.
- Region mapping: a missing/unknown TERYT stays “Nieprzypisane”, not dropped.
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
- `CoverageResponse { generated_at, totals, by_source, by_band, by_operator, by_region, quality }`
- `CoverageTotals { stations, geolocated, channels, operators, sources }`
- `SourceCoverage { source, stations, geolocated, channels }`
- `BandCoverage { band, stations, channels }`
- `OperatorCoverage { operator, stations, channels }`
- `RegionCoverage { teryt_code, name, stations, geolocated }`
- `QualityCoverage { missing_location, missing_operator, unknown_quality, stale_sources }`

- [ ] Add SQL aggregates over `stations`, `station_channels`, `operators`, `admin_boundaries`, `source_catalog`/`source_freshness`.
- [ ] Bands: `<30 MHz HF`, `<300 MHz VHF`, `<1 GHz UHF`, `<3 GHz SHF`, else EHF; boundary belongs to the upper band.
- [ ] Regions: group by the first two TERYT digits and join `admin_boundaries` level 1; unknown stays `Nieprzypisane`.
- [ ] `stale_sources` counts enabled/approved sources whose freshness is stale.
- [ ] Tests: empty DB returns zeros; mixed fixtures produce exact counts; source gates hide pending sources; no `raw` in JSON; auth required.
- [ ] Run `cargo test -p api-server --test analytics -- --ignored`.
- [ ] Commit.

### Task D2: Coverage page

**Files:**
- Create: `frontend/src/features/analytics/AnalyticsPage.tsx`, `analytics.ts`, `useAnalytics.tsx`, tests
- Modify: `frontend/src/App.tsx`, shell navigation, `frontend/src/types/api.ts`
- Test: `frontend/src/features/analytics/AnalyticsPage.test.tsx`

**Interfaces:**
- `GET /api/v1/analytics/coverage` with the response above.
- Route `/analytics`; navigation label **„Pokrycie”**.
- Cards: stations, geolocated %, channels, operators, sources, stale sources.
- Tables/bars: top bands, top operators, regions, source freshness.
- Empty state: „Brak danych do analizy”.

- [ ] RED tests for cards, band/operator/region tables, empty and error states, auth route.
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
- `NearbyGroup { kind, source, count, items: Vec<NearbyItem> }`
- `NearbyItem { id, name, distance_m, source_url: Option<String> }`

- [ ] Validate `radius_m` 100..50_000 and `limit` 1..100; unknown station 404.
- [ ] Station without location: 200 with `station_location=null` and no groups.
- [ ] Groups: `CELL_SITES` (OpenCelliD), `BROADCAST` (DAB/DVB sites), `AMATEUR` (PZK/AllStar/M17), `AVIATION` (OurAirports), `OSM` (external sites), `MARITIME` (point features only).
- [ ] Every group joins `source_catalog` enabled/approved; no `raw`/contact fields.
- [ ] Sort by distance, cap each group and total; tests for gates, radius, no-location, no-raw, auth.
- [ ] Run ignored DB tests and clippy.
- [ ] Commit.

### Task D4: Nearby station panel

**Files:**
- Modify: `frontend/src/features/stations/StationDetailPanel.tsx`, `useStationDetail`/types, tests
- Create: `frontend/src/features/stations/nearby.ts`, tests

**Interfaces:**
- Section **„W pobliżu”** in the station detail drawer.
- Group headers with counts and source attribution; items show name/distance and a safe external link when present.
- Empty: „Brak danych w promieniu …”; no-location: „Stacja nie ma współrzędnych”.

- [ ] RED tests for loading/empty/no-location/groups/distance formatting/links.
- [ ] Implement with the existing Sheet/table components.
- [ ] Run focused station tests, full suite, typecheck, lint, build, size.
- [ ] Commit.

### Task D5: Docs, gates, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/phase-c-closure.md`

- [ ] Document `/analytics`, `/api/v1/analytics/coverage`, `/api/v1/stations/{id}/nearby`, auth and source-gate rules.
- [ ] Record that D1/D2 add no migration and no worker.
- [ ] Run full backend/frontend gates and open the PR.
- [ ] Deploy API/frontend only; verify `/ready`, `/analytics`, and a nearby request.

## Optional follow-ups (not Phase D)

- **Saved map views** (schema 40): user-scoped name + camera + filters; CRUD and a “Zapisz widok” control.
- **Ops SLO page**: reuse the worker fleet summary and source freshness; no schema.
- **Permission-gated sources**: only after written terms.
