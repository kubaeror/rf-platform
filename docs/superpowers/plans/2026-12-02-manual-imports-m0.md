# Manual Imports M0 Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Deliver the M0 manual-import inbox: a validated admin upload path with SHA-256, S3/SeaweedFS archive, history, retry/delete/download, and source acquisition-mode visibility. No parser worker is enabled in this plan.

**Architecture:** Migration 0022 adds `source_catalog.acquisition_mode` plus per-source manual file policy, extends `manual_imports` with the license confirmation, and seeds the first `SEMI_MANUAL`/`MANUAL_ONLY` sources. The API gains an S3-backed `ManualImportStore` and admin multipart endpoints; the frontend gains an `/admin/manual-imports` page and an upload dialog. Parsers and the generic manual-worker loop follow in the next plan (2b pilots), then B2.

**Tech Stack:** Rust 1.99 / edition 2024, Axum 0.8 (`multipart`), SQLx 0.9 + PostgreSQL/PostGIS, `object_store` 0.14 (S3/SeaweedFS), React 19, TanStack Query, MSW, Vitest.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-manual-offline-workers.md` (M0 + generic manual-import framework), `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (source/worker contract), `/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md` (freshness/license rules).

## Global Constraints

- Free sources only; no paid, trial-only, or credit-card-required source may be enabled.
- API keys never appear in CI, tests, API responses, or logs. The API exposes only the `api_key_env` name.
- Uploads are admin-only, CSRF-protected, extension/size validated, SHA-256 checksummed, and license-confirmed.
- Raw uploads are archived at `manual/<source>/<YYYY-MM-DD>/<sha256>/<upload-id>/<sanitized-filename>` in the existing S3/SeaweedFS bucket. Never trust a client filename as a path.
- Manual/archival data is never labeled live. `source_freshness`/`data_freshness` must say `MANUAL` or `ARCHIVAL`.
- No worker parses uploads in this plan; `UPLOADED` is a valid inbox state. Retry resets a `FAILED` row to `UPLOADED`.
- Every schema change bumps `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`.
- Tests never call the live network or a real S3 endpoint: use `object_store::memory::InMemory`.
- Admin copy is Polish.

## Review Focus

- A multipart upload must reject a missing/negative license confirmation, a disallowed extension, a file over the per-source limit, and an empty file **before** any object or database row is created.
- A file named `../../etc/passwd` or `a/b.csv` must be stored under a sanitized basename, never outside the `manual/<source>/...` prefix.
- A database insert failure after the object write must delete the object (or leave no orphan that the retry path would duplicate); a failed delete must not remove the database row silently.
- A source with `acquisition_mode = AUTO_BULK` or `DROP` must reject uploads even if an admin knows the key; disabled manual sources may receive inbox uploads but must remain visibly disabled.
- A retry must be accepted only for `FAILED`; delete only for `FAILED`; download must work for every status without exposing the storage key.

---

### Task 1: Migration 0022 and source/manual-import schema

**Files:**
- Create: `backend/migrations/0022_manual_imports.sql`
- Create: `backend/crates/api-server/tests/manual_imports.rs`
- Modify: `backend/crates/api-server/src/lib.rs:38`
- Modify: `scripts/check-schema.sql`
- Modify: `backend/crates/api-server/src/models.rs` (source fields only)
- Modify: `backend/crates/api-server/src/db/sources.rs` (source select/row fields)
- Modify: `backend/crates/api-server/src/routes/sources.rs` (acquisition-mode filter)
- Modify: `backend/crates/api-server/tests/sources.rs` (new source fields)

**Interfaces:**
- Consumes: `source_catalog`, `manual_imports`, `source_freshness` from migrations 0020/0021.
- Produces: `source_catalog.acquisition_mode` (`AUTO_BULK`, `AUTO_KEY`, `SEMI_MANUAL`, `MANUAL_ONLY`, `DROP`), `manual_file_types text[]`, `manual_max_bytes bigint`; `manual_imports.license_confirmed boolean`; seeded sources `REPEATERBOOK` (`SEMI_MANUAL`) and `KRRIT` (`MANUAL_ONLY`); `SourceStatus.acquisition_mode`, `manual_file_types`, `manual_max_bytes`.

- [ ] **Step 1: Write the failing schema/source test**

Create `backend/crates/api-server/tests/manual_imports.rs` with:

```rust
//! Manual import inbox and upload API tests.
//!
//! Run with a local PostGIS database and Redis:
//! `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
//!     REDIS_URL=redis://127.0.0.1:6379 \
//!     cargo test -p api-server --test manual_imports -- --ignored`

mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn manual_import_schema_and_seed_exist(pool: PgPool) {
    let columns: Vec<String> = sqlx::query_scalar(
        "SELECT column_name
         FROM information_schema.columns
         WHERE table_schema = 'public'
           AND table_name = 'source_catalog'
           AND column_name IN ('acquisition_mode', 'manual_file_types', 'manual_max_bytes')
         ORDER BY column_name",
    )
    .fetch_all(&pool)
    .await
    .expect("source acquisition columns");
    assert_eq!(
        columns,
        vec!["acquisition_mode", "manual_file_types", "manual_max_bytes"]
    );

    let license_confirmed: bool = sqlx::query_scalar(
        "SELECT EXISTS (
             SELECT 1
             FROM information_schema.columns
             WHERE table_schema = 'public'
               AND table_name = 'manual_imports'
               AND column_name = 'license_confirmed'
         )",
    )
    .fetch_one(&pool)
    .await
    .expect("manual_imports license_confirmed");
    assert!(license_confirmed);

    let modes: Vec<(String, String)> = sqlx::query_as(
        "SELECT key, acquisition_mode
         FROM source_catalog
         WHERE key IN ('RRL', 'BRANDMEISTER', 'REPEATERBOOK', 'KRRIT')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .expect("seeded acquisition modes");

    assert_eq!(
        modes,
        vec![
            ("BRANDMEISTER".to_string(), "AUTO_BULK".to_string()),
            ("KRRIT".to_string(), "MANUAL_ONLY".to_string()),
            ("REPEATERBOOK".to_string(), "SEMI_MANUAL".to_string()),
            ("RRL".to_string(), "AUTO_BULK".to_string()),
        ]
    );

    let freshness: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key IN ('REPEATERBOOK', 'KRRIT')",
    )
    .fetch_one(&pool)
    .await
    .expect("manual source freshness");
    assert_eq!(freshness, 2);
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_imports -- --ignored
```
Expected: FAIL because `acquisition_mode` or `license_confirmed` is missing.

- [ ] **Step 3: Create migration 0022**

Create `backend/migrations/0022_manual_imports.sql`:

```sql
-- Manual-import acquisition metadata and inbox upload fields.
--
-- `acquisition_mode` describes how a source receives data:
-- AUTO_BULK, AUTO_KEY, SEMI_MANUAL, MANUAL_ONLY, DROP.
-- Existing sources keep the default AUTO_BULK until their worker/runtime is
-- planned; manual sources are seeded disabled with pending licenses.

ALTER TABLE source_catalog
    ADD COLUMN acquisition_mode text NOT NULL DEFAULT 'AUTO_BULK',
    ADD COLUMN manual_file_types text[],
    ADD COLUMN manual_max_bytes bigint;

ALTER TABLE source_catalog
    ADD CONSTRAINT source_catalog_acquisition_mode_chk CHECK (
        acquisition_mode IN (
            'AUTO_BULK', 'AUTO_KEY', 'SEMI_MANUAL', 'MANUAL_ONLY', 'DROP'
        )
    ),
    ADD CONSTRAINT source_catalog_manual_file_types_chk CHECK (
        manual_file_types IS NULL OR cardinality(manual_file_types) > 0
    ),
    ADD CONSTRAINT source_catalog_manual_max_bytes_chk CHECK (
        manual_max_bytes IS NULL OR manual_max_bytes > 0
    );

ALTER TABLE manual_imports
    ADD COLUMN license_confirmed boolean NOT NULL DEFAULT false;

CREATE INDEX manual_imports_status_idx ON manual_imports (status);
CREATE INDEX manual_imports_source_uploaded_idx
    ON manual_imports (source_key, uploaded_at DESC, id DESC);

INSERT INTO source_catalog
    (key, name, category, license, attribution, enabled, auth_mode, key_free,
     license_status, data_freshness, acquisition_mode, manual_file_types,
     manual_max_bytes, terms_url)
VALUES
    (
        'REPEATERBOOK', 'RepeaterBook', 'EXTERNAL_STATIC',
        'RepeaterBook terms (non-commercial)', 'RepeaterBook', false,
        'FREE_APPROVAL', true, 'pending', 'MANUAL', 'SEMI_MANUAL',
        ARRAY['csv', 'json', 'zip'], 67108864,
        'https://www.repeaterbook.com/'
    ),
    (
        'KRRIT', 'KRRiT broadcast licences', 'EXTERNAL_STATIC',
        'KRRiT public pages/PDF', 'KRRiT', false,
        'NO_API', true, 'pending', 'ARCHIVAL', 'MANUAL_ONLY',
        ARRAY['pdf', 'zip'], 67108864,
        'https://www.gov.pl/web/krrit'
    )
ON CONFLICT (key) DO NOTHING;

INSERT INTO source_freshness (source_key, data_freshness)
SELECT key, data_freshness
FROM source_catalog
WHERE key IN ('REPEATERBOOK', 'KRRIT')
ON CONFLICT (source_key) DO NOTHING;
```

- [ ] **Step 4: Bump the schema version and check-schema**

Change `backend/crates/api-server/src/lib.rs` to:

```rust
pub const EXPECTED_SCHEMA_VERSION: i64 = 22;
```

In `scripts/check-schema.sql`:

- update the header to `0022_manual_imports.sql`;
- add `acquisition_mode,manual_file_types,manual_max_bytes` to the `source_catalog` column list;
- add `license_confirmed` to the `manual_imports` column list;
- add `source_catalog_acquisition_mode_chk`, `source_catalog_manual_file_types_chk`, and `source_catalog_manual_max_bytes_chk` to the CHECK list;
- add `manual_imports:license_confirmed` to the NOT NULL check list;
- add `REPEATERBOOK` and `KRRIT` to the seeded source array.

- [ ] **Step 5: Add the source wire fields**

In `backend/crates/api-server/src/models.rs`, add to `SourceStatus`:

```rust
pub acquisition_mode: String,
pub manual_file_types: Option<Vec<String>>,
pub manual_max_bytes: Option<i64>,
```

In `backend/crates/api-server/src/db/sources.rs`, add the fields to `SOURCE_SELECT`/`SourceRow`/`From<SourceRow>` and add an `acquisition_mode` filter in `SourceFilters` and `push_source_filters`:

```rust
if let Some(acquisition_mode) = &filters.acquisition_mode {
    query.push(" AND s.acquisition_mode = ");
    query.push_bind(acquisition_mode);
}
```

In `backend/crates/api-server/src/routes/sources.rs`, accept `acquisition_mode` in `SourceListQuery`, validate it against a new `SOURCE_ACQUISITION_MODES` constant, and pass it to `SourceFilters`.

- [ ] **Step 6: Extend the source API test**

In `backend/crates/api-server/tests/sources.rs`, assert that the detail response for `REPEATERBOOK` contains:

```rust
assert_eq!(body["acquisition_mode"], "SEMI_MANUAL");
assert_eq!(body["manual_max_bytes"], 67_108_864_i64);
assert_eq!(body["manual_file_types"], serde_json::json!(["csv", "json", "zip"]));
```

and that `GET /api/v1/admin/sources?acquisition_mode=MANUAL_ONLY` returns only `KRRIT`.

- [ ] **Step 7: Run the tests and schema check**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_imports -- --ignored
cargo test -p api-server --test sources -- --ignored
```
Expected: both PASS.

Then verify the full schema on a scratch database:
```bash
docker exec ingest-progress-postgis-1 dropdb -U rf --if-exists rf_schema_check
docker exec ingest-progress-postgis-1 createdb -U rf rf_schema_check
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_schema_check'
sqlx migrate run
docker exec -i ingest-progress-postgis-1 psql -U rf -d rf_schema_check -v ON_ERROR_STOP=1 < ../scripts/check-schema.sql
docker exec ingest-progress-postgis-1 dropdb -U rf --if-exists rf_schema_check
```
Expected: `schema checks passed`.

- [ ] **Step 8: Commit**

```bash
git add backend/migrations/0022_manual_imports.sql \
        backend/crates/api-server/tests/manual_imports.rs \
        backend/crates/api-server/tests/sources.rs \
        backend/crates/api-server/src/lib.rs \
        backend/crates/api-server/src/models.rs \
        backend/crates/api-server/src/db/sources.rs \
        backend/crates/api-server/src/routes/sources.rs \
        scripts/check-schema.sql
git commit -m "feat(db): add manual import acquisition metadata"
```

---

### Task 2: S3-backed manual-import store and app wiring

**Files:**
- Create: `backend/crates/api-server/src/manual_store.rs`
- Modify: `backend/crates/api-server/Cargo.toml`
- Modify: `backend/crates/api-server/src/lib.rs`
- Modify: `backend/crates/api-server/src/main.rs`

**Interfaces:**
- Consumes: `S3_ENDPOINT`, `S3_REGION`, `S3_ACCESS_KEY`, `S3_SECRET_KEY`, `S3_BUCKET`.
- Produces:
  - `pub struct ManualImportStore` (`Clone`)
  - `ManualImportStore::in_memory()`
  - `ManualImportStore::from_env_for(environment: Environment) -> anyhow::Result<Self>`
  - `pub fn object_key(source_key: &str, filename: &str, sha256: &str, now: DateTime<Utc>, upload_id: Uuid) -> String`
  - `pub async fn put(&self, key: &str, bytes: Bytes) -> Result<(), ManualStoreError>`
  - `pub async fn get(&self, key: &str) -> Result<Bytes, ManualStoreError>`
  - `pub async fn delete(&self, key: &str) -> Result<(), ManualStoreError>`
  - `AppState.manual_store: ManualImportStore`

- [ ] **Step 1: Add dependencies**

In `backend/crates/api-server/Cargo.toml`:

- change `axum` to include the `multipart` feature;
- add `object_store = { version = "0.14.2", default-features = false, features = ["aws"] }`;
- add `bytes = "1.10.1"`.

- [ ] **Step 2: Write the failing store tests**

Create `backend/crates/api-server/src/manual_store.rs` with tests first:

```rust
use bytes::Bytes;
use chrono::{DateTime, TimeZone, Utc};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn object_key_uses_a_sanitized_basename_and_prefix() {
        let now = Utc.with_ymd_and_hms(2026, 12, 2, 12, 0, 0).unwrap();
        let upload_id = Uuid::parse_str("00000000-0000-0000-0000-000000000001").unwrap();
        let key = object_key(
            "REPEATERBOOK",
            "../../etc/passwd",
            &"a".repeat(64),
            now,
            upload_id,
        );
        assert!(key.starts_with("manual/REPEATERBOOK/2026-12-02/"));
        assert!(!key.contains(".."));
        assert!(!key.contains("etc/passwd"));
        assert!(key.ends_with("/passwd"));
    }

    #[tokio::test]
    async fn in_memory_store_round_trips_and_deletes() {
        let store = ManualImportStore::in_memory();
        let key = "manual/TEST/2026-12-02/hash/file.csv";
        store.put(key, Bytes::from_static(b"a,b\n1,2\n")).await.unwrap();
        assert_eq!(
            store.get(key).await.unwrap(),
            Bytes::from_static(b"a,b\n1,2\n")
        );
        store.delete(key).await.unwrap();
        assert!(store.get(key).await.is_err());
    }
}
```

- [ ] **Step 3: Run the tests to verify they fail**

Run:
```bash
cd backend && cargo test -p api-server manual_store
```
Expected: compile failure because `manual_store` does not exist.

- [ ] **Step 4: Implement the store**

Implement `manual_store.rs`:

- `ManualImportStore` wraps `Arc<dyn object_store::ObjectStore>`.
- `in_memory()` uses `object_store::memory::InMemory`.
- `from_env()` requires all five S3 variables, validates the endpoint as `http`/`https`, builds `AmazonS3Builder` with `with_allow_http(endpoint.scheme() == "http")`, and returns a config error naming the missing variable (never its value).
- `put`/`get`/`delete` map `object_store::Error` to `ManualStoreError`.
- `object_key` uses `initials/…`? No: the exact layout is `manual/<source>/<YYYY-MM-DD>/<sha256>/<upload-id>/<sanitized-filename>`; sanitize to ASCII alphanumeric plus `.`, `-`, `_`, replace everything else with `_`, and fall back to `file`.

- [ ] **Step 5: Wire the store into `AppState`**

In `lib.rs`:

```rust
pub mod manual_store;
...
pub struct AppState {
    pub db: sqlx::PgPool,
    pub redis: deadpool_redis::Pool,
    pub config: Arc<ApiConfig>,
    pub manual_store: manual_store::ManualImportStore,
}
```

`AppState::from_config` (test constructors) uses `ManualImportStore::in_memory()`. In `main.rs`, build the production state with:

```rust
manual_store: api_server::manual_store::ManualImportStore::from_env()?,
```

Keep the startup error free of secret values.

- [ ] **Step 6: Run the store tests**

Run:
```bash
cd backend && cargo test -p api-server manual_store
```
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/api-server/Cargo.toml \
        backend/crates/api-server/src/manual_store.rs \
        backend/crates/api-server/src/lib.rs \
        backend/crates/api-server/src/main.rs \
        backend/Cargo.lock
git commit -m "feat(api): add S3 manual import store"
```

---

### Task 3: Manual-import admin API

**Files:**
- Create: `backend/crates/api-server/src/db/manual_imports.rs`
- Create: `backend/crates/api-server/src/routes/manual_imports.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs`
- Modify: `backend/crates/api-server/src/routes/mod.rs`
- Modify: `backend/crates/api-server/src/lib.rs`
- Modify: `backend/crates/api-server/src/models.rs`
- Modify: `backend/crates/api-server/tests/manual_imports.rs`

**Interfaces:**
- Consumes: `ManualImportStore`, `manual_imports`, `source_catalog`, `CurrentUser`.
- Produces:
  - `GET /api/v1/admin/manual-imports?source=&status=&q=&limit=&offset=`
  - `POST /api/v1/admin/manual-imports/{source}/upload` (multipart: `file`, `license_confirmed`)
  - `POST /api/v1/admin/manual-imports/{id}/retry`
  - `DELETE /api/v1/admin/manual-imports/{id}`
  - `GET /api/v1/admin/manual-imports/{id}/download`
  - `ManualImportSummary { id, source_key, filename, content_sha256, bytes, content_type, uploaded_by, uploaded_by_username, uploaded_at, status, error, processed_at, license_confirmed }`
  - `ManualImportsResponse { imports, total }`

- [ ] **Step 1: Write the failing upload/list/retry/delete tests**

Append to `backend/crates/api-server/tests/manual_imports.rs` a multipart helper and tests covering:

1. `upload_requires_admin_and_license_confirmation`
2. `upload_rejects_non_manual_source_and_bad_extension`
3. `upload_creates_object_and_inbox_row_then_lists_and_downloads`
4. `retry_accepts_only_failed_and_delete_removes_failed_object`
5. `upload_rejects_oversized_file_using_source_policy`
6. `manual_import_list_filters_by_source_status_and_filename`

Use `ManualImportStore::in_memory()` in `state`:

```rust
let mut state = state(pool);
state.manual_store = api_server::manual_store::ManualImportStore::in_memory();
let app = api_server::app(state.clone());
```

Build the multipart body manually:

```rust
fn multipart_file(
    boundary: &str,
    filename: &str,
    content_type: &str,
    bytes: &[u8],
    license_confirmed: bool,
) -> Vec<u8> {
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{filename}\"\r\n\
             Content-Type: {content_type}\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"license_confirmed\"\r\n\r\n",
    );
    body.extend_from_slice(if license_confirmed { b"true" } else { b"false" });
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    body
}
```

For the oversized case, insert a test source with `manual_max_bytes = 8` and upload more than 8 bytes.

- [ ] **Step 2: Run the tests to verify they fail**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_imports -- --ignored
```
Expected: FAIL with `404` / missing route.

- [ ] **Step 3: Add models and DB queries**

Append to `models.rs`:

```rust
#[derive(Debug, Clone, Serialize)]
pub struct ManualImportSummary {
    pub id: i64,
    pub source_key: String,
    pub filename: String,
    pub content_sha256: String,
    pub bytes: i64,
    pub content_type: Option<String>,
    pub uploaded_by: Uuid,
    pub uploaded_by_username: String,
    pub uploaded_at: DateTime<Utc>,
    pub status: String,
    pub error: Option<String>,
    pub processed_at: Option<DateTime<Utc>>,
    pub license_confirmed: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ManualImportsResponse {
    pub imports: Vec<ManualImportSummary>,
    pub total: i64,
}

#[derive(Debug, Deserialize)]
pub struct ManualImportListQuery {
    pub source: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub limit: Option<u32>,
    pub offset: Option<u32>,
}
```

Create `db/manual_imports.rs` with:

- `ManualImportFilters { source, status, q, limit, offset }`
- `list_imports(pool, filters) -> Result<ManualImportsResponse, ApiError>` joining `users` for `uploaded_by_username`, newest first, `LIMIT/OFFSET`.
- `get_import(pool, id) -> Result<Option<ManualImportSummary>, ApiError>`.
- `insert_import(...) -> Result<ManualImportSummary, ApiError>`.
- `mark_retry(pool, id) -> Result<Option<ManualImportSummary>, ApiError>`; `UPDATE ... SET status='UPLOADED', error=NULL, processed_at=NULL WHERE id=$1 AND status='FAILED'`.
- `delete_failed(pool, id) -> Result<Option<String>, ApiError>` returning the `storage_key` after deleting a row only when status is `FAILED`.
- A helper `get_storage_key(pool, id) -> Result<Option<(String, String, Option<String>)>, ApiError>` for download.

- [ ] **Step 4: Implement the multipart route**

Create `routes/manual_imports.rs` with a router and `.layer(DefaultBodyLimit::max(68 * 1024 * 1024))`.

Upload flow:

1. Load source policy:
```sql
SELECT name, acquisition_mode, license_status, manual_file_types, manual_max_bytes
FROM source_catalog WHERE key = $1
```
- 404 if missing;
- 409 if `acquisition_mode NOT IN ('SEMI_MANUAL','MANUAL_ONLY')`;
- 409 if `license_status = 'rejected'`;
- effective max = `manual_max_bytes.unwrap_or(64 MiB)`, hard-capped at 64 MiB;
- effective extensions = `manual_file_types.unwrap_or(default)`.

2. Iterate multipart fields; for `file`, capture filename/content type and read chunks into a `Vec<u8>` with a running limit; for `license_confirmed`, parse `true`/`false`.
3. Validate non-empty file, license confirmed, extension in the allowlist, size.
4. `sha256 = hex(Sha256::digest(&bytes))`; `upload_id = Uuid::new_v4()`; `key = object_key(..., upload_id)`.
5. `manual_store.put(&key, Bytes::from(bytes.clone()))`; on error return 503/internal.
6. Insert the DB row with status `UPLOADED`; if insert fails, best-effort `manual_store.delete(&key)` and return the DB error.
7. Return `201 Created` with the summary.

Download:

```rust
pub async fn download_import(...) -> Result<Response, ApiError> {
    let (storage_key, filename, content_type) = ...;
    let bytes = state.manual_store.get(&storage_key).await?;
    let mut response = Response::new(Body::from(bytes));
    response.headers_mut().insert(CONTENT_TYPE, ...);
    response.headers_mut().insert(CONTENT_DISPOSITION, ...);
    Ok(response)
}
```

Use `Content-Disposition: attachment; filename="<sanitized>"`.

- [ ] **Step 5: Mount the router and add audit logs**

In `lib.rs`, merge `routes::manual_imports::router()` into the admin router before `route_layer`.

After each committed upload/retry/delete, log:
```rust
tracing::info!(admin_user_id = %user.id, source_key = %source_key, import_id = id, "manual import changed");
```
Never log file bytes, checksum secrets, or storage credentials.

- [ ] **Step 6: Run the API tests**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_imports -- --ignored
```
Expected: all tests PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/api-server/src/db/manual_imports.rs \
        backend/crates/api-server/src/routes/manual_imports.rs \
        backend/crates/api-server/src/db/mod.rs \
        backend/crates/api-server/src/routes/mod.rs \
        backend/crates/api-server/src/lib.rs \
        backend/crates/api-server/src/models.rs \
        backend/crates/api-server/tests/manual_imports.rs
git commit -m "feat(api): add manual import upload and history API"
```

---

### Task 4: Manual imports frontend

**Files:**
- Create: `frontend/src/features/admin/manual-imports/useManualImports.tsx`
- Create: `frontend/src/features/admin/manual-imports/ManualImportsPage.tsx`
- Create: `frontend/src/features/admin/manual-imports/UploadImportDialog.tsx`
- Create: `frontend/src/features/admin/manual-imports/manual-imports.test.tsx`
- Create: `frontend/src/routes/AdminManualImportsPage.tsx`
- Modify: `frontend/src/lib/api.ts` (`apiUpload`, `apiDownload`)
- Modify: `frontend/src/types/api.ts`
- Modify: `frontend/src/App.tsx`
- Modify: `frontend/src/features/shell/UserMenu.tsx`

**Interfaces:**
- Consumes: the Task 3 endpoints and `SourceStatus.acquisition_mode`.
- Produces: `/admin/manual-imports`, nav “Importy ręczne”, upload dialog, history table, download/retry/delete.

- [ ] **Step 1: Add upload/download helpers**

In `frontend/src/lib/api.ts`:

```ts
export async function apiUpload<T>(path: string, body: FormData): Promise<T> {
  const headers = new Headers({ Accept: 'application/json' })
  const csrfToken = getCsrfToken()
  if (csrfToken) {
    headers.set('X-CSRF-Token', csrfToken)
  }
  const response = await fetch(path, {
    method: 'POST',
    headers,
    body,
    credentials: 'same-origin',
  })
  if (response.status === 401) {
    notifyUnauthorized()
  }
  if (!response.ok) {
    throw await errorFromResponse(response)
  }
  return (await response.json()) as T
}

export async function apiDownload(path: string): Promise<{ blob: Blob; filename: string }> {
  const response = await fetch(path, { credentials: 'same-origin' })
  if (response.status === 401) {
    notifyUnauthorized()
  }
  if (!response.ok) {
    throw await errorFromResponse(response)
  }
  return {
    blob: await response.blob(),
    filename: filenameFromDisposition(response.headers.get('Content-Disposition')),
  }
}
```

- [ ] **Step 2: Add wire types**

Append to `types/api.ts`:

```ts
export type ManualImportStatus = 'UPLOADED' | 'PARSING' | 'SUCCEEDED' | 'FAILED'

export interface ManualImportSummary {
  id: number
  source_key: string
  filename: string
  content_sha256: string
  bytes: number
  content_type: string | null
  uploaded_by: string
  uploaded_by_username: string
  uploaded_at: string
  status: ManualImportStatus
  error: string | null
  processed_at: string | null
  license_confirmed: boolean
}

export interface ManualImportsResponse {
  imports: ManualImportSummary[]
  total: number
}
```

Also add `acquisition_mode`, `manual_file_types`, `manual_max_bytes` to `SourceStatus`.

- [ ] **Step 3: Write the failing page tests**

Create `manual-imports.test.tsx` covering:

1. `lists imports with status and checksum` — MSW list returns two rows; assert source, filename, `UPLOADED`, short SHA, uploaded-by.
2. `filters by source and status` — assert request query params.
3. `uploads a file with license confirmation` — source select `REPEATERBOOK`, file input, checkbox, submit; inspect `FormData` has `file` and `license_confirmed=true`; assert POST and refreshed list.
4. `retry and delete are only offered for failed imports` — assert buttons absent for `SUCCEEDED`, present for `FAILED`; click retry/delete and assert POST/DELETE.
5. `shows an API error when upload is rejected` — 409 response; assert message.

Use `renderWithProviders(<AdminManualImportsPage />, { route: '/admin/manual-imports' })` and MSW handlers.

- [ ] **Step 4: Run the tests to verify they fail**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/manual-imports/manual-imports.test.tsx
```
Expected: FAIL because the route/page do not exist.

- [ ] **Step 5: Implement hooks and page**

`useManualImports.tsx`:

- constants `MANUAL_IMPORTS_REFETCH_INTERVAL_MS = 15_000`, `MANUAL_IMPORTS_SEARCH_DEBOUNCE_MS = 250`;
- `MANUAL_IMPORT_STATUSES`;
- `manualImportStatusLabel`, `manualImportStatusVariant`;
- `useManualImports(params)`, `useUploadManualImport()`, `useRetryManualImport()`, `useDeleteManualImport()`;
- `useDownloadManualImport()` calls `apiDownload`, creates an object URL, clicks a temporary anchor, revokes the URL.

`ManualImportsPage.tsx`:

- filters: source select (only `SEMI_MANUAL`/`MANUAL_ONLY` sources), status, search;
- table columns: source, filename, size, SHA-256 (first 12 chars), uploaded by/at, status/error, actions;
- actions: download always, retry/delete only for `FAILED`;
- empty/loading/error states in Polish;
- “Wgraj plik” button opens `UploadImportDialog`.

`UploadImportDialog.tsx`:

- source select, file input, license confirmation checkbox;
- shows allowed extensions and max size from the selected source;
- disables submit until source + file + checkbox;
- on success closes and invalidates `['manual-imports']`;
- on `ApiError` shows the API message.

- [ ] **Step 6: Add route and navigation**

Create `frontend/src/routes/AdminManualImportsPage.tsx` with the same `ProtectedRoute adminOnly` wrapper as the other admin routes. Add the lazy route in `App.tsx` and a `RadioTower`/`Upload` menu item in `UserMenu.tsx`:

```tsx
<DropdownMenuItem asChild>
  <Link to="/admin/manual-imports">
    <Upload />
    Importy ręczne
  </Link>
</DropdownMenuItem>
```

- [ ] **Step 7: Run the page tests and build**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/manual-imports/manual-imports.test.tsx
npm run typecheck
npm run build
```
Expected: tests PASS; typecheck/build exit 0.

- [ ] **Step 8: Commit**

```bash
git add frontend/src/features/admin/manual-imports \
        frontend/src/routes/AdminManualImportsPage.tsx \
        frontend/src/lib/api.ts \
        frontend/src/types/api.ts \
        frontend/src/App.tsx \
        frontend/src/features/shell/UserMenu.tsx
git commit -m "feat(frontend): add manual import inbox"
```

---

### Task 5: Sources page acquisition integration

**Files:**
- Modify: `frontend/src/features/admin/sources/useSources.tsx`
- Modify: `frontend/src/features/admin/sources/SourcesPage.tsx`
- Modify: `frontend/src/features/admin/sources/sources.test.tsx`

**Interfaces:**
- Consumes: `SourceStatus.acquisition_mode`, `manual_file_types`, `manual_max_bytes`.
- Produces: acquisition-mode badge/filter and an “Importy ręczne” link on the Sources page.

- [ ] **Step 1: Write the failing source-page test**

In `sources.test.tsx`, add:

```tsx
it('shows acquisition mode and links manual sources to the inbox', async () => {
  server.use(
    sourcesHandler(() => [
      makeSource({
        key: 'REPEATERBOOK',
        name: 'RepeaterBook',
        acquisition_mode: 'SEMI_MANUAL',
        manual_file_types: ['csv', 'json', 'zip'],
        manual_max_bytes: 67_108_864,
      }),
    ]),
  )

  renderPage()

  expect(await screen.findByText('SEMI_MANUAL')).toBeInTheDocument()
  expect(
    screen.getByRole('link', { name: 'Importy ręczne' }),
  ).toHaveAttribute('href', '/admin/manual-imports')
})
```

Update the `makeSource` fixture in that file with the three new fields.

- [ ] **Step 2: Run the test to verify it fails**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/sources/sources.test.tsx
```
Expected: FAIL because the badge/link do not exist.

- [ ] **Step 3: Implement the badge, filter, and link**

In `useSources.tsx`:

- add `SOURCE_ACQUISITION_MODES` and `sourceAcquisitionModeLabel` / `SourceAcquisitionBadge`;
- include `acquisition_mode` in the `SourcesParams` type and request query when the filter is active.

In `SourcesPage.tsx`:

- add an acquisition-mode filter and badge column;
- add a header action link “Importy ręczne” to `/admin/manual-imports` when the filtered catalog contains a manual source (or always show it; the page handles empty state).

- [ ] **Step 4: Run the source tests and full frontend suite**

Run:
```bash
cd frontend
npm test -- --run src/features/admin/sources/sources.test.tsx
npm test -- --run
npm run typecheck
```
Expected: all PASS.

- [ ] **Step 5: Commit**

```bash
git add frontend/src/features/admin/sources
git commit -m "feat(frontend): show source acquisition modes"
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
Expected: exit 0; all non-ignored tests pass.

- [ ] **Step 2: Backend DB suites**

Run:
```bash
cd backend
export DATABASE_URL='postgres://rf:rf_dev_password@localhost:5432/rf_platform'
export REDIS_URL='redis://localhost:6379'
cargo test -p api-server --test manual_imports -- --ignored
cargo test -p api-server --test sources -- --ignored
```
Expected: all PASS.

- [ ] **Step 3: Frontend suite and build**

Run:
```bash
cd frontend
npm test -- --run
npm run typecheck
npm run lint
npm run build
```
Expected: exit 0.

- [ ] **Step 4: Secret and path guard**

Run:
```bash
git grep -n "S3_SECRET\|S3_ACCESS_KEY\|license_confirmed\|object_key" -- backend/crates/api-server frontend/src/features/admin/manual-imports | head -40
```
Expected: only env-var names, field names, and key-layout code; no credential values and no path concatenation from an unsanitized filename.

- [ ] **Step 5: Commit any verification fixes**

Commit only if a check required a code change; otherwise no empty commit.

---

## Self-Review

- Spec coverage: M0 source catalog/manual imports API, upload validation, SHA-256, S3 archive, history, retry/delete/download, acquisition modes, permissions, empty/unknown states → Tasks 1–5. Worker parsers and pilots are deliberately in the next plan.
- Deferred explicitly: `manual_imports` parser claims/`worker_runs`, RepeaterBook CSV parser, RadioID bulk import, S3 lifecycle/pruning, source license approval PATCH, and B2 external-sites/MVT.
- Type consistency: `ManualImportSummary`/`ManualImportsResponse` names match the TypeScript wire types; `ManualImportStore` is the only storage type; source acquisition fields are added once and reused by both pages.
- Review Focus tests: license/extension/size/empty rejection (Task 3), sanitized key (Task 2), insert-failure cleanup (implemented best-effort in Task 3; forced-failure injection is not practical with the shared test schema), manual-mode gate (Task 3), retry/delete status gate (Tasks 3–4), download without storage key (Tasks 3–4).
