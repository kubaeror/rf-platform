# Phase C8a — Amateur Networks Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add a Poland-first amateur-network catalog: PZK repeater map, BrandMeister talkgroups, AllStar nodes, and M17 reflectors, with DVRef seeded but disabled until a licensed callsign is provided.

**Architecture:** New `amateur_*` tables separate from UKE `stations`/`network_sites` and C11 `broadcast_*`. Four `worker-runtime` adapters write the catalog; one authenticated API service exposes summary/networks/talkgroups/nodes/reflectors; one MVT layer maps PZK repeater sites; the frontend adds a `Sieci amatorskie` tab and a default-off map layer. BrandMeister devices stay in the existing live-worker layer; C8a adds talkgroups only.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, csv/serde_json, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C8), research `/tmp/opencode/research/phase-c/c8/REPORT.md`.

## Global Constraints

- Sources: `PZK` (private/non-commercial conditional), `BRANDMEISTER_TALKGROUPS`, `ALLSTAR` (CC BY-SA 4.0), `M17` (CC BY 4.0), `DVREF` (CC BY 4.0, disabled/pending callsign).
- PZK is enabled only because this deployment is private/non-commercial/MIT; no public bulk export and no monetisation. If the deployment becomes public, disable PZK and remove its map layer until written permission.
- DVRef requires `DVREF_CALLSIGN` and `DVREF_CONTACT`; never invent a callsign. Seed it disabled and do not deploy a DVRef app in C8a.
- No writes to UKE `stations`, `station_channels`, `station_sources`, `station_history`, `network_sites`, or C11 `broadcast_*`.
- Privacy: no owner names, emails, postal addresses, or IPs. AllStar `gennodes.php` is never fetched; AllMon only. PZK stores public repeater metadata; opt-outs are checked before every upsert.
- BrandMeister devices remain in the existing live-worker layer; C8a adds talkgroups only, never duplicates hotspots or devices.
- Schema 36; counts 40 sources / 29 workers / 29 data_status.
- Cadences: PZK daily, BrandMeister talkgroups weekly, AllStar 6 h, M17 daily, DVRef 6 h (disabled). Fetch-budget retry 1 h for enabled sources.
- One worker per source; tests never call the live network; no source keys in CI.
- Exact attribution: PZK `Dane: przemienniki.net / PZK`; BrandMeister `Dane: BrandMeister`; AllStar `Dane: AllStarLink (CC BY-SA 4.0)`; M17 `M17 Project hostfiles (CC BY 4.0); data provided by DVRef`; DVRef `Reflector data provided by DVRef`.

## Review Focus

- **PZK foreign/mislabeled rows:** `country='pl'` is not sufficient (e.g. `DB0FBG` at 50.88,13.33). Require the Poland bbox and a Polish callsign prefix; drop the point or the row consistently.
- **PZK masks:** decode `mode` and `status` bitmasks; do not trust `mode_txt` alone. Map 4=FM, 32=D-STAR, 256=ATV, 1024=DMR, 2048=P25, 4096=C4FM, 8192=TETRA, 16384=M17; status 1=on_air, 2=off_air, 4=unknown, 8=testing, 16=building, 32=planned.
- **PZK frequencies:** store integer Hz; `offset_hz = rx - tx` signed; never derive from band labels.
- **AllStar privacy:** never parse `gennodes.php`; no IPs; filter to Polish callsign prefixes before storing.
- **BrandMeister shape:** `/v2/talkgroup` is a JSON object map `{tgid: name}`, not an array; 1,851 keys; guard against a truncated map.
- **M17 licence:** require `_metadata.license` containing CC BY 4.0 and the attribution; 234 reflectors, 3 PL.
- **DVRef:** no callsign means no request, no worker deploy, no data; the network row may be listed as pending.
- **Source gates:** disabled/pending sources return no data; PZK is the only new map layer; UKE/C11 counts unchanged.

---

### Task 1: Migration 0036, amateur tables/seeds, schema 36 contract

**Files:**
- Create: `backend/migrations/0036_phase_c8a_amateur_networks.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 36`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/check-db-roles.sh`, tests `sources.rs`, `workers.rs`, `data_status.rs`
- Modify: `backend/crates/api-server/src/db/live.rs` worker/source category allowlists
- Modify: `frontend/src/features/admin/workers/useWorkers.tsx`, `frontend/src/features/admin/sources/useSources.tsx`
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`

**Interfaces:**
- Add `AMATEUR` to `source_catalog_category_chk`, `worker_catalog_category_chk`, and `worker_catalog_data_category_chk`.
- Tables:
  - `amateur_networks(network_id text PK, name, mode, operator, homepage, source_key FK, license, attribution, auth_mode, enabled, metadata jsonb, first_seen, last_seen, fetched_at)`.
  - `amateur_talkgroups(id bigserial, network_id FK, tgid int, name, description, country_code, language, timeslot, bridge, source_key, external_id, fetched_at, raw jsonb; unique(network_id, tgid))`.
  - `amateur_nodes(id bigserial, network_id FK, external_id text, callsign, name, modes text[], freq_hz bigint, offset_hz bigint, color_code smallint, ran smallint, nac smallint, location geography(Point,4326), location_text, country_code, status, last_seen_at, source_key, license, attribution, confidence, fetched_at, raw jsonb; unique(network_id, external_id); GiST location)`.
  - `amateur_reflectors(id bigserial, network_id FK, external_id text, designator, name, modules text[], host, port, country_code, sponsor, last_verified_at, source_key, license, attribution, fetched_at, raw jsonb; unique(network_id, external_id))`.
  - `amateur_optouts(network_id, external_id, reason, created_at; unique(network_id, external_id))`.
- Seed networks: `PZK` (enabled), `BRANDMEISTER` (enabled), `ALLSTAR` (enabled), `M17` (enabled), `DVREF` (disabled).
- Seed sources with the exact licences/attributions above; `PZK` enabled/approved with `privacy_review` stating private/non-commercial only; `DVREF` disabled, `key_free=false`, `auth_mode='FREE_APPROVAL'`, `api_key_env='DVREF_CALLSIGN'`.
- Seed workers: `pzk-repeaters` (86400s, retry budget 3600, daily 2, stale 604800), `brandmeister-talkgroups` (604800s, daily 2, stale 2592000), `allstar-nodes` (21600s, daily 4, stale 86400), `m17-reflectors` (86400s, daily 2, stale 172800), `dvref-ysf` (21600s, daily 4, stale 86400, enabled=false, needs_secrets=true, prefix `DVREF_`).
- Counts: sources 40, workers 29, data_status 29. No `rf_live` grants; `rf_api` loop/worker DSN; no writes to UKE/C11 tables.

- [ ] **Step 1: Write migration 0036, checks, seeds, and admin category allowlists.**
- [ ] **Step 2: Update schema/constraint/role/count/docs contracts.**
- [ ] **Step 3: Verify on a fresh schema-36 DB: check-schema, check-constraints, role bootstrap/check, counts tests.**
- [ ] **Step 4: Commit `feat(db): add amateur network catalog`.**

---

### Task 2: PZK repeater worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/pzk.rs`
- Create tests: `tests/pzk.rs`, `tests/pzk_run.rs`
- Create fixture: `tests/fixtures/c8a/pzk_rpts.json` (5 rows: PL DMR, PL D-STAR+C4FM, DE, null fields, foreign callsign with `country=pl`)
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::Pzk` → worker `pzk-repeaters`, source `PZK`, CLI `pzk-repeaters`, interval 86400s, retry 3600s.
- Fetch `https://przemienniki.net/export/rpts.json` with UA `rf-platform-pzk/0.1`; require `generated`, `repeaters`, `masks`.
- Parse only `deleted=="0"`, `visible=="1"`, Poland bbox `(14.0,48.9,24.3,55.0)`, and callsign prefix `SP|SQ|SR|SN|SO|HF|3Z`; drop foreign/mislabeled rows.
- `external_id = id`; `callsign = qra`; `name = qth`; `location_text = qth`; `country_code='PL'`; `status` from mask; `modes` from mask; `freq_hz = qrg_tx*1e6`; `offset_hz = (qrg_rx-qrg_tx)*1e6`; `last_seen_at = updated_at`.
- Upsert `amateur_networks` PZK and `amateur_nodes`; check `amateur_optouts`; no prune unless a complete snapshot of at least 500 PL rows and 50% of current; abort on short/empty.
- Tests: masks, bbox/prefix, frequencies/offset, opt-out, idempotence, prune guard, no UKE/C11 writes.

- [ ] **Step 1: Parser tests RED, then parser GREEN.**
- [ ] **Step 2: DB sync tests RED/GREEN; wire source/CLI.**
- [ ] **Step 3: Full worker suite, ignored DB suite, fmt/clippy.**
- [ ] **Step 4: Commit `feat(worker): add PZK repeater sync`.**

---

### Task 3: BrandMeister talkgroup worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/brandmeister_talkgroups.rs`
- Create tests: `tests/brandmeister_talkgroups.rs`, `tests/brandmeister_talkgroups_run.rs`
- Fixture: `tests/fixtures/c8a/brandmeister_talkgroups.json` (5 keys incl. `260`, blank name, duplicate)
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::BrandmeisterTalkgroups` → worker `brandmeister-talkgroups`, source `BRANDMEISTER_TALKGROUPS`, CLI `brandmeister-talkgroups`, interval 604800s, retry 3600s.
- Fetch `https://api.brandmeister.network/v2/talkgroup`; parse the JSON object map `{tgid: name}`; validate at least 1,000 keys; skip blank names; upsert `amateur_talkgroups` network `BRANDMEISTER`.
- `external_id = tgid`, `country_code` null, `raw={"name":...}`; no devices/hotspots; no coords.
- Tests: object map, 260/2600, blank/duplicate, count guard, idempotence, gate, no live network.

- [ ] **Step 1: Parser tests RED/GREEN.**
- [ ] **Step 2: DB sync tests, wire source/CLI, full suite.**
- [ ] **Step 3: Commit `feat(worker): add BrandMeister talkgroups`.**

---

### Task 4: AllStar and M17 workers

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/allstar.rs`, `m17.rs`
- Create tests: `tests/allstar.rs`, `tests/allstar_run.rs`, `tests/m17.rs`, `tests/m17_run.rs`
- Fixtures: `tests/fixtures/c8a/allstar_allmon.txt` (10 lines, 2 PL, 1 malformed, 1 empty), `m17_hosts.json` (3 reflectors, 1 PL, one missing ipv4, one no modules)
- Modify: `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::Allstar` → `allstar-nodes`, source `ALLSTAR`, CLI `allstar-nodes`, interval 21600s, retry 3600s.
- Parse `node|callsign|description|location`; filter Polish callsign prefixes; store `amateur_nodes` network `ALLSTAR`, `external_id=node`, `callsign`, `name=description`, `location_text=location`, `country_code='PL'`, `modes=['AllStar']`, no location. Never fetch `gennodes.php`.
- `WorkerSource::M17` → `m17-reflectors`, source `M17`, CLI `m17-reflectors`, interval 86400s, retry 3600s.
- Parse `_metadata` + `reflectors`; require CC BY 4.0 metadata/attribution; store all 234 reflectors in `amateur_reflectors` network `M17`, `external_id=designator`, `host=dns` only (raw IPv4 is never stored), `port`, `modules`, `country_code`, `sponsor`, `last_verified_at`; no coords.
- Tests: pipe parsing/prefix filter/no IPs, M17 metadata/licence, missing fields, idempotence, count guards.

- [ ] **Step 1: AllStar tests/worker GREEN.**
- [ ] **Step 2: M17 tests/worker GREEN.**
- [ ] **Step 3: Full worker suite, fmt/clippy.**
- [ ] **Step 4: Commit `feat(worker): add AllStar and M17 directories`.**

---

### Task 5: Amateur API and MVT

**Files:**
- Create: `backend/crates/api-server/src/db/amateur.rs`, `routes/amateur.rs`, tests `amateur.rs`, `amateur_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/v1/amateur/summary` — counts per network/mode, last success, licence/attribution, stale.
- `GET /api/v1/amateur/networks` — catalog with source/licence/attribution/enabled and node/talkgroup/reflector counts.
- `GET /api/v1/amateur/talkgroups?network=&q=&limit=&offset=` — BrandMeister talkgroups, stable sort `(network_id, tgid)`.
- `GET /api/v1/amateur/nodes?network=&mode=&bbox=&q=&status=&country=PL` — PZK/AllStar nodes; default PL; bbox only for geolocated rows.
- `GET /api/v1/amateur/nodes/{network}/{external_id}` — detail with provenance.
- `GET /api/v1/amateur/reflectors?network=&q=&country=PL` — M17; DVRef pending not returned.
- MVT `amateur_nodes` — PZK only, current, PZK gate enabled+approved; properties `node_id`, `callsign`, `name`, `modes`, `status`, `freq_hz`, `offset_hz`; default off; reject `as_of`/`category`.
- No `raw`; no public export; no UKE/C11 tables.
- Tests: gates (PZK approved, DVRef disabled), summary, networks, talkgroups, nodes/filters/bbox, detail 404, MVT, no raw, no writes.

- [ ] **Step 1: API tests RED.**
- [ ] **Step 2: db/routes/models GREEN.**
- [ ] **Step 3: MVT tests/implementation.**
- [ ] **Step 4: Full api-server, ignored DB suite, fmt/clippy; commit `feat(api): add amateur network endpoints`.**

---

### Task 6: Amateur UI, map layer, and admin filters

**Files:**
- Create: `frontend/src/features/amateur/AmateurPage.tsx`, `amateur.ts`, `useAmateur.ts`, tests
- Modify: `OpenDataPage.tsx`, `types/api.ts`, map config/sources/layers/MapView/LayerToggles, `stores/ui.ts`, admin worker/source filters
- Modify: `frontend/src/features/map/map.test.tsx`, `open-data.test.tsx`, admin tests

**Interfaces:**
- Tab `Sieci amatorskie` with segmented control `Talkgrupy` / `Węzły` / `Reflektory`.
- Filters: network, mode, country (default PL), status, text search; pagination 50.
- Map layer `amateur_nodes` (PZK) default off, labelled `Repeatery społecznościowe`; colors by mode/status; popup callsign, network, modes, TX/RX, offset, status, location, updated_at, attribution.
- Tables: talkgroups (network, TGID, name), nodes (callsign, network, modes, TX/RX, location, status), reflectors (designator, name, modules, country, sponsor, last verified).
- Exact attribution per source; `Dane: przemienniki.net / PZK`, `Dane: BrandMeister`, `Dane: AllStarLink (CC BY-SA 4.0)`, `M17 Project hostfiles (CC BY 4.0); data provided by DVRef`.
- Admin category `AMATEUR` in worker and source filters.
- Tests: tab/filters/tables/attribution, layer toggle/URL/colors/popup, DVRef absent/pending, no live network.

- [ ] **Step 1: Tests RED.**
- [ ] **Step 2: Implement GREEN; keep existing tabs/layers unchanged.**
- [ ] **Step 3: Full frontend suite, typecheck, lint, build, size; commit `feat(ui): add amateur networks tab and PZK layer`.**

---

### Task 7: Docs, full gates, PR, merge, deploy

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, Phase C plan/ledger.

**Interfaces:**
- Docs: source/licence/attribution, PZK private/non-commercial condition, DVRef callsign gate, PZK bbox/prefix, masks, AllStar no IPs, BrandMeister talkgroups only, counts.
- Deploy: migration 0036, API/frontend, `rf-pzk-repeaters-worker`, `rf-brandmeister-talkgroups-worker`, `rf-allstar-nodes-worker`, `rf-m17-reflectors-worker`; no DVRef app.
- Post-deploy: PZK ~646 nodes, BrandMeister 1,851 talkgroups, AllStar 66 nodes, M17 234 reflectors/3 PL; UKE/C11 counts unchanged; DVRef absent.
- Full gates; PR/CI/merge; deploy migration/API/frontend/workers.
