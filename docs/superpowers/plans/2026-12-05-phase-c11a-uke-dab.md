# Phase C11a — UKE DAB+ Permits Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest the official UKE DAB+ permit snapshot (dane.gov.pl dataset 723) into separate `broadcast_*` tables and expose a current DAB network/multiplex/site/transmitter map and list.

**Status:** Complete — migration 0034/schema 34; worker, API, UI, docs, and gates verified 2026-12-05. PR #69; CI green. Merge/deploy left to the maintainer.

**Architecture:** One `worker-runtime` process (`WORKER_SOURCE=uke-dab`) discovers the latest DAB ZIP through the dane.gov.pl JSON:API, downloads it, parses `pozwolenia_dab_r` and `_h` CSVs (CP1250), merges current/valid decisions, and upserts `broadcast_*`. DVB is C11b, not this plan.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, zip, csv, encoding_rs, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C11), research `/tmp/opencode/research/phase-c/c11/REPORT.md`.

## Global Constraints

- Source `UKE_DAB`, worker `uke-dab-worker`, `enabled=true`, `license_status='approved'`, CC BY 4.0.
- Attribution: `Źródło danych: Urząd Komunikacji Elektronicznej (UKE) — Wykazy pozwoleń radiowych dla stacji radiofonicznych pracujących w służbie radiodyfuzyjnej (DAB+), CC BY 4.0; dane przetworzone przez RF Platform.`
- Never write `stations`, `station_channels`, `station_sources`, `station_history`, `network_sites`.
- Use `identyfikator` as stable site ID; merge `_r` and `_h`; `Uchylenie` is a revocation, not a transmitter.
- Do not infer EId/SId/ONID/NID/TSID/LCN or RDS PI; leave official IDs null.
- CP1250 CSV; dates `DD.MM.YYYY`; DMS coordinates; frequency decimal comma.
- One worker; monthly cadence; tests never call the live network.
- Schema 34; counts 34 sources / 23 workers / 23 data_status.
- DAB only; DVB/P25/RDS/EmiMaps/KRRiT automation out of scope.

## Review Focus

- **`_R` alone is incomplete:** MUXRL Warszawa regular permit exists only in `_H`; merge and select by validity/decision, not raw `_r` count.
- **Revocations:** `Uchylenie` must revoke the target decision, never create a current transmitter.
- **Duplicate rows:** regular + experimental both kept with flags; duplicate decision numbers with different antenna/ERP kept as separate rows.
- **Coordinates:** parse DMS exactly; reject/skip invalid; never fabricate.
- **No UKE writes:** tests assert regulatory table counts unchanged.
- **No inferred IDs:** EId/SId/TSID etc. stay null.

---

### Task 1: Migration 0034, seeds, schema contract

**Files:**
- Create: `backend/migrations/0034_phase_c11_uke_dab.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 34`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, role scripts, counts tests, README/deploy/restore-drill
- Test: fresh schema-34 DB + schema/constraints/roles/counts

**Interfaces:**
- `broadcast_networks`: bigserial id, source_key FK, network_key text, label, standard (`DAB`), operator, scope, is_experimental, first_seen/last_seen, raw jsonb; unique `(source_key, network_key)`.
- `broadcast_multiplexes`: id, network_id FK, source_key, mux_key, block_or_channel, frequency_hz bigint, bandwidth_hz int default 1536000, region_label, official_ensemble_id int null, official_network_id/transport_stream_id int null, valid_from/valid_to date, status, first/last seen, raw; unique `(source_key, mux_key)`.
- `broadcast_sites`: id, source_key, external_id, name, location geography(Point,4326), voivodeship, city, address, site_type, height_amsl_m numeric, first/last seen, raw; unique `(source_key, external_id)`, GiST location.
- `broadcast_transmitters`: id, multiplex_id FK, site_id FK, source_key, decision_number, decision_date date, permit_status, is_experimental, is_current, erp_watts numeric, erp_dbw numeric, antenna_height_agl_m, site_height_amsl_m, polarization, antenna_type, antenna_configuration, radiation_pattern jsonb, system, valid_from/valid_to date, row_hash char(64), first/last seen, raw; unique `(source_key, row_hash)` and an index `(site_id, multiplex_id)`.
- `broadcast_transmitter_history`: id, transmitter_id FK, observed_at, decision_number/date, valid_from/to, permit_status, erp_watts, antenna_height_agl_m, polarization, radiation_pattern, row_hash, raw; unique `(transmitter_id, row_hash)`.
- Seed source `UKE_DAB` (category `EXTERNAL_STATIC`, data freshness `MONTHLY`, refresh 86400 so failures retry daily, daily budget 4, stale 5184000, confidence HIGH, terms `https://dane.gov.pl/pl/dataset/723`, CC BY 4.0, attribution above).
- Seed worker `uke-dab-worker` (UKE_DAB, `BROADCAST`, `BROADCAST`, `FETCH_SYNC`, `HTTP_ZIP`, `service`/`interval`, endpoint resources API, `2592000s`, priority 50, enabled, network yes, secrets no, retention 3650).
- Seed `source_freshness` (`UKE_DAB`, `MONTHLY`).
- No explicit grants; `rf_api` loop/worker DSN pattern; no `rf_live`.
- Counts: sources 34, workers 23, data_status 23.

- [x] Step 1: migration/seeds.
- [x] Step 2: schema/constraint/role/count/docs contracts.
- [x] Step 3: fresh schema-34 checks.
- [x] Step 4: commit `feat(db): add UKE DAB+ broadcast source`.

---

### Task 2: UKE DAB worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_dab.rs`
- Create tests: `tests/uke_dab.rs`, `tests/uke_dab_run.rs`
- Create fixtures: DAB ZIP with `_r`/`_h` CSVs from research; invalid DMS; revocation; duplicate/experimental rows
- Modify: `worker-runtime/Cargo.toml` (encoding_rs), `sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::UkeDab` → `uke-dab-worker`, source `UKE_DAB`, CLI `uke-dab`, interval 2592000s/retry 86400s.
- Discovery: GET `https://api.dane.gov.pl/1.4/datasets/723/resources?per_page=100`; choose newest resource with title `Wykazy pozwoleń radiowych...` and `format=zip` by `created`; download `file_url`; ZIP entries `pozwolenia_dab_r_*.csv` and `_h`.
- Parser: CP1250 → UTF-8; semicolon CSV; `pole;` legend column; exact headers from research. Parse `Identyfikator`, `Nazwa stacji`, `Lokalizacja stacji`, `Województwo`, DMS lat/lon, frequency (decimal comma), ERP kW/dBW, antenna height, polarization, radiation pattern (36 values), decision/validity dates, `Uchylenie`.
- Merge `_r` + `_h`: active decisions by validity; `Uchylenie` revokes target; keep regular+experimental; keep distinct antenna rows; latest active regular decision preferred.
- Upsert networks/multiplexes/sites/transmitters; history only when `row_hash` changes; no delete on incomplete snapshot; if DAB files missing/row count drops >50%, abort before writes.
- Attribution/licence on every row; no inferred EId/SId.
- Tests: CP1250 decode, DMS, merge/revocation, experimental, duplicates, history, 304/404/429, no UKE writes.

- [x] Step 1: parser fixtures/tests RED.
- [x] Step 2: parser GREEN.
- [x] Step 3: DB sync/merge tests RED.
- [x] Step 4: sync GREEN; wire source/CLI.
- [x] Step 5: full worker suite; commit `feat(worker): add UKE DAB+ sync`.

---

### Task 3: Broadcast API and MVT

**Files:**
- Create: `api-server/src/db/broadcast.rs`, `routes/broadcast.rs`, tests `broadcast.rs`, `broadcast_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/v1/broadcast/dab/summary` — network/multiplex/site/transmitter counts, as_of/stale, source/licence.
- `GET /api/v1/broadcast/dab/networks` — networks with multiplex count/site count.
- `GET /api/v1/broadcast/dab/networks/{key}` — network + multiplex layers + transmitters.
- `GET /api/v1/broadcast/dab/sites?bbox=&q=&voivodeship=&network=` — site list/detail.
- MVT `broadcast_sites` — site points, `dab_site`/network/block/erp properties; default off; source gate `UKE_DAB` enabled+approved.
- No raw; current transmitters only for map; history only in detail if needed.
- Tests: gate, filters, summary, detail, MVT, no UKE writes.

- [x] Step 1: API tests RED.
- [x] Step 2: DB/routes/models GREEN.
- [x] Step 3: MVT.
- [x] Step 4: commit `feat(api): add UKE DAB+ broadcast endpoints`.

---

### Task 4: DAB map layer and list

**Files:**
- Create: `frontend/src/features/broadcast/DabList.tsx` + helpers/tests
- Modify: map sources/layers/MapView/LayerToggles/mapConfig, open-data nav/types/tests

**Interfaces:**
- `broadcast_sites` current-only layer, default **off**; circle colors by network/scope (national/regional/local/experimental); popup site, network, block/channel, frequency, ERP, polarization, valid dates, attribution.
- Open-data `Radiofonia DAB+` list with filters (voivodeship, network, scope) and stale badge.
- Attribution exact from Global Constraints; label "dane przetworzone".
- Tests: toggle/URL/colors/popup/list/filters, no live network.

- [x] Step 1: tests RED.
- [x] Step 2: implement GREEN.
- [x] Step 3: full frontend gates; commit `feat(ui): add DAB+ broadcast layer`.

---

### Task 5: Docs, deploy, gates

**Files:** README, deploy/coolify, restore-drill, Phase C plan/ledger.

- Document source/licence/attribution, `_r`+`_h` merge, no inferred IDs, monthly cadence, no EmiMaps/RDS.
- Deploy migration 0034, API/frontend, `rf-uke-dab-worker` (`WORKER_SOURCE=uke-dab`). No secrets.
- Post-deploy: ~99 sites / 17 networks; map/list data; UKE table counts unchanged.
- Full gates; rebase/PR/CI/merge/deploy.

- [x] Step 1: docs/restore-drill schema 34, source/licence/attribution, merge/cadence, out-of-scope sources.
- [x] Step 2: full backend and frontend gates; fresh schema-34 schema/constraints/roles checks.
- [x] Step 3: commit, push, PR #69, green CI; merge/deploy left to the maintainer.

## Post-merge follow-ups (2026-12-05 final review)

- `summary.as_of` is the ingest time, not the UKE snapshot date. Persist `data_date`/`created` in a snapshot row (or label the field as ingest time) before treating it as source freshness.
- `transmitter_row_hash` does not cover `polarization`, `radiation_pattern`, `antenna_type`, `permit_status`, or `frequency_hz`, so those changes update in place without a history row. Harden the hash in the shared C11b engine and add a change test.
- `broadcast_sites.city` currently duplicates the station name. Parse a locality from `Lokalizacja stacji` or leave it null.
- The DAB scope filter is client-side and capped at 200 sites; add a server-side `scope` filter if the dataset grows beyond that.
- Revocation fallback remains inferred when no exact decision number exists; documented and acceptable for the UKE source.
