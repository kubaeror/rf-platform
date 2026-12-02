# Source Freshness Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add the database and admin-visible foundation for per-source fetch budgets, conditional caching, freshness, and single-flight locks, so every future worker can obey free API limits and the admin can see honest source state.

**Architecture:** Migration 0021 adds `fetch_cache`, `fetch_budget`, and `source_freshness`, seeded from `source_catalog`. A new `fetch-runtime` library owns the policy and SQL primitives (retry/backoff, atomic budget reservation, conditional headers, cache/freshness recording, advisory lock). The API gains admin-only source list/detail/enable endpoints that join the catalog with freshness and budget state, and the frontend gains a grouped Sources page using the same category vocabulary as the Workers page. No worker fetches a live network in this plan; the runtime is exercised by unit and isolated-database tests.

**Tech Stack:** Rust 1.99 / edition 2024, Axum 0.8, SQLx 0.9 + PostgreSQL 18/PostGIS 3.7, Tokio, chrono, React 19, TanStack Query, MSW, Vitest.

**Spec:** `docs/superpowers/specs/` is not present in this repository; the binding specs are
`/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md`,
`/home/ubuntu/.opencode/plan/2026-12-01-manual-offline-workers.md`, and the
B1 / rate-limit / admin sections of
`/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md`.

## Global Constraints

- Free sources only: no paid, trial-only, or credit-card-required source may be enabled.
- Source API keys never appear in CI, tests, API responses, or logs. The API exposes only the `api_key_env` name.
- Enabling a source or worker requires `license_status = 'approved'`, `key_free = true`, and an auth mode in `FREE_NO_KEY`, `FREE_KEY`, `FREE_ACCOUNT`, `FREE_APPROVAL`, `RECIPROCITY`.
- External data never writes to the authoritative UKE `stations` / `network_sites` tables.
- Every schema change bumps `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`.
- Admin endpoints are mounted under the existing admin router (admin role + CSRF middleware).
- Tests never call the live network. Database tests use `#[sqlx::test]` and are `#[ignore]`d like the existing suites.
- Admin copy is Polish, matching the Workers page.
- No new runtime dependency is added to `api-server`; `fetch-runtime` is a sibling workspace crate.

## Review Focus

- A budget window that is exactly 24 hours old must reset, and `daily_limit = 0` must block every request without wrapping or underflow.
- `Retry-After` must accept both delta-seconds and HTTP-date forms; a malformed or absent value must not move `next_allowed_at` backwards.
- A 304 must refresh freshness and `fetched_at` without changing the stored content hash, because a 304 has no body to parse.
- Advisory-lock contention must return `None` and must release on both success and error; a leaked session lock would silently stop a source forever.
- Enabling a source must reject `pending` / `rejected` licenses and non-free auth modes while leaving the disabled row visible and editable back to disabled.

---

### Task 1: Fetch-runtime schema and freshness seed

**Files:**
- Create: `backend/migrations/0021_fetch_runtime.sql`
- Create: `backend/crates/api-server/tests/sources.rs`
- Modify: `backend/crates/api-server/src/lib.rs:38`
- Modify: `scripts/check-schema.sql` (append after the existing 0020 checks, before `\echo 'schema checks passed'`)

**Interfaces:**
- Consumes: `source_catalog(key, data_freshness, daily_budget, refresh_interval_secs, stale_after_secs)` from migration 0020.
- Produces: tables `fetch_cache(source_key, request_key, etag, last_modified, content_sha256, fetched_at, expires_at, next_allowed_at, status)`, `fetch_budget(source_key, daily_limit, used_today, window_started_at, min_interval_secs, last_request_at, next_allowed_at, updated_at)`, `source_freshness(source_key, last_success_at, last_attempt_at, last_error, data_freshness, stale_after_secs, stale, last_snapshot_key, updated_at)`; one seeded `source_freshness` row per `source_catalog` row.

- [ ] **Step 1: Write the failing schema test**

Create `backend/crates/api-server/tests/sources.rs` with:

```rust
//! Source catalog, freshness, and admin source API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test sources -- --ignored`

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn fetch_runtime_tables_and_freshness_seed_exist(pool: PgPool) {
    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT table_name
         FROM information_schema.tables
         WHERE table_schema = 'public'
           AND table_name IN ('fetch_cache', 'fetch_budget', 'source_freshness')
         ORDER BY table_name",
    )
    .fetch_all(&pool)
    .await
    .expect("fetch runtime tables");

    assert_eq!(
        tables,
        vec!["fetch_budget", "fetch_cache", "source_freshness"]
    );

    let catalog_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_catalog")
        .fetch_one(&pool)
        .await
        .expect("source catalog count");
    let freshness_rows: i64 = sqlx::query_scalar("SELECT count(*) FROM source_freshness")
        .fetch_one(&pool)
        .await
        .expect("source freshness count");

    assert_eq!(
        freshness_rows, catalog_rows,
        "every catalog source gets a freshness row"
    );

    let freshness: String =
        sqlx::query_scalar("SELECT data_freshness FROM source_freshness WHERE source_key = 'RRL'")
            .fetch_one(&pool)
            .await
            .expect("RRL freshness");
    assert_eq!(freshness, "DAILY");
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p api-server --test sources fetch_runtime_tables_and_freshness_seed_exist -- --ignored
```
Expected: FAIL with `relation "source_freshness" does not exist` (or a missing-table assertion).

- [ ] **Step 3: Create the migration**

Create `backend/migrations/0021_fetch_runtime.sql`:

```sql
-- Per-source HTTP cache, free-tier budget, and freshness state.
--
-- Workers reserve budget before every request, send conditional headers from
-- fetch_cache, and record the outcome in fetch_cache/source_freshness. These
-- tables are runtime state; source_catalog remains the curated description.

CREATE TABLE fetch_cache (
    source_key text NOT NULL REFERENCES source_catalog(key) ON DELETE CASCADE,
    request_key text NOT NULL,
    etag text,
    last_modified text,
    content_sha256 char(64),
    fetched_at timestamptz NOT NULL,
    expires_at timestamptz,
    next_allowed_at timestamptz,
    status text NOT NULL,
    PRIMARY KEY (source_key, request_key),
    CONSTRAINT fetch_cache_status_chk CHECK (
        status IN ('OK', 'NOT_MODIFIED', 'RATE_LIMITED', 'ERROR')
    ),
    CONSTRAINT fetch_cache_sha256_chk CHECK (
        content_sha256 IS NULL OR content_sha256 ~ '^[0-9a-f]{64}$'
    )
);

CREATE TABLE fetch_budget (
    source_key text PRIMARY KEY REFERENCES source_catalog(key) ON DELETE CASCADE,
    daily_limit bigint,
    used_today bigint NOT NULL DEFAULT 0,
    window_started_at timestamptz NOT NULL,
    min_interval_secs int NOT NULL DEFAULT 60,
    last_request_at timestamptz,
    next_allowed_at timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT fetch_budget_daily_limit_chk CHECK (daily_limit IS NULL OR daily_limit >= 0),
    CONSTRAINT fetch_budget_used_today_chk CHECK (used_today >= 0),
    CONSTRAINT fetch_budget_min_interval_chk CHECK (min_interval_secs >= 0)
);

CREATE TABLE source_freshness (
    source_key text PRIMARY KEY REFERENCES source_catalog(key) ON DELETE CASCADE,
    last_success_at timestamptz,
    last_attempt_at timestamptz,
    last_error text,
    data_freshness text NOT NULL DEFAULT 'UNKNOWN',
    stale_after_secs bigint,
    stale boolean NOT NULL DEFAULT false,
    last_snapshot_key text,
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT source_freshness_data_freshness_chk CHECK (
        data_freshness IN (
            'LIVE', 'HOURLY', 'DAILY', 'WEEKLY', 'MONTHLY', 'QUARTERLY',
            'YEARLY', 'ARCHIVAL', 'MANUAL', 'UNKNOWN'
        )
    ),
    CONSTRAINT source_freshness_stale_after_chk CHECK (
        stale_after_secs IS NULL OR stale_after_secs > 0
    )
);

CREATE INDEX fetch_cache_next_allowed_idx ON fetch_cache (next_allowed_at);
CREATE INDEX source_freshness_stale_idx ON source_freshness (stale) WHERE stale;

CREATE TRIGGER fetch_budget_set_updated_at
    BEFORE UPDATE ON fetch_budget
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();
CREATE TRIGGER source_freshness_set_updated_at
    BEFORE UPDATE ON source_freshness
    FOR EACH ROW EXECUTE FUNCTION set_updated_at();

INSERT INTO source_freshness (source_key, data_freshness)
SELECT key, data_freshness
FROM source_catalog
ON CONFLICT (source_key) DO NOTHING;
```

- [ ] **Step 4: Bump the expected schema version**

In `backend/crates/api-server/src/lib.rs`, change:

```rust
pub const EXPECTED_SCHEMA_VERSION: i64 = 20;
```

to:

```rust
pub const EXPECTED_SCHEMA_VERSION: i64 = 21;
```

- [ ] **Step 5: Extend `scripts/check-schema.sql`**

Append these blocks before the final `\echo 'schema checks passed'`:

```sql
-- 0021: per-source fetch cache, budget, and freshness state.
DO $$
DECLARE
    tbl text;
    expected text[] := ARRAY['fetch_cache', 'fetch_budget', 'source_freshness'];
BEGIN
    FOREACH tbl IN ARRAY expected LOOP
        IF to_regclass(format('public.%I', tbl)) IS NULL THEN
            RAISE EXCEPTION 'missing table %', tbl;
        END IF;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'fetch_cache:source_key,request_key,etag,last_modified,content_sha256,fetched_at,expires_at,next_allowed_at,status',
        'fetch_budget:source_key,daily_limit,used_today,window_started_at,min_interval_secs,last_request_at,next_allowed_at,updated_at',
        'source_freshness:source_key,last_success_at,last_attempt_at,last_error,data_freshness,stale_after_secs,stale,last_snapshot_key,updated_at'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        cols := string_to_array(split_part(spec, ':', 2), ',');
        FOREACH col IN ARRAY cols LOOP
            IF NOT EXISTS (
                SELECT 1
                FROM information_schema.columns
                WHERE table_schema = 'public'
                  AND table_name = tbl
                  AND column_name = col
            ) THEN
                RAISE EXCEPTION 'missing column %.%', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;

DO $$
DECLARE
    spec text;
    specs text[] := ARRAY[
        'fetch_cache:source_key,request_key',
        'fetch_budget:source_key',
        'source_freshness:source_key'
    ];
    tbl text;
    cols text[];
    col text;
BEGIN
    FOREACH spec IN ARRAY specs LOOP
        tbl := split_part(spec, ':', 1);
        cols := string_to_array(split_part(spec, ':', 2), ',');
        FOREACH col IN ARRAY cols LOOP
            IF NOT EXISTS (
                SELECT 1
                FROM information_schema.columns
                WHERE table_schema = 'public'
                  AND table_name = tbl
                  AND column_name = col
                  AND is_nullable = 'NO'
            ) THEN
                RAISE EXCEPTION 'column %.% must be NOT NULL', tbl, col;
            END IF;
        END LOOP;
    END LOOP;
END
$$;
```

Also update the header comment at the top of `scripts/check-schema.sql` from `0020_source_worker_catalog.sql` to `0021_fetch_runtime.sql`.

- [ ] **Step 6: Run the schema test to verify it passes**

Run the Step 2 command again.
Expected: PASS (`1 passed`).

- [ ] **Step 7: Commit**

```bash
git add backend/migrations/0021_fetch_runtime.sql \
        backend/crates/api-server/tests/sources.rs \
        backend/crates/api-server/src/lib.rs \
        scripts/check-schema.sql
git commit -m "feat(db): add fetch cache, budget, and source freshness"
```

---

### Task 2: `fetch-runtime` budget, cache, backoff, and lock primitives

**Files:**
- Create: `backend/crates/fetch-runtime/Cargo.toml`
- Create: `backend/crates/fetch-runtime/src/lib.rs`
- Create: `backend/crates/fetch-runtime/src/policy.rs`
- Create: `backend/crates/fetch-runtime/src/budget.rs`
- Create: `backend/crates/fetch-runtime/src/cache.rs`
- Create: `backend/crates/fetch-runtime/src/lock.rs`
- Modify: `backend/Cargo.toml` (workspace members)

**Interfaces:**
- Consumes: the three tables from Task 1.
- Produces:
  - `pub fn parse_retry_after(value: Option<&str>, now: DateTime<Utc>) -> Option<DateTime<Utc>>`
  - `pub fn backoff_delay(attempt: u32, base: Duration, max: Duration) -> Duration`
  - `pub struct BudgetReservation { pub allowed: bool, pub used_today: i64, pub daily_limit: Option<i64>, pub next_allowed_at: Option<DateTime<Utc>> }`
  - `pub async fn reserve_budget(pool: &PgPool, source_key: &str, now: DateTime<Utc>) -> Result<BudgetReservation>`
  - `pub struct ConditionalHeaders { pub etag: Option<String>, pub last_modified: Option<String> }`
  - `pub async fn conditional_headers(pool: &PgPool, source_key: &str, request_key: &str) -> Result<ConditionalHeaders>`
  - `pub async fn record_success(pool: &PgPool, source_key: &str, request_key: &str, now: DateTime<Utc>, etag: Option<&str>, last_modified: Option<&str>, content_sha256: &str) -> Result<()>`
  - `pub async fn record_not_modified(pool: &PgPool, source_key: &str, request_key: &str, now: DateTime<Utc>) -> Result<()>`
  - `pub enum ErrorStatus { Error, RateLimited }`
  - `pub async fn record_error(pool: &PgPool, source_key: &str, request_key: &str, now: DateTime<Utc>, status: ErrorStatus, message: &str, next_allowed_at: Option<DateTime<Utc>>) -> Result<()>`
  - `pub async fn with_source_lock<F, T>(pool: &PgPool, source_key: &str, operation: F) -> Result<Option<T>> where F: Future<Output = Result<T>>`

- [ ] **Step 1: Add the workspace member and crate manifest**

In `backend/Cargo.toml`, add `"crates/fetch-runtime",` to `members`.

Create `backend/crates/fetch-runtime/Cargo.toml`:

```toml
[package]
name = "fetch-runtime"
version = "0.1.0"
edition.workspace = true
rust-version.workspace = true
license.workspace = true

[lib]
name = "fetch_runtime"
path = "src/lib.rs"

[dependencies]
chrono = { version = "0.4.45", features = ["serde"] }
sqlx = { version = "0.9.0", features = ["runtime-tokio", "tls-rustls", "postgres", "chrono", "macros", "migrate"] }
thiserror = "2.0.21"
tracing = "0.1.44"
```

- [ ] **Step 2: Write the failing policy tests**

Create `backend/crates/fetch-runtime/src/policy.rs` with tests only:

```rust
use chrono::{DateTime, Duration, TimeZone, Utc};

pub fn parse_retry_after(value: Option<&str>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    todo!()
}

pub fn backoff_delay(attempt: u32, base: Duration, max: Duration) -> Duration {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[test]
    fn retry_after_accepts_delta_seconds() {
        assert_eq!(parse_retry_after(Some("120"), at(0)), Some(at(120)));
    }

    #[test]
    fn retry_after_accepts_http_date() {
        assert_eq!(
            parse_retry_after(Some("Thu, 01 Jan 2026 00:02:00 GMT"), at(0)),
            Some(at(120))
        );
    }

    #[test]
    fn retry_after_rejects_invalid_and_past_values() {
        assert_eq!(parse_retry_after(None, at(0)), None);
        assert_eq!(parse_retry_after(Some("later"), at(0)), None);
        assert_eq!(
            parse_retry_after(Some("Wed, 21 Oct 2015 07:28:00 GMT"), at(0)),
            None,
            "a date before now must not move the clock backwards"
        );
    }

    #[test]
    fn backoff_doubles_and_caps() {
        let base = Duration::seconds(5);
        let max = Duration::seconds(40);
        assert_eq!(backoff_delay(0, base, max), base);
        assert_eq!(backoff_delay(1, base, max), Duration::seconds(10));
        assert_eq!(backoff_delay(3, base, max), max);
        assert_eq!(backoff_delay(99, base, max), max);
    }
}
```

Create `backend/crates/fetch-runtime/src/lib.rs` with only:

```rust
pub mod policy;
```

Keep this file open through the next steps: each step adds its own module and re-export after the module's tests are written.

- [ ] **Step 3: Run the policy tests to verify they fail**

Run:
```bash
cd backend && cargo test -p fetch-runtime policy
```
Expected: FAIL (`not yet implemented`).

- [ ] **Step 4: Implement the policy functions**

Replace the two `todo!()` bodies in `policy.rs`:

```rust
pub fn parse_retry_after(value: Option<&str>, now: DateTime<Utc>) -> Option<DateTime<Utc>> {
    let value = value?.trim();
    if value.is_empty() {
        return None;
    }

    if let Ok(seconds) = value.parse::<i64>() {
        return (seconds >= 0).then(|| now + Duration::seconds(seconds));
    }

    let parsed = DateTime::parse_from_rfc2822(value).ok()?.with_timezone(&Utc);
    (parsed > now).then_some(parsed)
}

pub fn backoff_delay(attempt: u32, base: Duration, max: Duration) -> Duration {
    let factor = 1_i64.checked_shl(attempt.min(31)).unwrap_or(i64::MAX);
    base.saturating_mul(factor.try_into().unwrap_or(i32::MAX)).min(max)
}
```

- [ ] **Step 5: Run the policy tests to verify they pass**

Run:
```bash
cd backend && cargo test -p fetch-runtime policy
```
Expected: PASS (`4 passed`).

- [ ] **Step 6: Write the failing budget tests**

Create `backend/crates/fetch-runtime/src/budget.rs` with the public signatures and tests (bodies may be `todo!()` for the first run), and add `pub mod budget;` to `lib.rs`:

```rust
use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;

use crate::Result;

const BUDGET_WINDOW: Duration = Duration::hours(24);

pub struct BudgetReservation {
    pub allowed: bool,
    pub used_today: i64,
    pub daily_limit: Option<i64>,
    pub next_allowed_at: Option<DateTime<Utc>>,
}

pub async fn reserve_budget(
    _pool: &PgPool,
    _source_key: &str,
    _now: DateTime<Utc>,
) -> Result<BudgetReservation> {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn first_reservation_allows_and_second_waits_for_min_interval(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 10, refresh_interval_secs = 60 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();

        let first = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(first.allowed);
        assert_eq!(first.used_today, 1);
        assert_eq!(first.daily_limit, Some(10));

        let second = reserve_budget(&pool, "RRL", at(1)).await.unwrap();
        assert!(!second.allowed);
        assert_eq!(second.used_today, 1);
        assert_eq!(second.next_allowed_at, Some(at(60)));

        let third = reserve_budget(&pool, "RRL", at(60)).await.unwrap();
        assert!(third.allowed);
        assert_eq!(third.used_today, 2);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn daily_limit_zero_blocks_every_request(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 0, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();

        let reservation = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(!reservation.allowed);
        assert_eq!(reservation.used_today, 0);
        assert_eq!(reservation.daily_limit, Some(0));
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn old_window_resets_usage(pool: PgPool) {
        sqlx::query("UPDATE source_catalog SET daily_budget = 5, refresh_interval_secs = 0 WHERE key = 'RRL'")
            .execute(&pool)
            .await
            .unwrap();
        reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        sqlx::query(
            "UPDATE fetch_budget SET used_today = 5, window_started_at = $1 WHERE source_key = 'RRL'",
        )
        .bind(at(-25 * 3600))
        .execute(&pool)
        .await
        .unwrap();

        let reservation = reserve_budget(&pool, "RRL", at(0)).await.unwrap();
        assert!(reservation.allowed, "a 25-hour-old window resets");
        assert_eq!(reservation.used_today, 1);
    }
}
```

- [ ] **Step 7: Run the budget tests to verify they fail**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p fetch-runtime budget -- --ignored
```
Expected: FAIL (`not yet implemented`).

- [ ] **Step 8: Implement `reserve_budget`**

Add to `lib.rs` (keep `pub mod policy;` and `pub mod budget;` already there):

```rust
pub use budget::{BudgetReservation, reserve_budget};

#[derive(Debug, thiserror::Error)]
pub enum FetchRuntimeError {
    #[error("database error: {0}")]
    Database(#[from] sqlx::Error),
    #[error("unknown source: {0}")]
    UnknownSource(String),
}

pub type Result<T> = std::result::Result<T, FetchRuntimeError>;
```

Step 9 will add the `cache` and `lock` modules and their re-exports.

Implement `reserve_budget` with one transaction and one row lock:

```rust
pub async fn reserve_budget(
    pool: &PgPool,
    source_key: &str,
    now: DateTime<Utc>,
) -> Result<BudgetReservation> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_budget
             (source_key, daily_limit, window_started_at, min_interval_secs)
         SELECT key, daily_budget, $2, COALESCE(refresh_interval_secs, 60)
         FROM source_catalog
         WHERE key = $1
         ON CONFLICT (source_key) DO NOTHING",
    )
    .bind(source_key)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    #[derive(sqlx::FromRow)]
    struct BudgetRow {
        daily_limit: Option<i64>,
        used_today: i64,
        window_started_at: DateTime<Utc>,
        min_interval_secs: i32,
        last_request_at: Option<DateTime<Utc>>,
        next_allowed_at: Option<DateTime<Utc>>,
    }

    let row = sqlx::query_as::<_, BudgetRow>(
        "SELECT daily_limit, used_today, window_started_at, min_interval_secs,
                last_request_at, next_allowed_at
         FROM fetch_budget
         WHERE source_key = $1
         FOR UPDATE",
    )
    .bind(source_key)
    .fetch_optional(&mut *tx)
    .await?;

    let Some(row) = row else {
        tx.rollback().await?;
        return Err(FetchRuntimeError::UnknownSource(source_key.to_string()));
    };

    let mut used_today = row.used_today;
    let mut window_started_at = row.window_started_at;
    if now - window_started_at >= BUDGET_WINDOW {
        used_today = 0;
        window_started_at = now;
    }

    let interval_end = row
        .last_request_at
        .map(|last| last + Duration::seconds(i64::from(row.min_interval_secs)));
    let mut next_allowed_at = row.next_allowed_at.max(interval_end);

    let within_interval = next_allowed_at.is_some_and(|next| next > now);
    let at_limit = row.daily_limit.is_some_and(|limit| used_today >= limit);
    let allowed = !within_interval && !at_limit;

    if allowed {
        used_today += 1;
        next_allowed_at = Some(now + Duration::seconds(i64::from(row.min_interval_secs)));
    } else if at_limit && !within_interval {
        next_allowed_at = Some(window_started_at + BUDGET_WINDOW);
    }

    sqlx::query(
        "UPDATE fetch_budget
         SET daily_limit = $2, used_today = $3, window_started_at = $4,
             min_interval_secs = $5, last_request_at = CASE WHEN $6 THEN $7 ELSE last_request_at END,
             next_allowed_at = $8
         WHERE source_key = $1",
    )
    .bind(source_key)
    .bind(row.daily_limit)
    .bind(used_today)
    .bind(window_started_at)
    .bind(row.min_interval_secs)
    .bind(allowed)
    .bind(now)
    .bind(next_allowed_at)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;

    Ok(BudgetReservation {
        allowed,
        used_today,
        daily_limit: row.daily_limit,
        next_allowed_at,
    })
}
```

`Option<DateTime<Utc>>::max` is available because `Option<T: Ord>` is `Ord`. If the compiler rejects it, use `match (row.next_allowed_at, interval_end) { ... }`.

- [ ] **Step 9: Write the failing cache and lock tests**

Create `backend/crates/fetch-runtime/src/cache.rs`:

```rust
use chrono::{DateTime, Utc};
use sqlx::PgPool;

use crate::Result;

pub struct ConditionalHeaders {
    pub etag: Option<String>,
    pub last_modified: Option<String>,
}

pub enum ErrorStatus {
    Error,
    RateLimited,
}

impl ErrorStatus {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Error => "ERROR",
            Self::RateLimited => "RATE_LIMITED",
        }
    }
}

pub async fn conditional_headers(
    _pool: &PgPool,
    _source_key: &str,
    _request_key: &str,
) -> Result<ConditionalHeaders> {
    todo!()
}

pub async fn record_success(
    _pool: &PgPool,
    _source_key: &str,
    _request_key: &str,
    _now: DateTime<Utc>,
    _etag: Option<&str>,
    _last_modified: Option<&str>,
    _content_sha256: &str,
) -> Result<()> {
    todo!()
}

pub async fn record_not_modified(
    _pool: &PgPool,
    _source_key: &str,
    _request_key: &str,
    _now: DateTime<Utc>,
) -> Result<()> {
    todo!()
}

pub async fn record_error(
    _pool: &PgPool,
    _source_key: &str,
    _request_key: &str,
    _now: DateTime<Utc>,
    _status: ErrorStatus,
    _message: &str,
    _next_allowed_at: Option<DateTime<Utc>>,
) -> Result<()> {
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::reserve_budget;
    use chrono::{Duration, TimeZone};

    fn at(seconds: i64) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap() + Duration::seconds(seconds)
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn success_stores_hash_and_headers_then_304_keeps_hash(pool: PgPool) {
        let hash = "a".repeat(64);
        record_success(&pool, "RRL", "/rrl.zip", at(0), Some("etag-1"), Some("lm-1"), &hash)
            .await
            .unwrap();

        let headers = conditional_headers(&pool, "RRL", "/rrl.zip").await.unwrap();
        assert_eq!(headers.etag.as_deref(), Some("etag-1"));
        assert_eq!(headers.last_modified.as_deref(), Some("lm-1"));

        record_not_modified(&pool, "RRL", "/rrl.zip", at(60)).await.unwrap();

        let (status, stored_hash): (String, String) = sqlx::query_as(
            "SELECT status, content_sha256 FROM fetch_cache WHERE source_key = 'RRL' AND request_key = '/rrl.zip'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "NOT_MODIFIED");
        assert_eq!(stored_hash, hash);

        let (last_success, stale): (Option<DateTime<Utc>>, bool) =
            sqlx::query_as("SELECT last_success_at, stale FROM source_freshness WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(last_success, Some(at(60)));
        assert!(!stale);
    }

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn rate_limit_records_error_and_moves_budget_clock(pool: PgPool) {
        // A real request reserves budget before it can receive a 429, so the
        // budget row exists by the time the error is recorded.
        reserve_budget(&pool, "RRL", at(0)).await.unwrap();

        record_error(
            &pool,
            "RRL",
            "/rrl.zip",
            at(0),
            ErrorStatus::RateLimited,
            "429",
            Some(at(120)),
        )
        .await
        .unwrap();

        let (status, next_allowed): (String, Option<DateTime<Utc>>) = sqlx::query_as(
            "SELECT status, next_allowed_at FROM fetch_cache WHERE source_key = 'RRL' AND request_key = '/rrl.zip'",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        assert_eq!(status, "RATE_LIMITED");
        assert_eq!(next_allowed, Some(at(120)));

        let (last_error, last_attempt): (Option<String>, Option<DateTime<Utc>>) =
            sqlx::query_as("SELECT last_error, last_attempt_at FROM source_freshness WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(last_error.as_deref(), Some("429"));
        assert_eq!(last_attempt, Some(at(0)));

        let budget_next: Option<DateTime<Utc>> =
            sqlx::query_scalar("SELECT next_allowed_at FROM fetch_budget WHERE source_key = 'RRL'")
                .fetch_one(&pool)
                .await
                .unwrap();
        assert_eq!(budget_next, Some(at(120)));
    }
}
```

Add `pub mod cache;` and `pub mod lock;` to `lib.rs` now, plus:

```rust
pub use cache::{
    ConditionalHeaders, ErrorStatus, conditional_headers, record_error, record_not_modified,
    record_success,
};
pub use lock::with_source_lock;
```

Create `backend/crates/fetch-runtime/src/lock.rs`:

```rust
use std::future::Future;

use sqlx::PgPool;

use crate::Result;

pub async fn with_source_lock<F, T>(
    _pool: &PgPool,
    _source_key: &str,
    _operation: F,
) -> Result<Option<T>>
where
    F: Future<Output = Result<T>>,
{
    todo!()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[sqlx::test(migrations = "../../migrations")]
    #[ignore]
    async fn lock_is_exclusive_and_released_after_the_operation(pool: PgPool) {
        let outer = with_source_lock(&pool, "RRL", async {
            let inner = with_source_lock(&pool, "RRL", async { Ok(1) }).await?;
            Ok(inner.is_none())
        })
        .await
        .unwrap()
        .unwrap();
        assert!(outer, "the nested acquisition must lose the lock");

        let again = with_source_lock(&pool, "RRL", async { Ok(7) })
            .await
            .unwrap();
        assert_eq!(again, Some(7), "the lock must be released after commit");
    }
}
```

- [ ] **Step 10: Run the cache/lock tests to verify they fail**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p fetch-runtime -- --ignored
```
Expected: FAIL with `not yet implemented`.

- [ ] **Step 11: Implement cache and lock**

In `cache.rs`:

- `conditional_headers`:
```rust
pub async fn conditional_headers(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
) -> Result<ConditionalHeaders> {
    let row: Option<(Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT etag, last_modified
         FROM fetch_cache
         WHERE source_key = $1 AND request_key = $2",
    )
    .bind(source_key)
    .bind(request_key)
    .fetch_optional(pool)
    .await?;

    let (etag, last_modified) = row.unwrap_or((None, None));
    Ok(ConditionalHeaders { etag, last_modified })
}
```

- `record_success`:
```rust
pub async fn record_success(
    pool: &PgPool,
    source_key: &str,
    request_key: &str,
    now: DateTime<Utc>,
    etag: Option<&str>,
    last_modified: Option<&str>,
    content_sha256: &str,
) -> Result<()> {
    let mut tx = pool.begin().await?;

    sqlx::query(
        "INSERT INTO fetch_cache
             (source_key, request_key, etag, last_modified, content_sha256,
              fetched_at, next_allowed_at, status)
         VALUES ($1, $2, $3, $4, $5, $6, NULL, 'OK')
         ON CONFLICT (source_key, request_key) DO UPDATE
         SET etag = EXCLUDED.etag,
             last_modified = EXCLUDED.last_modified,
             content_sha256 = EXCLUDED.content_sha256,
             fetched_at = EXCLUDED.fetched_at,
             next_allowed_at = NULL,
             status = 'OK'",
    )
    .bind(source_key)
    .bind(request_key)
    .bind(etag)
    .bind(last_modified)
    .bind(content_sha256)
    .bind(now)
    .execute(&mut *tx)
    .await?;

    mark_fresh(&mut tx, source_key, now).await?;
    tx.commit().await?;
    Ok(())
}
```

- `record_not_modified`: same upsert but omit hash/headers and set status `NOT_MODIFIED`, and `fetched_at = $3`; then `mark_fresh`.
- `record_error`: upsert status/message, set `next_allowed_at`; update freshness `last_attempt_at`, `last_error`; if `next_allowed_at` is Some, update `fetch_budget`.
- Add a private `mark_fresh` helper that updates `source_freshness`:
```rust
async fn mark_fresh(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    source_key: &str,
    now: DateTime<Utc>,
) -> Result<()> {
    sqlx::query(
        "UPDATE source_freshness
         SET last_success_at = $2, last_attempt_at = $2, last_error = NULL,
             stale = false
         WHERE source_key = $1",
    )
    .bind(source_key)
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
```

In `lock.rs`:
```rust
pub async fn with_source_lock<F, T>(
    pool: &PgPool,
    source_key: &str,
    operation: F,
) -> Result<Option<T>>
where
    F: Future<Output = Result<T>>,
{
    let mut tx = pool.begin().await?;
    let acquired: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtextextended($1, 0))",
    )
    .bind(source_key)
    .fetch_one(&mut *tx)
    .await?;

    if !acquired {
        tx.rollback().await?;
        return Ok(None);
    }

    let value = operation.await?;
    tx.commit().await?;
    Ok(Some(value))
}
```

- [ ] **Step 12: Run the full runtime test suite**

Run:
```bash
cd backend
cargo test -p fetch-runtime
set -a; . ../.env; set +a
cargo test -p fetch-runtime -- --ignored
```
Expected: unit tests PASS; database tests PASS against the local PostGIS/Redis.

- [ ] **Step 13: Commit**

```bash
git add backend/Cargo.toml backend/crates/fetch-runtime
git commit -m "feat(fetch): add budget, cache, freshness, and lock runtime"
```

---

### Task 3: Admin sources API

**Files:**
- Create: `backend/crates/api-server/src/db/sources.rs`
- Create: `backend/crates/api-server/src/routes/sources.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs` (export `sources`)
- Modify: `backend/crates/api-server/src/models.rs` (source response/query models)
- Modify: `backend/crates/api-server/src/routes/mod.rs` (export `sources`)
- Modify: `backend/crates/api-server/src/lib.rs` (merge the sources router into the admin router)
- Modify: `backend/crates/api-server/tests/sources.rs` (append API tests)

**Interfaces:**
- Consumes: `fetch_budget`, `source_freshness` (Task 1) and `source_catalog`.
- Produces:
  - `GET /api/v1/admin/sources` → `{ "sources": SourceStatus[] }`
  - `GET /api/v1/admin/sources/{key}` → `SourceStatus`
  - `PATCH /api/v1/admin/sources/{key}` with `{ "enabled": bool }` → `SourceStatus`
  - `SourceStatus` wire fields: `key`, `name`, `category`, `license`, `attribution`, `enabled`, `auth_mode`, `key_free`, `api_key_env`, `terms_url`, `license_status`, `privacy_review`, `data_freshness`, `refresh_interval_secs`, `daily_budget`, `bulk_source_url`, `stale_after_secs`, `confidence`, `updated_at`, `last_success_at`, `last_attempt_at`, `last_error`, `stale`, `last_snapshot_key`, `budget_used_today`, `budget_daily_limit`, `budget_next_allowed_at`.

- [ ] **Step 1: Write the failing API tests**

Append to `backend/crates/api-server/tests/sources.rs`:

```rust
use axum::Router;
use axum::http::{Method, StatusCode};
use axum::response::Response;
use serde_json::{Value, json};

use common::{body_json, login_as_admin, request, send, state};

const IP_LIST: &str = "203.0.113.101";
const IP_FILTER: &str = "203.0.113.102";
const IP_SORT: &str = "203.0.113.103";
const IP_PATCH: &str = "203.0.113.104";
const IP_ANON: &str = "203.0.113.105";

async fn get(app: &Router, uri: &str, jar: &common::CookieJar, ip: &str) -> Response {
    send(app, request(Method::GET, uri, ip, jar, false, None)).await
}

async fn patch(
    app: &Router,
    uri: &str,
    jar: &common::CookieJar,
    ip: &str,
    body: Value,
) -> Response {
    send(app, request(Method::PATCH, uri, ip, jar, true, Some(body))).await
}

fn source_names(body: &Value) -> Vec<String> {
    body["sources"]
        .as_array()
        .expect("sources array")
        .iter()
        .map(|source| source["key"].as_str().expect("source key").to_string())
        .collect()
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_list_is_admin_only_and_grouped_by_default(pool: PgPool) {
    let app = api_server::app(state(pool));
    let jar = login_as_admin(&app, "source-list", IP_LIST).await;

    let response = get(&app, "/api/v1/admin/sources", &jar, IP_LIST).await;
    assert_eq!(response.status(), StatusCode::OK);
    let body = body_json(response).await;
    let names = source_names(&body);
    assert_eq!(names.len(), 14);
    // Default order is category ASC, key ASC: LIVE_RF sorts before UKE_PL.
    assert_eq!(names.first().map(String::as_str), Some("BRANDMEISTER"));
    assert_eq!(names.last().map(String::as_str), Some("RRL"));
    assert!(body["sources"][0].get("api_key_env").is_some());

    let anonymous = request(Method::GET, "/api/v1/admin/sources", IP_ANON, &common::CookieJar::default(), false, None);
    assert_eq!(send(&app, anonymous).await.status(), StatusCode::UNAUTHORIZED);
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_list_filters_and_sort_are_validated(pool: PgPool) {
    let app = api_server::app(state(pool));
    let jar = login_as_admin(&app, "source-filter", IP_FILTER).await;

    let response = get(&app, "/api/v1/admin/sources?category=LIVE_RF", &jar, IP_FILTER).await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(source_names(&body_json(response).await), vec![
        "BRANDMEISTER", "FM_POLAND", "SONDEHUB", "WEBSDR"
    ]);

    let response = get(
        &app,
        "/api/v1/admin/sources?sort=name&order=desc",
        &jar,
        IP_SORT,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let names = source_names(&body_json(response).await);
    assert_eq!(names.first().map(String::as_str), Some("WebSDR"));

    for query in ["category=NOPE", "auth_mode=NOPE", "sort=nope", "order=desc"] {
        let response = get(
            &app,
            &format!("/api/v1/admin/sources?{query}"),
            &jar,
            IP_SORT,
        )
        .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST, "{query}");
    }
}

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn source_patch_enforces_license_and_reports_unknown(pool: PgPool) {
    let app = api_server::app(state(pool.clone()));
    let jar = login_as_admin(&app, "source-patch", IP_PATCH).await;

    sqlx::query(
        "INSERT INTO source_catalog (key, name, category, license_status, auth_mode, key_free)
         VALUES ('PENDING_SOURCE', 'Pending source', 'EXTERNAL_STATIC', 'pending', 'FREE_KEY', true)",
    )
    .execute(&pool)
    .await
    .unwrap();

    let response = patch(
        &app,
        "/api/v1/admin/sources/PENDING_SOURCE",
        &jar,
        IP_PATCH,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CONFLICT);

    let response = patch(
        &app,
        "/api/v1/admin/sources/PENDING_SOURCE",
        &jar,
        IP_PATCH,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], false);

    let response = patch(
        &app,
        "/api/v1/admin/sources/RRL",
        &jar,
        IP_PATCH,
        json!({ "enabled": true }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(body_json(response).await["enabled"], true);

    let response = patch(
        &app,
        "/api/v1/admin/sources/UNKNOWN",
        &jar,
        IP_PATCH,
        json!({ "enabled": false }),
    )
    .await;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p api-server --test sources -- --ignored
```
Expected: FAIL with `404` / missing route.

- [ ] **Step 3: Add the response and query models**

Append to `backend/crates/api-server/src/models.rs` (near the worker models):

```rust
/// One curated source joined with runtime freshness and budget state.
#[derive(Debug, Clone, Serialize)]
pub struct SourceStatus {
    pub key: String,
    pub name: String,
    pub category: String,
    pub license: Option<String>,
    pub attribution: Option<String>,
    pub enabled: bool,
    pub auth_mode: String,
    pub key_free: bool,
    /// Environment variable name only; the value is never stored or returned.
    pub api_key_env: Option<String>,
    pub terms_url: Option<String>,
    pub license_status: String,
    pub privacy_review: Option<String>,
    pub data_freshness: String,
    pub refresh_interval_secs: Option<i32>,
    pub daily_budget: Option<i32>,
    pub bulk_source_url: Option<String>,
    pub stale_after_secs: Option<i32>,
    pub confidence: String,
    pub updated_at: DateTime<Utc>,
    pub last_success_at: Option<DateTime<Utc>>,
    pub last_attempt_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub stale: bool,
    pub last_snapshot_key: Option<String>,
    pub budget_used_today: i64,
    pub budget_daily_limit: Option<i64>,
    pub budget_next_allowed_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SourcesResponse {
    pub sources: Vec<SourceStatus>,
}

#[derive(Debug, Deserialize)]
pub struct SourceListQuery {
    pub category: Option<String>,
    pub auth_mode: Option<String>,
    pub key_free: Option<String>,
    pub license_status: Option<String>,
    pub enabled: Option<String>,
    pub stale: Option<String>,
    pub q: Option<String>,
    pub sort: Option<String>,
    pub order: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct SourceUpdateRequest {
    pub enabled: bool,
}
```

- [ ] **Step 4: Add the DB module**

Create `backend/crates/api-server/src/db/sources.rs` with the select, filters, sort, and update. Use `QueryBuilder<Postgres>` exactly like `db/live.rs`:

```rust
const SOURCE_SELECT: &str = "\
    SELECT s.key, s.name, s.category, s.license, s.attribution, s.enabled,
           s.auth_mode, s.key_free, s.api_key_env, s.terms_url,
           s.license_status, s.privacy_review, s.data_freshness,
           s.refresh_interval_secs, s.daily_budget, s.bulk_source_url,
           s.stale_after_secs, s.confidence, s.updated_at,
           f.last_success_at, f.last_attempt_at, f.last_error,
           COALESCE(f.stale, false) AS stale, f.last_snapshot_key,
           COALESCE(b.used_today, 0) AS budget_used_today,
           b.daily_limit AS budget_daily_limit,
           b.next_allowed_at AS budget_next_allowed_at
    FROM source_catalog s
    LEFT JOIN source_freshness f ON f.source_key = s.key
    LEFT JOIN fetch_budget b ON b.source_key = s.key";
```

Define `SourceRow` with `#[derive(sqlx::FromRow)]`, `From<SourceRow> for SourceStatus`, constants, sort/order enums, `SourceFilters`, `list_sources`, `get_source`, `set_source_enabled` (`SourceEnableOutcome::{Updated, NotFound, NotApproved}`). Use `QueryBuilder` for filters:

- `category`, `auth_mode`, `license_status` equality.
- `key_free` / `enabled` / `stale` booleans.
- `q`: `(s.key ILIKE $n ESCAPE '\' OR s.name ILIKE $n ESCAPE '\')`.
- Default order: `s.category ASC, s.key ASC`; explicit sort appends `s.key ASC`.

`set_source_enabled` mirrors `live::set_worker_enabled` but on `source_catalog`:

```sql
WITH target AS (
    SELECT key, license_status, key_free, auth_mode
    FROM source_catalog
    WHERE key = $1
), updated AS (
    UPDATE source_catalog s
    SET enabled = $2
    FROM target t
    WHERE s.key = t.key
      AND (
          NOT $2
          OR (
              t.license_status = 'approved'
              AND t.key_free
              AND t.auth_mode IN (
                  'FREE_NO_KEY', 'FREE_KEY', 'FREE_ACCOUNT',
                  'FREE_APPROVAL', 'RECIPROCITY'
              )
          )
      )
    RETURNING s.key
)
SELECT EXISTS (SELECT 1 FROM target), EXISTS (SELECT 1 FROM updated)
```

- [ ] **Step 5: Add the route module and mount it**

Create `backend/crates/api-server/src/routes/sources.rs`:

```rust
use axum::Json;
use axum::Router;
use axum::extract::{Path, Query, State};
use axum::routing::{get, patch};

use crate::AppState;
use crate::db::sources::{self, SourceDirection, SourceEnableOutcome, SourceFilters, SourceOrder, SourceSort};
use crate::error::ApiError;
use crate::models::{SourceListQuery, SourceStatus, SourceUpdateRequest, SourcesResponse};

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/api/v1/admin/sources", get(list_sources))
        .route(
            "/api/v1/admin/sources/{key}",
            get(get_source).patch(update_source),
        )
}
```

Handlers:
- `list_sources`: normalize/validate filters against `SOURCE_CATEGORIES`, `SOURCE_AUTH_MODES`, `SOURCE_LICENSE_STATUSES`; parse `key_free`/`enabled`/`stale` with a shared `parse_bool`; parse sort/order; reject `order` without `sort`.
- `get_source`: `sources::get_source(...).await?.map(Json).ok_or_else(|| ApiError::not_found("nie znaleziono źródła"))`.
- `update_source`: `Extension<CurrentUser>`, match outcome, `tracing::info!` audit, then read back and return.

Mount:
- `backend/crates/api-server/src/routes/mod.rs`: add `pub mod sources;`.
- `backend/crates/api-server/src/db/mod.rs`: add `pub mod sources;`.
- `backend/crates/api-server/src/lib.rs`: add `.merge(routes::sources::router())` to the `admin` router before `route_layer`.

- [ ] **Step 6: Run the source API tests to verify they pass**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p api-server --test sources -- --ignored
```
Expected: all source tests PASS (including the schema test from Task 1).

- [ ] **Step 7: Commit**

```bash
git add backend/crates/api-server/src/db/sources.rs \
        backend/crates/api-server/src/routes/sources.rs \
        backend/crates/api-server/src/db/mod.rs \
        backend/crates/api-server/src/routes/mod.rs \
        backend/crates/api-server/src/models.rs \
        backend/crates/api-server/src/lib.rs \
        backend/crates/api-server/tests/sources.rs
git commit -m "feat(api): add admin source catalog and freshness API"
```

---

### Task 4: Admin Sources page

**Files:**
- Create: `frontend/src/features/admin/sources/useSources.tsx`
- Create: `frontend/src/features/admin/sources/SourcesPage.tsx`
- Create: `frontend/src/features/admin/sources/sources.test.tsx`
- Create: `frontend/src/routes/AdminSourcesPage.tsx`
- Modify: `frontend/src/types/api.ts`
- Modify: `frontend/src/App.tsx`
- Modify: `frontend/src/features/shell/UserMenu.tsx`
- Modify: `frontend/src/features/shell/shell.test.tsx` (only if the existing nav assertion enumerates links)

**Interfaces:**
- Consumes: `GET /api/v1/admin/sources`, `GET /api/v1/admin/sources/{key}`, `PATCH /api/v1/admin/sources/{key}` from Task 3.
- Produces: `/admin/sources` route, nav entry “Źródła”, grouped table, filters, detail drawer, enable/disable confirmation.

- [ ] **Step 1: Add wire types**

Append to `frontend/src/types/api.ts`:

```ts
export type SourceSort =
  | 'key'
  | 'name'
  | 'category'
  | 'data_freshness'
  | 'last_success_at'
  | 'enabled'
  | 'updated_at'

export interface SourceStatus {
  key: string
  name: string
  category: string
  license: string | null
  attribution: string | null
  enabled: boolean
  auth_mode: string
  key_free: boolean
  api_key_env: string | null
  terms_url: string | null
  license_status: string
  privacy_review: string | null
  data_freshness: string
  refresh_interval_secs: number | null
  daily_budget: number | null
  bulk_source_url: string | null
  stale_after_secs: number | null
  confidence: string
  updated_at: string
  last_success_at: string | null
  last_attempt_at: string | null
  last_error: string | null
  stale: boolean
  last_snapshot_key: string | null
  budget_used_today: number
  budget_daily_limit: number | null
  budget_next_allowed_at: string | null
}

export interface SourcesResponse {
  sources: SourceStatus[]
}
```

- [ ] **Step 2: Write the failing page tests**

Create `frontend/src/features/admin/sources/sources.test.tsx` following the Workers test harness. Cover:

1. `renders seeded sources grouped by category` — MSW returns two sources in `UKE_PL` and `LIVE_RF`; assert `admin-sources-page`, category headings `UKE_PL` / `LIVE_RF`, rows.
2. `filters and sorts send validated query parameters` — click category `LIVE_RF`, assert request URL has `category=LIVE_RF`; click the `Nazwa` header, assert `sort=name&order=asc`.
3. `stale and license badges are visible` — source with `stale: true`, `license_status: 'pending'`, `key_free: false`; assert “Nieświeże”, “Licencja: pending”, “Klucz: płatny”。
4. `detail drawer shows provenance without secrets` — open “Szczegóły”; assert attribution, terms URL, `api_key_env` name, budget `3 / 10`, last error; assert the secret value is absent (fixture contains only the env name).
5. `enable toggle patches the source and surfaces a license conflict` — first PATCH returns 200, then a second source returns 409; assert toast/error text.

Use `http.get('/api/v1/admin/sources', ...)` and `http.patch('/api/v1/admin/sources/:key', ...)`. Render `AdminSourcesPage` from `@/routes/AdminSourcesPage` with route `/admin/sources`.

- [ ] **Step 3: Run the tests to verify they fail**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/sources/sources.test.tsx
```
Expected: FAIL because the route/page do not exist.

- [ ] **Step 4: Implement `useSources.tsx`**

Include:
- `SOURCES_REFETCH_INTERVAL_MS = 30_000`, `SOURCES_SEARCH_DEBOUNCE_MS = 250`.
- `SOURCE_CATEGORIES` re-exported from `WORKER_CATEGORY_ORDER`.
- `SOURCE_AUTH_MODES`, `SOURCE_LICENSE_STATUSES`, `SOURCE_FRESHNESS`.
- `groupSourcesByCategory` (same canonical/unknown-last behavior as workers).
- Polish labels: auth modes (`Bez klucza`, `Darmowy klucz`, `Darmowe konto`, `Wymaga zgody`, `Wzajemność`, `Ograniczone`, `Brak API`, `Płatne`), license statuses, freshness (`LIVE`, `HOURLY`, ... with Polish descriptions).
- `SourceCategoryBadge`, `SourceEnabledBadge`, `SourceLicenseBadge`, `SourceStaleBadge`, `SourceKeyBadge`, `formatSourceBudget(used, limit)`.
- `useSources(params)`, `useSourceDetail(key)`, `useUpdateSourceEnabled()` invalidating `['admin-sources']` and `['admin-source', key]`.

- [ ] **Step 5: Implement `SourcesPage.tsx`**

Mirror the Workers page structure:
- Filters: category, auth mode, key free (`true`/`false`), license status, enabled, stale, search.
- Sortable headers: `key` (Źródło), `name` (Nazwa), `category` (Kategoria), `data_freshness` (Świeżość), `last_success_at` (Ostatni sukces), `enabled` (Flaga), `updated_at` (Aktualizacja).
- Grouped `TableBody` sections by category with `data-testid="source-category-group"`.
- Columns: source key/name + key badge + stale badge; category; auth mode + key free; license status; freshness; last success; budget `used / limit`; enabled badge; actions.
- Detail `Sheet`: all catalog fields, terms URL as link, `api_key_env` label “Zmienna klucza (nazwa)”, budget, next allowed, last error, snapshot key. Never render a secret value.
- Confirmation `Dialog` for enable/disable; on `ApiError` status 409 show “Źródło nie ma zatwierdzonej licencji lub nie jest darmowe.”
- Empty/loading/error states in Polish.

- [ ] **Step 6: Add the route and navigation**

`frontend/src/routes/AdminSourcesPage.tsx`:

```tsx
import { Route, Routes } from 'react-router-dom'

import { SourcesPage } from '@/features/admin/sources/SourcesPage'
import { ProtectedRoute } from '@/features/auth/ProtectedRoute'

export function AdminSourcesPage() {
  return (
    <Routes>
      <Route element={<ProtectedRoute adminOnly />}>
        <Route path="*" element={<SourcesPage />} />
      </Route>
    </Routes>
  )
}
```

In `App.tsx`, add the lazy import and route next to the other admin routes:

```tsx
const AdminSourcesPage = lazy(() =>
  import('@/routes/AdminSourcesPage').then((module) => ({
    default: module.AdminSourcesPage,
  })),
)
```

```tsx
<Route path="/admin/sources" element={lazyRoute(<AdminSourcesPage />)} />
```

In `UserMenu.tsx`, import `RadioTower` from `lucide-react` and add before the Workers item:

```tsx
<DropdownMenuItem asChild>
  <Link to="/admin/sources">
    <RadioTower />
    Źródła
  </Link>
</DropdownMenuItem>
```

Update `shell.test.tsx` only if it asserts an exact admin link list.

- [ ] **Step 7: Run the page tests to verify they pass**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/sources/sources.test.tsx
```
Expected: all tests PASS.

- [ ] **Step 8: Run typecheck and build**

Run:
```bash
cd frontend
npm run typecheck
npm run build
```
Expected: both exit 0.

- [ ] **Step 9: Commit**

```bash
git add frontend/src/features/admin/sources \
        frontend/src/routes/AdminSourcesPage.tsx \
        frontend/src/types/api.ts \
        frontend/src/App.tsx \
        frontend/src/features/shell/UserMenu.tsx \
        frontend/src/features/shell/shell.test.tsx
git commit -m "feat(frontend): add admin sources and freshness page"
```

---

### Task 5: Cross-stack verification

**Files:**
- No new files. This task proves the branch.

**Interfaces:**
- Consumes: every deliverable from Tasks 1–4.
- Produces: green backend/frontend checks and a recorded ledger entry.

- [ ] **Step 1: Format and lint the backend**

Run:
```bash
cd backend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
```
Expected: exit 0 for both.

- [ ] **Step 2: Run the backend unit suites**

Run:
```bash
cd backend && cargo test --workspace
```
Expected: all non-ignored tests PASS.

- [ ] **Step 3: Run the database suites touched by this plan**

Run:
```bash
cd backend
set -a; . ../.env; set +a
cargo test -p fetch-runtime -- --ignored
cargo test -p api-server --test sources -- --ignored
```
Expected: all tests PASS.

- [ ] **Step 4: Run the frontend suites and production build**

Run:
```bash
cd frontend
npm test -- --run
npm run build
```
Expected: all tests PASS; build exits 0.

- [ ] **Step 5: Verify no secret or network access was introduced**

Run:
```bash
git diff --stat origin/Master...HEAD
git grep -n "api_key_env\|API_KEY\|token\|secret" -- backend/crates/fetch-runtime frontend/src/features/admin/sources backend/crates/api-server/src/db/sources.rs
```
Expected: only env-variable names and documentation; no token values, no live fetch in tests.

- [ ] **Step 6: Commit any verification fixes**

If a check required a code change, commit it with a focused message. If everything was already clean, do not create an empty commit.

---

## Self-Review

- Spec coverage: rate-limit plan §`fetch_cache`/`fetch_budget`/`source_freshness`, conditional GET, 429/Retry-After, single-flight, stale flags → Tasks 1–2; B1/M0 admin source catalog, filters, detail, license/key visibility, enable gate → Tasks 3–4; schema version/check-schema → Task 1; no CI secrets → Global Constraints and Task 5.
- Deliberately out of scope for this plan: manual-import upload/S3, external-sites API/MVT, actual HTTP fetch loop, and worker rollout. They follow in the next plans and consume these interfaces.
- Type consistency: `SourceStatus` fields match the SQL aliases; `SourceSort` matches the API allowlist; `ErrorStatus` is reused by cache tests; `BudgetReservation` is the only budget return type.
- Review Focus tests: exact-24h reset (`old_window_resets_usage`), zero limit (`daily_limit_zero_blocks_every_request`), HTTP-date/invalid `Retry-After` (`retry_after_*`), 304 hash preservation (`success_stores_hash_and_headers_then_304_keeps_hash`), lock contention/release (`lock_is_exclusive_and_released_after_the_operation`), enable gate (`source_patch_enforces_license_and_reports_unknown`).
