# RadioID AUTO_BULK Worker Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship 2b-B: the RadioID.net `AUTO_BULK` worker that downloads `user.csv`, respects the fetch budget/conditional GET, and upserts `callsign_directory` with heartbeat/run history.

**Architecture:** Reuse the existing `worker-runtime` crate and `worker-runtime` image. Add a `RADIOID` source/worker catalog seed, a streaming CSV parser plus batched `callsign_directory` upsert, and a RadioID adapter that uses `fetch-runtime` for budget, ETag/Last-Modified, 304/429 handling, and freshness. One image, one source per process (`WORKER_SOURCE=radioid`), no new deployable binary.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL, reqwest (rustls), `fetch-runtime`, `worker-runtime`, Tokio; existing Coolify image and migration job.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-manual-offline-workers.md` (RadioID daily CSV), `/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md` (conditional GET/budget/freshness), `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (one worker per source; callsign directory).

## Global Constraints

- Free source only; no key required (`FREE_NO_KEY`). No source credential enters CI.
- One deployable worker per source; the shared image selects exactly one source via `WORKER_SOURCE`.
- RadioID writes only `callsign_directory`; it never touches UKE `stations`.
- Conditional GET, daily budget, single-flight lock, heartbeat, `worker_runs`, and `source_freshness` are mandatory.
- Tests never call the live network; use a local mock HTTP server.
- Every schema change bumps `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`.
- Store only public DMR ID/callsign/name/country metadata.

## Review Focus

- A 304 must update freshness/cache status and must not re-download or re-write callsign rows.
- A 429/5xx must record `next_allowed_at` from `Retry-After`/backoff and must not write partial callsign rows.
- Budget exhaustion must skip the HTTP request entirely; the next run sees `next_allowed_at`.
- CSV parsing must skip malformed/zero/negative `RADIO_ID` rows without failing the whole import; a failed batch must roll back.
- Re-downloading the same file must update existing `(source, dmr_id)` rows, not duplicate them.
- The worker must write OK/FAILED heartbeat and run rows; errors must not expose the full URL with query secrets (the URL is public here, but keep the pattern).

---

### Task 1: Migration 0024 and RADIOID seeds

**Files:**
- Create: `backend/migrations/0024_radioid_worker.sql`
- Create: `backend/crates/api-server/tests/radioid_worker.rs`
- Modify: `backend/crates/api-server/src/lib.rs` (schema 24)
- Modify: `scripts/check-schema.sql`
- Modify: `backend/crates/api-server/tests/workers.rs`
- Modify: `backend/crates/api-server/tests/data_status.rs`
- Modify: `backend/crates/api-server/tests/sources.rs`

**Interfaces:**
- Consumes: `source_catalog`, `worker_catalog`, `source_freshness`.
- Produces: `RADIOID` source + `radioid` worker, both enabled/approved; schema 24.

- [ ] **Step 1: Write the failing migration test**

Create `backend/crates/api-server/tests/radioid_worker.rs`:

```rust
mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn radioid_source_and_worker_are_seeded(pool: PgPool) {
    let source: (bool, String, String, Option<String>) = sqlx::query_as(
        "SELECT enabled, license_status, acquisition_mode, bulk_source_url
         FROM source_catalog WHERE key = 'RADIOID'",
    )
    .fetch_one(&pool)
    .await
    .expect("radio source");
    assert!(source.0);
    assert_eq!(source.1, "approved");
    assert_eq!(source.2, "AUTO_BULK");
    assert_eq!(
        source.3.as_deref(),
        Some("https://database.radioid.net/static/user.csv")
    );

    let worker: (bool, String, String) = sqlx::query_as(
        "SELECT enabled, fetch_mode, data_category
         FROM worker_catalog WHERE worker = 'radioid'",
    )
    .fetch_one(&pool)
    .await
    .expect("radio worker");
    assert!(worker.0);
    assert_eq!(worker.1, "HTTP_CSV");
    assert_eq!(worker.2, "CALLSIGNS");
}
```

- [ ] **Step 2: Run it to verify it fails**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test radioid_worker -- --ignored
```
Expected: FAIL because `RADIOID` is missing.

- [ ] **Step 3: Create migration 0024**

```sql
-- RadioID.net daily AUTO_BULK callsign directory.

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, bulk_source_url,
     refresh_interval_secs, daily_budget, stale_after_secs, confidence)
VALUES
    ('RADIOID', 'RadioID.net', 'EXTERNAL_STATIC',
     'RadioID.net public DMR ID database', 'RadioID.net', true,
     'FREE_NO_KEY', true, 'approved', 'DAILY', 'AUTO_BULK',
     'https://database.radioid.net/static/user.csv', 86400, 4, 172800, 'HIGH')
ON CONFLICT (key) DO NOTHING;

INSERT INTO worker_catalog
    (worker, source_key, category, data_category, worker_kind, fetch_mode,
     deployment_kind, health_mode, schedule, priority, enabled, needs_network,
     needs_secrets, retention_days)
VALUES
    ('radioid', 'RADIOID', 'EXTERNAL_STATIC', 'CALLSIGNS', 'FETCH_SYNC',
     'HTTP_CSV', 'service', 'interval', '86400s', 100, true, true, false, NULL)
ON CONFLICT (worker) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
VALUES ('RADIOID', 'DAILY')
ON CONFLICT (source_key) DO NOTHING;
```

- [ ] **Step 4: Schema/check-schema and existing count tests**

Bump `EXPECTED_SCHEMA_VERSION` to 24.

In `scripts/check-schema.sql`:
- update the header to `0024_radioid_worker.sql`;
- add `RADIOID` to the seeded source array;
- add `radioid` to the seeded worker array.

Update existing DB tests:
- `workers.rs`: source count 17, worker count 6, add the RADIOID source metadata row and radioid worker tuple, expected list order;
- `data_status.rs`: empty seeded workers 6;
- `sources.rs`: seeded source count 17.

- [ ] **Step 5: Run the migration and seed tests**

```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test radioid_worker -- --ignored
cargo test -p api-server --test workers -- --ignored
cargo test -p api-server --test data_status -- --ignored
cargo test -p api-server --test sources -- --ignored
```
Expected: all PASS.

- [ ] **Step 6: Commit**

```bash
git add backend/migrations/0024_radioid_worker.sql \
        backend/crates/api-server/tests/radioid_worker.rs \
        backend/crates/api-server/tests/workers.rs \
        backend/crates/api-server/tests/data_status.rs \
        backend/crates/api-server/tests/sources.rs \
        backend/crates/api-server/src/lib.rs \
        scripts/check-schema.sql
git commit -m "feat(db): seed the RadioID callsign worker"
```

---

### Task 2: RadioID CSV parser and batched upsert

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/radioid.rs`
- Create: `backend/crates/worker-runtime/tests/radioid.rs`
- Modify: `backend/crates/worker-runtime/src/sources/mod.rs`

**Interfaces:**
- Produces:
  - `RadioIdEntry { dmr_id: i64, callsign: String, name: Option<String>, country: Option<String> }`
  - `ParseReport { entries: Vec<RadioIdEntry>, skipped: i64, errors: Vec<String> }`
  - `parse_csv(bytes: &[u8]) -> anyhow::Result<ParseReport>`
  - `upsert(pool, &[RadioIdEntry]) -> anyhow::Result<RunStats>`

- [ ] **Step 1: Write failing parser/upsert tests**

`tests/radioid.rs`:

```rust
use worker_runtime::sources::radioid::{parse_csv, upsert};

#[test]
fn parses_radioid_headers_and_skips_bad_ids() {
    let csv = b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,CITY,STATE,COUNTRY\n\
1023007,VA3BOC,Hans,,Cornwall,Ontario,Canada\n\
0,BAD,,,,\n\
1023008,VE3JMR,Mark,,Niagara Falls,Ontario,Canada\n";
    let report = parse_csv(csv).unwrap();
    assert_eq!(report.entries.len(), 2);
    assert_eq!(report.skipped, 1);
    assert_eq!(report.entries[0].dmr_id, 1_023_007);
    assert_eq!(report.entries[0].callsign, "VA3BOC");
    assert_eq!(report.entries[0].name.as_deref(), Some("Hans"));
    assert_eq!(report.entries[0].country.as_deref(), Some("Canada"));
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn upsert_is_idempotent_and_updates_names(pool: sqlx::PgPool) {
    let first = parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,Old,,PL\n").unwrap();
    let stats = upsert(&pool, &first.entries).await.unwrap();
    assert_eq!(stats.seen, 1);
    assert_eq!(stats.changed, 1);

    let second = parse_csv(b"RADIO_ID,CALLSIGN,FIRST_NAME,LAST_NAME,COUNTRY\n1,AAA,New,,PL\n").unwrap();
    upsert(&pool, &second.entries).await.unwrap();
    let (count, name): (i64, Option<String>) = sqlx::query_as(
        "SELECT (SELECT count(*) FROM callsign_directory WHERE source = 'RADIOID'),
                (SELECT name FROM callsign_directory WHERE source = 'RADIOID' AND dmr_id = 1)",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(name.as_deref(), Some("New"));
}
```

- [ ] **Step 2: Run to verify it fails**

```bash
cd backend && cargo test -p worker-runtime --test radioid
```
Expected: compile failure.

- [ ] **Step 3: Implement the parser and batched upsert**

- Normalize headers (BOM, lowercase, spaces/`-` to `_`).
- Aliases: `radio_id`/`dmr_id`/`id`, `callsign`, `first_name`, `last_name`, `name`, `country`.
- `dmr_id` must parse positive; callsign non-empty. `name` = trimmed `first_name` + `last_name`, or `name` alias.
- CSV `flexible(true)`, skip malformed records with counts.
- Upsert in chunks of 1000 in one transaction using `QueryBuilder`:
  ```sql
  INSERT INTO callsign_directory (source, dmr_id, callsign, name, country)
  VALUES (…), …
  ON CONFLICT (source, dmr_id) DO UPDATE
  SET callsign = EXCLUDED.callsign,
      name = EXCLUDED.name,
      country = EXCLUDED.country,
      updated_at = now()
  ```
- Return `RunStats { seen: entries.len(), changed: entries.len() }`.

- [ ] **Step 4: Run tests**

```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime --test radioid
cargo test -p worker-runtime --test radioid -- --ignored
```
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/worker-runtime/src/sources/radioid.rs \
        backend/crates/worker-runtime/src/sources/mod.rs \
        backend/crates/worker-runtime/tests/radioid.rs
git commit -m "feat(worker): add RadioID parser and upsert"
```

---

### Task 3: RadioID HTTP adapter with budget and conditional GET

**Files:**
- Modify: `backend/crates/worker-runtime/Cargo.toml` (reqwest, dev tokio net)
- Modify: `backend/crates/worker-runtime/src/run.rs`
- Modify: `backend/crates/worker-runtime/src/main.rs`
- Create: `backend/crates/worker-runtime/tests/radioid_run.rs`

**Interfaces:**
- Consumes: `fetch_runtime::{reserve_budget, conditional_headers, record_success, record_not_modified, record_error, ErrorStatus}`, `fetch_runtime::policy::parse_retry_after`, `radioid::{parse_csv, upsert}`.
- Produces: `WorkerSource::RadioId`, `WorkerSource::interval() -> Duration` (300 s RepeaterBook, 86 400 s RadioID), `radioid::run(pool, policy)`; `--source radioid` CLI.

- [ ] **Step 1: Write failing adapter tests with a local mock server**

Use tokio `TcpListener` (add `net`/`io-util` dev features) to serve a fixed HTTP response. Test:

1. `radioid_run_downloads_and_upserts`:
   - update `source_catalog` RADIOID `bulk_source_url` to the mock URL, `refresh_interval_secs=0`, `daily_budget=10`;
   - run `run_once(&pool, &in_memory, WorkerSource::RadioId)`;
   - assert 2 `callsign_directory` rows, heartbeat OK, `worker_runs` 1, `fetch_cache` status `OK`, `source_freshness.last_success_at` set.
2. `radioid_304_does_not_rewrite_rows`:
   - server returns `200` with `ETag: "v1"` first, then `304` on a request carrying `If-None-Match: "v1"`;
   - second run returns `Some(RunStats { seen: 0, changed: 0 })`; cache status `NOT_MODIFIED`; callsign count unchanged; freshness moves.
3. `radioid_429_sets_next_allowed_and_returns_error`:
   - server returns `429` with `Retry-After: 60`; run errors; `fetch_budget.next_allowed_at` is in the future; no callsign writes.

If a full mock server is too heavy, extract `fetch_url` behind a trait and use a stub; do not call the live network.

- [ ] **Step 2: Run to verify failure**

```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p worker-runtime --test radioid_run -- --ignored
```
Expected: compile failure / unsupported source.

- [ ] **Step 3: Implement `radioid::run`**

- Load `bulk_source_url` in `SourcePolicy` (add field).
- `now = Utc::now()`; `request_key = url`.
- `reserve_budget`; if not allowed return `Ok(Some(RunStats::default()))` and log next allowed.
- `conditional_headers`; send `If-None-Match`/`If-Modified-Since`.
- `reqwest::Client` with 60 s timeout and `rf-platform-radioid/0.1` user agent.
- Match status:
  - `304`: `record_not_modified`; return 0.
  - `429`/`5xx`: parse `Retry-After`; `record_error` with `RateLimited`/`Error` and next allowed; bail.
  - non-success other: `record_error` with Error; bail.
  - `200`: enforce max 64 MiB using `Content-Length` and body length; hash body; `parse_csv`; `upsert`; `record_success` with ETag/Last-Modified; return stats.
- `run_inner` dispatches `RadioId` to `radioid::run` under the same source lock.
- `WorkerSource::RadioId` maps to `radioid`/`RADIOID`; CLI accepts `radioid`.
- Replace the global `EXPECTED_INTERVAL` with `WorkerSource::interval()`; `run_once` uses it for heartbeat, and `main` sleeps that interval.

- [ ] **Step 4: Run adapter tests**

Expected: all PASS.

- [ ] **Step 5: Commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add RadioID fetch and budget adapter"
```

---

### Task 4: Worker app docs and local smoke

**Files:**
- Modify: `deploy/coolify.md` (worker app example/env).
- No new image; `worker-runtime` image already exists.

- [ ] **Step 1: Document the RadioID app**

Add a row/example:

```markdown
| `rf-radioid-worker` | `worker-runtime` | `WORKER_SOURCE=radioid`; shares DB/S3 env; no port. |
```

- [ ] **Step 2: Local CLI smoke**

Use a scratch DB migrated through 0024 and a local mock/served CSV; do not hit the live network:
```bash
cd backend
DATABASE_URL=... WORKER_SOURCE=radioid cargo run -p worker-runtime -- run --once
```
Expected: exits 0 or a clear source/budget error; no panic.

- [ ] **Step 3: Commit**

```bash
git add deploy/coolify.md
git commit -m "docs(worker): add RadioID worker app"
```

---

### Task 5: Cross-stack verification

- [ ] `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
- [ ] DB suites: `worker-runtime --ignored`, `api-server --test radioid_worker`, `workers`, `data_status`, `sources`.
- [ ] Scratch DB migration through 0024 + `scripts/check-schema.sql`.
- [ ] Frontend regression: `npm test -- --run`, typecheck, lint, build.
- [ ] `cargo audit` with existing CI ignores; verify no new advisory.
- [ ] Commit any fixes.

## Self-Review

- Spec coverage: AUTO_BULK RadioID, free/no-key, daily cadence, conditional GET/budget, callsign directory, heartbeat/runs/freshness. → Tasks 1–3.
- Deferred: deployment app creation (Coolify), raw snapshot archive, stale computation, prune of absent DMR IDs, B2.
- Type consistency: `WorkerSource::RadioId`, `RadioIdEntry`, `ParseReport`, `RunStats` reused; CLI/source mapping one-to-one.
- Review Focus tests: 304, 429, budget, malformed CSV, idempotent upsert, heartbeat/run, no network in tests.
