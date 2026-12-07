# Phase C13a — RIPE Atlas Probes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest the public RIPE Atlas Poland probe directory into a small `infra_atlas_probe` table and expose a current-only probe list and map layer, with PeeringDB seeded disabled/pending.

**Architecture:** One `worker-runtime` adapter (`c13-atlas`) fetches two paginated `/api/v2/probes/?country_code=PL` pages, upserts `infra_atlas_probe`, and marks absent probes inactive. One authenticated API (`/api/infra/v1/*`) and one MVT layer (`atlas_probes`) serve probes; the frontend adds a default-off `RIPE Atlas probes` layer and an infrastructure tab. No measurements, results, PeeringDB, OpenInfraMap, TeleGeography, or OSM data.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, serde_json, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C13), research `/tmp/opencode/research/phase-c/c13/REPORT.md`.

**Status:** Implemented on `feat/c13a-atlas-probes` (migration 0038, schema 38);
the 2026-12-06 live probe had 831 probes (285 connected, 45 disconnected, 398
abandoned, 80 written off, 23 never connected; 14 connected anchors). PR and
deploy are separate maintainer actions after CI is green.

## Global Constraints

- Source `RIPE_ATLAS`, worker `c13-atlas`, enabled/approved; CLI `c13-atlas`; worker schedule `86400s`, retry `3600s`.
- RIPE Atlas terms v3.5: anonymous read, research/non-commercial use; if the platform becomes commercial, obtain prior RIPE NCC permission. Keep the non-commercial notice visible.
- Attribution: `RIPE Atlas, RIPE NCC`; terms `https://www.ripe.net/about-us/legal/ripe-atlas-service-terms-and-conditions/`.
- `PEERINGDB` seeded disabled/pending; no worker code or app in C13a. Its AUP requires prior permission, no bulk pass-on.
- No measurements, measurement results, probe results, PeeringDB IX/facilities, OSM/Geofabrik, OpenInfraMap, TeleGeography, or IX-F/IXPDB.
- Never write UKE `stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, or C12a `external_*`/maritime tables.
- Geometry EPSG:4326 Point; mark `precision='obfuscated'`; null geometry is kept in the row but never mapped. Probe coordinates are approximate; popup says “approximate location”.
- Schema 38; counts 48 sources / 37 workers / 37 data_status (one enabled Atlas worker + one disabled PeeringDB seed).
- Tests never call `atlas.ripe.net` or `www.peeringdb.com`; use checked-in fixtures or a local mock.
- One worker per source; no source keys in CI.

## Review Focus

- **Pagination:** two pages of `page_size=500`; validate `count`/`results`/`id`; abort without partial writes on any page failure.
- **Status:** connected (1), disconnected (2), abandoned (3?) — use the API `status.name`; default list connected, allow disconnected/abandoned filter.
- **Map scope:** `atlas_probes` is PL-only and intentionally renders all active statuses (connected, disconnected, abandoned) with status colours so the map is not visually empty when a probe drops; the JSON list still defaults to connected.
- **Null geometry:** keep the probe row (`active`/`last_seen_at`) but omit it from MVT and map; never fabricate coordinates.
- **Disappearance:** absent probes are marked `active=false`/last_seen, never hard-deleted.
- **Tags/prefix/ASN:** store tags JSON, ASN v4/v6, prefixes, anchor/public flags, first/last connected, uptime; `description` is never stored (owner free text could contain a name); no personal data.
- **PeeringDB:** pending seed only; no data, no layer, no worker app; key-free with `needs_secrets=false` and no secret prefix.
- **Attribution:** RIPE Atlas, RIPE NCC visible in list, popup, and sources endpoint; approximate-location note.
- **No cross-source merge:** probes are measurement vantage points, not UKE radio sites.

---

### Task 1: Migration 0038, Atlas table/seeds, schema 38 contract

**Files:**
- Create: `backend/migrations/0038_phase_c13a_atlas_probes.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 38`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/check-db-roles.sh`, tests `sources.rs`, `workers.rs`, `data_status.rs`
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`

**Interfaces:**
- `infra_atlas_probe(probe_id bigint PK, status_id smallint, status_name text, country_code char(2), asn_v4 bigint, asn_v6 bigint, is_anchor boolean, is_public boolean, description text, tags_json jsonb, prefix_v4 text, prefix_v6 text, first_connected timestamptz, last_connected timestamptz, total_uptime bigint, geom geometry(Point,4326), precision text not null default 'obfuscated', fetched_at timestamptz, last_seen_at timestamptz, active boolean not null default true)`. The `description` column is reserved and always `NULL`; the worker never stores owner free text.
- Indexes: GiST `geom`, `(status_name)`, `(active)`, `(asn_v4)`.
- Seed source `RIPE_ATLAS` (`GEOSPATIAL`, `RIPE Atlas Service Terms v3.5`, attribution, enabled, FREE_NO_KEY, approved, DAILY, refresh 3600, daily_budget 4, stale 259200, HIGH) and `PEERINGDB` (disabled/pending, AUP, daily 20, stale 604800, notes “prior permission required”).
- Seed worker `c13-atlas` (RIPE_ATLAS, GEOSPATIAL/GEOSPATIAL, FETCH_SYNC, HTTP_JSON, service/interval, endpoint, `86400s`, priority 50, enabled, network yes, secrets no, retention 3650) and `c13-peeringdb` (disabled, key-free, `needs_secrets=false`, no secret prefix).
- Counts: sources 48, workers 37, data_status 37. No new category; use existing `GEOSPATIAL`. No grants/`rf_live`.
- Docs/restore-drill/check contracts.

- [ ] **Step 1: Migration/table/seeds/contracts.**
- [ ] **Step 2: Fresh schema-38 check-schema/constraints/roles/counts.**
- [ ] **Step 3: Commit `feat(db): add Atlas probe catalog`.**

---

### Task 2: RIPE Atlas worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/atlas.rs`
- Tests: `tests/atlas.rs`, `tests/atlas_run.rs`
- Fixtures: `tests/fixtures/c13/atlas/probes-pl-page1.json`, `probes-pl-page2.json`, `probes-429.json`, `probes-schema-drift.json`
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::Atlas` → `c13-atlas`, source `RIPE_ATLAS`, CLI `c13-atlas`, interval 86400s, retry 3600s.
- Fetch `https://atlas.ripe.net/api/v2/probes/?country_code=PL&page_size=500` page 1 and `&page=2`; UA `rf-platform-atlas/0.1`; validate `count`, `results`, each `id`; require at least 500 results; 30 s timeout; 3 retries on 429/5xx with backoff; no partial writes.
- Parse: `id`, `status.id/name`, `geometry` Point (may be null), `country_code`, `asn_v4/v6`, `is_anchor`, `is_public`, `tags[].name/slug`, `prefix_v4/v6`, `first_connected`, `last_connected`, `total_uptime`; never parse/store `description` or address fields.
- Upsert by `probe_id`, set `fetched_at`, `last_seen_at`, `active=true`, `precision='obfuscated'`; after a complete run mark absent probes `active=false` (no delete). Null geometry stays null; never fabricate/derive coordinates.
- Guard: require 500+ results and 50% of current; abort on short/empty/schema drift.
- Tests: pagination 831 (500+331), connected/disconnected/abandoned/never connected/written off, null geometry kept, disappearance inactive, idempotence, 429/5xx no partial, no UKE/C11/C8/C12 writes.

- [ ] **Step 1: Parser tests RED/GREEN.**
- [ ] **Step 2: DB sync tests, wire source/CLI.**
- [ ] **Step 3: Full worker suite, ignored DB, fmt/clippy.**
- [ ] **Step 4: Commit `feat(worker): add RIPE Atlas probes`.**

---

### Task 3: Atlas API and MVT

**Files:**
- Create: `backend/crates/api-server/src/db/infra.rs`, `routes/infra.rs`, tests `infra.rs`, `infra_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/infra/v1/sources` — Atlas enabled/approved with licence/attribution/terms/last sync/stale; PeeringDB listed pending/disabled (no data).
- `GET /api/infra/v1/probes?status=connected|disconnected|abandoned|all&country=PL&bbox=&q=&limit=&offset=` — Page of probes (default connected, country PL); fields id, status, ASN, anchor/public, tags, prefixes, first/last connected, uptime, lat/lon, precision, source/licence/attribution.
- MVT `atlas_probes` at `/api/v1/map/tiles/atlas_probes/{z}/{x}/{y}.mvt` — active PL probes with non-null geometry; intentionally renders all statuses (connected/disconnected/abandoned) with `status` for colouring, while the JSON list stays connected-by-default; source gate RIPE_ATLAS enabled+approved; current-only; reject `as_of`/`category`; properties `probe_id`, `status`, `asn_v4`, `is_anchor`, `country_code`, `first_connected`, `last_connected`, `total_uptime`, `tags` (timestamps/uptime as text, NULL/omitted when absent; tags comma-joined with blank-name→slug fallback).
- No raw; no UKE/C11/C8/C12 writes; no live network.

- [ ] **Step 1: API/MVT tests RED.**
- [ ] **Step 2: db/routes/models/tiles GREEN.**
- [ ] **Step 3: Full api-server, ignored DB, fmt/clippy; commit `feat(api): add Atlas probe endpoints`.**

---

### Task 4: Atlas UI tab and map layer

**Files:**
- Create: `frontend/src/features/atlas/AtlasPage.tsx`, `atlas.ts`, `useAtlas.ts`, tests
- Modify: `OpenDataPage.tsx`, `types/api.ts`, map config/sources/layers/MapView/LayerToggles, `stores/ui.ts`
- Modify: map/open-data tests

**Interfaces:**
- Open-data tab `Infrastruktura sieci` with Atlas probes table: ID, status, ASN, anchor, tags, first/last connected, approximate location; filters status (connected default), search, pagination.
- Map layer `RIPE Atlas probes` default off; circle color by status; popup ID/status/ASN/tags/anchor/country/first-last/uptime/external Atlas link, reading the enriched MVT fields (`country_code`, `first_connected`, `last_connected`, `total_uptime`; absent values hidden); “approximate location” note; attribution `RIPE Atlas, RIPE NCC`.
- PeeringDB pending note only; no layer/data.
- Tests: tab/table/filters/attribution/layer toggle/popup/default off; no live network; existing tabs/layers unchanged.

- [ ] **Step 1: Tests RED.**
- [ ] **Step 2: Implement GREEN.**
- [ ] **Step 3: Full frontend suite, typecheck/lint/build/size; commit `feat(ui): add Atlas probe layer`.**

---

### Task 5: Docs, full gates, PR, merge, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, Phase C plan/ledger.

**Interfaces:**
- Docs: RIPE Atlas terms/non-commercial notice, attribution, probes only (no measurements), obfuscated geometry, PeeringDB disabled/pending, counts 48/37/37.
- Deploy: migration 0038, API/frontend, `rf-c13-atlas-worker`; no PeeringDB app.
- Post-deploy: about 831 probe records / 285 connected / 45 disconnected / 14 connected anchors (pin the actual snapshot in the report); map/list; UKE/C11/C8/C12 counts unchanged.
- Full gates; PR/CI/merge/deploy.
