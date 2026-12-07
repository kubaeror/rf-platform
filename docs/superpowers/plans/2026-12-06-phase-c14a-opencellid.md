# Phase C14a — OpenCelliD Cell Sites Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest the Poland OpenCelliD country export (MCC 260) into a source-isolated `cell_sites` table and expose an authenticated cell list, detail, and zoom-gated MVT layer with estimated-position and CC BY-SA 4.0 attribution.

**Architecture:** One `worker-runtime` adapter (`opencellid`) downloads the token-gated `file=260.csv.gz`, decompresses and parses the CSV, and batch-upserts observed cells. One API (`/api/v1/cell-sites`, detail, MVT `cell_sites`) and a default-off map layer/“Sieć komórkowa” tab serve the data. The API token lives only in Coolify runtime env as `OPENCELLID_API_KEY`.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, csv, flate2, Tokio, React/TypeScript, MapLibre.

**Status:** Tasks 1–4 are implemented on `feat/c14a-opencellid` with clean
per-task reviews; Task 5 runs the full gates, opens the PR, and documents the
merge/deploy steps. Nothing is merged or deployed from this branch. Migration
0039, schema 39, counts 49 sources / 38 workers / 38 data-status worker rows.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C14), research `/tmp/opencode/research/phase-c/c14/REPORT.md`.

## Global Constraints

- Source `OPENCELLID`, worker `opencellid`, enabled/approved; CLI `opencellid`; worker schedule `86400s`, retry `3600s`.
- CC BY-SA 4.0. Exact attribution: `Cell tower data from OpenCellID (https://opencellid.org), licensed under CC BY-SA 4.0 (https://creativecommons.org/licenses/by-sa/4.0/). Changes: coordinates retained as published; rows filtered to MCC 260 and deduplicated by radio/MCC/MNC/LAC/CID.` Show it in the API metadata, map attribution, and detail panel. ShareAlike applies to the derived cell layer.
- Token: `OPENCELLID_API_KEY` only in the `rf-opencellid-worker` app environment. Never commit, test against, log, or store the token in `fetch_cache`/`raw`. The worker URL is redacted in logs/errors.
- Download only `https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz` with the token; Poland MCC 260 only. Use ETag/Last-Modified with a redacted cache key. Max 2 file downloads/day; one run per day.
- Table `cell_sites` is source-isolated. Never write UKE `stations`/`network_sites`, C11 `broadcast_*`, C8a `amateur_*`, C12a `external_*`, or C13a `infra_atlas_probe`.
- Estimated positions: expose `range_m` and the “estimated position” caveat; never imply exact tower coordinates. Invalid coordinates keep the row with `location=NULL`.
- Schema 39; counts 49 sources / 38 workers / 38 data_status. Add category `CELLULAR` and data category `CELL_SITES`; update backend/frontend admin filters.
- Tests never call `opencellid.org`; fixtures are static gzip/CSV; CI has no token.
- One worker per source; no source key in CI.

## Review Focus

- **Token redaction:** the download URL contains the token; never log it, store it, or include it in an error/`fetch_cache.request_key`.
- **CSV shape:** columns `radio,mcc,net,area,cell,unit,lon,lat,range,samples,changeable,created,updated,averageSignal`; `net`=MNC, `area`=LAC/TAC, `cell`=CID, `unit`=PSC/PCI; timestamps Unix seconds; filter MCC 260.
- **Composite ID:** `radio:mcc:mnc:lac:cid[:unit]`; dedupe last-wins; cell IDs can be reused, so keep `first_seen`/`updated`.
- **gzip/ETag:** 2.2 MB gzip; decompress safely with a size cap; 304 skips writes; 401/429 stop until next day; 5xx retry 3×.
- **Bulk performance:** ~1.6M logical cells all-time, export lower; do not issue one SQL statement per row. Batch upsert (UNNEST/QueryBuilder) and stream/parse.
- **Snapshot guard:** require at least 25,000 valid MCC-260 rows and 50% of the current active count; otherwise quarantine and keep the last good snapshot. Mark absent rows `active=false`, never delete. (The export covers only 18 months; an observed 2024 Poland export was ~96,348 rows; the 2026-12-07 export had 107,795 rows; 38,274 were 14-column and the 13-column remainder is recovered by padding the omitted trailing `averageSignal`.)
- **Conditional requests:** ETag/Last-Modified use a redacted cache key; a 304 skips writes and refreshes freshness. A 304 still consumes one of the shared 2/day budget reservations — a conservative tradeoff documented in the adapter.
- **Map scale:** MVT only at `z >= 10`, `LIMIT` per tile, source gate enabled+approved; no global list without bbox.
- **ShareAlike/attribution:** do not strip attribution; keep the derived cell layer separate.

---

### Task 1: Migration 0039, cell_sites, seeds, schema 39, admin filters

**Files:**
- Create: `backend/migrations/0039_phase_c14a_opencellid.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 39`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/check-db-roles.sh`, tests `sources.rs`, `workers.rs`, `data_status.rs`
- Modify: backend `db/live.rs` source/worker category allowlists; frontend `useWorkers.tsx`/`useSources.tsx`
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`

**Interfaces:**
- Add `CELLULAR` to `source_catalog_category_chk` and `worker_catalog_category_chk`; add `CELL_SITES` to `worker_catalog_data_category_chk`.
- `cell_sites(id bigserial PK, source_key text FK, external_id text NOT NULL, radio text NOT NULL, mcc smallint NOT NULL, mnc smallint, lac bigint, cid bigint, pci_psc integer, location geography(Point,4326), range_m integer, samples integer, first_seen_at timestamptz, updated_at timestamptz, fetched_at timestamptz NOT NULL, active boolean NOT NULL DEFAULT true, license text NOT NULL, attribution text NOT NULL, raw jsonb NOT NULL DEFAULT '{}'::jsonb; unique(source_key, external_id); GiST(location); index(radio, mcc, mnc); index(active))`.
- Seed source `OPENCELLID`: category `CELLULAR`, license `CC BY-SA 4.0`, exact attribution, enabled/approved, `auth_mode='FREE_ACCOUNT'`, `key_free=false`, `api_key_env='OPENCELLID_API_KEY'`, terms `https://opencellid.org/downloads.php`, `DAILY`, refresh 3600 (1 h retry gate; the daily budget 2 caps attempts), daily_budget 2, stale 172800, confidence MEDIUM; privacy review estimated cell positions/no personal data/share-alike.
- Seed worker `opencellid`: `CELLULAR`/`CELL_SITES`, `BATCH_INGEST`, `HTTP_ZIP`, service/interval, endpoint `https://opencellid.org/ocid/downloads?type=mcc&file=260.csv.gz`, `86400s`, priority 50, enabled, network yes, secrets true, prefix `OPENCELLID_`, retention 730.
- Counts: sources 49, workers 38, data_status 38. No grants/`rf_live`.
- Admin filters: add CELLULAR to backend source/worker lists and frontend source/worker lists; keep source and worker lists separate.

- [x] **Step 1: Migration/table/seeds/category checks/filters.**
- [x] **Step 2: Schema/constraint/role/count/docs contracts.**
- [x] **Step 3: Fresh schema-39 check-schema/constraints/roles/counts/admin tests.**
- [x] **Step 4: Commit `feat(db): add OpenCelliD cell-site catalog`.**

---

### Task 2: OpenCelliD worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/opencellid.rs`
- Tests: `tests/opencellid.rs`, `tests/opencellid_run.rs`
- Fixtures: `tests/fixtures/c14a/cells.csv.gz` (10 schema-valid rows: GSM, UMTS with unit, LTE, NR, missing unit, invalid coords, non-260, duplicate)
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`, `Cargo.toml` (`flate2`)

**Interfaces:**
- `WorkerSource::OpenCellId` → `opencellid`, source `OPENCELLID`, CLI `opencellid`, 86400s/3600s.
- Read `OPENCELLID_API_KEY`; if missing, bail before any network request with a clear `OPENCELLID_API_KEY is not set` error. Never log the token or full URL.
- Build the token URL for `file=260.csv.gz`; use a redacted cache key (`opencellid:mcc:260`) for ETag/Last-Modified; 304/skip; 401/429 no retry until next day; 5xx 3× backoff; max gzip 16 MB; decompressed CSV cap 256 MB.
- Parse an optional exact header (the real country export is headerless; skip a matching first row, reject a header-like mismatch); filter `mcc=260`; validate radio in GSM/UMTS/LTE/NR/CDMA; composite external ID; coordinates in Poland envelope 13.0..25.0/48.5..56.5 else `location=NULL`; range/samples; created/updated Unix seconds; dedupe last-wins.
- Bulk upsert in batches (UNNEST/QueryBuilder or equivalent), set active=true/fetched_at; after complete run mark absent `active=false`; guard >=25,000 valid rows and 50% of current active; no partial writes.
- Tests: missing key, gzip/CSV, composite IDs, non-260, invalid coords, duplicates, guard, 304/401/429/5xx, no UKE/C11/C8/C12/C13 writes, no live network.

- [x] **Step 1: Parser/gzip tests RED/GREEN.**
- [x] **Step 2: DB batch upsert tests, wire source/CLI.**
- [x] **Step 3: Full worker suite, ignored DB, fmt/clippy.**
- [x] **Step 4: Commit `feat(worker): add OpenCelliD sync`.**

---

### Task 3: Cell-site API and zoom-gated MVT

**Files:**
- Create: `backend/crates/api-server/src/db/cell_sites.rs`, `routes/cell_sites.rs`, tests `cell_sites.rs`, `cell_sites_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/v1/cell-sites?bbox=minLon,minLat,maxLon,maxLat&radio=&mcc=260&mnc=&limit=5000&offset=` — bbox required; authenticated Page; source gate; factual fields + `range_m`, `samples`, `precision='estimated'`, `license`, `attribution`; no raw.
- `GET /api/v1/cell-sites/{id}` — detail; 404 unknown/disabled.
- MVT `cell_sites` at `/api/v1/map/tiles/cell_sites/{z}/{x}/{y}.mvt` — only `z >= 10`; active rows with location; source gate; `LIMIT 5000`; properties `cell_id`, `external_id`, `radio`, `mcc`, `mnc`, `lac`, `range_m`, `samples`; reject `as_of`/`category`/`source`.
- No UKE/C11/C8/C12/C13 writes; no live network.
- Tests: bbox required, radio/MNC filters, cap, detail, gate, zoom gate/empty low zoom, exact MVT properties, no raw/writes.

- [x] **Step 1: API/MVT tests RED.**
- [x] **Step 2: db/routes/models/tiles GREEN.**
- [x] **Step 3: Full api-server, ignored DB, fmt/clippy; commit `feat(api): add OpenCelliD endpoints`.**

---

### Task 4: OpenCelliD UI tab and map layer

**Files:**
- Create: `frontend/src/features/cells/CellsPage.tsx`, `cells.ts`, `useCells.ts`, tests
- Modify: `OpenDataPage.tsx`, `types/api.ts`, map config/sources/layers/MapView/LayerToggles, `stores/ui.ts`
- Modify: map/open-data tests

**Interfaces:**
- Open-data tab `Sieć komórkowa` with radio filter (GSM/UMTS/LTE/NR/CDMA), MNC filter, current map bbox (or Poland default) and pagination; empty/pending states; CC BY-SA attribution.
- Map layer `Stacje bazowe (OpenCelliD)` default off; points at z>=10; popup radio/MCC/MNC/LAC/CID/range/samples, “estimated position” caveat, external OpenCelliD link, attribution.
- No raw; null-location rows are detail-only (the bbox list cannot include them) and are never mapped.
- Tests: tab/filters/attribution/layer toggle/popup/zoom note; no live network; existing tabs/layers unchanged.

- [x] **Step 1: Tests RED.**
- [x] **Step 2: Implement GREEN.**
- [x] **Step 3: Full frontend suite/typecheck/lint/build/size; commit `feat(ui): add OpenCelliD cell layer`.**

---

### Task 5: Docs, full gates, PR, merge, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, Phase C plan/ledger.

**Interfaces:**
- Docs: CC BY-SA 4.0/ShareAlike, exact attribution, token only in the worker app environment, Poland MCC 260 export, estimated positions/range, 2 downloads/day, row counts (about 1.6M logical all-time; actual export count from first run), no UKE writes.
- Deploy: migration 0039, API/frontend, `rf-opencellid-worker` (`WORKER_SOURCE=opencellid`) with `OPENCELLID_API_KEY` in its app environment; verify first run row count/last-modified; no token in CI.
- Post-deploy: row count, radio/MNC distribution, map/list, attribution, UKE/C11/C8/C12/C13 counts unchanged.
- Full gates; PR/CI/merge/deploy.
