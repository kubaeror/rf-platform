# Phase C10a — GIOŚ Air Quality Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add Poland-wide current air-quality stations and AQI from GIOŚ (CC BY 4.0), keyless and enabled. IMGW weather/hydrology is deferred pending its CC BY-NC-ND legal review.

**Architecture:** One `worker-runtime` process (`WORKER_SOURCE=gios-air-quality`) fetches the active station list once per hourly cycle and each station's AQI endpoint, writing `env_stations` and `env_current`. A read-only environment API and map layer expose station AQI/category/sub-indices. No UKE table writes.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest, serde, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C10), research `/tmp/opencode/research/phase-c/c10/REPORT.md`.

## Global Constraints

- GIOŚ only in C10a; IMGW/Open-Meteo/Blitzortung stay deferred/rejected.
- Base `https://api.gios.gov.pl/pjp-api/v1/rest/`; keyless; CC BY 4.0; attribution `Źródło danych: GIOŚ - EKOINFONET`.
- Terms: no more than twice per hour per resource; one station-index sweep per hour. Technical API limits are higher; the courtesy limit wins.
- One worker per source; no shared multi-source process.
- Never write/merge into UKE `stations`/`network_sites`.
- Separate `env_*` tables; no station-name joins at runtime; use `(source_key, external_id)`.
- Time: source timestamps are Europe/Warsaw local without offset; convert to UTC.
- Tests never call the live network; fixtures are static.
- Schema bumps to 33; update `EXPECTED_SCHEMA_VERSION`, `check-schema.sql`, `check-constraints.sql`, counts, roles, docs, restore drill.
- Source seed: `GIOS`, category `ENVIRONMENT`, data_category `WEATHER`, enabled/approved, `FREE_NO_KEY`, refresh `3600`, daily_budget `24` cycles, stale `10800`, confidence HIGH, terms `https://powietrze.gios.gov.pl/pjp/content/terms_of_service`.
- No new secrets.

## Review Focus

- **Manual vs automatic:** manual sensors return HTTP 200 with `error_code`; never treat an error body as data. C10a uses only the station AQI endpoint, which is automatic.
- **Missing/null sub-indices:** `-1` overall index or null pollutant sub-indices must be `MISSING`, not 0.
- **Coordinates:** reject/skip `0,0` or out-of-Poland stations; keep the station row with `location=NULL`? C10a map only needs valid points; store `location` nullable and hide from map if null.
- **Rate/courtesy:** one index request per station per hour; bounded concurrency; no retry storm.
- **Partial sweep:** keep last good values; do not blank or delete stations on a failed index request.
- **Local time:** Europe/Warsaw to UTC, deterministic DST handling.
- **No live network in tests.**

---

### Task 1: Migration 0033, seeds, schema contract

**Files:**
- Create: `backend/migrations/0033_phase_c10_gios_air_quality.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 33`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`, `scripts/bootstrap-db-roles.sh`, `scripts/check-db-roles.sh`
- Modify: counts tests, `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`
- Test: fresh schema-33 scratch DB + schema/constraints/roles/counts

**Interfaces:**
- `env_stations`: `id uuid PK DEFAULT gen_random_uuid()`, `source_key text FK`, `external_id text`, `station_kind text` (`AIR_QUALITY`), `name text`, `city text`, `voivodeship text`, `location geography(Point,4326)`, `location_precision text` (`EXACT`/`UNKNOWN`), `metadata jsonb`, `first_seen_at`, `last_seen_at`, `license`, `attribution`, `raw jsonb`; unique `(source_key, external_id)`, GiST `location`, btree `(source_key, station_kind)`.
- `env_current`: `station_id uuid FK`, `variable text`, `value double precision`, `unit text`, `observed_at`, `fetched_at`, `quality text` (`OK`/`SUSPECT`/`MISSING`), `detail jsonb`, `raw jsonb`; unique `(station_id, variable)`, index `(variable, observed_at)`.
- Seed source `GIOS` with the Global Constraints values, freshness LIVE, confidence HIGH.
- Seed worker `gios-air-quality` (`GIOS`, `ENVIRONMENT`, `WEATHER`, `LIVE_POLL`, `HTTP_JSON`, service/interval, endpoint `https://api.gios.gov.pl/pjp-api/v1/rest/station/findAll?page=0&size=1000`, `3600s`, priority 60, enabled, network yes, secrets no, retention 30).
- Seed `source_freshness` LIVE.
- No explicit grants; rely on the `rf_api` loop/worker-runtime DSN pattern; no `rf_live` grant.
- Counts: sources 33, workers 22, data_status 22.

- [ ] **Step 1: Write migration/seeds.**
- [ ] **Step 2: Update schema/constraint/role/count/docs contracts.**
- [ ] **Step 3: Fresh scratch DB checks.**
- [ ] **Step 4: Commit** `feat(db): add GIOŚ air-quality source`.

---

### Task 2: GIOŚ worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/gios_air_quality.rs`
- Create tests: `tests/gios_air_quality.rs`, `tests/gios_air_quality_run.rs`
- Create fixtures: station list, index normal, index `-1`/null sub-indices, manual error body, HTTP 429/500, local-time DST edge
- Modify: `worker-runtime/src/sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::GiosAirQuality` → `gios-air-quality`, source `GIOS`, CLI `gios-air-quality`, interval `3600s`, retry `3600s`.
- `parse_stations(body) -> Vec<GiosStation>`: JSON-LD envelope/pagination; `Identyfikator stacji` as external ID, `Kod stacji`, name/city/voivodeship/address, `WGS84 φ N`/`WGS84 λ E` strings; skip/flag missing/0,0/out-of-Poland coordinates.
- `parse_index(station_id, body) -> GiosIndex`: overall `Wartość indeksu`/`Nazwa kategorii indeksu`/calc time/status/critical code; dynamic per-pollutant sub-indices (`PM10`, `PM2.5`, `NO2`, `O3`, `SO2`, `CO`, `C6H6`); `-1`/null => missing.
- Sync:
  - Fetch station list (1 request, size 1000); upsert stations; set `last_seen_at`.
  - For each station with a valid location, fetch `/aqindex/getIndex/{id}` with bounded concurrency (e.g. 4) and 10 s timeout; one attempt per station per run, no inline long sleeps.
  - Store `env_current`:`aqi` (0–5, unit `index`, detail category/critical) and `aqi_<pollutant>` sub-index variables (unit `index`, detail category). Missing values quality `MISSING`.
  - A failed station index keeps the previous current row; log/record error; if >10% of stations fail, record source error/alert but keep data.
  - Reserve budget once per run; 24 cycles/day.
  - Local times parsed as Europe/Warsaw -> UTC; reject nonexistent DST times, log.
- Tests: station pagination/coords, index normal/missing, error_code body not data, 429/500 keeps last good, partial sweep, concurrency bound, idempotent upsert, DST edge, no network.

- [ ] **Step 1: Parser tests/fixtures RED.**
- [ ] **Step 2: Parsers GREEN.**
- [ ] **Step 3: DB sync tests RED.**
- [ ] **Step 4: Sync GREEN; wire source/CLI.**
- [ ] **Step 5: Full worker suite; commit** `feat(worker): add GIOŚ air-quality sync`.

---

### Task 3: Environment API and MVT

**Files:**
- Create: `backend/crates/api-server/src/db/environment.rs`, `routes/environment.rs`
- Create tests: `tests/environment.rs`, `tests/environment_tiles.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`, `db/tiles.rs`, `routes/map.rs`

**Interfaces:**
- `GET /api/v1/environment/air-quality/summary` — station count, worst/mean AQI, as_of/stale, source metadata.
- `GET /api/v1/environment/air-quality/stations?bbox=&q=&aqi=&limit=&offset=` — station rows with current AQI/category.
- `GET /api/v1/environment/air-quality/stations/{id}` — station + all current variables/sub-indices.
- MVT `air_quality` — station points with `aqi`, `category`, `name`, `city`, `observed_at`; only non-null location; visibility gate `GIOS` enabled+approved.
- No raw exposure; unknown station 404; partial current data returns station with nulls; stable pagination by station name/id.
- Tests: gate, bbox/q/aqi filters, detail variables, missing AQI, MVT colors/properties, no raw.

- [ ] **Step 1: API tests RED.**
- [ ] **Step 2: Implement DB/routes/models GREEN.**
- [ ] **Step 3: MVT tests/implementation.**
- [ ] **Step 4: Commit** `feat(api): add GIOŚ air-quality endpoints`.

---

### Task 4: Air-quality map layer and list

**Files:**
- Create: `frontend/src/features/environment/AirQualityList.tsx` + tests, layer helpers
- Modify: map sources/layers/MapView/LayerToggles/mapConfig, open-data page/nav, types, tests, attribution

**Interfaces:**
- `air_quality` current-only MVT layer, default **off**; colors 0 green, 1 yellow-green, 2 yellow, 3 orange, 4 red, 5 purple, missing grey; popup station/city/AQI category/sub-indices/source time/attribution.
- Open-data `Jakość powietrza` list with search, AQI filter, stale badge, source link.
- Attribution exact `Źródło danych: GIOŚ - EKOINFONET` and CC BY 4.0; note processed/aggregated values.
- Tests: layer toggle/URL/colors, list filters, missing AQI, attribution, no live network.

- [ ] **Step 1: Tests RED.**
- [ ] **Step 2: Implement page/list/layer GREEN.**
- [ ] **Step 3: Full frontend gates; commit** `feat(ui): add air-quality layer`.

---

### Task 5: Docs, deploy, gates

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`, Phase C plan/ledger

**Rules:**
- Document GIOŚ CC BY 4.0/attribution, hourly courtesy limit, station/index sweep, AQI scale, no IMGW enablement.
- Deploy migration 0033, API/frontend, then `rf-gios-air-quality-worker` (`WORKER_SOURCE=gios-air-quality`). No secrets.
- Post-deploy: station count ~288, current AQI rows, map/list data, no UKE writes.
- Full gates: backend fmt/clippy/workspace, ignored DB suites, frontend tests/typecheck/lint/build, schema/constraints/roles/docs, images.

- [ ] **Step 1: Docs/restore-drill schema 33/counts.**
- [ ] **Step 2: Full gates.**
- [ ] **Step 3: Rebase, PR, CI, merge, deploy, verify.**
