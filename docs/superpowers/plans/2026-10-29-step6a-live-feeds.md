# Step 6a — Live Feeds Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ingest BrandMeister, FM Poland, SondeHub, and a curated WebSDR list; expose them through authenticated JSON/MVT endpoints; render live layers and a Live panel; show worker and receiver status in admin.

**Architecture:** A new `live-workers` binary owns four independent source tasks and writes source-specific tables plus `worker_heartbeats`. The API adds read-only live JSON/MVT endpoints and admin worker/WebSDR endpoints. The frontend adds live map layers, a Live panel, and two admin pages, all lazy-loaded and live-only.

**Tech Stack:** Rust 1.99.1, Axum 0.8.9, SQLx 0.9.0, PostgreSQL 18 + PostGIS 3.6, reqwest, rumqttc; React 19, TypeScript 5.9, TanStack Query, MapLibre 6, Vitest, Playwright.

**Spec:** `docs/superpowers/specs/2026-10-29-step6-live-watchdog-design.md`

## Global Constraints

- All routes except `/health`, `/ready`, and `POST /api/v1/auth/login` require auth; admin routes require the `admin` role. Unsafe methods require CSRF.
- One origin; relative `/api/v1` URLs; no CORS. JSON responses are `no-store`; live MVT is `private, max-age=30`.
- Live data is live-only. `as_of` is rejected on live endpoints with 400; live layers and the Live panel are hidden while `as_of` is set.
- BrandMeister poll interval is at least 15 minutes. FM Poland is 10 minutes. SondeHub uses the MQTT stream; never poll `/sondes/telemetry`. WebSDR checks run every 5 minutes.
- Never scrape websdr.org or KiwiSDR directories. The WebSDR list is admin-curated.
- Never expose `raw` JSON, webhook URLs, bot tokens, or file hashes in API responses or logs.
- WebSDR URLs are http/https only; reject loopback/private/link-local/multicast at creation and on every redirect/DNS resolution unless `WEBSDR_ALLOW_PRIVATE=true` (dev only).
- All new UI copy is Polish. Desktop/tablet first; dark theme; existing performance budgets: entry <180 KB, map <500 KB, CSS <60 KB, total JS <700 KB gzip.
- Manual Coolify deploys only; no auto-deploy, webhooks, or previews. Workers have no public domain.
- No new frontend dependency is required. Backend additions are `reqwest` and `rumqttc` only.
- Keep the existing station/channel tables untouched; live repeaters never enter `stations`.

## Review Focus

1. **Source cadence and rate limits.** A worker must not hammer a source: BM ≥15 min, FM Poland 10 min, SondeHub stream only (no telemetry REST), WebSDR 5 min. Pinned by `config_defaults_match_source_limits` and `sondehub_uses_the_presigned_stream_not_telemetry`.
2. **Live/historical separation.** With `as_of` set, live layers and the Live panel must disappear and show the "Dane live są dostępne tylko dla teraz." state. Pinned by `live_layers_are_hidden_in_historical_mode`.
3. **No raw or secret leakage.** Live JSON must not contain `raw`; admin WebSDR responses must not contain credentials. Pinned by `live_responses_omit_raw_payloads` and `admin_web_sdr_responses_omit_internal_fields`.
4. **SSRF through WebSDR URLs.** A public URL that redirects to `127.0.0.1`/`10.x`/`169.254.169.254` must be rejected. Pinned by `websdr_guard_rejects_private_and_loopback_targets` and `websdr_guard_rechecks_redirect_hops`.
5. **Stale repeaters.** A successful poll that omits a repeater must mark it offline once, not leave it online forever and not alert on every poll. Pinned by `reconcile_marks_absent_repeaters_offline_once`.

---

## File Structure

```
backend/migrations/0008_live.sql
backend/crates/live-workers/
  Cargo.toml
  src/main.rs
  src/lib.rs
  src/cli.rs
  src/config.rs
  src/context.rs
  src/heartbeat.rs
  src/db.rs
  src/sources/mod.rs
  src/sources/brandmeister.rs
  src/sources/fm_poland.rs
  src/sources/sondehub.rs
  src/sources/web_sdr.rs
  src/sources/fixtures/brandmeister.json
  src/sources/fixtures/fm_poland.json
  src/sources/fixtures/sondehub_message.json
backend/crates/api-server/src/db/live.rs
backend/crates/api-server/src/routes/live.rs
backend/crates/api-server/src/routes/live_admin.rs
backend/crates/api-server/tests/live.rs
backend/crates/api-server/tests/live_tiles.rs
backend/Dockerfile.live-workers
frontend/src/features/live/
  useLive.tsx
  LivePanel.tsx
  LiveRepeaterList.tsx
  LiveSondeList.tsx
  WebSdrList.tsx
  LiveDetailPopover.tsx
  live.test.tsx
frontend/src/features/admin/workers/
  useWorkers.tsx
  WorkersPage.tsx
  workers.test.tsx
frontend/src/features/admin/web-sdrs/
  useWebSdrs.tsx
  WebSdrsPage.tsx
  WebSdrDialog.tsx
  web-sdrs.test.tsx
frontend/src/routes/AdminWorkersPage.tsx
frontend/src/routes/AdminWebSdrsPage.tsx
frontend/e2e/live.spec.ts
```

Modified: `backend/crates/live-workers/Cargo.toml`, `backend/crates/api-server/src/{lib.rs,models.rs,routes/mod.rs,db/mod.rs,db/tiles.rs,routes/map.rs}`, `frontend/src/{App.tsx,types/api.ts,stores/ui.ts,features/shell/SidePanel.tsx,features/shell/UserMenu.tsx,features/map/{mapConfig.ts,mapSources.ts,mapLayers.ts,MapView.tsx,LayerToggles.tsx},routes/MapPage.tsx}`, `Makefile`, `.github/workflows/ci.yml`, `README.md`, `deploy/coolify.md`, `scripts/check-schema.sql`, `scripts/check-docs.sh`, `scripts/frontend-e2e.sh`, `.env.example`.

---

### Task 1: Live schema

**Files:**
- Create: `backend/migrations/0008_live.sql`
- Modify: `scripts/check-schema.sql`
- Test: `scripts/check-schema.sql`

**Interfaces:**
- Produces tables `live_repeaters`, `live_repeater_history`, `live_sondes`, `sonde_positions`, `web_sdr_receivers`, `web_sdr_checks`, `worker_heartbeats`.

- [ ] **Step 1: Write the migration**

Create `backend/migrations/0008_live.sql` with the exact columns, constraints, indexes, and `set_updated_at()` triggers from the design's “Data model” section. Required named constraints:

```sql
live_repeaters_source_type_chk CHECK (source_type IN ('BRANDMEISTER','FM_POLAND'))
live_repeaters_kind_chk CHECK (repeater_kind IN ('REPEATER','HOTSPOT','NODE','VOIP','UNKNOWN'))
live_repeaters_status_chk CHECK (status IN ('ONLINE','OFFLINE','UNKNOWN'))
live_repeaters_source_uq UNIQUE (source_type, source_id)
live_sondes_status_chk CHECK (status IN ('ACTIVE','LANDED','UNKNOWN'))
sonde_positions_serial_time_uq UNIQUE (serial, observed_at)
web_sdr_receivers_status_chk CHECK (status IN ('ONLINE','OFFLINE','UNKNOWN'))
web_sdr_receivers_source_chk CHECK (source IN ('MANUAL','KIWISDR'))
web_sdr_receivers_url_uq UNIQUE (url)
web_sdr_receivers_url_chk CHECK (url ~ '^https?://')
worker_heartbeats_status_chk CHECK (status IN ('RUNNING','OK','DEGRADED','FAILED','UNKNOWN'))
```

Use `geography(Point,4326)` for `live_repeaters.location`, `live_sondes.latest_position`, `sonde_positions.location`, and `web_sdr_receivers.location`. Add GiST indexes on those columns and btree indexes on `source_type`, `status`, `freq_tx_hz`, `last_seen_at`, `frequency_hz`, `is_active`, and `checked_at`. Add `set_updated_at` triggers for the four tables that have `updated_at`.

- [ ] **Step 2: Apply the migration twice**

Run:

```bash
cd backend && sqlx migrate run && sqlx migrate run
```

Expected: the first run applies `0008_live.sql`; the second reports no pending migrations.

- [ ] **Step 3: Extend the schema check**

Add assertions to `scripts/check-schema.sql` for the seven table names, the key columns (`live_repeaters.source_type`, `live_repeaters.location`, `live_sondes.serial`, `sonde_positions.observed_at`, `web_sdr_receivers.url`, `worker_heartbeats.worker`), every named constraint above, the GiST indexes, and the `*_set_updated_at` triggers. Follow the existing `DO $$ ... $$` style.

- [ ] **Step 4: Run the schema check**

Run:

```bash
psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f scripts/check-schema.sql
```

Expected: `schema checks passed`.

- [ ] **Step 5: Commit**

```bash
git add backend/migrations/0008_live.sql scripts/check-schema.sql
git commit -m "feat: add live schema"
```

---

### Task 2: Worker foundation

**Files:**
- Modify: `backend/crates/live-workers/Cargo.toml`
- Create: `backend/crates/live-workers/src/{main.rs,lib.rs,cli.rs,config.rs,context.rs,heartbeat.rs}`
- Create: `backend/crates/live-workers/src/sources/mod.rs`
- Test: unit tests in `config.rs`, `heartbeat.rs`; ignored DB test in `heartbeat.rs`

**Interfaces:**
- Produces `Config` with fields `database_url: String`, `user_agent: String`, `http_timeout: Duration`, `brandmeister_interval: Duration`, `fm_poland_interval: Duration`, `web_sdr_interval: Duration`, `web_sdr_timeout: Duration`, `websdr_allow_private: bool`, `sondehub_enabled: bool`, `sondehub_bbox: Bbox`, `sondehub_topic: String`, `sondehub_max_reconnect: Duration`, `sondehub_once: Duration`.
- Produces `Bbox { min_lon: f64, min_lat: f64, max_lon: f64, max_lat: f64 }` in `config.rs`.
- Produces `Config::from_env() -> anyhow::Result<Config>` and `Config::from_lookup<F: Fn(&str) -> Option<String>>(lookup: F) -> anyhow::Result<Config>`.
- Produces `SourceKind` with variants `BrandMeister`, `FmPoland`, `SondeHub`, `WebSdr`; `SourceKind::all() -> &'static [SourceKind]`, `as_str()`, `from_str()`.
- Produces `RunStats { seen: i64, changed: i64 }` and `WorkerContext { pool: sqlx::PgPool, config: Arc<Config>, http: reqwest::Client }`.
- Produces `upsert_heartbeat(pool: &PgPool, worker: &str, status: HeartbeatStatus, expected_interval: Duration, stats: RunStats, error: Option<&str>) -> anyhow::Result<()>`.
- Produces `run_locked<F, T>(pool: &PgPool, name: &str, future: F) -> anyhow::Result<Option<T>>` where `F: Future<Output = anyhow::Result<T>>`; it takes `pg_try_advisory_lock(hashtext($1))` on a dedicated connection, returns `None` when another replica holds it, and releases the lock on completion.
- Produces `run_source(kind: SourceKind, ctx: &WorkerContext) -> anyhow::Result<RunStats>` (dispatch; source modules may return `Ok(RunStats::default())` until their task lands).
- Produces `run_maintenance(pool: &PgPool) -> anyhow::Result<()>` for live retention (sonde positions 7 days, `live_sondes` 7 days after last seen, WebSDR checks 7 days, repeater history 90 days).

- [ ] **Step 1: Write the failing config test**

In `config.rs`, add:

```rust
#[test]
fn config_defaults_match_source_limits() {
    let config = Config::from_lookup(|_| None).expect("defaults");
    assert_eq!(config.brandmeister_interval, Duration::from_secs(900));
    assert_eq!(config.fm_poland_interval, Duration::from_secs(600));
    assert_eq!(config.web_sdr_interval, Duration::from_secs(300));
    assert_eq!(config.http_timeout, Duration::from_secs(30));
    assert!(!config.websdr_allow_private);
    assert_eq!(config.sondehub_topic, "sondes/#");
}
```

- [ ] **Step 2: Run it to verify it fails**

Run: `cd backend && cargo test -p live-workers config_defaults_match_source_limits`

Expected: FAIL because `Config` does not exist.

- [ ] **Step 3: Implement config, CLI, context, and heartbeat**

Add dependencies matching the workspace: `anyhow`, `chrono`, `clap` (derive), `reqwest` (rustls, json), `serde`, `serde_json`, `sha2`, `hex`, `sqlx` (runtime-tokio, tls-rustls, postgres, chrono, uuid, json), `tokio` (macros, rt-multi-thread, signal, time, net), `tracing`, `tracing-subscriber` (env-filter), `uuid`, `dotenvy`. Use `clap` commands `run [--source all|brandmeister|fm-poland|sondehub|web-sdr] [--once]` and `seed-websdr --file <csv>` (the seed command can return “not implemented” until Task 6). Create `sources/mod.rs` with stub `run_once` functions for the four sources returning `Ok(RunStats::default())`; later tasks replace them.

Implement `Config::from_lookup` with the env names and defaults from the design. Parse `SONDEHUB_BBOX` as four finite `f64` values (`min_lon,min_lat,max_lon,max_lat`) and reject invalid boxes. `SONDEHUB_ONCE_SECS` defaults to 30. Implement `HeartbeatStatus` as a `Copy` enum with `as_str()`. Implement `run_locked` with a dedicated pooled connection, `pg_try_advisory_lock`, and `pg_advisory_unlock` in a guard so an error still releases it.

Implement `upsert_heartbeat` with:

```sql
INSERT INTO worker_heartbeats
    (worker, status, expected_interval_secs, last_started_at, last_finished_at,
     last_success_at, last_error, items_seen, items_changed, updated_at)
VALUES ($1, $2, $3, now(), now(), CASE WHEN $2 = 'OK' THEN now() ELSE NULL END, $4, $5, $6, now())
ON CONFLICT (worker) DO UPDATE SET
    status = EXCLUDED.status,
    expected_interval_secs = EXCLUDED.expected_interval_secs,
    last_started_at = EXCLUDED.last_started_at,
    last_finished_at = EXCLUDED.last_finished_at,
    last_success_at = CASE WHEN EXCLUDED.status = 'OK' THEN now() ELSE worker_heartbeats.last_success_at END,
    last_error = EXCLUDED.last_error,
    items_seen = EXCLUDED.items_seen,
    items_changed = EXCLUDED.items_changed,
    updated_at = now()
```

- [ ] **Step 4: Run the config test**

Run: `cd backend && cargo test -p live-workers config_defaults_match_source_limits`

Expected: PASS.

- [ ] **Step 5: Write the failing heartbeat and maintenance DB tests**

Add `#[sqlx::test(migrations = "../../migrations")] #[ignore]` tests:

```rust
heartbeat_upsert_keeps_last_success_on_failure
maintenance_prunes_only_old_live_rows
advisory_lock_is_exclusive
```

The heartbeat test upserts `OK` then `FAILED` and asserts `last_success_at` is unchanged and `last_error` is set. The maintenance test inserts old and fresh rows into `sonde_positions`, `live_sondes`, `web_sdr_checks`, and `live_repeater_history`, runs `run_maintenance`, and asserts only the old rows are removed. The lock test holds the lock on one connection and asserts a second `run_locked` returns `None`. Run with the local DB:

```bash
cd backend
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
  cargo test -p live-workers -- --ignored
```

Expected: FAIL before the SQL is implemented; PASS after.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/live-workers
git commit -m "feat: scaffold live workers"
```

---

### Task 3: BrandMeister source

**Files:**
- Create: `backend/crates/live-workers/src/sources/brandmeister.rs`
- Create: `backend/crates/live-workers/src/sources/fixtures/brandmeister.json`
- Create: `backend/crates/live-workers/src/db.rs`
- Modify: `backend/crates/live-workers/src/sources/mod.rs`
- Test: unit tests in `brandmeister.rs`; ignored DB tests in `db.rs`

**Interfaces:**
- Produces `RepeaterDraft { source_type: &'static str, source_id: String, callsign: Option<String>, name: Option<String>, repeater_kind: &'static str, location: Option<GeoPoint>, location_name: Option<String>, freq_tx_hz: Option<i64>, freq_rx_hz: Option<i64>, color_code: Option<i16>, ctcss_tenths_hz: Option<i32>, mode: Option<String>, status: &'static str, description: Option<String>, website: Option<String>, last_seen_at: Option<DateTime<Utc>>, raw: serde_json::Value, row_hash: String }`.
- Produces `parse_devices(body: &str) -> anyhow::Result<Vec<RepeaterDraft>>`.
- Produces `upsert_repeaters(pool: &PgPool, source_type: &str, drafts: &[RepeaterDraft], reconcile: bool) -> anyhow::Result<RunStats>`.
- Produces `run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats>`.
- `GeoPoint` is a local `{ lat: f64, lon: f64 }` struct in `db.rs` or `lib.rs`; do not depend on the API crate.

- [ ] **Step 1: Write the failing parser tests**

Use the fixture with a Polish BM device (`callsign: "SP5ABC"`, `tx: "439.3750"`, `rx: "431.7750"`), a foreign device (`callsign: "GB7HH"`), and one with a missing `last_seen`. Assert:

```rust
assert_eq!(drafts[0].freq_tx_hz, Some(439_375_000));
assert_eq!(drafts[0].freq_rx_hz, Some(431_775_000));
assert_eq!(drafts[0].callsign.as_deref(), Some("SP5ABC"));
assert_eq!(drafts[0].status, "ONLINE");
assert!(drafts.iter().all(|d| d.source_id != "gb7hh"));
```

Add `parse_devices_marks_offline_by_last_seen` with a `last_seen` older than 24 h.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd backend && cargo test -p live-workers brandmeister`

Expected: FAIL because `parse_devices` does not exist.

- [ ] **Step 3: Implement the parser**

Fetch `GET https://api.brandmeister.network/v2/device?repeater=true` with `ctx.config.user_agent` and `ctx.config.http_timeout`. Parse the JSON array; an empty array is an error and must not reconcile. Keep devices whose callsign starts with `SP`, `SQ`, `SO`, `SN`, `HF`, or `3Z`, or whose lat/lng fall inside `14.0,48.9,24.3,55.0`. Map fields exactly as the design's BrandMeister section says. Parse MHz strings with `f64` and round to integer Hz; reject non-finite or non-positive values. Compute `row_hash` with SHA-256 over the typed fields excluding `last_seen_at`. Derive status from `last_seen` (24 h threshold). Store the full source object in `raw`.

- [ ] **Step 4: Run the parser tests**

Run: `cd backend && cargo test -p live-workers brandmeister`

Expected: PASS.

- [ ] **Step 5: Implement the DB upsert and reconciliation**

`upsert_repeaters` runs in one transaction. For each draft:

- `INSERT ... ON CONFLICT (source_type, source_id) DO UPDATE ... RETURNING id, row_hash, status`.
- On insert: write `live_repeater_history` with `change_kind='NEW'`.
- On update where `row_hash` changed: update the row, set `last_changed_at=now()`, write history with `change_kind='CHANGED'`.
- On update where only status changed: update status and `last_changed_at=now()`, write history with `change_kind='STATUS'`.
- On unchanged: update `last_seen_at` only.

If `reconcile` is true, after the upsert mark rows of the same `source_type` not present in the draft ids as `OFFLINE`; for each such row whose previous status was not `OFFLINE`, write history with `change_kind='OFFLINE'`. Return `RunStats { seen: drafts.len() as i64, changed }`.

- [ ] **Step 6: Write and run the DB tests**

Add `#[sqlx::test(migrations = "../../migrations")] #[ignore]` tests:

```rust
upsert_repeaters_writes_history_only_on_change
reconcile_marks_absent_repeaters_offline_once
```

Run:

```bash
cd backend
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
  cargo test -p live-workers -- --ignored
```

Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/live-workers
git commit -m "feat: ingest brandmeister repeaters"
```

---

### Task 4: FM Poland source

**Files:**
- Create: `backend/crates/live-workers/src/sources/fm_poland.rs`
- Create: `backend/crates/live-workers/src/sources/fixtures/fm_poland.json`
- Modify: `backend/crates/live-workers/src/sources/mod.rs`
- Test: unit tests in `fm_poland.rs`; reuse the ignored DB tests from Task 3

**Interfaces:**
- Produces `parse_nodes(body: &str) -> anyhow::Result<Vec<RepeaterDraft>>`.
- Produces `run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats>`.

- [ ] **Step 1: Write the failing parser test**

Fixture: `{"nodes":{"HF2K":{"LAT":"54.1604817","LONG":"19.4107178","TXFREQ":"145.25","RXFREQ":"145.25","CTCSS":"100.0","Mode":"WIDE FM","Type":"3","Location":"Elbląg","Website":"http://www.fm-poland.pl"},"NOCOORD":{"LAT":"","LONG":"","TXFREQ":"","RXFREQ":"","Mode":"VOIP","Type":"5"}}}`.

Assert `parse_nodes` returns one draft, `freq_tx_hz == Some(145_250_000)`, `ctcss_tenths_hz == Some(1000)`, `repeater_kind == "REPEATER"`, `status == "ONLINE"`, and no draft for `NOCOORD`.

- [ ] **Step 2: Run it to verify it fails**

Run: `cd backend && cargo test -p live-workers fm_poland`

Expected: FAIL because `parse_nodes` does not exist.

- [ ] **Step 3: Implement the parser and poller**

Fetch `GET http://reflector.fm-poland.pl/api/` every `fm_poland_interval`. Parse `nodes` as an object. Keep nodes with finite `LAT`/`LONG`. Map `TXFREQ`/`RXFREQ` MHz to Hz, `CTCSS` ×10 to `ctcss_tenths_hz`, `Mode`, `Location`, `Website`, and `Type` per the design. Set `status="ONLINE"`, `last_seen_at=now()`, `raw` to the node object, and `source_id` to the object key. Call `upsert_repeaters` with `reconcile=true`; an empty `nodes` object still reconciles. An HTTP error or malformed body returns `Err` and does not reconcile.

- [ ] **Step 4: Run the parser test**

Run: `cd backend && cargo test -p live-workers fm_poland`

Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/live-workers
git commit -m "feat: ingest fm poland nodes"
```

---

### Task 5: SondeHub source

**Files:**
- Modify: `backend/crates/live-workers/Cargo.toml` (add `rumqttc` with `use-rustls` and `websocket` features)
- Create: `backend/crates/live-workers/src/sources/sondehub.rs`
- Create: `backend/crates/live-workers/src/sources/fixtures/sondehub_message.json`
- Modify: `backend/crates/live-workers/src/db.rs`
- Modify: `backend/crates/live-workers/src/sources/mod.rs`
- Test: unit tests in `sondehub.rs`; ignored DB test in `db.rs`

**Interfaces:**
- Produces `SondeUpdate { serial: String, sonde_type: Option<String>, manufacturer: Option<String>, frequency_hz: Option<i64>, observed_at: DateTime<Utc>, location: GeoPoint, alt_m: Option<f64>, vel_v_mps: Option<f64>, vel_h_mps: Option<f64>, heading_deg: Option<f64>, temperature_c: Option<f64>, humidity_pct: Option<f64>, pressure_hpa: Option<f64>, snr_db: Option<f64>, raw: serde_json::Value }`.
- Produces `parse_message(value: &serde_json::Value) -> Option<SondeUpdate>`.
- Produces `SondeFilter { bbox: Bbox, seen: HashMap<String, DateTime<Utc>> }` with `accept(&mut self, update: &SondeUpdate) -> bool`.
- Produces `upsert_sonde_position(pool: &PgPool, update: &SondeUpdate) -> anyhow::Result<bool>` (returns true when a new position was inserted).
- Produces `sweep_landed(pool: &PgPool) -> anyhow::Result<u64>`.
- Produces `run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats>` (streams for `SONDEHUB_ONCE_SECS`, default 30, when `--once` is used).

- [ ] **Step 1: Write the failing parser and filter tests**

Using the fixture (`serial: "G3143820"`, `datetime: "2026-10-29T15:36:00.000Z"`, `lat: 52.2`, `lon: 21.0`, `alt: 1234.5`, `frequency: 404.9998125`), assert:

```rust
assert_eq!(update.serial, "G3143820");
assert_eq!(update.frequency_hz, Some(404_999_813));
assert_eq!(update.location.lat, 52.2);
```

Add `sonde_filter_accepts_inside_bbox_then_tracks_outside` and `sonde_filter_ignores_unknown_outside_bbox`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd backend && cargo test -p live-workers sondehub`

Expected: FAIL because `parse_message` does not exist.

- [ ] **Step 3: Implement the parser and filter**

Parse each message payload as JSON; ignore messages without finite `lat`/`lon` or with `datetime` older than 24 h. Accept a sonde if its first position is inside `sondehub_bbox`; once accepted, accept all positions for up to 6 h after the last seen position, even outside the bbox. Do not reference `/sondes/telemetry` anywhere in the source. Add a unit test `sondehub_uses_the_presigned_stream_not_telemetry` that asserts the module's URL constants contain `/sondes/websocket` and not `/sondes/telemetry`.

- [ ] **Step 4: Implement the MQTT loop**

Fetch a fresh presigned URL with `GET https://api.v2.sondehub.org/sondes/websocket` on every connect/reconnect. Connect with `rumqttc` over WebSocket/TLS and subscribe to `ctx.config.sondehub_topic` (`sondes/#`). Call `upsert_sonde_position` for each accepted update.

Run a 60-second `sweep_landed` loop while connected. Update the heartbeat `OK` on connect and every 60 s while the connection is alive; `DEGRADED` on disconnect. Reconnect with exponential backoff capped at `sondehub_max_reconnect`. Add a unit test `sondehub_heartbeat_updates_on_keepalive` that asserts a connected stream with no messages still reports `OK` after a keepalive tick.

- [ ] **Step 5: Implement the DB writes**

`upsert_sonde_position` inserts into `live_sondes` with `ON CONFLICT (serial) DO UPDATE` (latest position, altitude, velocities, heading, last_seen, status `ACTIVE`) and inserts into `sonde_positions` with `ON CONFLICT (serial, observed_at) DO NOTHING`. Return whether the position insert affected a row.

`sweep_landed` updates `live_sondes` set `status='LANDED'` where `status='ACTIVE'` and `last_seen_at < now() - interval '30 minutes'`; returns the affected count.

- [ ] **Step 6: Write and run the DB test**

Add `#[sqlx::test(migrations = "../../migrations")] #[ignore]` test `sonde_position_insert_is_idempotent` and `sweep_landed_marks_stale_sondes`. Run:

```bash
cd backend
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
  cargo test -p live-workers -- --ignored
```

Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/live-workers
git commit -m "feat: ingest sondehub telemetry"
```

---

### Task 6: WebSDR checker and seed

**Files:**
- Create: `backend/crates/live-workers/src/sources/web_sdr.rs`
- Create: `backend/crates/live-workers/src/url_guard.rs`
- Modify: `backend/crates/live-workers/Cargo.toml` (add `url`)
- Modify: `backend/crates/live-workers/src/lib.rs` (export `url_guard`)
- Modify: `backend/crates/live-workers/src/db.rs`
- Modify: `backend/crates/live-workers/src/{sources/mod.rs,main.rs}` (wire `seed-websdr`)
- Test: unit tests in `url_guard.rs` and `web_sdr.rs`; ignored DB test in `db.rs`

**Interfaces:**
- Produces `validate_receiver_url(raw: &str, allow_private: bool) -> anyhow::Result<url::Url>`.
- Produces `check_receiver(client: &reqwest::Client, url: &url::Url, timeout: Duration, allow_private: bool) -> ReceiverCheck` where `ReceiverCheck { status: &'static str, http_status: Option<i32>, latency_ms: Option<i32>, users: Option<i32>, error: Option<String> }`.
- Produces `run_once(ctx: &WorkerContext) -> anyhow::Result<RunStats>`.
- Produces `seed_websdr(pool: &PgPool, csv_path: &Path) -> anyhow::Result<RunStats>`.

- [ ] **Step 1: Write the failing URL guard tests**

```rust
#[test]
fn websdr_guard_rejects_private_and_loopback_targets() {
    for raw in ["http://127.0.0.1:8073/", "http://10.0.0.1/", "http://169.254.169.254/", "file:///etc/passwd"] {
        assert!(validate_receiver_url(raw, false).is_err(), "{raw} must be rejected");
    }
    assert!(validate_receiver_url("https://example.com/sdr", false).is_ok());
}
```

Add `websdr_guard_rechecks_redirect_hops`: `validate_redirect_target("http://127.0.0.1/", false)` must be `Err`, and `https://example.com/` must be `Ok`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cd backend && cargo test -p live-workers url_guard`

Expected: FAIL because the module does not exist.

- [ ] **Step 3: Implement the URL guard**

Use the `url` crate (add it). `validate_receiver_url` accepts only `http`/`https`, rejects `localhost`, loopback, private, link-local, multicast, and unspecified IPs (use `std::net::IpAddr` and `is_loopback`/`is_private`/`is_link_local`/`is_multicast`/`is_unspecified`). For hostnames, resolve with `tokio::net::lookup_host` and reject if any resolved address is disallowed. `validate_redirect_target` applies the same rule to each hop.

- [ ] **Step 4: Implement the checker, poller, and seed**

`check_receiver` follows at most 3 redirects manually, re-validating every hop, with the configured timeout and a 512 KB body cap. It marks `ONLINE` when the status is 2xx and the body contains one of `WebSDR`, `KiwiSDR`, `OpenWebRX`, `PhantomSDR`; otherwise `OFFLINE`. It records latency and best-effort users; errors are `OFFLINE` with a short error string (never the full body).

`run_once` selects active receivers, checks them with limited concurrency (max 4), updates `web_sdr_receivers.status/last_checked_at/last_online_at/users`, inserts `web_sdr_checks`, and returns `RunStats`.

`seed_websdr` reads `name,url,lat,lon,location_name,bands`, validates each URL, and upserts by URL. It is idempotent. Wire the `seed-websdr --file <csv>` CLI command in `main.rs` to this function.

- [ ] **Step 5: Run the unit tests**

Add `websdr_checker_detects_markers_and_offline` covering a 2xx body with `WebSDR`/`KiwiSDR`/`OpenWebRX`/`PhantomSDR`, a 2xx body without a marker, and a timeout/error. Run:

```bash
cd backend && cargo test -p live-workers url_guard web_sdr
```

Expected: PASS.

- [ ] **Step 6: Write and run the DB test**

Add `#[sqlx::test(migrations = "../../migrations")] #[ignore]` test `websdr_check_updates_status_and_writes_history` that inserts a receiver, calls the DB update with an `ONLINE` check, and asserts the receiver and `web_sdr_checks` rows. Run with the local DB.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/live-workers
git commit -m "feat: check websdr receivers"
```

---

### Task 7: Live JSON API

**Files:**
- Create: `backend/crates/api-server/src/db/live.rs`
- Create: `backend/crates/api-server/src/routes/live.rs`
- Modify: `backend/crates/api-server/src/{lib.rs,models.rs,routes/mod.rs,db/mod.rs}`
- Test: `backend/crates/api-server/tests/live.rs`

**Interfaces:**
- Produces wire types `LiveRepeaterSummary { id, source_type, source_id, callsign, name, repeater_kind, location, location_name, freq_tx_hz, freq_rx_hz, color_code, ctcss_tenths_hz, mode, status, last_seen_at, updated_at }`, `LiveRepeaterDetail` (summary + `description`, `website`, `first_seen_at`, `last_changed_at`), `LiveSondeSummary { serial, sonde_type, manufacturer, frequency_hz, status, latest_position, latest_alt_m, latest_vel_v_mps, latest_vel_h_mps, latest_heading_deg, last_seen_at }`, `LiveSondeDetail` (summary + `positions`), `SondePosition { observed_at, location, alt_m, vel_v_mps, vel_h_mps, heading_deg, temperature_c, humidity_pct, pressure_hpa, snr_db }`, `WebSdrSummary { id, name, url, location, location_name, bands, status, users, last_checked_at, last_online_at }`, `LiveSummary { repeaters: i64, sondes: i64, web_sdrs: i64, last_repeater_update: Option<DateTime<Utc>>, last_sonde_update: Option<DateTime<Utc>>, last_web_sdr_check: Option<DateTime<Utc>> }`, `LiveRepeaterQuery`, `LiveSondeQuery`, `WebSdrQuery`.
- Produces `list_repeaters(pool, filters, page) -> Result<Page<LiveRepeaterSummary>, ApiError>`, `get_repeater(pool, id) -> Result<Option<LiveRepeaterDetail>, ApiError>`, `list_sondes`, `get_sonde`, `list_web_sdrs`, `summary`.
- Produces routes `/api/v1/live/repeaters`, `/api/v1/live/repeaters/{id}`, `/api/v1/live/sondes`, `/api/v1/live/sondes/{serial}`, `/api/v1/live/web-sdrs`, `/api/v1/live/summary`.

- [ ] **Step 1: Write the failing API tests**

Add `tests/live.rs` with the existing `common` helpers. Seed one `live_repeaters` row (BrandMeister, Warsaw), one `live_sondes` + `sonde_positions`, and one `web_sdr_receivers` row. Tests:

```rust
live_endpoints_require_auth
list_repeaters_filters_bbox_status_and_source
live_responses_omit_raw_payloads
repeater_detail_omits_raw
live_summary_returns_counts
live_endpoints_reject_as_of
sonde_detail_returns_positions
```

Run: `cd backend && cargo test -p api-server --test live -- --ignored` (with the local DB). Expected: FAIL because the routes do not exist.

- [ ] **Step 2: Implement the models and queries**

Add the wire structs to `models.rs` with `Serialize` and `#[serde(rename_all = "snake_case")]` where needed. Follow the design's field lists exactly. Query structs use `Option<String>`/`Option<u32>` and are deserialized by `axum::extract::Query`.

In `db/live.rs`, use `QueryBuilder` for filters (`bbox`, `q`, `source_type`, `status`) and `LIMIT/OFFSET`. Select only typed columns; never `raw`. For sonde detail, load the sonde and up to 720 positions from the last `hours` (default 2, clamp 1–6), ordered by `observed_at ASC`. Reuse the station bbox parser by extracting a shared `parse_bbox` helper or copying the validated logic into `routes/live.rs`.

- [ ] **Step 3: Wire the routes**

Add `routes/live.rs` with `router()` and handlers. Mount it in `lib.rs` inside the protected router. Reject `as_of` on every live endpoint with `ApiError::bad_request("as_of is not supported for live data")`.

- [ ] **Step 4: Run the API tests**

Run:

```bash
cd backend
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform \
REDIS_URL=redis://127.0.0.1:6379 \
  cargo test -p api-server --test live -- --ignored
```

Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/api-server
git commit -m "feat: add live api endpoints"
```

---

### Task 8: Live MVT layers

**Files:**
- Modify: `backend/crates/api-server/src/db/tiles.rs`
- Modify: `backend/crates/api-server/src/routes/map.rs`
- Test: `backend/crates/api-server/tests/live_tiles.rs`

**Interfaces:**
- Extends `TileLayer` with `LiveRepeaters`, `LiveSondes`, `WebSdrs`; `as_str()` returns `live_repeaters`, `live_sondes`, `web_sdrs`.
- Produces `LIVE_LAYER_CACHE_CONTROL = "private, max-age=30"`.

- [ ] **Step 1: Write the failing tile tests**

Add `tests/live_tiles.rs` using the existing cache-header helpers. Seed a live repeater, sonde, and WebSDR. Tests:

```rust
live_repeater_tile_is_non_empty
live_sonde_and_web_sdr_tiles_are_non_empty
live_tiles_have_etag_and_thirty_second_cache
live_tiles_reject_as_of
```

Run with the local DB. Expected: FAIL because the layers are unknown.

- [ ] **Step 2: Implement the tile SQL**

Add `CURRENT_LIVE_REPEATERS_SQL`, `CURRENT_LIVE_SONDES_SQL`, and `CURRENT_WEB_SDRS_SQL` following the existing `tile_sql!` pattern. Use the same circumscribed-circle prefilter and `ST_AsMVTGeom`. Feature properties exactly as the design lists. The MVT layer names are `live_repeaters`, `live_sondes`, `web_sdrs`.

- [ ] **Step 3: Wire the cache policy**

In `routes/map.rs`, use `LIVE_LAYER_CACHE_CONTROL` when `layer` is a live layer (regardless of `as_of`). Reject `as_of` for live layers with 400 before rendering.

- [ ] **Step 4: Run the tile tests**

Run the same `cargo test -p api-server --test live_tiles -- --ignored` command. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/api-server
git commit -m "feat: add live map tiles"
```

---

### Task 9: Frontend types, hooks, and map layers

**Files:**
- Modify: `frontend/src/types/api.ts`
- Create: `frontend/src/features/live/useLive.tsx`
- Modify: `frontend/src/features/map/{mapConfig.ts,mapSources.ts,mapLayers.ts,MapView.tsx}`
- Modify: `frontend/src/stores/ui.ts`
- Test: `frontend/src/features/live/live.test.tsx`, `frontend/src/features/map/map.test.tsx`

**Interfaces:**
- Produces `LiveRepeaterSummary`, `LiveRepeaterDetail`, `LiveSondeSummary`, `LiveSondeDetail`, `SondePosition`, `WebSdrSummary`, `LiveSummary`, `LiveRepeaterParams`, `LiveSondeParams`, `WebSdrParams` in `types/api.ts`.
- Produces `useLiveRepeaters(params)`, `useLiveSondes(params)`, `useLiveWebSdrs(params)`, `useSondeDetail(serial, hours)`.
- Produces `LiveTileLayer = 'live_repeaters' | 'live_sondes' | 'web_sdrs'` and `buildLiveTileUrl(layer, version)`.
- Produces `syncLiveSourceTiles(map, version)` and `LIVE_TILE_REFRESH_MS = 30_000`.
- Produces `useLiveTileVersion(): number`, a hook that increments every `LIVE_TILE_REFRESH_MS` while mounted.
- Extends `MapFilters` with `showLiveRepeaters`, `showSondes`, `showWebSdrs`.
- Changes `applyVisibility(map, filters, asOf: string | null)`; live layers are `none` when `asOf` is non-null.

- [ ] **Step 1: Write the failing hook and map tests**

In `live.test.tsx`, use MSW handlers for the live endpoints and assert:

```ts
const { result } = renderHook(() => useLiveRepeaters({ bbox: '14,49,24,55' }), { wrapper })
await waitFor(() => expect(result.current.data?.items).toHaveLength(1))
expect(requests[0].pathname).toBe('/api/v1/live/repeaters')
```

In `map.test.tsx`, assert `buildLiveTileUrl('live_sondes', 42)` contains `/api/v1/map/tiles/live_sondes/{z}/{x}/{y}.mvt?v=42` and that `applyVisibility` hides live layers when `asOf` is set. Add `live_layers_are_hidden_in_historical_mode`.

Run: `cd frontend && npm test -- --run src/features/live/live.test.tsx src/features/map/map.test.tsx`. Expected: FAIL.

- [ ] **Step 2: Implement the types and hooks**

Mirror the backend wire types exactly. Use `apiFetch` and query keys `['live-repeaters', params]`, `['live-sondes', params]`, `['live-web-sdrs', params]`, `['live-sonde', serial, hours]`. Set `refetchInterval` to 60_000 for repeaters/WebSDR, 15_000 for sondes, and `keepPreviousData` for lists.

- [ ] **Step 3: Implement the map sources and layers**

Add `SOURCE_IDS.liveRepeaters`, `liveSondes`, `webSdrs`; add them to `TILE_LAYERS` only for live rendering (do not include them in the historical `syncSourceTiles`). Add `LAYER_IDS.liveRepeaterCircles`, `liveRepeaterLabels`, `liveSondeCircles`, `liveSondeLabels`, `webSdrCircles`, `webSdrLabels`, and `sondeTrackLine`. Add colors and filters per the design. Call `useLiveTileVersion()` in `MapPage` and pass the version to `MapView`; `MapView` calls `syncLiveSourceTiles(map, version)` when it changes. `applyVisibility` sets live layers to `none` when `asOf` is non-null.

- [ ] **Step 4: Run the frontend tests**

Run the same Vitest command. Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add frontend/src
git commit -m "feat: add live map layers"
```

---

### Task 10: Live panel and detail popovers

**Files:**
- Create: `frontend/src/features/live/{LivePanel.tsx,LiveRepeaterList.tsx,LiveSondeList.tsx,WebSdrList.tsx,LiveDetailPopover.tsx}`
- Modify: `frontend/src/features/shell/SidePanel.tsx`
- Modify: `frontend/src/features/map/{MapView.tsx,LayerToggles.tsx}`
- Modify: `frontend/src/routes/MapPage.tsx`
- Modify: `frontend/src/stores/ui.ts`
- Test: `frontend/src/features/live/live.test.tsx`

**Interfaces:**
- Produces `LiveSelection = { kind: 'repeater'; id: string } | { kind: 'sonde'; serial: string } | { kind: 'websdr'; id: string }`.
- Adds `liveSelection: LiveSelection | null`, `setLiveSelection`, `showLiveRepeaters`, `showSondes`, `showWebSdrs`.
- `MapView` gains `liveSelection: LiveSelection | null`, `onSelectLive: (selection: LiveSelection) => void`, and renders live click handlers plus the selected sonde track.

- [ ] **Step 1: Write the failing panel tests**

Assert the Live tab exists, lists repeaters/sondes/WebSDRs from MSW, clicking a repeater calls the fly-to/selection callback, the sonde detail shows a track, and historical mode shows `Dane live są dostępne tylko dla teraz.` plus `Wróć do teraz`. Add `live_layers_are_hidden_in_historical_mode` if not already covered in Task 9.

Run: `cd frontend && npm test -- --run src/features/live/live.test.tsx`. Expected: FAIL.

- [ ] **Step 2: Implement the panel**

Add `'live'` to `PanelTab`, `PANEL_TABS`, and `PANEL_TITLES`; render `LivePanel` in `SidePanel`. The panel uses the store `mapView.bbox`, the three hooks, and a segmented control (`Przemienniki`, `Sondy`, `WebSDR`). Lists are paginated at 50 and show the design's fields. Empty/error/loading states use the exact Polish copy from the design. Clicking an item sets `liveSelection`, calls `flyToStation`/`flyTo` via the map handle, and opens the detail popover. Every popover includes the source attribution and link required by the design (BrandMeister, FM Poland, SondeHub CC BY-SA 2.0, or the WebSDR operator URL).

- [ ] **Step 3: Implement the map click handlers**

Add live layers to `CLICKABLE_LAYERS`; on click, parse the feature properties and call `onSelectLive`. Keep the existing tool-click precedence.

- [ ] **Step 4: Implement the sonde track**

Render the selected sonde track from `useSondeDetail` as a GeoJSON line in `sondeTrackLine`; clear it when the selection changes or `asOf` is set.

- [ ] **Step 5: Run the tests**

Run: `cd frontend && npm test -- --run src/features/live/live.test.tsx src/features/map/map.test.tsx`. Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add frontend/src
git commit -m "feat: add live panel"
```

---

### Task 11: Admin worker status

**Files:**
- Modify: `backend/crates/api-server/src/{db/live.rs,routes/live_admin.rs,models.rs,routes/mod.rs,lib.rs}`
- Create: `frontend/src/features/admin/workers/{useWorkers.tsx,WorkersPage.tsx}`
- Create: `frontend/src/routes/AdminWorkersPage.tsx`
- Modify: `frontend/src/{App.tsx,features/shell/UserMenu.tsx}`
- Test: `backend/crates/api-server/tests/live.rs`, `frontend/src/features/admin/workers/workers.test.tsx`

**Interfaces:**
- Produces `WorkerStatus { worker: String, status: String, expected_interval_secs: i32, last_started_at: Option<DateTime<Utc>>, last_finished_at: Option<DateTime<Utc>>, last_success_at: Option<DateTime<Utc>>, last_error: Option<String>, items_seen: i64, items_changed: i64, age_seconds: Option<i64>, healthy: bool }`.
- Produces `GET /api/v1/admin/workers` → `WorkersResponse { workers: Vec<WorkerStatus> }`.
- Produces `useWorkers()` and `WorkersPage`.

- [ ] **Step 1: Write the failing backend test**

Add `admin_workers_requires_admin` and `admin_workers_returns_derived_health` to `tests/live.rs`. Seed a heartbeat `OK` 30 s ago and a `FAILED` one; assert `healthy` is true/false and `age_seconds` is present. Run the live test suite; expected FAIL.

- [ ] **Step 2: Implement the endpoint**

Query `worker_heartbeats` ordered by worker. Derive `age_seconds = now - last_success_at` and `healthy = status IN ('OK','RUNNING') AND age_seconds <= expected_interval_secs * 2 + 60`. Mount under the admin router.

- [ ] **Step 3: Write the failing frontend test**

Render `AdminWorkersPage` with a normal user (access denied) and an admin (table rows). Assert the Polish labels and 15 s polling. Run the test; expected FAIL.

- [ ] **Step 4: Implement the page and route**

Add the lazy route `/admin/workers`, the `UserMenu` link `Workery` with a `Activity`/`Cpu` icon, and the page. Use `formatDateTime`, status badges, and a 15 s `refetchInterval`. Read-only.

- [ ] **Step 5: Run the tests and commit**

```bash
cd backend && DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test live -- --ignored
cd ../frontend && npm test -- --run src/features/admin/workers/workers.test.tsx
git add backend/crates/api-server frontend/src
git commit -m "feat: add live worker admin"
```

---

### Task 12: WebSDR admin management

**Files:**
- Modify: `backend/crates/api-server/src/{db/live.rs,routes/live_admin.rs,models.rs}`
- Create: `frontend/src/features/admin/web-sdrs/{useWebSdrs.tsx,WebSdrsPage.tsx,WebSdrDialog.tsx}`
- Create: `frontend/src/routes/AdminWebSdrsPage.tsx`
- Modify: `frontend/src/{App.tsx,features/shell/UserMenu.tsx}`
- Test: `backend/crates/api-server/tests/live.rs`, `frontend/src/features/admin/web-sdrs/web-sdrs.test.tsx`

**Interfaces:**
- Produces `GET /api/v1/admin/web-sdrs` → `{ receivers: WebSdrSummary[] }`; `POST /api/v1/admin/web-sdrs` body `WebSdrCreateRequest { name, url, lat?, lon?, location_name?, bands?, notes? }`; `PATCH /api/v1/admin/web-sdrs/{id}` body `WebSdrUpdateRequest` with optional fields + `is_active`; `DELETE` → 204.
- Reuses the worker's URL validation semantics in the API (http/https, reject literal private/loopback/link-local/multicast hosts unless `WEBSDR_ALLOW_PRIVATE=true`). The worker performs the full DNS/redirect re-validation; the API rejects literal private hosts and `localhost` at creation time.

- [ ] **Step 1: Write the failing backend tests**

Add `admin_web_sdr_crud_is_admin_only`, `admin_web_sdr_rejects_private_url`, and `admin_web_sdr_responses_omit_internal_fields` to `tests/live.rs`. Run; expected FAIL.

- [ ] **Step 2: Implement the CRUD endpoints**

Add queries in `db/live.rs` and handlers in `routes/live_admin.rs`. Validate the URL and coordinates; set `created_by` to the current admin's id on create. Never return `raw`/internal fields. Mount under the admin router.

- [ ] **Step 3: Write the failing frontend test**

Render `AdminWebSdrsPage` as admin; assert the table, create dialog, URL validation message, edit, deactivate, and delete confirmation. Assert a normal user sees `Brak dostępu`. Run; expected FAIL.

- [ ] **Step 4: Implement the page and route**

Add the lazy route `/admin/web-sdrs`, the `UserMenu` link `WebSDR`, and the page/dialog. Use the existing `table`, `dialog`, `input`, `label`, `button` components. All copy in Polish.

- [ ] **Step 5: Run the tests and commit**

```bash
cd backend && DATABASE_URL=postgres://rf:rf_dev_password@localhost:5433/rf_platform REDIS_URL=redis://127.0.0.1:6379 cargo test -p api-server --test live -- --ignored
cd ../frontend && npm test -- --run src/features/admin/web-sdrs/web-sdrs.test.tsx
git add backend/crates/api-server frontend/src
git commit -m "feat: manage websdr receivers"
```

---

### Task 13: Deployment, docs, smoke, and E2E

**Files:**
- Create: `backend/Dockerfile.live-workers`
- Modify: `Makefile`, `.github/workflows/ci.yml`, `.env.example`, `README.md`, `deploy/coolify.md`, `scripts/check-docs.sh`, `scripts/frontend-e2e.sh`
- Create: `frontend/e2e/live.spec.ts`
- Test: `docker build`, `shellcheck`, `check-docs.sh`, `make frontend-e2e`

**Interfaces:**
- Produces a production image for `live-workers` and a documented Coolify resource with no public domain.
- Produces E2E seed rows for one live repeater, one sonde + position, and one WebSDR receiver.

- [ ] **Step 1: Add the Dockerfile and Makefile targets**

`backend/Dockerfile.live-workers` mirrors `Dockerfile.ingestor`: Rust builder builds `-p live-workers`, runtime is `debian:trixie-slim` with `ca-certificates` and non-root `rf`, entrypoint `/app/live-workers`, default command `run`. Add `live-test`, `live-once`, `live-db-test` targets and `.PHONY`.

- [ ] **Step 2: Update CI, env, docs, and check-docs**

Add `LIVE_*`, `SONDEHUB_*`, and `WEBSDR_ALLOW_PRIVATE` to `.env.example` with safe defaults and no secrets. Add `live-workers` to the CI build (workspace build already covers it) and a DB test step following the migrations job. Update README with sources, cadences, attribution, local commands, and the admin pages. Update `deploy/coolify.md` with the resource row, env, no public port, manual deploy, and post-deploy checks. Add required strings to `scripts/check-docs.sh`.

- [ ] **Step 3: Extend the E2E seed and spec**

In `scripts/frontend-e2e.sh`, after the smoke station insert, seed:

```sql
INSERT INTO live_repeaters (source_type, source_id, callsign, name, location, location_name,
  freq_tx_hz, freq_rx_hz, color_code, mode, status, last_seen_at, row_hash)
VALUES ('BRANDMEISTER', 'e2e-bm', 'SP5E2E', 'E2E Repeater',
  ST_SetSRID(ST_MakePoint(21.0122, 52.2297), 4326)::geography, 'Warszawa',
  439375000, 431775000, 1, 'DMR', 'ONLINE', now(), repeat('c', 64));
-- one live_sondes + sonde_positions row, one web_sdr_receivers row
```

Clean up the rows in the trap. Add `frontend/e2e/live.spec.ts`: log in, open `/map`, open the Live tab, assert the repeater/sonde/WebSDR rows, assert a `/api/v1/map/tiles/live_repeaters/` request is 200, and toggle the live layer.

- [ ] **Step 4: Run the deployment and E2E checks**

```bash
docker build -f backend/Dockerfile.live-workers -t rf-live-workers backend
bash -n scripts/frontend-e2e.sh
shellcheck scripts/frontend-e2e.sh
./scripts/check-docs.sh
make frontend-e2e
```

Expected: image builds; shellcheck clean; `docs ok`; `frontend e2e ok`.

- [ ] **Step 5: Run the full gates**

```bash
cd backend && cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
cd ../frontend && npm test -- --run && npm run lint && npm run typecheck && npm run build && npm run size
```

Expected: all green; budgets unchanged or better.

- [ ] **Step 6: Commit**

```bash
git add backend/Dockerfile.live-workers Makefile .github/workflows/ci.yml .env.example README.md deploy/coolify.md scripts/check-docs.sh scripts/frontend-e2e.sh frontend/e2e/live.spec.ts
git commit -m "chore: deploy and document live feeds"
```
