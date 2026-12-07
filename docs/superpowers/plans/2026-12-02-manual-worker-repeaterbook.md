# Manual Worker Runtime and RepeaterBook Pilot Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship the first 2b worker: a shared manual-worker runtime plus the RepeaterBook upload parser, with claim/parse/upsert/freshness/heartbeat behavior and a deployable `worker-runtime` image. RadioID AUTO_BULK is the next plan; B2 follows.

**Architecture:** Extract the S3 manual store into a small `blob-store` crate shared by the API and workers. A new `worker-runtime` crate owns worker heartbeats/runs, the `manual_imports` claim state machine, and source adapters; `repeaterbook` is the first adapter. One image runs one source selected by `WORKER_SOURCE`, so separate Coolify apps can share the image without sharing a process. The parser writes only `external_sites`/`external_site_channels`, never UKE `stations`.

**Tech Stack:** Rust 1.100 / edition 2024, SQLx 0.9 + PostgreSQL/PostGIS, `object_store` 0.14, `csv`, `serde_json`, `zip`, Tokio, clap; React/API already delivered in M0.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-manual-offline-workers.md` (M2 RepeaterBook, generic manual-import framework), `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (one worker per source; external data contract), `/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md` (freshness/stale rules). M0 plan: `docs/superpowers/plans/2026-12-02-manual-imports-m0.md`.

## Global Constraints

- One deployable worker per source; shared libraries are allowed, shared multi-source worker processes are not.
- A worker runs only when its `source_catalog` row is `enabled = true` and `license_status = 'approved'`.
- External data never overwrites UKE `stations`/`network_sites`.
- Every external row carries `source`, `license`, `attribution`, `confidence`, `fetched_at`; RepeaterBook is `confidence = MEDIUM`.
- Uploads are already admin-only, CSRF-protected, extension/size validated, SHA-256 archived, and license-confirmed. The worker re-checks the source policy and never trusts the client filename.
- Parse/write is one transaction: a failed parse or row write rolls back and leaves previous external data intact.
- No live network in tests. RepeaterBook tests use small CSV/JSON/ZIP fixtures; S3 uses `object_store::memory::InMemory`.
- Every schema change bumps `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`.
- Worker names: `repeaterbook`; source key: `REPEATERBOOK`; image: `worker-runtime`.
- Source keys/API keys remain absent from CI; the worker image contains no source credentials.

## Review Focus

- Claiming must use `FOR UPDATE SKIP LOCKED`; a second worker/replica must not process the same `UPLOADED` row, and an already `PARSING`/`SUCCEEDED` row must never be reclaimed.
- A malformed CSV/JSON/ZIP row must not partially write external sites/channels; a failed import must keep the previous successfully parsed dataset.
- Frequency parsing must distinguish MHz from Hz deterministically and reject `0`, negative, NaN, and absurd values.
- Re-uploading the same RepeaterBook export must update rows by `(source, external_id)`, not duplicate sites/channels.
- The worker must write `worker_heartbeats` and `worker_runs` for both success and failure, with the failure error visible but not the storage key or credentials.
- A disabled or unapproved source must be refused before claiming an upload.

---

### Task 1: Extract `blob-store` and keep the API behavior identical

**Files:**
- Create: `backend/crates/blob-store/Cargo.toml`
- Create: `backend/crates/blob-store/src/lib.rs`
- Modify: `backend/Cargo.toml`
- Modify: `backend/crates/api-server/Cargo.toml`
- Modify: `backend/crates/api-server/src/manual_store.rs` (thin re-export)
- Modify: `backend/crates/api-server/src/lib.rs`
- Modify: `backend/crates/api-server/src/main.rs`
- Modify: `backend/crates/api-server/tests/manual_imports.rs` (import path only if needed)

**Interfaces:**
- Consumes: the M0 `ManualImportStore` behavior and tests.
- Produces: `blob_store::{ManualImportStore, ManualStoreError, object_key}`; `ManualImportStore::{in_memory, from_env_for(production: bool), from_env, put, get, delete}`.

- [ ] **Step 1: Create the crate and move the failing tests**

Create `backend/crates/blob-store/Cargo.toml`:

```toml
[package]
name = "blob-store"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[lib]
name = "blob_store"
path = "src/lib.rs"

[dependencies]
anyhow = "1.0.104"
bytes = "1.12.1"
chrono = { version = "0.4.45", features = ["serde"] }
object_store = { version = "0.14.2", default-features = false, features = ["aws"] }
thiserror = "2.0.21"
tracing = "0.1.44"
url = "2.5.8"
uuid = "1.29.0"
```

Move the implementation and tests from `backend/crates/api-server/src/manual_store.rs` to `backend/crates/blob-store/src/lib.rs`. Keep the exact public names and key layout `manual/<source>/<date>/<sha256>/<upload-id>/<filename>`. Change `from_env_for(environment: Environment)` to `from_env_for(production: bool)`; the API passes `config.environment.is_production()`.

- [ ] **Step 2: Run the moved tests to verify they fail before wiring**

Run:
```bash
cd backend
cargo test -p blob-store
```
Expected: compile failure or missing crate registration until the workspace member and module are added.

- [ ] **Step 3: Register the crate and re-export it from the API**

In `backend/Cargo.toml`, add `"crates/blob-store",` to `members`.

In `backend/crates/api-server/Cargo.toml`, add:

```toml
blob-store = { path = "../blob-store" }
```

Replace `backend/crates/api-server/src/manual_store.rs` with a thin re-export:

```rust
pub use blob_store::{ManualImportStore, ManualStoreError, object_key};
```

In `main.rs`, use:

```rust
manual_store: api_server::manual_store::ManualImportStore::from_env_for(config.environment.is_production())?,
```

The existing `AppState.manual_store` type and M0 route code stay unchanged.

- [ ] **Step 4: Run the API tests and the blob-store tests**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p blob-store
cargo test -p api-server --lib manual_store
cargo test -p api-server --test manual_imports -- --ignored
```
Expected: all PASS; output behavior and object keys unchanged.

- [ ] **Step 5: Commit**

```bash
git add backend/Cargo.toml backend/Cargo.lock backend/crates/blob-store \
        backend/crates/api-server/Cargo.toml \
        backend/crates/api-server/src/manual_store.rs \
        backend/crates/api-server/src/main.rs
git commit -m "refactor(blob-store): share the manual import store"
```

---

### Task 2: Migration 0023 — claim state and RepeaterBook worker seed

**Files:**
- Create: `backend/migrations/0023_manual_worker.sql`
- Create: `backend/crates/api-server/tests/manual_worker.rs`
- Modify: `backend/crates/api-server/src/lib.rs:38`
- Modify: `scripts/check-schema.sql`
- Modify: `backend/crates/api-server/tests/workers.rs` (seed counts/worker names)

**Interfaces:**
- Consumes: `manual_imports` from 0020/0022, `worker_catalog`, `source_catalog`.
- Produces: `manual_imports.attempts int NOT NULL DEFAULT 0`, `manual_imports.claimed_at timestamptz`, claim index, `worker_catalog` row `repeaterbook`, and an approved/enabled `REPEATERBOOK` source.

- [ ] **Step 1: Write the failing migration test**

Create `backend/crates/api-server/tests/manual_worker.rs`:

```rust
mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_worker_schema_and_seed_exist(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name = 'manual_imports'
           AND column_name IN ('attempts', 'claimed_at')
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("manual import claim columns");
    assert_eq!(columns, vec!["attempts", "claimed_at"]);

    let (enabled, license, worker_enabled): (bool, String, bool) = sqlx::query_as(
        "SELECT s.enabled, s.license_status, w.enabled
         FROM source_catalog s
         JOIN worker_catalog w ON w.source_key = s.key
         WHERE s.key = 'REPEATERBOOK' AND w.worker = 'repeaterbook'",
    )
    .fetch_one(&pool)
    .await
    .expect("repeaterbook source/worker");
    assert!(enabled);
    assert_eq!(license, "approved");
    assert!(worker_enabled);

    let index: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1 FROM pg_class WHERE relname = 'manual_imports_claim_idx'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("claim index");
    assert!(index);
}
```

- [ ] **Step 2: Run it to verify it fails**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_worker -- --ignored
```
Expected: FAIL with missing `attempts`/`claimed_at`.

- [ ] **Step 3: Create migration 0023**

Create `backend/migrations/0023_manual_worker.sql`:

```sql
-- Manual worker claim state and the first SEMI_MANUAL worker.

ALTER TABLE manual_imports
    ADD COLUMN attempts int NOT NULL DEFAULT 0,
    ADD COLUMN claimed_at timestamptz,
    ADD CONSTRAINT manual_imports_attempts_chk CHECK (attempts >= 0);

CREATE INDEX manual_imports_claim_idx
    ON manual_imports (source_key, status, uploaded_at, id);

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('repeaterbook', 'REPEATERBOOK', 'EXTERNAL_STATIC', 'EXTERNAL_SITES',
     'FETCH_SYNC', 'MANUAL', 'service', 'interval', '300s', 100, true, false,
     false, NULL)
ON CONFLICT (worker) DO NOTHING;

-- The admin confirms the license on every upload. The pilot source is
-- approved for those admin-supplied exports; it does not fetch the site.
UPDATE source_catalog
SET enabled = true, license_status = 'approved'
WHERE key = 'REPEATERBOOK';
```

- [ ] **Step 4: Bump schema version and check-schema**

Change `EXPECTED_SCHEMA_VERSION` to `23`.

In `scripts/check-schema.sql`:

- update the header to `0023_manual_worker.sql`;
- add `attempts,claimed_at` to the `manual_imports` column list;
- add `manual_imports:manual_imports_attempts_chk` to the CHECK list;
- add `manual_imports_claim_idx` to the index checks (single-column helper for `source_key` plus a dedicated multi-column check for `(source_key, status, uploaded_at, id)`);
- add `repeaterbook` to the seeded worker array.

- [ ] **Step 5: Update the existing worker seed tests**

In `backend/crates/api-server/tests/workers.rs`:

- include `repeaterbook` in `worker_catalog` seed assertions;
- keep `source_count = 16` (no new sources) and `worker_count = 5`.

- [ ] **Step 6: Run the schema and seed tests**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_worker -- --ignored
cargo test -p api-server --test workers -- --ignored
```
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/migrations/0023_manual_worker.sql \
        backend/crates/api-server/tests/manual_worker.rs \
        backend/crates/api-server/tests/workers.rs \
        backend/crates/api-server/src/lib.rs \
        scripts/check-schema.sql
git commit -m "feat(db): add manual worker claim state and seed"
```

---

### Task 3: `worker-runtime` claim, heartbeat, and run loop

**Files:**
- Create: `backend/crates/worker-runtime/Cargo.toml`
- Create: `backend/crates/worker-runtime/src/lib.rs`
- Create: `backend/crates/worker-runtime/src/heartbeat.rs`
- Create: `backend/crates/worker-runtime/src/manual.rs`
- Create: `backend/crates/worker-runtime/src/run.rs`
- Create: `backend/crates/worker-runtime/tests/claim.rs`
- Modify: `backend/Cargo.toml`

**Interfaces:**
- Consumes: `manual_imports`, `worker_catalog`, `worker_heartbeats`, `worker_runs`, `blob-store`, `fetch-runtime::with_source_lock`.
- Produces:
  - `RunStats { seen: i64, changed: i64 }`
  - `HeartbeatStatus::{Running, Ok, Degraded, Failed, Unknown}`
  - `record_run(pool, worker, started_at, finished_at, status, stats, error) -> anyhow::Result<()>`
  - `upsert_heartbeat(pool, worker, status, expected_interval, stats, error) -> anyhow::Result<()>`
  - `claim_next(pool, source_key) -> anyhow::Result<Option<ClaimedImport>>`
  - `mark_succeeded(pool, id) -> anyhow::Result<()>`
  - `mark_failed(pool, id, error) -> anyhow::Result<()>`
  - `run_once(pool, store, source) -> anyhow::Result<Option<RunStats>>`

- [ ] **Step 1: Create the crate and failing claim tests**

Create `backend/crates/worker-runtime/Cargo.toml`:

```toml
[package]
name = "worker-runtime"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[lib]
name = "worker_runtime"
path = "src/lib.rs"

[dependencies]
anyhow = "1.0.104"
blob-store = { path = "../blob-store" }
bytes = "1.12.1"
chrono = { version = "0.4.45", features = ["serde"] }
clap = { version = "4.6.7", features = ["derive", "env"] }
csv = "1.4.0"
dotenvy = "0.15.7"
fetch-runtime = { path = "../fetch-runtime" }
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
sqlx = { version = "0.9.0", features = ["runtime-tokio", "tls-rustls", "postgres", "chrono", "uuid", "json", "migrate", "macros"] }
tokio = { version = "1.54.1", features = ["macros", "rt-multi-thread", "time"] }
tracing = "0.1.44"
tracing-subscriber = { version = "0.3.23", features = ["env-filter"] }
uuid = { version = "1.29.0", features = ["v4", "serde"] }
zip = "4.6.1"
```

Add `"crates/worker-runtime",` to workspace members.

Create `tests/claim.rs` with:

```rust
use worker_runtime::manual::{claim_next, mark_failed, mark_succeeded};

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn claim_skips_non_uploaded_rows_and_increments_attempts(pool: sqlx::PgPool) {
    let uploaded: i64 = sqlx::query_scalar(
        "INSERT INTO manual_imports
             (source_key, filename, content_sha256, bytes, storage_key, uploaded_by, status, license_confirmed)
         SELECT 'REPEATERBOOK', 'a.csv', repeat('a', 64), 4, 'manual/a.csv', id, 'UPLOADED', true
         FROM users LIMIT 1
         RETURNING id",
    )
    .fetch_one(&pool)
    .await
    .expect("seed user needed");

    let claimed = claim_next(&pool, "REPEATERBOOK").await.unwrap().unwrap();
    assert_eq!(claimed.id, uploaded);
    assert_eq!(claimed.attempts, 1);

    let second = claim_next(&pool, "REPEATERBOOK").await.unwrap();
    assert!(second.is_none(), "PARSING rows are not reclaimed");

    mark_failed(&pool, uploaded, "parse failed").await.unwrap();
    let status: String = sqlx::query_scalar("SELECT status FROM manual_imports WHERE id = $1")
        .bind(uploaded)
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(status, "FAILED");

    sqlx::query("UPDATE manual_imports SET status = 'UPLOADED' WHERE id = $1")
        .bind(uploaded)
        .execute(&pool)
        .await
        .unwrap();
    let again = claim_next(&pool, "REPEATERBOOK").await.unwrap().unwrap();
    assert_eq!(again.attempts, 2);
    mark_succeeded(&pool, uploaded).await.unwrap();
}
```

The test needs a user row; the test fixture should insert one explicitly rather than rely on `LIMIT 1`. Add:

```rust
let user_id: uuid::Uuid = sqlx::query_scalar(
    "INSERT INTO users (username, password_hash, role)
     VALUES ('claim-user', 'x', 'ADMIN') RETURNING id",
)
.fetch_one(&pool)
.await
.unwrap();
```
Bind it in the insert.

- [ ] **Step 2: Run the claim test to verify it fails**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime --test claim -- --ignored
```
Expected: compile failure because the crate/modules do not exist.

- [ ] **Step 3: Implement `manual.rs`**

```rust
pub struct ClaimedImport {
    pub id: i64,
    pub filename: String,
    pub content_sha256: String,
    pub storage_key: String,
    pub attempts: i32,
}

pub async fn claim_next(pool: &PgPool, source_key: &str) -> anyhow::Result<Option<ClaimedImport>> {
    // One statement: select the oldest UPLOADED row FOR UPDATE SKIP LOCKED,
    // set status=PARSING, claimed_at=now(), attempts=attempts+1.
}

pub async fn mark_succeeded(pool: &PgPool, id: i64) -> anyhow::Result<()> {
    // status=SUCCEEDED, error=NULL, processed_at=now()
}

pub async fn mark_failed(pool: &PgPool, id: i64, error: &str) -> anyhow::Result<()> {
    // status=FAILED, error=truncated, processed_at=now()
}
```

`claim_next` must error if `storage_key` is NULL.

- [ ] **Step 4: Implement heartbeat/run helpers**

Copy the proven `worker_heartbeats`/`worker_runs` upsert logic from `live-workers/src/heartbeat.rs`, with `RunStats`, `HeartbeatStatus`, `record_run`, and `upsert_heartbeat`. Keep the `WHERE EXISTS (SELECT 1 FROM worker_catalog ...)` guard on run inserts.

Add a unit test that a failure heartbeat preserves `last_success_at` and a success moves it, using the existing live-workers test shape.

- [ ] **Step 5: Implement `run.rs`**

```rust
pub enum WorkerSource { RepeaterBook }

pub async fn run_once(
    pool: &PgPool,
    store: &ManualImportStore,
    source: WorkerSource,
) -> anyhow::Result<Option<RunStats>> {
    // 1. Query source_catalog: enabled, license_status must be approved.
    // 2. with_source_lock(pool, "REPEATERBOOK", async { ... })
    // 3. claim_next; None => Ok(None)
    // 4. heartbeat RUNNING; process adapter; mark success/failure;
    //    record_run; return Some(stats) or Err.
}
```

For this task, `run_once` can return `Ok(None)` without an adapter until Task 4; keep the source-policy and lock path compiling. Add a test that a disabled/unapproved source returns an error and no row is claimed.

- [ ] **Step 6: Run claim/heartbeat tests**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime -- --ignored
```
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/Cargo.toml backend/Cargo.lock backend/crates/worker-runtime
git commit -m "feat(worker): add manual claim and heartbeat runtime"
```

---

### Task 4: RepeaterBook parser and upsert

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/mod.rs`
- Create: `backend/crates/worker-runtime/src/sources/repeaterbook.rs`
- Create: `backend/crates/worker-runtime/tests/repeaterbook.rs`
- Modify: `backend/crates/worker-runtime/src/run.rs`
- Modify: `backend/crates/worker-runtime/src/lib.rs`

**Interfaces:**
- Consumes: `manual_imports`, `external_sites`, `external_site_channels`, `source_catalog`, `ManualImportStore`.
- Produces:
  - `Repeater { external_id, callsign, name, location, lat, lon, freq_tx_hz, freq_rx_hz, ctcss_hz, mode }`
  - `parse(bytes: &[u8], filename: &str) -> anyhow::Result<ParseReport>`
  - `ParseReport { repeaters: Vec<Repeater>, skipped: i64, errors: Vec<String> }`
  - `upsert(pool, repeaters, license, attribution) -> anyhow::Result<RunStats>`

- [ ] **Step 1: Write failing parser tests**

Create `tests/repeaterbook.rs` with fixtures:

```rust
#[test]
fn parses_csv_mhz_rows_and_skips_invalid_ones() {
    let csv = b"callsign,frequency,input_frequency,ctcss,mode,name,location,latitude,longitude\n\
SQ1ABC,145.500,145.100,88.5,FM,SQ1ABC repeater,Szczecin,53.4285,14.5528\n\
BAD,0,,,,,,,,,\n";
    let report = worker_runtime::sources::repeaterbook::parse(csv, "repeaters.csv").unwrap();
    assert_eq!(report.repeaters.len(), 1);
    assert_eq!(report.skipped, 1);
    let r = &report.repeaters[0];
    assert_eq!(r.callsign, "SQ1ABC");
    assert_eq!(r.freq_tx_hz, 145_500_000);
    assert_eq!(r.freq_rx_hz, Some(145_100_000));
    assert_eq!(r.ctcss_hz, Some(88.5));
}

#[test]
fn parses_json_and_zip_and_rejects_empty_archives() {
    // JSON array with one row; ZIP containing calls.csv; empty ZIP error.
}
```

Add unit tests for frequency parsing:
- `"145.5"` → 145_500_000
- `"145500000"` → 145_500_000
- `0`, `-1`, `NaN`, `"not-a-number"` → skipped/error.

- [ ] **Step 2: Run the parser tests to verify they fail**

Run:
```bash
cd backend && cargo test -p worker-runtime --test repeaterbook
```
Expected: compile failure (module missing).

- [ ] **Step 3: Implement parsing**

- Normalize CSV headers by trimming a UTF-8 BOM, lowercasing, and replacing spaces/hyphens with `_`.
- Accept alias headers as in the plan.
- Parse frequency:
  ```rust
  fn parse_frequency_hz(raw: &str) -> Option<i64> {
      let value: f64 = raw.trim().parse().ok()?;
      if !value.is_finite() || value <= 0.0 { return None; }
      let hz = if value >= 1_000.0 { value } else { value * 1_000_000.0 };
      let hz = hz.round();
      (hz > 0.0 && hz <= 1e12).then_some(hz as i64)
  }
  ```
- `ctcss` parse as `f64` positive or None.
- `lat`/`lon` parse only when both are in range (`-90..=90`, `-180..=180`); otherwise location `NULL` and record a skip reason.
- `external_id` = provided `id`/`external_id` else `format!("{callsign}:{freq_tx_hz}")`.
- JSON: accept array or `{ "repeaters": [...] }`/`{ "data": [...] }`.
- ZIP: use `zip::ZipArchive`; find the first `.csv` or `.json` entry, reject if none; enforce a decompressed size limit (for example 64 MiB) and single-entry processing.

- [ ] **Step 4: Implement upsert**

`upsert` runs one transaction and returns `RunStats { seen, changed }`.

For each repeater:

```sql
INSERT INTO external_sites
    (source, external_id, category, name, operator, location, tags,
     license, attribution, confidence, fetched_at, updated_at)
VALUES
    ('REPEATERBOOK', $1, 'REPEATER', $2, $2,
     CASE WHEN $3::float8 IS NULL OR $4::float8 IS NULL THEN NULL
          ELSE ST_SetSRID(ST_MakePoint($4, $3), 4326)::geography END,
     $5::jsonb, $6, $7, 'MEDIUM', now(), now())
ON CONFLICT (source, external_id) DO UPDATE
SET name = EXCLUDED.name,
    operator = EXCLUDED.operator,
    location = EXCLUDED.location,
    tags = EXCLUDED.tags,
    license = EXCLUDED.license,
    attribution = EXCLUDED.attribution,
    confidence = EXCLUDED.confidence,
    fetched_at = now(),
    updated_at = now()
RETURNING id, (xmax <> 0) AS updated
```

Then `DELETE FROM external_site_channels WHERE site_id = $1` and insert one channel:

```sql
INSERT INTO external_site_channels
    (site_id, freq_tx_hz, freq_rx_hz, mode, ctcss_hz, status)
VALUES ($1, $2, $3, $4, $5, 'UNKNOWN')
```

`tags` is `{"callsign": ..., "mode": ...}`. The license/attribution values are read from `source_catalog` in `run_once` and passed in.

Add a DB test:
- parse two rows, upsert, assert 2 sites + 2 channels;
- upsert the same rows, assert still 2 sites/channels;
- inject an invalid row that violates a channel constraint and assert the transaction rolls back with the previous data intact.

- [ ] **Step 5: Wire RepeaterBook into `run_once`**

- Query `source_catalog` for `enabled`, `license_status`, `license`, `attribution`.
- Require enabled + approved before claiming.
- Claim one import.
- `store.get(storage_key)`; parse; upsert; `mark_succeeded`.
- On parse/upsert error: `mark_failed` with a redacted error; return error so heartbeat/run record `FAILED`.
- `items_seen = repeaters.len()`, `items_changed = updated+inserted channels`.

Add integration test:
- put a CSV in `InMemory`, insert an `UPLOADED` row, call `run_once`, assert `SUCCEEDED`, external rows, one `worker_runs` OK, heartbeat OK.
- malformed CSV: status `FAILED`, error present, no external rows, run/heartbeat FAILED.

- [ ] **Step 6: Run the worker tests**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime
cargo test -p worker-runtime -- --ignored
```
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add RepeaterBook parser and upsert"
```

---

### Task 5: CLI, Docker image, and CI wiring

**Files:**
- Create: `backend/crates/worker-runtime/src/main.rs`
- Create: `backend/Dockerfile.worker-runtime`
- Modify: `.github/workflows/ci.yml` (images matrix and promote list)
- Modify: `deploy/coolify.md` (image table row)
- Modify: `backend/crates/worker-runtime/Cargo.toml` (add the binary target)

**Interfaces:**
- Consumes: `run_once` and `blob-store`.
- Produces: `worker-runtime run [--source repeaterbook] [--once]`, `WORKER_SOURCE` env fallback, and a `ghcr.io/.../worker-runtime` image.

- [ ] **Step 1: Implement the CLI**

Add to `backend/crates/worker-runtime/Cargo.toml`:

```toml
[[bin]]
name = "worker-runtime"
path = "src/main.rs"
```

```rust
#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    Run(RunArgs),
}

#[derive(Args)]
struct RunArgs {
    #[arg(long, env = "WORKER_SOURCE", default_value = "repeaterbook")]
    source: String,
    #[arg(long)]
    once: bool,
}
```

`run` builds `Sqlite`? No — `DATABASE_URL` + `blob-store::ManualImportStore::from_env()` and loops `run_once` every 300 s unless `--once`.

- [ ] **Step 2: Add a CLI smoke test**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
export S3_ENDPOINT='http://localhost:8333'
export S3_REGION='us-east-1'
export S3_ACCESS_KEY='any'
export S3_SECRET_KEY='any'
export S3_BUCKET='rf-raw'
cargo run -p worker-runtime -- run --source repeaterbook --once
```
Expected: exits 0 with no uploads (or a clear source-disabled error if the source is not approved).

- [ ] **Step 3: Add the Dockerfile**

Copy `Dockerfile.live-workers` and change the build package/binary:

```dockerfile
RUN cargo build --release -p worker-runtime --locked
...
COPY --from=builder /app/target/release/worker-runtime /app/worker-runtime
ENTRYPOINT ["/app/worker-runtime"]
CMD ["run"]
```

Do not install poppler or other ingestor-only tools.

- [ ] **Step 4: Add the image to CI**

In `.github/workflows/ci.yml`:

- add `worker-runtime` to the `images` matrix with `context: backend`, `file: Dockerfile.worker-runtime`;
- add `worker-runtime` to the `promote` image list;
- update the comment that says “Six cold Rust/frontend builds” to the new count.

Do not add it to the deploy script’s app UUID list yet; there is no Coolify app for it in this plan.

- [ ] **Step 5: Update the deployment guide**

Add a row to `deploy/coolify.md`:

```markdown
| `worker-runtime` | `ghcr.io/kubaeror/rf-platform/worker-runtime` | Shared image; one app per source with `WORKER_SOURCE=repeaterbook`; no port. |
```

- [ ] **Step 6: Run the build and CI-adjacent checks**

Run:
```bash
cd backend
cargo fmt --all --check
cargo clippy -p worker-runtime --all-targets -- -D warnings
cargo test -p worker-runtime
```
Expected: exit 0.

Build the image locally:
```bash
docker build -f backend/Dockerfile.worker-runtime -t rf-worker-runtime:test backend
```
Expected: image builds; do not push it manually.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/worker-runtime/src/main.rs backend/Dockerfile.worker-runtime \
        .github/workflows/ci.yml deploy/coolify.md
git commit -m "feat(worker): add runtime image and CLI"
```

---

### Task 6: Cross-stack verification

**Files:**
- No new files.

- [ ] **Step 1: Backend format, lint, workspace tests**

Run:
```bash
cd backend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
Expected: exit 0.

- [ ] **Step 2: DB suites**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime -- --ignored
cargo test -p api-server --test manual_imports -- --ignored
cargo test -p api-server --test manual_worker -- --ignored
cargo test -p api-server --test workers -- --ignored
```
Expected: all PASS.

- [ ] **Step 3: Schema check**

Run the scratch-database migration + `scripts/check-schema.sql` command from the M0 plan.
Expected: `schema checks passed`.

- [ ] **Step 4: Frontend regression**

Run:
```bash
cd frontend
npm test -- --run
npm run typecheck
npm run lint
npm run build
```
Expected: exit 0; M0 manual-import UI unchanged.

- [ ] **Step 5: Secret/path guard**

Run:
```bash
git grep -n "S3_SECRET\|S3_ACCESS_KEY\|storage_key\|archive" -- backend/crates/worker-runtime backend/crates/blob-store | head -40
```
Expected: no credential values; storage key appears only in DB/object code, never in a heartbeat/run error.

- [ ] **Step 6: Commit verification fixes**

Commit only if a check required a code change.

---

## Self-Review

- Spec coverage: one worker per source; manual claim state; RepeaterBook parser/upsert; worker heartbeat/runs; freshness via next RadioID plan; admin upload already M0. → Tasks 1–5.
- Explicitly deferred: RadioID AUTO_BULK, external-sites API/MVT/UI, source license editing, stale computation, S3 retention, Coolify app for the worker, and B2. Next plan consumes these interfaces.
- Type consistency: `RunStats`/`HeartbeatStatus` are the only run/heartbeat types; `ClaimedImport` is the only claim shape; `parse`/`upsert` are the RepeaterBook adapter boundary; `blob_store::ManualImportStore` replaces the API-local type.
- Review Focus tests: claim/SKIP LOCKED (Task 3), rollback on parse failure (Task 4), frequency boundaries (Task 4), idempotent upsert (Task 4), heartbeat/run on failure (Tasks 3–4), disabled source refusal (Task 3).
