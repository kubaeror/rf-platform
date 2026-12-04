# Phase C9a — NOAA SWPC Space Weather Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the first space-weather/HF-propagation release from NOAA SWPC: Kp, solar wind/IMF, X-ray, proton flux, R/S/G scales, alerts, F10.7/solar cycle, and the numeric D-RAP HAF grid.

**Architecture:** One `worker-runtime` process (`WORKER_SOURCE=noaa-swpc`) polls `services.swpc.noaa.gov` with per-product due times, parses into append-only observations plus scales/alerts/grid snapshots, and exposes a read-only propagation API and dashboard. NOAA SWPC is public domain, so the source is enabled and approved.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL, reqwest, serde, Tokio, React/TypeScript, MapLibre.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (C9), research `/tmp/opencode/research/phase-c/c9/REPORT.md`.

## Global Constraints

- NOAA SWPC only in C9a: `https://services.swpc.noaa.gov/`, no key, public domain.
- Do not write or merge into UKE `stations`/`network_sites`.
- Time series and snapshots stay in `space_weather_*` tables; D-RAP is an overlay, not a station source.
- Never mix observed, estimated, predicted, preliminary, or definitive rows without a `quality`/`kind` label. Never overwrite an observed row with a forecast.
- Timestamps are UTC; upstream `time_tag` values often omit `Z`.
- One worker per source; no shared multi-source process.
- Tests never call the live network; fixtures are static.
- Schema bumps to 32; update `EXPECTED_SCHEMA_VERSION`, `check-schema.sql`, `check-constraints.sql`, counts, roles, docs, restore drill.
- Source seed: `NOAA_SWPC`, `enabled=true`, `license_status='approved'`, `auth_mode='FREE_NO_KEY'`, `refresh_interval_secs=300`, `daily_budget=350`, `stale_after_secs=1800`, terms `https://www.weather.gov/disclaimer`.
- Attribution: `Space weather data: NOAA Space Weather Prediction Center (SWPC), public domain.` No NOAA/NWS logo or implied endorsement.
- D-RAP label: **Highest Affected Frequency (HAF) for 1 dB vertical absorption, MHz** — not absorption dB.

## Review Focus

- **Endpoints moved:** SWPC reorganized products during research (`solar-wind/plasma-7-day.json` is 404). Pin current URLs; a 404/schema change must fail loudly, not write empty data.
- **Units/ranges:** Kp 0–9; wind 0–3000 km/s; density 0–1000 cm^-3; Bt/Bz −200..200 nT; X-ray >0; proton ≥0; HAF 0–100 MHz; grid length rows×cols.
- **Mixed Kp products:** 1-minute estimated Kp and 3-hour official Kp must stay separate rows and labels.
- **Partial failure:** keep the last good snapshot; expose per-product `stale`/`as_of`; do not blank the dashboard.
- **D-RAP grid order:** row 0 = 89°N, row 89 = 89°S; longitude −178..178 step 4; 90×90; Poland bbox summary computed at ingest.
- **No live network in tests.**

---

### Task 1: Migration 0032, seeds, schema contract

**Files:**
- Create: `backend/migrations/0032_phase_c9_space_weather.sql`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 32`)
- Modify: `scripts/check-schema.sql`, `scripts/check-constraints.sql`
- Modify: `scripts/bootstrap-db-roles.sh`, `scripts/check-db-roles.sh`
- Modify: counts tests, `README.md`, `deploy/coolify.md`, `docs/runbooks/restore-drill.md`
- Test: fresh schema-32 scratch DB + `check-schema`/`check-constraints` + counts/roles

**Interfaces:**
- Tables:
  - `space_weather_observations`: id, source_key FK, product, component default `''`, valid_at, value, unit, quality default `observed`, issued_at, fetched_at, raw jsonb; unique `(source_key, product, component, valid_at)`; indexes `(product, valid_at desc)`, `(source_key, valid_at desc)`.
  - `space_weather_scales`: id, source_key, valid_on date, issued_at, lead_day smallint, r_scale/s_text/r_minor_prob/r_major_prob, s_scale/s_text/s_prob, g_scale/g_text, fetched_at; unique `(source_key, valid_on, lead_day)`.
  - `space_weather_alerts`: id, source_key, product_id, issue_datetime, message_code, serial_number, message, fetched_at; unique `(source_key, product_id, issue_datetime)`.
  - `space_weather_grids`: id, source_key, product, valid_at, issued_at, lat_min/lat_max/lon_min/lon_max, lat_step/lon_step, rows, cols, grid_order, values real[], unit, quality, bbox_max, bbox_mean, fetched_at, raw_sha256; unique `(source_key, product, valid_at)`; checks for bounds, rows>0, cols>0, `array_length(values,1)=rows*cols`.
  - `space_weather_feed_state`: source_key, product, last_success_at, last_attempt_at, last_valid_at, last_error, expected_interval_secs, stale_after_secs; PK `(source_key, product)`.
- Seed source `NOAA_SWPC` with the Global Constraints values, category `SPACE_WEATHER`, freshness `LIVE`, confidence `HIGH`.
- Seed worker `noaa-swpc-worker` (`NOAA_SWPC`, `SPACE_WEATHER`, `PROPAGATION`, `LIVE_POLL`/`FETCH_SYNC`, `HTTP_JSON`, service/interval, endpoint `https://services.swpc.noaa.gov/`, `300s`, priority 70, enabled, `needs_network=true`, `needs_secrets=false`, retention 365).
- Seed `source_freshness` LIVE.
- Grants: no explicit migration grants; rely on the `rf_api` loop and established worker-runtime DSN pattern.
- Counts: sources 32, workers 21, data_status 21.

- [ ] **Step 1: Write migration and seeds.**
- [ ] **Step 2: Update schema/constraint/role/count/docs contracts.**
- [ ] **Step 3: Apply to a fresh scratch DB and run checks.**
- [ ] **Step 4: Commit** `feat(db): add NOAA SWPC space weather source`.

---

### Task 2: NOAA SWPC worker and parsers

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/noaa_swpc.rs`
- Create tests: `tests/noaa_swpc.rs`, `tests/noaa_swpc_run.rs`
- Create fixtures from `/tmp/opencode/research/phase-c/c9/sample_*.json`, `sample_drap_frequencies.txt`
- Modify: `worker-runtime/src/sources/mod.rs`, `run.rs`, `main.rs`

**Interfaces:**
- `WorkerSource::NoaaSwpc` → worker `noaa-swpc-worker`, source `NOAA_SWPC`, CLI `noaa-swpc`, interval `300s`, retry `300s`.
- Parsers:
  - `parse_kp_3h`, `parse_kp_1m`, `parse_kp_forecast`, `parse_scales`, `parse_alerts`
  - `parse_wind_1m`, `parse_mag_1m`, `parse_xrays_1d`, `parse_protons_1d`
  - `parse_f107_30d`, `parse_solar_cycle`, `parse_dst`
  - `parse_drap_haf(text) -> DrapGrid` (90×90, lat 89..-89, lon -178..178)
- Product map and due times:
  - Fast (every 300 s): Kp 1m, scales, alerts, solar-wind summaries, F10.7 summary, X-ray latest/flares, D-RAP text.
  - Medium (900 s): Kp 3h, Kp forecast, X-ray 1-day, proton 1-day.
  - Slow (3600 s): wind 1m, mag 1m.
  - Daily (86400 s): F10.7 30-day, solar cycle, Dst.
- Use `space_weather_feed_state` + `fetch_cache` to decide due products; one budget reservation per run.
- HTTP: gzip, ETag/If-None-Match, 30 s connect/60 s total, 8 MiB cap, UA `rf-platform-noaa-swpc/0.1`; 304 = skip; 404/schema change = fail the product (record state), keep last good; 429/5xx backoff.
- Upserts are idempotent (`ON CONFLICT`), transactional per product. Store X-ray `component` energy bands; protons `>=1/>=5/>=10/... MeV`; D-RAP summaries `component='poland_bbox'`.
- Backfill: 7 days Kp 3h, 30 days F10.7, 1 day X-ray/proton, 24 h wind/mag, full solar-cycle file.
- Tests: parser shapes/units/ranges, D-RAP 90×90 and grid order, 304, 404, 429/5xx no blank, idempotent re-fetch, due-time gating, disabled/pending refusal (defensive).

- [ ] **Step 1: Write parser fixtures/tests; run RED.**
- [ ] **Step 2: Implement parsers; GREEN.**
- [ ] **Step 3: Write DB sync/due/backfill tests; RED.**
- [ ] **Step 4: Implement sync; GREEN.**
- [ ] **Step 5: Wire source/CLI/cadence; run full worker suite; commit** `feat(worker): add NOAA SWPC space weather`.

---

### Task 3: Propagation API

**Files:**
- Create: `backend/crates/api-server/src/db/propagation.rs`, `routes/propagation.rs`
- Create tests: `tests/propagation.rs`
- Modify: `db/mod.rs`, `routes/mod.rs`, `lib.rs`, `models.rs`

**Interfaces:**
- `GET /api/v1/propagation/summary` — current cards with `as_of`, `stale`, `source_key`: Kp estimated + 3h, G/R/S scales, wind speed/density/Bt/Bz, X-ray class/flux, ≥10 MeV proton, D-RAP Poland max/mean, F10.7, latest alerts.
- `GET /api/v1/propagation/observations?product=&hours=168&limit=` — time series.
- `GET /api/v1/propagation/alerts?limit=20`.
- `GET /api/v1/propagation/drap?lat=&lon=` — nearest HAF + Poland summary.
- `GET /api/v1/propagation/drap/grid?bbox=&step=` — clipped/downsampled GeoJSON cells, max 2,000 features.
- `GET /api/v1/propagation/sources` — source/licence/attribution/freshness metadata.
- Partial data: missing products return `null`/empty with `stale` flags, not 500.
- Tests: summary with complete/partial data, series filters, nearest-cell math, grid clipping/downsampling, stale flag, auth/no-network.

- [ ] **Step 1: Write API tests; RED.**
- [ ] **Step 2: Implement DB/routes/models; GREEN.**
- [ ] **Step 3: Commit** `feat(api): add NOAA SWPC propagation endpoints`.

---

### Task 4: Propagation dashboard and D-RAP map layer

**Files:**
- Create: `frontend/src/features/propagation/*` (cards, charts, D-RAP layer, page)
- Modify: map sources/layers/MapView/LayerToggles/mapConfig, routing/open-data nav, types, tests, attribution

**Interfaces:**
- Route/page `Propagacja` (or an open-data tab) with cards:
  - HF conditions hero: Kp/G, X-ray/R, ≥10 MeV proton/S, D-RAP Poland HAF.
  - Geomagnetic Kp gauge + 72 h sparkline, official vs estimated labels.
  - Solar wind speed/density/Bt/Bz + 24 h trends; southward Bz highlighted.
  - X-ray class/flux + R scale; proton ≥10 MeV + S scale.
  - D-RAP Poland max/mean + map layer; legend “HAF for 1 dB absorption (MHz)”.
  - F10.7/solar cycle and latest alerts.
- Map layer `drap_haf` from `/api/v1/propagation/drap/grid`, default **off**, color scale 0 transparent / 3–5 yellow / 5–7 orange / 7–10 red / 10–15 magenta / 15+ purple; tooltip HAF MHz, lat/lon, valid time.
- Every card shows `as_of` and a stale badge; attribution line.
- Tests: card rendering complete/partial, stale badge, D-RAP layer toggle/URL/colors, no live network.

- [ ] **Step 1: Write tests; RED.**
- [ ] **Step 2: Implement cards/page/layer; GREEN.**
- [ ] **Step 3: Run frontend tests/typecheck/lint/build; commit** `feat(ui): add propagation dashboard`.

---

### Task 5: Docs, deploy, gates

**Files:**
- Modify: `README.md`, `deploy/coolify.md`, `.env.example` only if needed,
  `docs/runbooks/restore-drill.md`, Phase C plan/ledger

**Rules:**
- Document source, attribution, public-domain status, product cadence, D-RAP label, moved-endpoint runbook.
- Deploy migration 0032, then API/frontend, then `rf-noaa-swpc-worker`
  (`WORKER_SOURCE=noaa-swpc`) from the worker-runtime image. No secrets.
- Post-deploy: summary returns current cards; D-RAP grid and Poland summary populate; no UKE table writes.
- Full gates: backend fmt/clippy/workspace, ignored DB suites, frontend tests/typecheck/lint/build, schema/constraints/roles/docs, images.

- [ ] **Step 1: Docs/env/restore-drill schema 32/counts.**
- [ ] **Step 2: Full gates.**
- [ ] **Step 3: Rebase, PR, green CI, merge, deploy, verify.**
