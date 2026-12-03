# Phase B — UKE Open Data Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Ship Phase B: five UKE open-data sources (hotspots JST, telecom operators, unlicensed radio equipment, SIIS broadband archive, numbering plans), their workers, APIs, map layers, and admin/user views.

**Architecture:** One shared `worker-runtime` image, one process per source via `WORKER_SOURCE`. A single migration `0025` adds the provenance columns, four new tables (`external_equipment`, `external_equipment_stations`, `numbering_plans`, `broadband_sites`), extends the worker data-category allowlist, and seeds all five sources/workers/freshness rows. New adapters reuse `fetch-runtime` for budget, conditional GET, freshness, and heartbeat. A shared `external` API module exposes sites/operators/equipment/broadband/numbering; the tile endpoint gains current-only `external_sites` and `broadband_sites` layers. The frontend adds two map layers and one Open Data page with Operators, Equipment, and Numbering tabs.

**Tech Stack:** Rust 1.100, SQLx/PostgreSQL/PostGIS, reqwest (rustls), `calamine` 0.39, `quick-xml` 0.42, `zip` 9, `csv` 1.4, Tokio, React/TypeScript, MapLibre, MSW.

**Spec:** `/home/ubuntu/.opencode/plan/2026-12-01-sorting-and-open-data.md` (B2–B6, lines 121–178), `/home/ubuntu/.opencode/plan/2026-12-01-rate-limits-and-offline-data.md` (budget/conditional GET/freshness), `/home/ubuntu/.opencode/plan/2026-12-01-ci-images-coolify-deploy.md` (immutable images).

## Global Constraints

- Free-only sources; no key, no login, no paid/trial service. All five seeds use `FREE_NO_KEY`, `key_free=true`, `license_status='approved'`.
- One worker per source. The shared `worker-runtime` image selects exactly one source via `WORKER_SOURCE`; no shared multi-source process.
- External data never writes `stations` or `network_sites`.
- Every external row carries `source`, `license`, `attribution`, `confidence`, and `fetched_at`.
- Tests never call the live network. Use a local `TcpListener` mock or a tiny local ZIP/XLSX fixture.
- Every schema change bumps `EXPECTED_SCHEMA_VERSION` and `scripts/check-schema.sql`.
- Preserve source values verbatim where the dataset is text-like: NIPs, leading zeroes, numbering patterns, house numbers.
- B5 is an **archival** source: SIIS 2020 nodes, not current coverage. UI/API must label it `ARCHIVAL 2020`.
- B4 is a **base-station register**, not a consumer product catalogue: `Wpisy` entries plus `Warunki wykorzystania` station conditions. It has no interface field and no removal flag.
- Worker names and CLI values are fixed: `uke-hotspots-worker`/`uke-hotspots`, `uke-telecom-operators-worker`/`uke-telecom-operators`, `uke-unlicensed-equipment-worker`/`uke-unlicensed-equipment`, `uke-siib-broadband-worker`/`uke-siib-broadband`, `uke-numbering-worker`/`uke-numbering`.
- No source API keys in CI; no new secrets for any Phase B source.

## Review Focus

- B2 XLSX `latitude` is easting and `longitude` is northing (EPSG:2180); the three corrupt points must be rejected without failing the import.
- B3 CSV is UTF-8 BOM, semicolon-delimited, with quoted semicolons; removed rows stay in the table with `status='removed'`.
- B4 `Warunki` coordinates are packed `DDMMSS`, frequency cells are sparse `Z,...`/`P,...` tokens, and non-token quarantine must not fail the whole row.
- B5 must read only `2020/infrastructure_node_view.csv` from the 1.15 GB ZIP; never load the 4.3 GB network-endpoint member, and never imply the data is current.
- B6 must preserve leading zeroes, spaces, hyphens, and range syntax (`12(5,7)`, `C0101`); a failure in one category must write nothing from that run.
- MVT layers are current-only: they must reject `as_of` and disappear in historical mode.
- New tables are indexed for their list filters and geometry; list endpoints paginate with a stable tie-breaker.
- UI must show source/license/attribution for external data and an explicit archival badge for B5.

---

### Task 1: Migration 0025, Phase B seeds, and schema checks

**Files:**
- Create: `backend/migrations/0025_phase_b_uke_open_data.sql`
- Create: `backend/crates/api-server/tests/phase_b_seeds.rs`
- Modify: `backend/crates/api-server/src/lib.rs` (`EXPECTED_SCHEMA_VERSION = 25`)
- Modify: `scripts/check-schema.sql`
- Modify: `backend/crates/api-server/tests/sources.rs`
- Modify: `backend/crates/api-server/tests/workers.rs`
- Modify: `backend/crates/api-server/tests/data_status.rs`
- Modify: `frontend/src/features/admin/workers/useWorkers.tsx` (data-category labels)

**Interfaces:**
- Consumes: `source_catalog`, `worker_catalog`, `source_freshness`, `external_sites`, `external_operators`.
- Produces: five sources/workers/freshness rows; `external_operators` provenance/typed columns; `external_equipment`, `external_equipment_stations`, `numbering_plans`, `broadband_sites`; schema 25; data categories `OPERATORS`, `EQUIPMENT`, `BROADBAND`, `NUMBERING`.

- [ ] **Step 1: Write the failing seed/schema test**

Create `backend/crates/api-server/tests/phase_b_seeds.rs`:

```rust
mod common;

use sqlx::PgPool;

#[sqlx::test(migrations = "../../migrations")]
#[ignore]
async fn phase_b_sources_workers_and_tables_are_seeded(pool: PgPool) {
    let sources: Vec<(String, bool, String, String)> = sqlx::query_as(
        "SELECT key, enabled, license_status, acquisition_mode
         FROM source_catalog
         WHERE key IN ('UKE_HOTSPOTS','UKE_TELECOM_OPERATORS',
                       'UKE_UNLICENSED_EQUIPMENT','UKE_SIIB_BROADBAND','UKE_NUMBERING')
         ORDER BY key",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(sources.len(), 5);
    assert!(sources.iter().all(|s| s.1 && s.2 == "approved" && s.3 == "AUTO_BULK"));

    let workers: Vec<(String, String, String)> = sqlx::query_as(
        "SELECT worker, data_category, fetch_mode FROM worker_catalog
         WHERE worker IN ('uke-hotspots-worker','uke-telecom-operators-worker',
                          'uke-unlicensed-equipment-worker','uke-siib-broadband-worker',
                          'uke-numbering-worker')
         ORDER BY worker",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(workers.len(), 5);
    assert_eq!(
        workers.iter().map(|w| w.1.as_str()).collect::<Vec<_>>(),
        vec!["EXTERNAL_SITES", "NUMBERING", "BROADBAND", "OPERATORS", "EQUIPMENT"]
    );

    for table in [
        "external_equipment",
        "external_equipment_stations",
        "numbering_plans",
        "broadband_sites",
    ] {
        let exists: bool = sqlx::query_scalar(
            "SELECT to_regclass(format('public.%I', $1)) IS NOT NULL",
        )
        .bind(table)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(exists, "missing table {table}");
    }

    let freshness: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM source_freshness
         WHERE source_key IN ('UKE_HOTSPOTS','UKE_TELECOM_OPERATORS',
                              'UKE_UNLICENSED_EQUIPMENT','UKE_SIIB_BROADBAND',
                              'UKE_NUMBERING')",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(freshness, 5);
}
```

- [ ] **Step 2: Run the test to verify it fails**

Run: `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform cargo test -p api-server --test phase_b_seeds -- --ignored`
Expected: FAIL because the five sources/tables do not exist.

- [ ] **Step 3: Create migration 0025**

Create `backend/migrations/0025_phase_b_uke_open_data.sql` with:

1. Extend the worker data-category allowlist:
```sql
ALTER TABLE worker_catalog DROP CONSTRAINT worker_catalog_data_category_chk;
ALTER TABLE worker_catalog ADD CONSTRAINT worker_catalog_data_category_chk CHECK (
    data_category IN (
        'STATIONS','NETWORK_SITES','REGISTRY','EXTERNAL_SITES','CALLSIGNS',
        'LIVE_NODES','LIVE_AIRCRAFT','LIVE_VESSELS','HF_SPOTS','WEATHER',
        'GEOSPATIAL','BROADCAST','SATELLITES','ANALYTICS',
        'OPERATORS','EQUIPMENT','BROADBAND','NUMBERING'
    )
);
```

2. Add operator provenance/typed columns:
```sql
ALTER TABLE external_operators
    ADD COLUMN legal_form text,
    ADD COLUMN region text,
    ADD COLUMN networks jsonb,
    ADD COLUMN website text,
    ADD COLUMN entry_date date,
    ADD COLUMN removal_date date,
    ADD COLUMN entry_mode text,
    ADD COLUMN license text,
    ADD COLUMN attribution text,
    ADD COLUMN confidence text,
    ADD COLUMN fetched_at timestamptz NOT NULL DEFAULT now();
CREATE INDEX external_operators_name_lower_idx ON external_operators (lower(name));
CREATE INDEX external_operators_source_status_idx ON external_operators (source, status);
```

3. Create `external_equipment`:
```sql
CREATE TABLE external_equipment (
    id uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    source text NOT NULL,
    external_id text NOT NULL,
    entity_name text NOT NULL,
    entity_address text,
    legal_form text,
    status text,
    decision_text text,
    application_no text,
    entry_date date,
    planned_use_start_date date,
    station_count integer NOT NULL DEFAULT 0 CHECK (station_count >= 0),
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_equipment_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX external_equipment_source_idx ON external_equipment (source);
CREATE INDEX external_equipment_name_lower_idx ON external_equipment (lower(entity_name));
```

4. Create `external_equipment_stations`:
```sql
CREATE TABLE external_equipment_stations (
    id bigserial PRIMARY KEY,
    equipment_id uuid NOT NULL REFERENCES external_equipment(id) ON DELETE CASCADE,
    source text NOT NULL,
    external_id text NOT NULL,
    operator_no text,
    station_id text,
    station_name text,
    city text,
    street text,
    house_no text,
    gus_code text,
    system_type text,
    cell_type text,
    antenna_height_m numeric,
    polarization text,
    erp numeric,
    azimuth_deg numeric,
    elevation_deg numeric,
    area_radius_km numeric,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    equipment jsonb NOT NULL DEFAULT '[]'::jsonb,
    frequency_specs jsonb NOT NULL DEFAULT '[]'::jsonb,
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_equipment_stations_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX external_equipment_stations_equipment_idx
    ON external_equipment_stations (equipment_id);
CREATE INDEX external_equipment_stations_location_gist
    ON external_equipment_stations USING gist (location);
CREATE INDEX external_equipment_stations_system_idx
    ON external_equipment_stations (system_type);
```

5. Create `numbering_plans`:
```sql
CREATE TABLE numbering_plans (
    id bigserial PRIMARY KEY,
    source text NOT NULL,
    external_id text NOT NULL,
    category text NOT NULL,
    number_raw text NOT NULL,
    number_prefix text,
    number_pattern text,
    number_kind text,
    provider_id text,
    provider_name text,
    zone_ab text,
    zone_name text,
    zone_symbol text,
    numbering_area text,
    number_type text,
    service_code text,
    service_description text,
    service_entity text,
    network text,
    location text,
    date_added date,
    date_deleted date,
    modified_at date,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT numbering_plans_source_external_id_uq UNIQUE (source, external_id),
    CONSTRAINT numbering_plans_category_chk CHECK (category IN (
        'PSTN','PLMN','MNC','NDSI','AUS','HESC','NDIN','NDS',
        'ISPC','NSPC','VOIP','NRNP','M2M','ORVC'
    ))
);
CREATE INDEX numbering_plans_category_idx ON numbering_plans (category);
CREATE INDEX numbering_plans_number_prefix_idx ON numbering_plans (number_prefix);
CREATE INDEX numbering_plans_provider_idx ON numbering_plans (provider_id);
CREATE INDEX numbering_plans_number_raw_idx ON numbering_plans (number_raw);
```

6. Create `broadband_sites`:
```sql
CREATE TABLE broadband_sites (
    id bigserial PRIMARY KEY,
    source text NOT NULL,
    external_id text NOT NULL,
    operator_id text,
    operator_name text,
    name text,
    node_type text,
    voivodeship text,
    county text,
    municipality text,
    city text,
    street text,
    house_no text,
    postal_code text,
    latitude double precision,
    longitude double precision,
    location geography(Point, 4326),
    snapshot_date date NOT NULL,
    license text,
    attribution text,
    confidence text NOT NULL DEFAULT 'UNKNOWN',
    raw jsonb NOT NULL DEFAULT '{}'::jsonb,
    fetched_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT broadband_sites_source_external_id_uq UNIQUE (source, external_id)
);
CREATE INDEX broadband_sites_location_gist ON broadband_sites USING gist (location);
CREATE INDEX broadband_sites_source_idx ON broadband_sites (source);
CREATE INDEX broadband_sites_operator_idx ON broadband_sites (operator_name);
```

7. Add `set_updated_at()` triggers for the four new/changed tables (`external_equipment`, `external_equipment_stations`, `numbering_plans`, `broadband_sites`).

8. Seed the five sources with `ON CONFLICT (key) DO NOTHING`:

| key | name | license | freshness | interval | budget | stale | URL |
|---|---|---|---|---|---|---|---|
| `UKE_HOTSPOTS` | UKE hotspoty JST | CC0 1.0 | ARCHIVAL | 2592000 | 1 | 31536000 | `https://api.dane.gov.pl/media/resources/20260226/Lista_hotspot%C3%B3w_JST_2026.xlsx` |
| `UKE_TELECOM_OPERATORS` | Rejestr przedsiębiorców telekomunikacyjnych | CC0 1.0 | WEEKLY | 604800 | 4 | 1209600 | `https://api.dane.gov.pl/media/resources/20250107/rejestr_RPT_b5674f1e.csv` |
| `UKE_UNLICENSED_EQUIPMENT` | Rejestr urządzeń radiowych używanych bez pozwolenia | CC BY 4.0 | MONTHLY | 2592000 | 1 | 5184000 | `https://api.dane.gov.pl/media/resources/20261030/rejestr_urzadzen_bez_pozwolen.zip` |
| `UKE_SIIB_BROADBAND` | SIIS 2020 broadband archive | CC0 1.0 | ARCHIVAL | 31536000 | 1 | 34560000 | `https://api.dane.gov.pl/media/resources/20210422/2020.zip` |
| `UKE_NUMBERING` | Tablice Zagospodarowania Numeracji | CC0 1.0 | WEEKLY | 604800 | 20 | 1209600 | `https://numeracja.uke.gov.pl/pl` |

Use `category='UKE_OPEN_DATA'`, `attribution='Urząd Komunikacji Elektronicznej'`, `enabled=true`, `auth_mode='FREE_NO_KEY'`, `key_free=true`, `license_status='approved'`, `acquisition_mode='AUTO_BULK'`, confidence `HIGH` (B5 `MEDIUM`).

9. Seed the five workers with `ON CONFLICT (worker) DO NOTHING`:

| worker | source | data_category | fetch_mode | schedule |
|---|---|---|---|---|
| `uke-hotspots-worker` | UKE_HOTSPOTS | EXTERNAL_SITES | HTTP_XLSX | 2592000s |
| `uke-telecom-operators-worker` | UKE_TELECOM_OPERATORS | OPERATORS | HTTP_CSV | 604800s |
| `uke-unlicensed-equipment-worker` | UKE_UNLICENSED_EQUIPMENT | EQUIPMENT | HTTP_ZIP | 2592000s |
| `uke-siib-broadband-worker` | UKE_SIIB_BROADBAND | BROADBAND | HTTP_ZIP | 31536000s |
| `uke-numbering-worker` | UKE_NUMBERING | NUMBERING | HTTP_JSON | 604800s |

All use `category='UKE_OPEN_DATA'`, `worker_kind='FETCH_SYNC'`, `deployment_kind='service'`, `health_mode='interval'`, `priority` 100/110/120/130/140, `enabled=true`, `needs_network=true`, `needs_secrets=false`.

10. Insert `source_freshness` rows for all five with their freshness tier (`ON CONFLICT DO NOTHING`).

- [ ] **Step 4: Update schema version and schema checks**

- `backend/crates/api-server/src/lib.rs`: `EXPECTED_SCHEMA_VERSION = 25`.
- `scripts/check-schema.sql`:
  - header migration name → `0025_phase_b_uke_open_data.sql`;
  - table list adds the four tables;
  - column specs add every new column and the altered `external_operators` columns;
  - geography checks add `external_equipment_stations.location` and `broadband_sites.location` (Point/4326);
  - constraint list adds the new unique/check/FK names;
  - allowlist set updates `worker_catalog_data_category_chk` with the four new labels;
  - PK/unique/FK list adds new keys;
  - indexes list adds the new indexes;
  - triggers list adds the four new triggers;
  - seeded source keys add the five keys; seeded workers add the five names.
- `frontend/src/features/admin/workers/useWorkers.tsx`: add `OPERATORS`, `EQUIPMENT`, `BROADBAND`, `NUMBERING` labels.

- [ ] **Step 5: Update count and seed tests**

- `sources.rs`: source count 17 → 22.
- `workers.rs`: source count 17 → 22; worker count 6 → 11; add the five expected worker tuples; add the five source metadata rows; extend the default-order expected list in sorted `UKE_OPEN_DATA` position; add the new empty tables to the empty-table assertion.
- `data_status.rs`: worker count 6 → 11.
- Do **not** add the five sources to `INGEST_SOURCE_NAMES` or the UKE ingest count (stays 10).

- [ ] **Step 6: Run migrations, schema check, and tests**

Run:
```bash
docker compose up -d postgis redis
docker exec radioid-worker-postgis-1 dropdb -U rf --if-exists rf_schema_check
docker exec radioid-worker-postgis-1 createdb -U rf rf_schema_check
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_schema_check \
  (cd backend && sqlx migrate run)
docker exec -i radioid-worker-postgis-1 psql -U rf -d rf_schema_check \
  -v ON_ERROR_STOP=1 < scripts/check-schema.sql
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
  cargo test -p api-server --test phase_b_seeds --test sources --test workers --test data_status -- --ignored
```
Expected: PASS.

- [ ] **Step 7: Commit**

```bash
git add backend/migrations/0025_phase_b_uke_open_data.sql backend/crates/api-server scripts/check-schema.sql frontend/src/features/admin/workers/useWorkers.tsx
git commit -m "feat(db): add Phase B UKE open-data schema and seeds"
```

---

### Task 2: B2 hotspots worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_hotspots.rs`
- Create: `backend/crates/worker-runtime/tests/uke_hotspots.rs`
- Create: `backend/crates/worker-runtime/tests/uke_hotspots_run.rs`
- Modify: `backend/crates/worker-runtime/src/run.rs`
- Modify: `backend/crates/worker-runtime/src/main.rs`
- Modify: `backend/crates/worker-runtime/src/sources/mod.rs`
- Modify: `backend/crates/worker-runtime/Cargo.toml` (`calamine = "0.39.0"`, `core-models = { path = "../core-models" }`, dev `rust_xlsxwriter = "0.101"`)

**Interfaces:**
- Consumes: `fetch_runtime::{reserve_budget, conditional_headers, record_success, record_not_modified, record_error}`, `core_models::puwg92::{Puwg92Point, puwg92_to_wgs84}`.
- Produces:
  - `pub struct Hotspot { pub external_id: String, pub name: Option<String>, pub tags: serde_json::Value, pub latitude: f64, pub longitude: f64 }`
  - `pub struct ParseReport { pub entries: Vec<Hotspot>, pub skipped: i64 }`
  - `pub fn parse_xlsx(bytes: &[u8]) -> anyhow::Result<ParseReport>`
  - `pub async fn upsert(pool: &PgPool, entries: &[Hotspot], run_start: DateTime<Utc>) -> anyhow::Result<RunStats>`
  - `pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> anyhow::Result<Option<RunStats>>`
  - `WorkerSource::UkeHotspots`, worker `uke-hotspots-worker`, source `UKE_HOTSPOTS`, interval 30 days, CLI `uke-hotspots`.

- [ ] **Step 1: Write the failing parser test**

In `tests/uke_hotspots.rs`, include a three-row XLSX fixture generated with `calamine`? Use a tiny committed `.xlsx` or generate with `rust_xlsxwriter` as a dev-dependency. Assert:
- id 12514 maps to lat 52.16, lon 20.82 (±0.01);
- corrupt point 18013 is skipped;
- `is_deleted="true"` is skipped;
- `latitude`/`longitude` are read as easting/northing, not WGS84.
Use a fixture with the 18 exact headers.

- [ ] **Step 2: Run the parser test to verify it fails**

Run: `cargo test -p worker-runtime --test uke_hotspots` — FAIL (`parse_xlsx` missing).

- [ ] **Step 3: Implement the parser and upsert**

- `parse_xlsx`: read the first sheet with `calamine::open_workbook_auto_from_rs(Cursor::new(bytes))`; normalize headers; parse the 18 columns.
- `latitude` = easting/Y, `longitude` = northing/X; build `Puwg92Point { x_northing: longitude, y_easting: latitude }`; convert; reject outside lon 13.5–24.5, lat 48.5–55.5.
- Skip `is_deleted == "true"`; normalize `.` URLs to `None`; strip NBSP/whitespace.
- `tags` JSON keys: `province_name`, `province_code`, `district_name`, `district_code`, `commune_name`, `commune_code`, `commune_type`, `city_name`, `city_code`, `street`, `street_no`, `range`, `regulation_url`.
- `upsert` uses `INSERT ... ON CONFLICT (source, external_id) DO UPDATE SET ... location = ST_SetSRID(ST_MakePoint($lon,$lat),4326)::geography ...` in 1,000-row batches, setting `fetched_at = now()`.
- After upsert, prune `source='UKE_HOTSPOTS' AND fetched_at < $run_start` only when new entries ≥ 50% of existing (otherwise skip with a warning).
- Add the `WorkerSource` variant/dispatch/CLI.
- HTTP adapter: budget, conditional GET, 120 s timeout, 16 MiB cap, 429/5xx handling, SHA-256, `record_success`, post-200 `record_error` on parse/upsert failure.

- [ ] **Step 4: Write the DB upsert and run tests**

In `tests/uke_hotspots.rs`, `#[sqlx::test] #[ignore]`:
- upsert is idempotent and updates name/tags;
- prune removes a row absent from a full snapshot and keeps other sources;
- a small snapshot below 50% does not prune.

In `tests/uke_hotspots_run.rs`, mock HTTP:
- 200 with a tiny XLSX → rows written, heartbeat OK, freshness set;
- 304 → no rewrite, heartbeat OK;
- 429 → no rows, `next_allowed_at` future, heartbeat FAILED;
- budget 0 → no HTTP contact, DEGRADED.

- [ ] **Step 5: Run the tests**

Run: `DATABASE_URL=... cargo test -p worker-runtime --test uke_hotspots --test uke_hotspots_run -- --ignored`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add UKE hotspots JST worker"
```

---

### Task 3: B3 telecom operators worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_telecom_operators.rs`
- Create: `backend/crates/worker-runtime/tests/uke_telecom_operators.rs`
- Create: `backend/crates/worker-runtime/tests/uke_telecom_operators_run.rs`
- Modify: `run.rs`, `main.rs`, `sources/mod.rs`

**Interfaces:**
- Produces:
  - `pub struct Operator { pub external_id: String, pub name: String, pub nip: Option<String>, pub legal_form: Option<String>, pub region: Option<String>, pub status: String, pub services: Vec<String>, pub networks: Vec<String>, pub website: Option<String>, pub entry_date: Option<NaiveDate>, pub removal_date: Option<NaiveDate>, pub entry_mode: Option<String>, pub raw: serde_json::Value }`
  - `pub fn parse_csv(bytes: &[u8]) -> anyhow::Result<Vec<Operator>>`
  - `pub async fn upsert(pool: &PgPool, operators: &[Operator], now: DateTime<Utc>) -> anyhow::Result<RunStats>`
  - `pub async fn run(pool: &PgPool, policy: &SourcePolicy) -> anyhow::Result<Option<RunStats>>`
  - `WorkerSource::UkeTelecomOperators`, worker `uke-telecom-operators-worker`, source `UKE_TELECOM_OPERATORS`, interval 7 days, CLI `uke-telecom-operators`.

- [ ] **Step 1: Write the failing parser test**

Use three rows: Orange (active, full services), Petrotel (removed 2026-12-02), COMPATEL (foreign NIP `GB409741390`, region `LONDYN`). Assert:
- BOM/semicolon parsing;
- `nr_pt` external ID;
- services split on `, `;
- `Standardowa sieć komórkowa (np. 2G, 3G, 4G, 5G)` stays one network token;
- removed row gets `status='removed'`;
- website normalization (`WWW.COMPATEL.COM` → `https://WWW.COMPATEL.COM`);
- `Wpis z urzędu` → `entry_mode=Some("ex_officio")`, `entry_date=None`.

- [ ] **Step 2: Run to verify it fails**

- [ ] **Step 3: Implement parser/upsert/adapter**

- Parse with `csv::ReaderBuilder::new().delimiter(b';').flexible(true).trim(Trim::All)`; normalize the BOM in the first header.
- Upsert `external_operators` with `ON CONFLICT (source, external_id) DO UPDATE` for all 23 fields, setting `fetched_at=now()`.
- Do not prune: removed rows remain with `status='removed'`.
- HTTP adapter: same pattern as Task 2, 16 MiB cap, 120 s timeout.
- Add enum/dispatch/CLI.

- [ ] **Step 4: Write DB/run tests**

- Idempotent upsert updates NIP/services/networks/status.
- 304 leaves rows untouched; 429 writes no rows; budget 0 skips HTTP.
- Assert `source_freshness.last_success_at` and worker heartbeat OK on 200.

- [ ] **Step 5: Run the tests and commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add UKE telecom operators worker"
```

---

### Task 4: B4 unlicensed radio equipment worker

**Files:**
- Create: `backend/crates/worker-runtime/src/xlsx_stream.rs`
- Create: `backend/crates/worker-runtime/src/sources/uke_unlicensed_equipment.rs`
- Create: `backend/crates/worker-runtime/tests/xlsx_stream.rs`
- Create: `backend/crates/worker-runtime/tests/uke_unlicensed_equipment.rs`
- Create: `backend/crates/worker-runtime/tests/uke_unlicensed_equipment_run.rs`
- Modify: `Cargo.toml` (`quick-xml = "0.42"`, `tempfile = "3.27"`, dev `rust_xlsxwriter = "0.101"`)
- Modify: `run.rs`, `main.rs`, `sources/mod.rs`, `src/lib.rs` (`pub mod xlsx_stream;`)

**Interfaces:**
- Produces:
  - `pub enum Cell { Empty, Text(String), Number(f64), Bool(bool) }` with `as_text`, `as_f64`, `as_i64`.
  - `pub struct Workbook<R: Read + Seek> { ... }` with `Workbook::open(reader: R)`, `for_each_row(&mut self, sheet: &str, f: impl FnMut(usize, Vec<Cell>) -> anyhow::Result<()>)`. The outer ZIP contains XLSX members: extract each `*.xlsx` member to a `NamedTempFile` and open that file; do not load the 179 MB workbook into memory.
  - `pub struct EquipmentEntry { pub external_id: String, pub entity_name: String, ... }`
  - `pub struct EquipmentStation { pub external_id: String, pub equipment_external_id: String, ... pub latitude: Option<f64>, pub longitude: Option<f64>, pub frequency_specs: serde_json::Value }`
  - `pub fn parse_workbook(zip_path: &Path, ...) -> anyhow::Result<()>` with callbacks for entries/stations, or an equivalent streaming design. `Wpisy` (31,954 rows) may be collected; `Warunki` (766k rows) must stream to the DB in bounded batches.
  - `pub async fn upsert(pool, entries, stations, run_start) -> Result<RunStats>`
  - `pub async fn run(pool, policy) -> Result<Option<RunStats>>`
  - `WorkerSource::UkeUnlicensedEquipment`, worker `uke-unlicensed-equipment-worker`, interval 30 days, CLI `uke-unlicensed-equipment`.

- [ ] **Step 1: Write the failing streaming XLSX test**

Generate a tiny XLSX in the test with `rust_xlsxwriter` (sheets `Wpisy` and `Warunki`, 2 rows each, a shared string, a number, a date serial). Assert `for_each_row` returns the expected `Cell` values in order and handles empty cells.

- [ ] **Step 2: Run to verify it fails**

- [ ] **Step 3: Implement `xlsx_stream`**

- Parse `xl/workbook.xml` + `xl/_rels/workbook.xml.rels` to map sheet names to paths; parse `xl/sharedStrings.xml` into `Vec<String>`; stream `xl/worksheets/sheetN.xml` with `quick-xml`.
- Handle `t="s"` (index), `t="inlineStr"` (`<is><t>`), `t="str"` (formula string), `t="b"`, numeric `<v>`.
- Map cell references (`A1`, `AB12`) to zero-based column indices.
- Keep memory bounded: one row at a time; shared strings only.

- [ ] **Step 4: Implement the equipment parser and upsert**

- `Wpisy`: headers `Nr kolejny wpisu`, `Data otrzymania wniosku`, `Data dokonania wpisu`, `Nazwa Podmiotu`, `Adres podmiotu`, `Forma prawna`, `Nr decyzji w sprawie rezerwacji częstotliwości`, `Przewidywana data rozpoczęcia używania`, `Nr wpływu`, `Nr alternatywny`, `Status`.
- `Warunki wykorzystania`: headers 1–35 as in research; columns 36+ are frequency specs.
- `external_id` for entries = `Nr alternatywny`; station `external_id` = SHA-256 of `alt_no|station_id|modification_no|system_type|lon|lat|frequency_specs`.
- Parse `Dł geogr.`/`Szer. geogr.` as packed DDMMSS:
  `deg = v / 10000`, `min = (v / 100) % 100`, `sec = v % 100`, `deg + min/60 + sec/3600`.
- Frequency specs: accept only cells matching `^[ZP],`; split on comma; `Z` has 8 fields, `P` has 3; quarantine others.
- `Urządzenia` split on `,` then `|`; trim; drop empty.
- Upsert entries first; query `SELECT external_id, id FROM external_equipment WHERE source='UKE_UNLICENSED_EQUIPMENT'` into a `HashMap<String, Uuid>`; then upsert stations in 500-row batches with `equipment_id`.
- After stations settle, update `external_equipment.station_count` for this source in one statement.
- Prune stations with `fetched_at < run_start` only when new stations ≥ 50% of existing.
- Download the 273 MB ZIP to a `NamedTempFile` with a 600 s timeout; compute SHA-256 while streaming; `zip::ZipArchive` over the temp file.
- Add enum/dispatch/CLI.

- [ ] **Step 5: Write DB/run tests**

- Tiny ZIP fixture with one XLSX (2 entries, 2 stations) served by the mock; assert entries/stations counts, DDMMSS conversion, frequency specs, idempotency.
- 304 leaves rows; 429 writes nothing; budget 0 skips HTTP.
- A malformed frequency token is quarantined without failing the row.

- [ ] **Step 6: Run the tests and commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add UKE unlicensed equipment worker"
```

---

### Task 5: B5 SIIS archival broadband worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_siib_broadband.rs`
- Create: `backend/crates/worker-runtime/tests/uke_siib_broadband.rs`
- Create: `backend/crates/worker-runtime/tests/uke_siib_broadband_run.rs`
- Modify: `run.rs`, `main.rs`, `sources/mod.rs`

**Interfaces:**
- Produces:
  - `pub struct BroadbandSite { pub external_id: String, pub operator_id: Option<String>, pub operator_name: Option<String>, pub name: Option<String>, pub node_type: Option<String>, pub voivodeship: Option<String>, pub county: Option<String>, pub municipality: Option<String>, pub city: Option<String>, pub street: Option<String>, pub house_no: Option<String>, pub postal_code: Option<String>, pub latitude: Option<f64>, pub longitude: Option<f64>, pub raw: serde_json::Value }`
  - `pub fn for_each_node_csv(reader: impl Read, f: impl FnMut(BroadbandSite) -> anyhow::Result<()>) -> anyhow::Result<()>`
  - `pub async fn upsert(pool, sites, run_start) -> Result<RunStats>`
  - `pub async fn run(pool, policy) -> Result<Option<RunStats>>`
  - `WorkerSource::UkeSiibBroadband`, worker `uke-siib-broadband-worker`, interval 365 days, CLI `uke-siib-broadband`.

- [ ] **Step 1: Write the failing CSV parser test**

Use the exact 2020 node header:
`id,name,users_entity_id,users_entity_id_name,owner_type,voivodeship_code_value,voivodeship_name,county_code_value,county_name,municipality_code_value,municipality_name,city_code_value,city_name,street_code_value,street_name,house_no,postal_code,latitude,longitude`
Assert a row maps fields; missing lat/lon yields `None`; leading-zero codes stay text.

- [ ] **Step 2: Run to verify it fails**

- [ ] **Step 3: Implement parser/upsert/download**

- Parse with `csv::ReaderBuilder` (comma, flexible, trim) from the ZIP entry `2020/infrastructure_node_view.csv`.
- Upsert `broadband_sites` in 1,000-row batches with `snapshot_date='2020-12-31'`, `license='CC0 1.0'`, `attribution='Urząd Komunikacji Elektronicznej'`, `confidence='MEDIUM'`.
- `location = ST_SetSRID(ST_MakePoint(lon,lat),4326)::geography` when both are present.
- Prune `fetched_at < run_start` only when new rows ≥ 50% of existing.
- Download the 1.15 GB ZIP to a `NamedTempFile` with a 1,800 s timeout; stream chunks, compute SHA-256, and only read the node member. Do not read `networkendpoint_view.csv`.
- Use `fetch_runtime` budget/conditional GET; graceful 304.
- Add enum/dispatch/CLI.

- [ ] **Step 4: Write DB/run tests**

- Tiny ZIP containing `2020/infrastructure_node_view.csv` with 3 rows; mock HTTP 200 → rows written, snapshot date/license set.
- 304 → no rewrite; budget 0 → no HTTP; 429 → no rows.
- Idempotent upsert; prune with threshold; other sources untouched.

- [ ] **Step 5: Run the tests and commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add SIIS archival broadband worker"
```

---

### Task 6: B6 numbering plans worker

**Files:**
- Create: `backend/crates/worker-runtime/src/sources/uke_numbering.rs`
- Create: `backend/crates/worker-runtime/tests/uke_numbering.rs`
- Create: `backend/crates/worker-runtime/tests/uke_numbering_run.rs`
- Modify: `run.rs`, `main.rs`, `sources/mod.rs`

**Interfaces:**
- Produces:
  - `pub const CATEGORIES: [&str; 14] = ["pstn","plmn","mnc","ndsi","aus","hesc","ndin","nds","ispc","nspc","voip","nrnp","m2m","orvc"];`
  - `pub fn parse_category(category: &str, body: &[u8]) -> anyhow::Result<Vec<NumberingPlan>>`
  - `pub struct NumberingPlan { pub external_id: String, pub category: String, pub number_raw: String, ... pub raw: serde_json::Value }`
  - `pub async fn upsert(pool, plans, run_start, seen_categories: &[String]) -> Result<RunStats>`
  - `pub async fn run(pool, policy) -> Result<Option<RunStats>>`
  - `WorkerSource::UkeNumbering`, worker `uke-numbering-worker`, interval 7 days, CLI `uke-numbering`.

- [ ] **Step 1: Write the failing parser test**

Use the researched JSON fixtures for PSTN, MNC, AUS, NRNP, ORVC. Assert:
- PSTN `scope="12(5,7)"` preserved as `number_raw`;
- MNC `number="01"` keeps the leading zero;
- NRNP `routing_number="C0101"` preserved;
- ORVC `date_deletion` maps to `date_deleted`;
- `external_id` is stable across the same body.

- [ ] **Step 2: Run to verify it fails**

- [ ] **Step 3: Implement parser/upsert/run**

- Build URLs `https://numeracja.uke.gov.pl/pl/{category}_tables.json?start=0&length=50000`.
- Reserve budget once per run; fetch all 14 with conditional headers and a 120 s timeout. A 304 category is retained (no rows to write, no prune). A non-304 category must have `recordsTotal == data.len()` and non-empty data.
- Fetch all bodies first; if any category fails, return an error before any DB write (all-or-nothing).
- Compute `external_id = sha256_hex(format!("{category}|{raw_json}"))`.
- Upsert all rows in one transaction; for every 200 category, delete rows of that category with `fetched_at < run_start` (prune only categories that returned a fresh full snapshot).
- Map category-specific keys per research:
  - PSTN: `scope`, `zone_ab/name/symbol`, `numbering_area`;
  - PLMN/M2M/VOIP/NDIN: `scope`;
  - MNC: `number`, `network`;
  - NDSI: `number`, `number_type`;
  - AUS: `number`, `service_description`, zone fields;
  - HESC: `number`, `service_description`, `entity_providing_services`;
  - NDIN: `scope`, `service_type_name`;
  - NDS/ISPC/NSPC: `number`, `location`/zone;
  - NRNP: `routing_number`, `routing_number_type`, zone, `numbering_area`;
  - ORVC: `phone_number`, `date_added`, `date_deletion`.
- Add enum/dispatch/CLI.

- [ ] **Step 4: Write DB/run tests**

- Multi-request mock returns two categories; assert rows/idempotency.
- A failure on the second category leaves both tables unchanged.
- 304 for one category keeps its rows; 200 for another prunes only that category.
- Budget 0 → no HTTP, DEGRADED.

- [ ] **Step 5: Run the tests and commit**

```bash
git add backend/crates/worker-runtime
git commit -m "feat(worker): add UKE numbering plans worker"
```

---

### Task 7: External data API and MVT layers

**Files:**
- Create: `backend/crates/api-server/src/db/external.rs`
- Create: `backend/crates/api-server/src/routes/external.rs`
- Create: `backend/crates/api-server/tests/external_api.rs`
- Create: `backend/crates/api-server/tests/external_tiles.rs`
- Modify: `backend/crates/api-server/src/db/mod.rs`
- Modify: `backend/crates/api-server/src/routes/mod.rs`
- Modify: `backend/crates/api-server/src/lib.rs` (merge into protected router)
- Modify: `backend/crates/api-server/src/models.rs`
- Modify: `backend/crates/api-server/src/db/tiles.rs`
- Modify: `backend/crates/api-server/src/routes/map.rs`

**Interfaces:**
- Produces:
  - `GET /api/v1/external-sites?source=&category=&bbox=&q=&limit=&offset=`
  - `GET /api/v1/external-operators?source=&status=&q=&nip=&limit=&offset=`
  - `GET /api/v1/equipment?source=&status=&q=&limit=&offset=`
  - `GET /api/v1/equipment/{id}` (detail with up to 500 stations)
  - `GET /api/v1/broadband-sites?source=&q=&bbox=&limit=&offset=`
  - `GET /api/v1/numbering-plans?category=&provider=&zone=&q=&limit=&offset=`
  - MVT layers `external_sites` (requires `category`, allow `HOTSPOT`) and `broadband_sites`, via the existing route `/api/v1/map/tiles/{layer}/{z}/{x}/{y}.mvt`.
  - Response types with `Page<T>` and a stable tie-breaker (`id`).

- [ ] **Step 1: Write the failing API test**

Insert fixture rows into `external_sites`, `external_operators`, `external_equipment`, `external_equipment_stations`, `numbering_plans`, `broadband_sites`. Assert:
- `GET /api/v1/external-sites?category=HOTSPOT` returns only hotspots, with `lat`/`lon`, source/license/attribution;
- operators filter by `q` and `status`, NIP preserved;
- equipment list returns `station_count`; detail returns stations;
- numbering preserves `number_raw="12(5,7)"` and `"01"`;
- bbox filters both sites and broadband;
- pagination is stable and `limit` is capped (e.g. 200);
- unauthenticated request is rejected.

- [ ] **Step 2: Run to verify it fails**

- [ ] **Step 3: Implement DB queries and routes**

- Follow existing `db/sources.rs`/`routes/sources.rs` patterns: `api_server::ApiError`, `Page<T>`, `normalize`/pagination helpers.
- Use allowlists for `source`, `status`, `category`, and sort; never interpolate user SQL.
- Convert geography with `ST_Y(location::geometry)`, `ST_X(...)`; return `null` when absent.
- Register routes in the protected router (authenticated); mutating routes are not needed.

- [ ] **Step 4: Implement MVT**

- Extend `TileLayer` with `ExternalSites` and `BroadbandSites`; add a `is_current_only()` classification (or include them in the existing current-only path) so `as_of` is rejected for both in `routes/map.rs` and cache control is short-lived.
- `TileQuery` gains `category: Option<String>`; allow only `HOTSPOT` for `external_sites`.
- `external_sites` MVT properties: `id`, `name`, `category`, `city` (`tags->>'city_name'`), `commune` (`tags->>'commune_name'`), `street` (`tags->>'street'`), `source`.
- `broadband_sites` MVT properties: `id`, `name`, `operator_name`, `snapshot_date`, `source`; label archival in the UI.
- Add GiST-backed `ST_AsMVTGeom` queries and ETag/cache headers consistent with existing tiles.
- Tests: content type, non-empty body, ASCII layer name, `as_of` rejected, category filter.

- [ ] **Step 5: Run tests and commit**

```bash
git add backend/crates/api-server
git commit -m "feat(api): expose Phase B external data and tiles"
```

---

### Task 8: Frontend map layers and Open Data page

**Files:**
- Create: `frontend/src/features/open-data/OpenDataPage.tsx`
- Create: `frontend/src/features/open-data/useOpenData.tsx`
- Create: `frontend/src/features/open-data/open-data.test.tsx`
- Create: `frontend/src/routes/OpenDataPage.tsx`
- Modify: `frontend/src/App.tsx`
- Modify: `frontend/src/features/shell/UserMenu.tsx`
- Modify: `frontend/src/types/api.ts`
- Modify: `frontend/src/features/map/mapConfig.ts`
- Modify: `frontend/src/features/map/mapSources.ts`
- Modify: `frontend/src/features/map/mapLayers.ts`
- Modify: `frontend/src/features/map/MapView.tsx`
- Modify: `frontend/src/features/map/LayerToggles.tsx`
- Modify: `frontend/src/stores/ui.ts`
- Modify: `frontend/src/features/map/map.test.tsx`

**Interfaces:**
- Consumes: Task 7 endpoints, existing `Page<T>` envelope, existing map source/layer patterns.
- Produces: `/open-data` page with Operators / Equipment / Numbering tabs; map layers `Hotspoty JST` and `SIIS 2020 (archiwalne)`.

- [ ] **Step 1: Write the failing UI test**

Add MSW handlers for `/api/v1/external-operators`, `/api/v1/equipment`, `/api/v1/numbering-plans`, `/api/v1/equipment/{id}`. Assert:
- tabs render and switch;
- operator search sends `q`;
- equipment detail shows stations;
- numbering filter by category preserves `12(5,7)`;
- empty states explain that the worker has not run.

- [ ] **Step 2: Run to verify it fails**

Run: `npm test -- --run src/features/open-data/open-data.test.tsx`

- [ ] **Step 3: Implement the page and hooks**

- One page, three tabs; table + filter + pagination patterns from `WorkersPage`/`LiveRepeaterList`.
- Show provenance (source, license) and `ARCHIVAL 2020` for broadband.
- Add route `/open-data` wrapped in `ProtectedRoute`; add a `UserMenu` link (admin-only for Equipment tab is acceptable; keep the page authenticated).

- [ ] **Step 4: Implement map layers**

- `mapConfig.ts`: add `externalSites` and `broadbandSites` sources. Tile URL:
  - `/api/v1/map/tiles/external_sites/{z}/{x}/{y}.mvt?category=HOTSPOT`
  - `/api/v1/map/tiles/broadband_sites/{z}/{x}/{y}.mvt`
- `mapSources.ts`: add both to the current-only tile set; do not include them in historical snapshot sync.
- `mapLayers.ts`: add circle layers with distinct colors, `LAYER_ORDER`, popup properties.
- `stores/ui.ts`: add `showHotspots: true`, `showBroadband: true`; hide both when `asOf !== null`.
- `LayerToggles.tsx`: add labels `Hotspoty JST` and `SIIS 2020 (archiwalne)`.
- `MapView.tsx`: click handling/popup for both layers.
- Update `map.test.tsx` source/layer counts and add visibility assertions.

- [ ] **Step 5: Run frontend tests and commit**

```bash
npm test -- --run
npm run typecheck && npm run lint && npm run build
git add frontend
git commit -m "feat(ui): add Phase B map layers and open data page"
```

---

### Task 9: Docs, deploy, final verification, PR

**Files:**
- Modify: `deploy/coolify.md`
- Modify: `README.md`
- Modify: `docs/runbooks/restore-drill.md`
- Modify: `scripts/check-docs.sh` if required
- Modify: `backend/Cargo.lock` (from dependencies)

**Interfaces:**
- Consumes: all previous tasks.
- Produces: five Coolify app examples, updated schema/API/layer/license docs, green full verification, pushed branch and PR.

- [ ] **Step 1: Update docs**

- `deploy/coolify.md`: add one app per worker with `WORKER_SOURCE` values, `ports_exposes=8080`, no domain, shared DB/S3 env. Note B5's first run downloads 1.15 GB and is archival; B4 downloads 273 MB.
- `README.md`: migration tree through 0025; schema 25; API endpoints; map layers; licence table (CC0/CC BY 4.0); worker runtime section.
- `docs/runbooks/restore-drill.md`: schema 25.
- Ensure `scripts/check-docs.sh` required strings and links pass.

- [ ] **Step 2: Run the full verification**

```bash
cd backend
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
CARGO_INCREMENTAL=0 cargo test --workspace
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
  cargo test -p api-server -- --ignored
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform \
  cargo test -p worker-runtime -- --ignored
cargo audit --ignore RUSTSEC-2026-0098 --ignore RUSTSEC-2026-0099 \
  --ignore RUSTSEC-2026-0382 --ignore RUSTSEC-2026-0049 \
  --ignore RUSTSEC-2026-0104 --ignore RUSTSEC-2026-0459
cd ../frontend && npm test -- --run && npm run typecheck && npm run lint && npm run build
cd .. && docker build -f backend/Dockerfile.worker-runtime -t rf-worker-runtime:phase-b backend
```

Scratch DB:
```bash
docker exec radioid-worker-postgis-1 dropdb -U rf --if-exists rf_schema_check
docker exec radioid-worker-postgis-1 createdb -U rf rf_schema_check
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_schema_check \
  (cd backend && sqlx migrate run)
docker exec -i radioid-worker-postgis-1 psql -U rf -d rf_schema_check \
  -v ON_ERROR_STOP=1 < scripts/check-schema.sql
```

Expected: all green.

- [ ] **Step 3: Commit docs and lockfile**

```bash
git add README.md deploy/coolify.md docs/runbooks/restore-drill.md scripts/check-docs.sh backend/Cargo.lock
git commit -m "docs: document Phase B workers and deploy"
```

- [ ] **Step 4: Push and open the PR**

```bash
git push -u origin feat/phase-b
gh pr create --base Master --head feat/phase-b \
  --title "feat: Phase B UKE open data" \
  --body-file /tmp/opencode/phase-b-pr.md
```

PR body must include: five sources/workers, the B4/B5 scope rulings, schema 25, verification evidence, deploy order (migrate → five worker apps), and the archival warning for B5.

- [ ] **Step 5: Watch required checks**

Run: `gh pr checks <number> --watch --interval 30`
Merge only when all required checks pass. After merge, deploy migration 0025 and the five worker apps; verify logs/freshness for each.

---

## Self-Review

- **Spec coverage:** B2 hotspots (Task 2 + map layer), B3 operators (Task 3 + Open Data tab), B4 equipment (Task 4 + Equipment tab), B5 broadband (Task 5 + archival map layer), B6 numbering (Task 6 + Numbering tab); API/MVT (Task 7); UI (Task 8); seeds/schema (Task 1); docs/deploy (Task 9).
- **Rulings documented:** B4 is a base-station register, not a product catalogue; B5 is the 2020 SIIS archive (nodes only) because no public current WFS/API exists; B6 uses the DataTables JSON endpoints; B2 uses the February 2026 snapshot; B3 uses the continuously refreshed dane.gov.pl resource with ETag.
- **Type consistency:** worker names, source keys, CLI values, table/column names, and endpoint paths are identical across tasks.
- **Review Focus:** each line has a test in its owning task (corrupt B2 point, B3 quoted semicolons/removed rows, B4 DDMMSS/non-token quarantine, B5 node-only archival, B6 leading zeroes/all-or-nothing, current-only MVT, stable pagination, provenance in UI).
