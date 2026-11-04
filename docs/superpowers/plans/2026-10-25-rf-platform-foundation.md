# RF Platform Foundation Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Bootstrap the `rf-platform` monorepo, local PostGIS/Redis/SeaweedFS stack, SQLx schema, and Axum health API so later ingestion, RF, and frontend plans can build on a stable foundation.

**Architecture:** A Rust workspace with six crates, PostgreSQL 18 + PostGIS 3.6 as the system of record, Redis for cache/live state, and S3-compatible object storage for raw snapshots. Docker Compose runs local infrastructure; Coolify runs the same services in production with manual deploys. This plan creates schema and health endpoints only; it ingests no data and renders no map.

**Tech Stack:** Rust 1.99.1 (edition 2024), Axum 0.8.9, SQLx 0.9.0, PostgreSQL 18 + PostGIS 3.6, Redis 8.10.2, SeaweedFS locally and in production (S3-compatible), Docker Compose, SQLx CLI, GitHub Actions validation only.

**Spec:** Conversation decisions dated 2026-10-25. This plan implements the foundation subset only. Later plans cover core-models, UKE ingestor, API/RF engine, Vite + React frontend, and live workers/watchdog.

## Global Constraints

- Data cutoff: 2026-01-01. No pre-2026 archives in the MVP.
- Use the latest stable versions available at implementation time. The plan pins the latest known-good versions as of 2026-10-25: Rust 1.99.1, PostgreSQL 18, PostGIS 3.6, Redis 8.10.2, Axum 0.8.9, SQLx 0.9.0. Run `cargo update` before the first build and commit `Cargo.lock`; pin Docker images to the exact tags (and digests in production) used.
- Frequencies: exact Hz as `BIGINT`; never floating point.
- Coordinates: WGS84 EPSG:4326; `GEOGRAPHY(Point,4326)`; `location` may be null only when `location_precision = 'UNKNOWN'`.
- Station model: `stations` (site/identity) + `station_channels` (one frequency per row) + `station_sources` (provenance).
- Business keys: lowercase SHA-256 hex, exactly 64 characters.
- Auth: invite-only; no public registration.
- Out of scope: APRS, Signal Wiki, Uniden, device registry (dataset 53), paid AIP, OpenRailwayMap public tiles.
- Map (later plan): OpenFreeMap `dark` style + MapLibre; no MapTiler/CARTO keys.
- Airband (later plan): UKE BIP + OpenAIP (CC BY-NC 4.0) + PANSA FIS public pages; no paid AIP.
- PKP (later plan): official PLK line/GSM-R metadata only; no line geometry in the MVP.
- Deploy: manual Coolify deploy only; no auto-deploy, no CD webhooks.
- Secrets: only `.env.example`; never commit real credentials.
- RODO: no personal names/addresses from amateur club records; technical data + callsign + city only.
- Licenses: UKE CC BY 4.0; GUGiK; OpenFreeMap/OSM attribution; OpenAIP CC BY-NC 4.0; community sources cache + attribution + link.

## Review Focus

These are the failure modes most likely to bite a person using this foundation. Each line is pinned to a test in the owning task.

1. **Dependency readiness:** `/ready` must return 503 when PostGIS or Redis is unavailable; compose healthchecks and the API readiness check must agree. Pinned in Task 8 (`ready_returns_503_when_dependencies_are_down`) and Task 11 (`make smoke`).
2. **Migration atomicity:** a failed migration must not leave a half-created schema; extensions must exist before geometry columns. Pinned in Tasks 3–7 (schema checks after each migration) and Task 11 (migrate twice, schema still valid).
3. **Geometry/SRID:** `stations.location` must be `geography(Point,4326)`, not `geometry`/SRID 0; a null location with `location_precision = 'EXACT'` must be rejected. Pinned in Task 3 (`geography_columns` check) and Task 4 (`check-constraints.sql`).
4. **Key collisions:** duplicate `business_key`, `(station_id, channel_key)`, and `(source_type, source_record_id, row_hash)` must fail at the database boundary. Pinned in Task 4 (`check-constraints.sql`).
5. **Secret/deploy drift:** `.env.example` must be complete but secret-free; Coolify docs must state manual deploy only and pre-deploy `sqlx migrate run`. Pinned in Task 9 (`check-docs.sh`) and Task 10 (CI has no deploy job).

---

## Scope

### In scope

- Repository scaffold and Rust workspace with six crates.
- `docker-compose.yml` for PostgreSQL 18 + PostGIS 3.6, Redis 8.10.2, SeaweedFS (S3-compatible).
- `.env.example`, `Makefile`, `README.md`, `deploy/coolify.md`.
- SQLx migrations for the full foundation schema.
- Axum `api-server` with `GET /health` and `GET /ready`.
- API Dockerfile for Coolify.
- CI validation (fmt, clippy, tests, migrations, schema checks) with no deployment.
- Smoke script that proves the whole foundation works locally.

### Out of scope

- Any data ingestion or parsing.
- MVT tiles, scanner, LOS, CHIRP export, auth endpoints, community report endpoints.
- Frontend code. Step 5 was a separate plan and shipped as a static SPA on **Vite 8 + React 19 + TypeScript 5.9 + Tailwind 4 + shadcn/ui + MapLibre GL JS 6** with the OpenFreeMap `dark` style; see `docs/superpowers/specs/2026-10-28-step5-frontend-design.md`.
- Live workers, watchdog, APRS, Signal Wiki, Uniden, device registry.
- Airband/PKP reference data loading; only the tables and indexes are created here.

---

## File Structure

```text
rf-platform/
├── .env.example
├── .gitignore
├── Makefile
├── README.md
├── docker-compose.yml
├── deploy/
│   └── coolify.md
├── scripts/
│   ├── check-schema.sql
│   ├── check-constraints.sql
│   ├── check-docs.sh
│   └── smoke.sh
└── backend/
    ├── .dockerignore
    ├── Cargo.toml
    ├── Cargo.lock
    ├── Dockerfile
    ├── rust-toolchain.toml
    ├── migrations/
    │   ├── 0001_extensions.sql
    │   ├── 0002_core.sql
    │   ├── 0003_channels_sources.sql
    │   ├── 0004_reference.sql
    │   ├── 0005_auth_community.sql
    │   └── 0006_indexes_triggers.sql
    └── crates/
        ├── api-server/
        │   ├── Cargo.toml
        │   ├── src/lib.rs
        │   ├── src/main.rs
        │   └── tests/health.rs
        ├── core-models/
        │   ├── Cargo.toml
        │   └── src/lib.rs
        ├── live-workers/
        │   ├── Cargo.toml
        │   └── src/main.rs
        ├── rf-engine/
        │   ├── Cargo.toml
        │   └── src/lib.rs
        ├── uke-ingestor/
        │   ├── Cargo.toml
        │   └── src/main.rs
        └── watchdog-bot/
            ├── Cargo.toml
            └── src/main.rs
```

Each file has one responsibility:

- `docker-compose.yml` — local infrastructure only.
- `migrations/` — schema, one concern per file.
- `api-server` — HTTP process; no business logic yet.
- `core-models` / `rf-engine` — empty libs until their plans.
- `uke-ingestor` / `live-workers` / `watchdog-bot` — empty binaries until their plans.
- `scripts/check-schema.sql` — structural assertions.
- `scripts/check-constraints.sql` — behavioral assertions for keys/nullability.
- `scripts/smoke.sh` — end-to-end foundation acceptance.

---

## Schema Contract

The implementer writes the SQL. This section is the exact decision set; do not invent extra columns, tables, or constraints in Step 1. Every constraint listed with a name must be created with `CONSTRAINT <name> ...`; do not rely on PostgreSQL's default constraint names, because `scripts/check-schema.sql` looks them up by name.

### Enums

```text
station_status      = ACTIVE | EXPIRED | CONFIRMED_DEAD
change_action       = CREATED | MODIFIED | EXPIRED | REACTIVATED
location_precision  = EXACT | PACKED_DMS | CITY | UNKNOWN
data_quality        = HIGH | MEDIUM | LOW | UNKNOWN
```

### Tables

Compact notation: `name type constraints`. All `created_at`/`updated_at` are `TIMESTAMPTZ NOT NULL DEFAULT now()` unless stated otherwise.

#### `operators`

```text
id serial primary key
name varchar(255) not null unique
normalized_name varchar(255) not null
nip varchar(20)
category varchar(50) not null default 'other'
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

#### `admin_boundaries`

```text
teryt_code varchar(10) primary key
name varchar(120) not null
level smallint not null check (level in (1,2,3))
geom geometry(MultiPolygon,4326) not null
```

#### `ingest_runs`

```text
id bigserial primary key
source_type varchar(30) not null
dataset_id varchar(50)
snapshot_date date
resource_url text
file_sha256 char(64)
status varchar(20) not null default 'RUNNING' check (status in ('RUNNING','SUCCEEDED','FAILED'))
rows_read bigint not null default 0
rows_inserted bigint not null default 0
rows_updated bigint not null default 0
rows_expired bigint not null default 0
error text
started_at timestamptz not null default now()
finished_at timestamptz
```

#### `stations`

```text
id uuid primary key default gen_random_uuid()
business_key char(64) not null
source_type varchar(30) not null
source_record_id varchar(100)
permit_number varchar(100)
permit_status varchar(30)
operator_id int references operators(id)
station_name varchar(255)
station_kind varchar(10) not null
network_type varchar(30)
location geography(Point,4326)
location_name varchar(255)
location_precision location_precision not null default 'UNKNOWN'
teryt_code varchar(10)
coverage_radius_km numeric(6,2)
point_b_location geography(Point,4326)
link_group_key char(64)
link_length_km numeric(8,3)
link_bearing_deg numeric(6,2)
callsign varchar(30)
status station_status not null default 'ACTIVE'
valid_from date
valid_to date
first_seen_snapshot date
last_seen_snapshot date
last_confirmed_at timestamptz
data_quality data_quality not null default 'UNKNOWN'
occurrence_count int not null default 1
source_dataset varchar(100)
source_file varchar(255)
source_url text
source_license varchar(50)
retrieved_at timestamptz
row_hash char(64) not null
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
stations_business_key_uq unique (business_key)
stations_location_precision_chk check (location is not null or location_precision = 'UNKNOWN')
stations_valid_window_chk check (valid_to is null or valid_from is null or valid_to >= valid_from)
stations_kind_chk check (station_kind in ('FB','FS','ML','MO','FC','MS','FW','LINK','SITE','AIRPORT','REPEATER','BROADCAST'))
stations_link_pair_chk check (point_b_location is null or link_group_key is not null)
stations_occurrence_count_chk check (occurrence_count > 0)
```

#### `station_channels`

```text
id bigserial primary key
station_id uuid not null references stations(id) on delete cascade
channel_key char(64) not null
freq_tx_hz bigint not null
freq_rx_hz bigint
bandwidth_hz int
emission_code varchar(20)
modulation varchar(30) not null default 'UNKNOWN'
is_digital boolean
modulation_source varchar(20) not null default 'NONE'
erp_dbw numeric(6,2)
erp_watts numeric(10,2)
eirp_dbm numeric(6,2)
antenna_height_agl numeric(6,2)
azimuth_deg numeric(6,2)
elevation_deg numeric(6,2)
antenna_gain_db numeric(6,2)
polarization varchar(5)
channel_role varchar(20) not null default 'TX'
status station_status not null default 'ACTIVE'
valid_from date
valid_to date
last_seen_snapshot date
row_hash char(64) not null
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
station_channels_station_channel_uq unique (station_id, channel_key)
station_channels_freq_tx_chk check (freq_tx_hz > 0)
station_channels_freq_rx_chk check (freq_rx_hz is null or freq_rx_hz > 0)
station_channels_bandwidth_chk check (bandwidth_hz is null or bandwidth_hz > 0)
station_channels_valid_window_chk check (valid_to is null or valid_from is null or valid_to >= valid_from)
station_channels_modulation_source_chk check (modulation_source in ('SOURCE','ITU','INFERRED','NONE'))
station_channels_role_chk check (channel_role in ('TX','RX','LINK','BROADCAST'))
station_channels_polarization_chk check (polarization is null or polarization in ('H','V','M','R','L'))
```

#### `station_sources`

```text
id bigserial primary key
station_id uuid not null references stations(id) on delete cascade
source_type varchar(30) not null
source_record_id varchar(100)
source_dataset varchar(100)
source_file varchar(255)
source_url text
source_license varchar(50)
retrieved_at timestamptz
raw jsonb not null default '{}'::jsonb
row_hash char(64) not null
occurrence_count int not null default 1
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required unique index (not a table constraint, because `source_record_id` may be null):

```text
station_sources_identity_uq unique (source_type, coalesce(source_record_id, ''), row_hash)
station_sources_occurrence_count_chk check (occurrence_count > 0)
```

#### `station_history`

```text
id bigserial primary key
station_id uuid not null references stations(id) on delete cascade
snapshot_date date not null
action change_action not null
before jsonb
after jsonb not null
diff jsonb not null default '{}'::jsonb
ingest_run_id bigint references ingest_runs(id) on delete set null
created_at timestamptz not null default now()
```

#### `network_sites`

```text
id uuid primary key default gen_random_uuid()
business_key char(64) not null
source_type varchar(30) not null
source_record_id varchar(100)
permit_number varchar(100)
operator_id int references operators(id)
network_type varchar(30) not null
band_min_hz bigint
band_max_hz bigint
center_hz bigint
site_ref varchar(100)
location geography(Point,4326)
location_name varchar(255)
teryt_code varchar(10)
status station_status not null default 'ACTIVE'
valid_from date
valid_to date
last_seen_snapshot date
source_dataset varchar(100)
source_file varchar(255)
source_url text
source_license varchar(50)
retrieved_at timestamptz
row_hash char(64) not null
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
network_sites_business_key_uq unique (business_key)
network_sites_band_chk check (band_min_hz is null or band_max_hz is null or band_min_hz <= band_max_hz)
```

#### `registry_entries`

```text
id uuid primary key default gen_random_uuid()
business_key char(64) not null
registry_type varchar(30) not null
permit_number varchar(100)
name varchar(255)
callsign varchar(30)
mmsi varchar(20)
atis varchar(20)
aircraft_type varchar(150)
frequency_min_hz bigint
frequency_max_hz bigint
location_name varchar(255)
status station_status not null default 'ACTIVE'
valid_to date
source_type varchar(30) not null
source_dataset varchar(100)
source_file varchar(255)
source_url text
source_license varchar(50)
retrieved_at timestamptz
row_hash char(64) not null
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
registry_entries_business_key_uq unique (business_key)
registry_entries_type_chk check (registry_type in ('MARITIME_SHIP','MARITIME_COAST','AVIATION_AIRCRAFT','RADIOLOCATION','RADIONAVIGATION'))
registry_entries_freq_chk check (frequency_min_hz is null or frequency_max_hz is null or frequency_min_hz <= frequency_max_hz)
```

#### `reference_channels`

```text
id serial primary key
channel_group varchar(30) not null
channel_name varchar(50) not null
freq_hz bigint not null
bandwidth_hz int
mode varchar(30)
description text
geometry geometry(MultiLineString,4326)
line_ids text[]
source varchar(255)
source_url text
license varchar(50)
confidence varchar(20) not null default 'MEDIUM'
reviewed_at timestamptz
valid_from date
valid_to date
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
reference_channels_group_chk check (channel_group in ('PKP','AIRBAND','MARITIME','MESHTASTIC','OTHER'))
reference_channels_confidence_chk check (confidence in ('HIGH','MEDIUM','LOW'))
reference_channels_identity_uq unique (channel_group, channel_name, freq_hz)
reference_channels_freq_chk check (freq_hz > 0)
```

#### `reference_sectors`

```text
id serial primary key
sector_type varchar(30) not null
name varchar(120) not null
airport_icao varchar(4)
freq_hz bigint
geometry geometry(MultiPolygon,4326)
source varchar(255)
source_url text
license varchar(50)
airac varchar(20)
confidence varchar(20) not null default 'MEDIUM'
reviewed_at timestamptz
valid_from date
valid_to date
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
reference_sectors_type_chk check (sector_type in ('FIS','APP','TWR','CTR','TMA','CTA','ATZ','OTHER'))
reference_sectors_confidence_chk check (confidence in ('HIGH','MEDIUM','LOW'))
reference_sectors_freq_chk check (freq_hz is null or freq_hz > 0)
```

#### `pkp_lines`

```text
id serial primary key
line_number varchar(10) not null
name varchar(255) not null
start_point varchar(255)
start_km numeric(8,3)
end_point varchar(255)
end_km numeric(8,3)
notes text
source varchar(255)
source_url text
valid_from date
valid_to date
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
pkp_lines_line_number_uq unique (line_number)
```

#### `pkp_gsm_r_segments`

```text
id serial primary key
line_number varchar(10) not null references pkp_lines(line_number) on delete cascade
region varchar(100)
gsm_r_baseline varchar(50)
start_km numeric(8,3)
end_km numeric(8,3)
notes text
source varchar(255)
source_url text
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
pkp_gsm_r_segments_identity_uq unique (line_number, region, start_km, end_km)
pkp_gsm_r_segments_km_chk check (start_km is null or end_km is null or start_km <= end_km)
```

#### `users`

```text
id uuid primary key default gen_random_uuid()
username varchar(50) not null
password_hash text not null
role varchar(20) not null default 'user'
is_active boolean not null default true
last_login_at timestamptz
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
users_username_uq unique (username)
users_role_chk check (role in ('admin','user'))
```

#### `sessions`

```text
id uuid primary key default gen_random_uuid()
user_id uuid not null references users(id) on delete cascade
token_hash char(64) not null
expires_at timestamptz not null
ip_hash char(64)
user_agent text
created_at timestamptz not null default now()
```

Required named constraints:

```text
sessions_token_hash_uq unique (token_hash)
```

#### `community_reports`

```text
id uuid primary key default gen_random_uuid()
station_id uuid references stations(id) on delete cascade
user_id uuid references users(id) on delete set null
report_type varchar(30) not null
freq_tx_hz bigint
location geography(Point,4326)
reported_ctcss numeric(5,1)
reported_dcs int
reported_dmr_cc smallint
description text not null
event_name varchar(150)
event_valid_until timestamptz
upvotes int not null default 0
downvotes int not null default 0
moderation_status varchar(20) not null default 'PENDING'
moderator_note text
reporter_hash char(64)
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
community_reports_type_chk check (report_type in ('ACTIVE_CONFIRM','DEAD_REPORT','SUBTONE_SUGGESTION','NEW_UNLICENSED','OTHER'))
community_reports_moderation_chk check (moderation_status in ('PENDING','APPROVED','REJECTED'))
community_reports_target_chk check (station_id is not null or freq_tx_hz is not null or location is not null)
community_reports_freq_chk check (freq_tx_hz is null or freq_tx_hz > 0)
community_reports_votes_chk check (upvotes >= 0 and downvotes >= 0)
```

#### `report_votes`

```text
report_id uuid not null references community_reports(id) on delete cascade
user_id uuid not null references users(id) on delete cascade
value smallint not null
created_at timestamptz not null default now()
primary key (report_id, user_id)
```

Required named constraints:

```text
report_votes_value_chk check (value in (-1, 1))
```

#### `watchdogs`

```text
id uuid primary key default gen_random_uuid()
channel_type varchar(20) not null
target_endpoint text not null
center_point geography(Point,4326)
radius_meters int
teryt_code varchar(10)
freq_min_hz bigint
freq_max_hz bigint
is_active boolean not null default true
created_at timestamptz not null default now()
updated_at timestamptz not null default now()
```

Required named constraints:

```text
watchdogs_channel_type_chk check (channel_type in ('DISCORD_WEBHOOK','TELEGRAM','WEBPUSH'))
watchdogs_target_chk check (center_point is not null or teryt_code is not null or freq_min_hz is not null)
watchdogs_freq_chk check (freq_min_hz is null or freq_max_hz is null or freq_min_hz <= freq_max_hz)
watchdogs_radius_chk check (radius_meters is null or radius_meters > 0)
```

### Required indexes

Create these exact index names in `0006_indexes_triggers.sql`:

```text
operators_normalized_name_trgm        gin (normalized_name gin_trgm_ops)
admin_boundaries_geom_gist            gist (geom)
stations_location_gist                gist (location)
stations_point_b_gist                 gist (point_b_location)
stations_name_trgm                    gin (station_name gin_trgm_ops)
stations_location_name_trgm           gin (location_name gin_trgm_ops)
stations_status_idx                   btree (status)
stations_source_type_idx              btree (source_type)
stations_station_kind_idx             btree (station_kind)
stations_callsign_idx                 btree (callsign)
stations_permit_number_idx            btree (permit_number)
stations_last_seen_idx                btree (last_seen_snapshot)
stations_link_group_key_idx           btree (link_group_key)
station_channels_station_idx          btree (station_id)
station_channels_freq_tx_idx          btree (freq_tx_hz)
station_channels_freq_rx_idx          btree (freq_rx_hz)
station_channels_modulation_idx       btree (modulation)
station_channels_status_idx           btree (status)
station_sources_station_idx           btree (station_id)
station_sources_source_type_idx       btree (source_type)
station_history_station_date_idx      btree (station_id, snapshot_date desc)
station_history_snapshot_date_idx     btree (snapshot_date desc)
network_sites_location_gist           gist (location)
network_sites_teryt_idx               btree (teryt_code)
network_sites_network_type_idx        btree (network_type)
network_sites_site_ref_idx            btree (site_ref)
registry_entries_type_idx             btree (registry_type)
registry_entries_callsign_idx         btree (callsign)
registry_entries_mmsi_idx             btree (mmsi)
registry_entries_permit_idx           btree (permit_number)
reference_channels_geom_gist          gist (geometry)
reference_channels_freq_idx           btree (freq_hz)
reference_channels_group_idx          btree (channel_group)
reference_sectors_geom_gist           gist (geometry)
reference_sectors_type_idx            btree (sector_type)
pkp_gsm_r_segments_line_idx           btree (line_number)
community_reports_location_gist       gist (location)
community_reports_station_idx         btree (station_id)
community_reports_user_idx            btree (user_id)
community_reports_moderation_idx      btree (moderation_status)
sessions_user_idx                     btree (user_id)
sessions_expires_idx                  btree (expires_at)
watchdogs_center_gist                 gist (center_point)
watchdogs_active_idx                  btree (is_active)
```

### Required triggers

Create a shared function and triggers:

```text
function set_updated_at() returns trigger
trigger operators_set_updated_at
trigger stations_set_updated_at
trigger station_channels_set_updated_at
trigger station_sources_set_updated_at
trigger network_sites_set_updated_at
trigger registry_entries_set_updated_at
trigger reference_channels_set_updated_at
trigger reference_sectors_set_updated_at
trigger pkp_lines_set_updated_at
trigger pkp_gsm_r_segments_set_updated_at
trigger users_set_updated_at
trigger community_reports_set_updated_at
trigger watchdogs_set_updated_at
```

---

## Tasks

### Task 1: Rust workspace scaffold

**Files:**
- Create: `.gitignore`
- Create: `backend/rust-toolchain.toml`
- Create: `backend/Cargo.toml`
- Create: `backend/crates/core-models/Cargo.toml`
- Create: `backend/crates/core-models/src/lib.rs`
- Create: `backend/crates/uke-ingestor/Cargo.toml`
- Create: `backend/crates/uke-ingestor/src/main.rs`
- Create: `backend/crates/rf-engine/Cargo.toml`
- Create: `backend/crates/rf-engine/src/lib.rs`
- Create: `backend/crates/live-workers/Cargo.toml`
- Create: `backend/crates/live-workers/src/main.rs`
- Create: `backend/crates/watchdog-bot/Cargo.toml`
- Create: `backend/crates/watchdog-bot/src/main.rs`
- Create: `backend/crates/api-server/Cargo.toml`
- Create: `backend/crates/api-server/src/main.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: workspace package names `core-models`, `uke-ingestor`, `rf-engine`, `live-workers`, `watchdog-bot`, `api-server`; `core-models` and `rf-engine` are libraries, the other four are binaries.

- [ ] **Step 1: Verify the workspace does not exist yet**

Run:

```bash
cargo metadata --no-deps --format-version 1 --manifest-path backend/Cargo.toml
```

Expected: FAIL with `could not find Cargo.toml` or `No such file or directory`.

- [ ] **Step 2: Create the workspace and crate skeletons**

`backend/Cargo.toml` must use:

```toml
[workspace]
resolver = "3"
members = [
  "crates/api-server",
  "crates/core-models",
  "crates/live-workers",
  "crates/rf-engine",
  "crates/uke-ingestor",
  "crates/watchdog-bot",
]

[workspace.package]
edition = "2024"
rust-version = "1.99"
license = "MIT"
```

`backend/rust-toolchain.toml`:

```toml
[toolchain]
channel = "1.99.1"
components = ["rustfmt", "clippy"]
```

Each library crate gets `src/lib.rs` with a crate-level doc comment. Each binary crate gets a `src/main.rs` with `fn main() {}`. All manifests use `edition.workspace = true`, `rust-version.workspace = true`, and `license.workspace = true`. The two libraries use `[lib]`; the four binaries use `[[bin]]` with the crate name.

`.gitignore` must include:

```text
/target
**/target
.env
.env.*
!.env.example
node_modules/
.next/
dist/
*.log
.DS_Store
```

- [ ] **Step 3: Generate the lockfile and verify the package count**

Run:

```bash
cd backend
cargo generate-lockfile
cargo metadata --no-deps --format-version 1 | python3 -c "import json,sys; print(len(json.load(sys.stdin)['packages']))"
```

Expected: `6`.

- [ ] **Step 4: Build the workspace**

Run:

```bash
cd backend
cargo build --workspace
```

Expected: PASS, six crates compiled.

- [ ] **Step 5: Commit**

```bash
git add .gitignore backend
git commit -m "chore: scaffold rust workspace"
```

---

### Task 2: Local infrastructure, environment template, Makefile

**Files:**
- Create: `docker-compose.yml`
- Create: `.env.example`
- Create: `Makefile`
- Modify: `.gitignore` (only if a missing ignore is discovered)

**Interfaces:**
- Consumes: nothing.
- Produces: services `postgis` (5432), `redis` (6379), `seaweedfs` (8333 S3); env keys `DATABASE_URL`, `REDIS_URL`, `S3_ENDPOINT`, `S3_REGION`, `S3_ACCESS_KEY`, `S3_SECRET_KEY`, `S3_BUCKET`, `API_BIND`, `RUST_LOG`, `SESSION_SECRET`, `MAP_STYLE_URL`, `APRS_ENABLED`; Make targets `up`, `down`, `ps`, `logs`, `migrate`, `test`, `lint`, `smoke`.

- [ ] **Step 1: Verify compose is absent**

Run:

```bash
docker compose config
```

Expected: FAIL with `no configuration file provided`.

- [ ] **Step 2: Create `docker-compose.yml`, `.env.example`, and `Makefile`**

`docker-compose.yml` must define:

```yaml
services:
  postgis:
    image: postgis/postgis:18-3.6
    environment:
      POSTGRES_USER: rf
      POSTGRES_PASSWORD: rf_dev_password
      POSTGRES_DB: rf_platform
    ports:
      - "5432:5432"
    volumes:
      - pgdata:/var/lib/postgresql
    healthcheck:
      test: ["CMD-SHELL", "pg_isready -U rf -d rf_platform"]
      interval: 5s
      timeout: 5s
      retries: 20

  redis:
    image: redis:8.10.2-alpine
    ports:
      - "6379:6379"
    volumes:
      - redisdata:/data
    healthcheck:
      test: ["CMD", "redis-cli", "ping"]
      interval: 5s
      timeout: 3s
      retries: 20

  seaweedfs:
    image: chrislusf/seaweedfs:latest
    command: mini -dir=/data
    environment:
      AWS_ACCESS_KEY_ID: admin
      AWS_SECRET_ACCESS_KEY: secret
      S3_BUCKET: rf-raw
    ports:
      - "8333:8333"
    volumes:
      - seaweeddata:/data
    healthcheck:
      test: ["CMD-SHELL", "nc -z 127.0.0.1 8333 || exit 1"]
      interval: 5s
      timeout: 3s
      retries: 20

volumes:
  pgdata:
  redisdata:
  seaweeddata:
```

PostgreSQL 18 changed its default data layout: mount the volume at `/var/lib/postgresql`, not `/var/lib/postgresql/data`.

`.env.example` must contain exactly these keys with dev-only values:

```dotenv
DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform
REDIS_URL=redis://localhost:6379
S3_ENDPOINT=http://localhost:8333
S3_REGION=us-east-1
S3_ACCESS_KEY=admin
S3_SECRET_KEY=secret
S3_BUCKET=rf-raw
API_BIND=0.0.0.0:8080
RUST_LOG=info
SESSION_SECRET=change-me-before-production
MAP_STYLE_URL=https://tiles.openfreemap.org/styles/dark
APRS_ENABLED=false
```

`Makefile` must include `.env` and export it:

```make
-include .env
export

.PHONY: up down ps logs migrate test lint fmt smoke

up:
	docker compose up -d --wait

down:
	docker compose down

ps:
	docker compose ps

logs:
	docker compose logs -f

migrate:
	cd backend && sqlx migrate run

test:
	cd backend && cargo test --workspace

lint:
	cd backend && cargo fmt --all --check
	cd backend && cargo clippy --workspace --all-targets -- -D warnings

fmt:
	cd backend && cargo fmt --all

smoke:
	./scripts/smoke.sh
```

- [ ] **Step 3: Validate and start infrastructure**

Run:

```bash
docker compose config
docker compose up -d --wait
docker compose ps
```

Expected: `docker compose config` exits 0; all three services show `healthy` (SeaweedFS may show `healthy` after its first healthcheck).

- [ ] **Step 4: Verify each service directly**

Run:

```bash
docker compose exec -T postgis pg_isready -U rf -d rf_platform
docker compose exec -T redis redis-cli ping
docker compose exec -T seaweedfs nc -z 127.0.0.1 8333
```

Expected: `accepting connections`; `PONG`; `nc` exits 0.

- [ ] **Step 5: Commit**

```bash
git add docker-compose.yml .env.example Makefile .gitignore
git commit -m "chore: add local postgis redis seaweedfs infrastructure"
```

---

### Task 3: Core schema migrations `0001_extensions.sql` and `0002_core.sql`

**Files:**
- Create: `scripts/check-schema.sql`
- Create: `backend/migrations/0001_extensions.sql`
- Create: `backend/migrations/0002_core.sql`

**Interfaces:**
- Consumes: running PostGIS service from Task 2.
- Produces: extensions `postgis`, `pg_trgm`, `unaccent`; enums `station_status`, `change_action`, `location_precision`, `data_quality`; tables `operators`, `admin_boundaries`, `ingest_runs`, `stations`, `station_history`.

- [ ] **Step 1: Write the failing schema checks for this task**

Create `scripts/check-schema.sql` with `\set ON_ERROR_STOP on` as its first line and `DO $$` blocks that raise an exception if any of these are missing:

- extensions `postgis`, `pg_trgm`, `unaccent`
- tables `operators`, `admin_boundaries`, `ingest_runs`, `stations`, `station_history`
- columns `stations.business_key`, `stations.location`, `stations.location_precision`, `stations.station_kind`, `stations.row_hash`
- `geography_columns` row for `public.stations.location` with `srid = 4326` and `type = 'Point'`
- constraints `stations_business_key_uq`, `stations_location_precision_chk`, `stations_valid_window_chk`, `stations_kind_chk`, `stations_link_pair_chk`
- `station_history` columns `before`, `after`, `diff`, `action`, `snapshot_date`

Use `to_regclass('public.<table>')` for tables and `information_schema.columns` for columns. Use `pg_constraint` for named constraints. In `geography_columns` the column is named `f_geography_column`; in `geometry_columns` it is `f_geometry_column`.

- [ ] **Step 2: Run the check to verify it fails**

Run:

```bash
set -a; source .env; set +a
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: FAIL with `missing postgis` or `missing table operators`.

- [ ] **Step 3: Write `0001_extensions.sql` and `0002_core.sql`**

`0001_extensions.sql`:

```sql
CREATE EXTENSION IF NOT EXISTS postgis;
CREATE EXTENSION IF NOT EXISTS pg_trgm;
CREATE EXTENSION IF NOT EXISTS unaccent;
```

`0002_core.sql` must create, in this order:

1. enums `station_status`, `change_action`, `location_precision`, `data_quality`
2. `operators`
3. `admin_boundaries`
4. `ingest_runs`
5. `stations` with the named constraints from the Schema Contract
6. `station_history` with FK to `ingest_runs`

Use the exact columns and constraints from the Schema Contract. Do not add indexes here; indexes belong to `0006_indexes_triggers.sql`.

- [ ] **Step 4: Apply the migrations and run the check**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: migrations apply; `check-schema.sql` exits 0.

- [ ] **Step 5: Commit**

```bash
git add backend/migrations/0001_extensions.sql backend/migrations/0002_core.sql scripts/check-schema.sql
git commit -m "feat: add core schema"
```

---

### Task 4: Channels, sources, and key-collision checks

**Files:**
- Create: `backend/migrations/0003_channels_sources.sql`
- Create: `scripts/check-constraints.sql`
- Modify: `scripts/check-schema.sql`

**Interfaces:**
- Consumes: `stations(id)`, `stations.business_key`.
- Produces: `station_channels`, `station_sources`; unique indexes `station_channels_station_channel_uq`, `station_sources_identity_uq`; behavioral checks for duplicate keys and null-location precision.

- [ ] **Step 1: Extend `check-schema.sql` for the new tables**

Add assertions for:

- tables `station_channels`, `station_sources`
- columns `station_channels.freq_tx_hz`, `station_channels.freq_rx_hz`, `station_channels.channel_key`, `station_channels.modulation`, `station_sources.source_type`, `station_sources.row_hash`
- constraints `station_channels_station_channel_uq`, `station_channels_freq_tx_chk`, `station_channels_freq_rx_chk`, `station_channels_valid_window_chk`
- unique index `station_sources_identity_uq`

- [ ] **Step 2: Write the failing behavioral checks**

Create `scripts/check-constraints.sql`:

```sql
\set ON_ERROR_STOP on

BEGIN;

-- valid minimal station: no location is allowed only with UNKNOWN precision
INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
VALUES (repeat('a', 64), 'TEST', 'FB', 'UNKNOWN', repeat('b', 64));

-- duplicate business_key must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
    VALUES (repeat('a', 64), 'TEST', 'FB', 'UNKNOWN', repeat('b', 64));
    RAISE EXCEPTION 'duplicate stations.business_key accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- null location with EXACT precision must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO stations (business_key, source_type, station_kind, location_precision, row_hash)
    VALUES (repeat('c', 64), 'TEST', 'FB', 'EXACT', repeat('d', 64));
    RAISE EXCEPTION 'null location with EXACT precision accepted';
  EXCEPTION WHEN check_violation THEN
    NULL;
  END;
END $$;

-- valid channel
INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
SELECT id, repeat('e', 64), 145000000, repeat('f', 64)
FROM stations WHERE business_key = repeat('a', 64);

-- duplicate channel key on the same station must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO station_channels (station_id, channel_key, freq_tx_hz, row_hash)
    SELECT id, repeat('e', 64), 145000000, repeat('f', 64)
    FROM stations WHERE business_key = repeat('a', 64);
    RAISE EXCEPTION 'duplicate station channel accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

-- valid source
INSERT INTO station_sources (station_id, source_type, source_record_id, row_hash)
SELECT id, 'TEST', 'record-1', repeat('1', 64)
FROM stations WHERE business_key = repeat('a', 64);

-- duplicate source identity must fail
DO $$
BEGIN
  BEGIN
    INSERT INTO station_sources (station_id, source_type, source_record_id, row_hash)
    SELECT id, 'TEST', 'record-1', repeat('1', 64)
    FROM stations WHERE business_key = repeat('a', 64);
    RAISE EXCEPTION 'duplicate station source accepted';
  EXCEPTION WHEN unique_violation THEN
    NULL;
  END;
END $$;

ROLLBACK;
```

- [ ] **Step 3: Run the checks to verify they fail**

Run:

```bash
set -a; source .env; set +a
psql "$DATABASE_URL" -f scripts/check-schema.sql
psql "$DATABASE_URL" -f scripts/check-constraints.sql
```

Expected: `check-schema.sql` fails with `missing table station_channels`; `check-constraints.sql` fails with `relation "station_channels" does not exist`.

- [ ] **Step 4: Write `0003_channels_sources.sql`**

Create `station_channels` and `station_sources` with the exact columns, named constraints, and unique index from the Schema Contract. Use `coalesce(source_record_id, '')` in `station_sources_identity_uq`.

- [ ] **Step 5: Apply migrations and rerun checks**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
psql "$DATABASE_URL" -f scripts/check-schema.sql
psql "$DATABASE_URL" -f scripts/check-constraints.sql
```

Expected: both scripts exit 0; no rows remain after `ROLLBACK`.

- [ ] **Step 6: Commit**

```bash
git add backend/migrations/0003_channels_sources.sql scripts/check-schema.sql scripts/check-constraints.sql
git commit -m "feat: add station channels and sources schema"
```

---

### Task 5: Reference and PKP schema

**Files:**
- Create: `backend/migrations/0004_reference.sql`
- Modify: `scripts/check-schema.sql`

**Interfaces:**
- Consumes: `operators(id)`.
- Produces: `network_sites`, `registry_entries`, `reference_channels`, `reference_sectors`, `pkp_lines`, `pkp_gsm_r_segments`.

- [ ] **Step 1: Extend `check-schema.sql`**

Add assertions for:

- tables `network_sites`, `registry_entries`, `reference_channels`, `reference_sectors`, `pkp_lines`, `pkp_gsm_r_segments`
- key columns in each table from the Schema Contract
- `reference_channels.geometry` is `geometry(MultiLineString,4326)`
- `reference_sectors.geometry` is `geometry(MultiPolygon,4326)`
- FK `pkp_gsm_r_segments.line_number` references `pkp_lines.line_number`
- constraints `network_sites_band_chk`, `registry_entries_type_chk`, `reference_channels_group_chk`, `reference_sectors_type_chk`, `pkp_lines_line_number_uq`, `pkp_gsm_r_segments_identity_uq`

For geometry checks, query `geometry_columns` for `f_table_name`, `f_geometry_column`, `srid`, and `type`; compare `upper(type)` to `MULTILINESTRING` / `MULTIPOLYGON`.

- [ ] **Step 2: Run the check to verify it fails**

Run:

```bash
set -a; source .env; set +a
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: FAIL with `missing table network_sites`.

- [ ] **Step 3: Write `0004_reference.sql`**

Create the six tables in this order:

1. `network_sites`
2. `registry_entries`
3. `reference_channels`
4. `reference_sectors`
5. `pkp_lines`
6. `pkp_gsm_r_segments`

Use the exact columns and named constraints from the Schema Contract. Do not insert seed rows; reference data loading is a later plan.

- [ ] **Step 4: Apply migrations and run the check**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: check exits 0.

- [ ] **Step 5: Commit**

```bash
git add backend/migrations/0004_reference.sql scripts/check-schema.sql
git commit -m "feat: add reference and pkp schema"
```

---

### Task 6: Auth, community, and watchdog schema

**Files:**
- Create: `backend/migrations/0005_auth_community.sql`
- Modify: `scripts/check-schema.sql`

**Interfaces:**
- Consumes: `stations(id)`.
- Produces: `users`, `sessions`, `community_reports`, `report_votes`, `watchdogs`.

- [ ] **Step 1: Extend `check-schema.sql`**

Add assertions for:

- tables `users`, `sessions`, `community_reports`, `report_votes`, `watchdogs`
- columns `users.username`, `users.password_hash`, `users.role`, `sessions.token_hash`, `sessions.expires_at`, `community_reports.moderation_status`, `community_reports.reporter_hash`, `report_votes.value`, `watchdogs.is_active`
- constraints `users_username_uq`, `users_role_chk`, `sessions_token_hash_uq`, `community_reports_type_chk`, `community_reports_moderation_chk`, `community_reports_target_chk`, `report_votes_value_chk`, `watchdogs_channel_type_chk`, `watchdogs_target_chk`
- primary key `report_votes_pkey` on `(report_id, user_id)`

- [ ] **Step 2: Run the check to verify it fails**

Run:

```bash
set -a; source .env; set +a
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: FAIL with `missing table users`.

- [ ] **Step 3: Write `0005_auth_community.sql`**

Create the five tables in this order:

1. `users`
2. `sessions`
3. `community_reports`
4. `report_votes`
5. `watchdogs`

Use the exact columns and named constraints from the Schema Contract. `users.role` defaults to `'user'`; `community_reports.moderation_status` defaults to `'PENDING'`; `watchdogs.is_active` defaults to `true`.

- [ ] **Step 4: Apply migrations and run the check**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: check exits 0.

- [ ] **Step 5: Commit**

```bash
git add backend/migrations/0005_auth_community.sql scripts/check-schema.sql
git commit -m "feat: add auth community and watchdog schema"
```

---

### Task 7: Indexes, triggers, and final schema verification

**Files:**
- Create: `backend/migrations/0006_indexes_triggers.sql`
- Modify: `scripts/check-schema.sql`

**Interfaces:**
- Consumes: all tables from Tasks 3–6.
- Produces: the exact index names and `updated_at` triggers from the Schema Contract.

- [ ] **Step 1: Extend `check-schema.sql` for indexes and triggers**

Add assertions for these critical indexes by name in `pg_indexes`:

```text
operators_normalized_name_trgm
admin_boundaries_geom_gist
stations_location_gist
stations_point_b_gist
stations_name_trgm
stations_location_name_trgm
stations_status_idx
stations_source_type_idx
stations_station_kind_idx
stations_callsign_idx
stations_permit_number_idx
stations_last_seen_idx
stations_link_group_key_idx
station_channels_station_idx
station_channels_freq_tx_idx
station_channels_freq_rx_idx
station_channels_modulation_idx
station_channels_status_idx
station_sources_station_idx
station_sources_source_type_idx
station_history_station_date_idx
station_history_snapshot_date_idx
network_sites_location_gist
network_sites_teryt_idx
network_sites_network_type_idx
network_sites_site_ref_idx
registry_entries_type_idx
registry_entries_callsign_idx
registry_entries_mmsi_idx
registry_entries_permit_idx
reference_channels_geom_gist
reference_channels_freq_idx
reference_channels_group_idx
reference_sectors_geom_gist
reference_sectors_type_idx
pkp_gsm_r_segments_line_idx
community_reports_location_gist
community_reports_station_idx
community_reports_user_idx
community_reports_moderation_idx
sessions_user_idx
sessions_expires_idx
watchdogs_center_gist
watchdogs_active_idx
```

Add assertions that function `set_updated_at()` exists and that triggers `stations_set_updated_at`, `station_channels_set_updated_at`, `station_sources_set_updated_at`, `users_set_updated_at`, `community_reports_set_updated_at`, and `watchdogs_set_updated_at` exist on their tables.

- [ ] **Step 2: Run the check to verify it fails**

Run:

```bash
set -a; source .env; set +a
psql "$DATABASE_URL" -f scripts/check-schema.sql
```

Expected: FAIL with `missing index operators_normalized_name_trgm` or `missing function set_updated_at`.

- [ ] **Step 3: Write `0006_indexes_triggers.sql`**

Create the function:

```sql
CREATE OR REPLACE FUNCTION set_updated_at()
RETURNS trigger
LANGUAGE plpgsql
AS $$
BEGIN
  NEW.updated_at = now();
  RETURN NEW;
END;
$$;
```

Create every index from the Schema Contract with the exact names. Create a `BEFORE UPDATE` trigger named `<table>_set_updated_at` for every table that has `updated_at`, using `FOR EACH ROW EXECUTE FUNCTION set_updated_at()`.

- [ ] **Step 4: Apply migrations and run the full check**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
psql "$DATABASE_URL" -f scripts/check-schema.sql
psql "$DATABASE_URL" -f scripts/check-constraints.sql
```

Expected: both exit 0.

- [ ] **Step 5: Prove migrations are idempotent**

Run:

```bash
set -a; source .env; set +a
(cd backend && sqlx migrate run)
```

Expected: exits 0 and reports no pending migrations.

- [ ] **Step 6: Commit**

```bash
git add backend/migrations/0006_indexes_triggers.sql scripts/check-schema.sql
git commit -m "feat: add schema indexes and updated_at triggers"
```

---

### Task 8: Axum health server and API Dockerfile

**Files:**
- Modify: `backend/crates/api-server/Cargo.toml`
- Create: `backend/crates/api-server/src/lib.rs`
- Modify: `backend/crates/api-server/src/main.rs`
- Create: `backend/crates/api-server/tests/health.rs`
- Create: `backend/Dockerfile`
- Create: `backend/.dockerignore`

**Interfaces:**
- Consumes: `DATABASE_URL`, `REDIS_URL`, `API_BIND`, `RUST_LOG`.
- Produces: `pub struct AppState { pub db: sqlx::PgPool, pub redis: deadpool_redis::Pool }`; `pub fn app(state: AppState) -> axum::Router`; `GET /health` → 200 `{"status":"ok"}`; `GET /ready` → 200 `{"status":"ready","db":"ok","redis":"ok"}` or 503 `{"status":"not_ready"}`.

- [ ] **Step 1: Write the failing tests**

Create `backend/crates/api-server/tests/health.rs`:

```rust
use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use tower::ServiceExt;

use api_server::{app, AppState};

#[tokio::test]
async fn health_returns_ok() {
    let response = app(AppState::for_test())
        .oneshot(Request::builder().uri("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = response.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(&body[..], br#"{"status":"ok"}"#);
}

#[tokio::test]
async fn ready_returns_503_when_dependencies_are_down() {
    let response = app(AppState::for_test_unreachable())
        .oneshot(Request::builder().uri("/ready").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run:

```bash
cd backend
cargo test -p api-server
```

Expected: FAIL with unresolved imports `api_server::app` / `api_server::AppState`.

- [ ] **Step 3: Implement `AppState`, `app`, `/health`, `/ready`**

`Cargo.toml` dependencies:

```toml
axum = "0.8.9"
tokio = { version = "1.54.1", features = ["macros", "rt-multi-thread", "signal", "time", "net"] }
tower-http = { version = "0.7.1", features = ["trace", "compression-gzip", "compression-br", "cors"] }
sqlx = { version = "0.9.0", features = ["runtime-tokio", "tls-rustls", "postgres"] }
deadpool-redis = "0.23.1"
serde = { version = "1.0.229", features = ["derive"] }
serde_json = "1.0.154"
tracing = "0.1.44"
tracing-subscriber = { version = "0.3.23", features = ["env-filter"] }
dotenvy = "0.15.7"
anyhow = "1.0.104"

[dev-dependencies]
tower = { version = "0.5.3", features = ["util"] }
http-body-util = "0.1.5"
```

`src/lib.rs` must define:

```rust
use std::time::Duration;

use axum::extract::State;
use axum::http::StatusCode;
use axum::response::Json;
use axum::routing::get;
use axum::Router;
use serde_json::{json, Value};
use tower_http::compression::CompressionLayer;
use tower_http::trace::TraceLayer;

#[derive(Clone)]
pub struct AppState {
    pub db: sqlx::PgPool,
    pub redis: deadpool_redis::Pool,
}

impl AppState {
    pub fn for_test() -> Self {
        Self {
            db: sqlx::postgres::PgPoolOptions::new()
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy("postgres://rf:rf_dev_password@127.0.0.1:5432/rf_platform")
                .expect("lazy postgres pool"),
            redis: deadpool_redis::Config::from_url("redis://127.0.0.1:6379")
                .create_pool(Some(deadpool_redis::Runtime::Tokio1))
                .expect("redis pool"),
        }
    }

    pub fn for_test_unreachable() -> Self {
        Self {
            db: sqlx::postgres::PgPoolOptions::new()
                .acquire_timeout(Duration::from_millis(200))
                .connect_lazy("postgres://rf:rf_dev_password@127.0.0.1:1/rf_platform")
                .expect("lazy postgres pool"),
            redis: deadpool_redis::Config::from_url("redis://127.0.0.1:1")
                .create_pool(Some(deadpool_redis::Runtime::Tokio1))
                .expect("redis pool"),
        }
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .with_state(state)
        .layer(TraceLayer::new_for_http())
        .layer(CompressionLayer::new())
}

async fn health() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn ready(State(state): State<AppState>) -> Result<Json<Value>, (StatusCode, Json<Value>)> {
    let check = async {
        sqlx::query("SELECT 1").execute(&state.db).await?;
        let mut conn = state.redis.get().await.map_err(|e| anyhow::anyhow!(e))?;
        deadpool_redis::redis::cmd("PING")
            .query_async::<String>(&mut conn)
            .await?;
        Ok::<(), anyhow::Error>(())
    };

    match tokio::time::timeout(Duration::from_secs(2), check).await {
        Ok(Ok(())) => Ok(Json(json!({"status": "ready", "db": "ok", "redis": "ok"}))),
        _ => Err((StatusCode::SERVICE_UNAVAILABLE, Json(json!({"status": "not_ready"})))),
    }
}
```

`/health` returns `Json(serde_json::json!({"status": "ok"}))`.

`/ready` must run `SELECT 1` against `state.db` and `PING` against `state.redis`, wrapped in `tokio::time::timeout(Duration::from_secs(2), ...)`. On success return 200 with `{"status":"ready","db":"ok","redis":"ok"}`. On any error or timeout return 503 with `{"status":"not_ready"}`.

`src/main.rs` loads `.env`, initializes tracing, reads `DATABASE_URL`, `REDIS_URL`, `API_BIND` (default `0.0.0.0:8080`), creates `PgPoolOptions::connect_lazy` and a `deadpool_redis` pool, binds `TcpListener`, and serves `app(state)`.

- [ ] **Step 4: Run the tests to verify they pass**

Run:

```bash
cd backend
cargo test -p api-server
cargo build -p api-server
```

Expected: both tests pass; binary builds.

- [ ] **Step 5: Add the API Dockerfile**

`backend/Dockerfile` must be a multi-stage build:

```dockerfile
FROM rust:1.99.1-trixie AS builder
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p api-server
RUN cargo install sqlx-cli --version 0.9.0 --no-default-features --features postgres,rustls

FROM debian:trixie-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=builder /app/target/release/api-server /usr/local/bin/api-server
COPY --from=builder /usr/local/cargo/bin/sqlx /usr/local/bin/sqlx
COPY migrations /app/migrations
WORKDIR /app
EXPOSE 8080
CMD ["api-server"]
```

`backend/.dockerignore`:

```text
target
.git
.env
```

Build context is `backend/`.

- [ ] **Step 6: Build the image**

Run:

```bash
docker build -f backend/Dockerfile -t rf-api:dev backend
```

Expected: image builds successfully.

- [ ] **Step 7: Commit**

```bash
git add backend/crates/api-server backend/Dockerfile backend/.dockerignore
git commit -m "feat: add api health server and dockerfile"
```

---

### Task 9: README and Coolify deployment guide

**Files:**
- Create: `README.md`
- Create: `deploy/coolify.md`
- Create: `scripts/check-docs.sh`

**Interfaces:**
- Consumes: commands and env keys from Tasks 1–8.
- Produces: operator documentation; `scripts/check-docs.sh` exits 0 only when required sections and phrases are present.

- [ ] **Step 1: Write the failing docs check**

Create `scripts/check-docs.sh`:

```bash
#!/usr/bin/env bash
set -euo pipefail

require() {
  local file="$1"
  local needle="$2"
  if ! grep -Fq "$needle" "$file"; then
    echo "missing in $file: $needle" >&2
    exit 1
  fi
}

require README.md "docker compose up -d --wait"
require README.md "sqlx migrate run"
require README.md "GET /health"
require README.md "CC BY 4.0"
require README.md "RODO"

require deploy/coolify.md "Manual deployments only"
require deploy/coolify.md "sqlx migrate run --source /app/migrations"
require deploy/coolify.md "postgis/postgis:18-3.6"
require deploy/coolify.md "SeaweedFS"
require deploy/coolify.md "Redis"
require deploy/coolify.md "Backups"

require .env.example "DATABASE_URL="
require .env.example "REDIS_URL="
require .env.example "S3_ENDPOINT="
require .env.example "SESSION_SECRET="

if grep -Fq "S3_SECRET_KEY=secret" deploy/coolify.md; then
  echo "production docs must not contain local dev S3 credentials" >&2
  exit 1
fi

echo "docs ok"
```

Run it before writing the docs:

```bash
chmod +x scripts/check-docs.sh
./scripts/check-docs.sh
```

Expected: FAIL with `README.md: No such file or directory`.

- [ ] **Step 2: Write `README.md`**

Required sections and exact phrases:

- `# RF Platform`
- Overview: Polish RF/spectrum intelligence platform, self-hosted, private.
- Architecture: Rust workspace, PostGIS, Redis, S3-compatible storage.
- Repository layout: match the File Structure section.
- Prerequisites: Docker Compose v2, Rust 1.99.1, `sqlx-cli`, `psql`.
- Quickstart: `cp .env.example .env`, `make up`, `cargo install sqlx-cli --version 0.9.0 --no-default-features --features postgres,rustls`, `make migrate`, `(cd backend && cargo run -p api-server)`, `curl http://localhost:8080/health`.
- Environment variables: table of keys from `.env.example`.
- Database: explain `stations` / `station_channels` / `station_sources`, and that `location` may be null only with `UNKNOWN`.
- API: `GET /health`, `GET /ready`.
- Data sources and licenses: UKE (CC BY 4.0), GUGiK, OpenFreeMap/OSM, OpenAIP (CC BY-NC 4.0, later), community sources (cache + attribution + link).
- RODO: no personal data from amateur club records; callsign + city + technical parameters only.
- Roadmap: Step 2 core-models, Step 3 ingestor, Step 4 API/RF, Step 5 frontend, Step 6 live/watchdog.
- Troubleshooting: ports 5432/6379/8333, `docker compose logs`, `sqlx migrate info`.

- [ ] **Step 3: Write `deploy/coolify.md`**

Required content:

- Resource list: PostGIS, Redis, SeaweedFS, API, later frontend/workers/watchdog.
- PostGIS: image `postgis/postgis:18-3.6`, env, persistent volume `/var/lib/postgresql` (PostgreSQL 18 path), scheduled backups to S3.
- Redis: image `redis:8.10.2-alpine`, cache only, no backup.
- SeaweedFS: one-click service, persistent volume, S3 credentials, bucket `rf-raw`.
- API: Git app, base directory `backend`, Dockerfile `Dockerfile`, port 8080, healthcheck `/health`, env `DATABASE_URL`, `REDIS_URL`, `API_BIND`, `RUST_LOG`.
- Pre-deployment command: `sqlx migrate run --source /app/migrations`.
- Manual deploy only: set **Manual deployments only** in Advanced > Deployment > Auto deploy; no Git webhooks, no preview deployments.
- Domains: temporary Coolify/`sslip.io` domains until a real domain is supplied.
- Backups: PostGIS scheduled dumps to S3; SeaweedFS volume backup; Redis is disposable.
- No dev credentials in production docs.

- [ ] **Step 4: Run the docs check**

```bash
chmod +x scripts/check-docs.sh
./scripts/check-docs.sh
```

Expected: `docs ok`.

- [ ] **Step 5: Commit**

```bash
git add README.md deploy/coolify.md scripts/check-docs.sh
git commit -m "docs: add readme and coolify deployment guide"
```

---

### Task 10: CI validation without deployment

**Files:**
- Create: `.github/workflows/ci.yml`

**Interfaces:**
- Consumes: workspace, migrations, schema checks, docs.
- Produces: GitHub Actions workflow `ci` with jobs `test` and `migrations`; no deploy job.

- [ ] **Step 1: Verify the workflow is absent**

Run:

```bash
test -f .github/workflows/ci.yml && echo present || echo absent
```

Expected: `absent`.

- [ ] **Step 2: Write `.github/workflows/ci.yml`**

The workflow must:

- trigger on `push` and `pull_request`
- use `ubuntu-latest`
- start a `postgis/postgis:18-3.6` service with `POSTGRES_USER=rf`, `POSTGRES_PASSWORD=rf_dev_password`, `POSTGRES_DB=rf_platform`, port 5432, and a `pg_isready` healthcheck
- install Rust 1.99.1 with `rustfmt` and `clippy`
- run `(cd backend && cargo fmt --all --check)`
- run `(cd backend && cargo clippy --workspace --all-targets -- -D warnings)`
- run `(cd backend && cargo test --workspace)`
- run `(cd backend && cargo build --workspace)`
- install `sqlx-cli` 0.9.0 with `--no-default-features --features postgres,rustls`
- install `postgresql-client`
- run `(cd backend && sqlx migrate run)` with `DATABASE_URL=postgres://rf:rf_dev_password@localhost:5432/rf_platform`
- run `psql "$DATABASE_URL" -f scripts/check-schema.sql`
- run `psql "$DATABASE_URL" -f scripts/check-constraints.sql`
- run `./scripts/check-docs.sh`
- contain **no deploy, no webhook, no Coolify step**

- [ ] **Step 3: Validate the YAML and confirm no deploy job**

Run:

```bash
python3 -c "import yaml; yaml.safe_load(open('.github/workflows/ci.yml')); print('yaml ok')"
if grep -Eiq 'deploy|coolify|webhook' .github/workflows/ci.yml; then echo "deploy step found" >&2; exit 1; fi
```

Expected: `yaml ok` and exit 0.

- [ ] **Step 4: Commit**

```bash
git add .github/workflows/ci.yml
git commit -m "ci: add validation workflow without deployment"
```

---

### Task 11: Foundation smoke test

**Files:**
- Create: `scripts/smoke.sh`
- Modify: `Makefile` only if `smoke` is missing

**Interfaces:**
- Consumes: compose, migrations, schema checks, API binary.
- Produces: `make smoke` exits 0 only when infrastructure is healthy, schema is valid, constraints hold, tests pass, and `/health` + `/ready` respond correctly.

- [ ] **Step 1: Verify the smoke script is absent**

Run:

```bash
test -f scripts/smoke.sh && echo present || echo absent
```

Expected: `absent`.

- [ ] **Step 2: Write `scripts/smoke.sh`**

```bash
#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")/.."

if [[ ! -f .env ]]; then
  echo "missing .env; run: cp .env.example .env" >&2
  exit 1
fi

set -a
source .env
set +a

docker compose up -d --wait
docker compose ps

(cd backend && sqlx migrate run)
(cd backend && sqlx migrate run) # idempotency check

docker compose exec -T postgis psql -U rf -d rf_platform < scripts/check-schema.sql
docker compose exec -T postgis psql -U rf -d rf_platform < scripts/check-constraints.sql
./scripts/check-docs.sh

(cd backend && cargo test --workspace)

(cd backend && cargo build -p api-server)
(cd backend && ./target/debug/api-server > /tmp/rf-api-smoke.log 2>&1 & echo $! > /tmp/rf-api-smoke.pid)
trap 'kill "$(cat /tmp/rf-api-smoke.pid)" 2>/dev/null || true' EXIT

for _ in $(seq 1 30); do
  if curl -fsS http://localhost:8080/health >/dev/null 2>&1; then
    break
  fi
  sleep 1
done

curl -fsS http://localhost:8080/health | grep -q '"status":"ok"'
curl -fsS http://localhost:8080/ready | grep -q '"status":"ready"'

echo "smoke ok"
```

- [ ] **Step 3: Run the smoke test**

```bash
chmod +x scripts/smoke.sh
make smoke
```

Expected: `smoke ok`; API process is killed by the trap.

- [ ] **Step 4: Commit**

```bash
git add scripts/smoke.sh Makefile
git commit -m "test: add foundation smoke test"
```

---

## Execution Handoff

This plan produces a working foundation: infrastructure starts, migrations apply, schema checks pass, constraints reject bad keys/null locations, and the API reports health/readiness.

After this plan, the next plans are:

1. `core-models` — coordinate/ITU/frequency/date parsers and key/hash functions, tested against real UKE rows.
2. `uke-ingestor` — dane.gov.pl client, RRL/broadcast/amateur/airport/PWP/radiolink/GSM parsers, diff engine, S3 archive.
3. `api-server + rf-engine` — MVT, scanner, history, LOS, CHIRP.
4. `frontend` — Vite 8 + React 19 + MapLibre 6 + OpenFreeMap `dark`, drawer, time-travel, export, admin.
5. `live-workers + watchdog` — BrandMeister, FM Poland, SondeHub, WebSDR, alerts.

Do not start Step 2 until this plan's smoke test passes and the schema checks are green.
